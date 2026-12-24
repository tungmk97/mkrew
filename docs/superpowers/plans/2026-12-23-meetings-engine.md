# Meetings Engine Implementation Plan (part 1, plan A)

> Merged as protocol 69, ADR 0132.

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The daemon can run a live meeting: capture the client's sound and the user's microphone, stream both to Soniox, turn the answers into saved English and Vietnamese segments, and serve meetings, notes and project keywords over the socket.

**Architecture:** `mkrew-core::meeting` holds the pure rules (segments, keywords, provider messages).
`mkrew-daemon::meeting` holds the devices, one task per provider stream (with reconnect), and one task for the live meeting that owns both sources, saves segments and broadcasts updates.
The UI (plan B) only talks `meeting.*` and `glossary.*`.

**Tech Stack:** Rust 2024, cpal 0.18.2 (Windows only), tokio, tokio-tungstenite 0.30 over rustls 0.23 (ring), rusqlite, keyring 3.6.

**Spec:** `docs/superpowers/specs/2026-12-23-meetings-live-design.md`, with its results in section 5. Executors read it and this plan.

**What follows:** Plan B (UI: `+` item, list, setup, live view, notes, keywords, title bar indicator, quit and update questions, `[meeting]` settings) is written when this plan is implemented, from its final types.
Until then the feature has no visible part.

## Planning amendments

Found while planning from the code; they refine spec sections 6, 7 and 11. Task 8 copies them into the spec.

- The daemon has no id per client, so it cannot see which client left. `meeting.probe` is a lease of 10 s that the UI renews every 5 s.
- `meeting.status` is also a request, because a UI that connects later must learn about a live meeting.
- Broadcast events can be dropped for a slow client. `meeting.update` carries `rev`, which grows by one; a gap tells the UI to call `meeting.get`.
- The buffer for a reconnect keeps every block that Soniox has not finished, instead of tracking pongs. The same buffer feeds a new stream when a reconnect is refused.
- A word that a replacement stream repeats is dropped by its time.
- `mk web` refuses `meeting.*` and `glossary.*` and never forwards their events: transcripts stay off the phone page.
- The keyword size counts what is sent: each English term goes out twice (recognition and translation).

## Global Constraints

- Work in the worktree `.worktrees/meetings` on branch `feat/meetings`, created from `master` by superpowers:using-git-worktrees. Give every omp tool path as an absolute path or one starting with `.worktrees/meetings/`, and set `cwd` for `bash`.
- Build with `CARGO_TARGET_DIR=C:/Users/NguyenTung/Workspace/PersonalProject/mkrew-build-kit/mkrew/target` and `-j 4`; daemon e2e with `-j 2`. Run `cargo` from the omp shell, not through Git Bash, whose `link` hides the MSVC linker. `touch` changed sources before a build you test (worktrees share `target/`).
- After a protocol change run `cargo build -p mkrew-cli -p mkrew-fakeagent --bins -j 4` before `cargo test -p mkrew-daemon --test daemon -j 2`.
- Numbers: `PROTOCOL_VERSION` 67 -> 68, migration `0026_meeting.sql`, ADR `0129-meetings.md`. Re-check all three at the start of Tasks 1, 3 and 8 and at merge time.
- No test uses the network, a real audio device or the real keyring. The fake provider listens on `127.0.0.1`.
- The API key and all meeting text (transcript, translation, notes, keywords) never reach a log line, an error, or a `Debug` of a request or event that is logged. The key is a `Secret`. The WebSocket library logs message contents at `trace`, so the daemon's log filter caps it (Task 8 Step 3).
- The provider URL can be changed only by `MKREW_MEETING_URL`, and only to `ws://127.0.0.1:<port>`: the key must not leave for another host.
- `cpal` is a Windows-only dependency of the daemon. On other systems `meeting.devices` answers `available: false` and `meeting.start` is refused.
- Limits: blocks of 100 ms, 16 kHz, mono, 16-bit; quiet slack 200 ms; ping every 5 s; reconnect window 10 s; replayed audio at most 5 minutes; stream replaced after 290 minutes; save every 500 ms; loudness every 200 ms; finish wait 10 s; retry waits 1 s doubling to 30 s; segment split after 240 characters at a sentence end; keywords 8,000 characters.
- `unsafe_code = "deny"`. No `unwrap`/`expect` outside tests unless provably infallible (comment why). `cargo clippy --workspace --all-targets -- -D warnings` clean.
- Commit only the task's files, Conventional Commits, configured git identity, no co-author line, never push. The user approves `Cargo.toml` changes by approving this plan. No em dash in docs, one sentence per line.

## Review Focus

- The connection drops in the middle of a sentence. Expect no missing and no repeated words. [Task 6 `a_dropped_connection_resumes_without_loss`; Task 7 `a_lost_stream_is_replaced_without_repeating_words`]
- The provider is unreachable for longer than the buffer holds. Expect a gap row, not silently missing speech. [Task 7 `audio_beyond_the_buffer_leaves_a_gap`]
- The headphones are unplugged during a call. Expect the source to come back on the new default device with correct times, and the other source not to stop. [Task 7 `a_lost_default_device_is_opened_again`]
- The key is wrong or the credit is used up. Expect the provider's reason in the status and notes that still save. [Task 7 `a_refused_key_stops_sending_and_shows_why`; Task 8 e2e]
- Two clients start a meeting at once. Expect one live meeting and `invalid_state` for the other. [Task 8 e2e `only_one_meeting_is_live`]

---

### Task 1: Protocol 68

**Files:**
- Create: `crates/mkrew-protocol/src/meeting.rs`, `crates/mkrew-protocol/src/meeting/tests.rs`
- Modify: `crates/mkrew-protocol/src/lib.rs`, `crates/mkrew-protocol/src/message.rs`
- Modify: `crates/mkrew-cli/src/web/relay.rs` (`daemon_request`, `for_browser`)
- Modify: `crates/mkrew-ui/src/redraw.rs`, `crates/mkrew-ui/src/sidebar.rs` (exhaustive `Event` matches)

**Interfaces:**
- Produces: every type below, re-exported from `mkrew_protocol`; `Request::{MeetingList, MeetingGet, MeetingStatus, MeetingDevices, MeetingProbe, MeetingSetKey, MeetingTestKey, MeetingStart, MeetingSet, MeetingStop, MeetingUpdateInfo, MeetingRemove, GlossaryGet, GlossarySave}`; `Event::{MeetingUpdate, MeetingStatus, MeetingLevel}`; `Request::is_meeting()`; `Event::is_meeting()`.

- [ ] **Step 1: Write the failing tests**

`crates/mkrew-protocol/src/meeting/tests.rs`:

```rust
use super::*;
use crate::message::{Event, Message, Request};
use serde_json::json;

fn id(n: u128) -> Ulid {
    Ulid::from_parts(1_700_000_000_000, n)
}

fn wire(request: Request) -> serde_json::Value {
    let message = Message::Request { id: 7, request };
    let value = serde_json::to_value(&message).unwrap();
    assert_eq!(serde_json::from_value::<Message>(value.clone()).unwrap(), message);
    value
}

#[test]
fn requests_have_their_wire_names_and_are_meeting_requests() {
    let glossary = Glossary {
        description: "Payments".into(),
        terms: vec![Term { source: "rollback".into(), target: None }],
    };
    let all = [
        ("meeting.list", Request::MeetingList(MeetingListParams { project_id: id(1), query: None })),
        ("meeting.get", Request::MeetingGet(MeetingRef { id: id(2) })),
        ("meeting.status", Request::MeetingStatus),
        ("meeting.devices", Request::MeetingDevices),
        ("meeting.probe", Request::MeetingProbe(MeetingProbeParams::default())),
        ("meeting.set_key", Request::MeetingSetKey(MeetingSetKeyParams { key: Secret("k".into()) })),
        ("meeting.test_key", Request::MeetingTestKey),
        ("meeting.start", Request::MeetingStart(MeetingStartParams {
            project_id: id(1), title: "Weekly".into(), output: String::new(),
            input: String::new(), translate: true,
        })),
        ("meeting.set", Request::MeetingSet(MeetingSetParams::default())),
        ("meeting.stop", Request::MeetingStop),
        ("meeting.update_info", Request::MeetingUpdateInfo(MeetingInfoParams {
            id: id(2), title: None, notes: Some("n".into()),
        })),
        ("meeting.remove", Request::MeetingRemove(MeetingRef { id: id(2) })),
        ("glossary.get", Request::GlossaryGet(GlossaryRef { project_id: id(1) })),
        ("glossary.save", Request::GlossarySave(GlossarySaveParams { project_id: id(1), glossary })),
    ];
    for (name, request) in all {
        assert!(request.is_meeting(), "{name}");
        assert_eq!(wire(request)["method"], name);
    }
    assert!(!Request::DaemonStatus.is_meeting());
}

#[test]
fn the_key_never_shows_in_debug() {
    let request = Request::MeetingSetKey(MeetingSetKeyParams { key: Secret("abc123".into()) });
    assert!(!format!("{request:?}").contains("abc123"));
}

#[test]
fn an_update_event_keeps_its_segments() {
    let event = Event::MeetingUpdate(MeetingUpdate {
        id: id(2),
        rev: 3,
        segments: vec![Segment {
            seq: 0,
            kind: SegmentKind::Speech,
            source: MeetingSource::Client,
            speaker: Some("1".into()),
            start_ms: 0,
            end_ms: 900,
            text: "Hello".into(),
            translation: Some("Xin chao".into()),
        }],
        pending: vec![PendingText {
            source: MeetingSource::Me,
            speaker: None,
            text: "And".into(),
        }],
    });
    assert!(event.is_meeting());
    let value = serde_json::to_value(Message::Event(event.clone())).unwrap();
    assert_eq!(value["event"], "meeting.update");
    assert_eq!(value["data"]["segments"][0]["source"], json!("client"));
    assert_eq!(serde_json::from_value::<Message>(value).unwrap(), Message::Event(event));
}
```

In `relay.rs` tests add:

```rust
    #[test]
    fn meetings_stay_off_the_phone_page() {
        let text = r#"{"type":"request","id":4,"method":"meeting.stop"}"#;
        assert!(matches!(daemon_request(text), FromBrowser::Reply(r) if r.contains("no meetings")));
        let status = Event::MeetingStatus(mkrew_protocol::MeetingStatus::default());
        assert!(!for_browser(&Frame::Message(Message::Event(status))));
    }
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-protocol -j 4 meeting`

Expected: compile errors, the module and the variants do not exist.

- [ ] **Step 3: Write the types**

`crates/mkrew-protocol/src/meeting.rs`:

```rust
//! Meetings (spec 2026-12-23, ADR 0129): `meeting.*` and `glossary.*`.

use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::db::Secret;

#[cfg(test)]
mod tests;

/// What a glossary may hold, counted by `mkrew_core::meeting::glossary_size`.
pub const GLOSSARY_CHARS_MAX: usize = 8_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeetingState {
    Live,
    Ended,
    /// The daemon stopped while it was live.
    Interrupted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeetingSource {
    /// What the computer plays.
    Client,
    /// The microphone.
    Me,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentKind {
    Speech,
    /// Audio that never reached the provider.
    Gap,
    /// Speaker numbers start again after this row.
    SpeakersReset,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Meeting {
    pub id: Ulid,
    pub project_id: Ulid,
    pub title: String,
    /// Unix ms.
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub state: MeetingState,
}

/// One row of a transcript. Times are ms from the start of the meeting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    pub seq: u32,
    pub kind: SegmentKind,
    pub source: MeetingSource,
    pub speaker: Option<String>,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub translation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingDetail {
    pub meeting: Meeting,
    pub notes: String,
    /// By `start_ms`, then `seq`.
    pub segments: Vec<Segment>,
}

/// Text the provider may still change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingText {
    pub source: MeetingSource,
    pub speaker: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Term {
    pub source: String,
    /// `None` keeps the English word in the translation.
    pub target: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Glossary {
    pub description: String,
    pub terms: Vec<Term>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDevices {
    /// This system can run a meeting.
    pub available: bool,
    pub outputs: Vec<String>,
    pub inputs: Vec<String>,
    pub has_key: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceState {
    Connecting,
    Live,
    Reconnecting,
    /// The device is gone; a default device is looked for again.
    DeviceLost,
    /// Sending stopped; `error` says why.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceStatus {
    pub source: MeetingSource,
    pub state: SourceState,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveMeeting {
    pub meeting: Meeting,
    pub translate: bool,
    pub output: String,
    pub input: String,
    pub sources: Vec<SourceStatus>,
}

/// Result of `meeting.status` and content of its event.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingStatus {
    pub live: Option<LiveMeeting>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingUpdate {
    pub id: Ulid,
    /// Grows by one per event; after a gap the client calls `meeting.get`.
    pub rev: u64,
    /// New and changed rows.
    pub segments: Vec<Segment>,
    /// All text that is not final now.
    pub pending: Vec<PendingText>,
}

/// Loudness (RMS, 0..=1) of a live meeting or a probe.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MeetingLevel {
    pub client: f32,
    pub me: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingListParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub query: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingRef {
    pub id: Ulid,
}

/// Device names; `""` is the system default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingProbeParams {
    pub output: String,
    pub input: String,
    /// Keeps the probe for 10 s; `false` ends it.
    pub on: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingSetKeyParams {
    /// Empty deletes the stored key.
    pub key: Secret,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingStartParams {
    pub project_id: Ulid,
    pub title: String,
    pub output: String,
    pub input: String,
    pub translate: bool,
}

/// Changes to the live meeting. Any of them also restarts a source that failed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingSetParams {
    #[serde(default)]
    pub translate: Option<bool>,
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub input: Option<String>,
    #[serde(default)]
    pub apply_keywords: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingInfoParams {
    pub id: Ulid,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlossaryRef {
    pub project_id: Ulid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlossarySaveParams {
    pub project_id: Ulid,
    pub glossary: Glossary,
}
```

In `lib.rs`: `pub mod meeting;`, `pub use meeting::*;`, `PROTOCOL_VERSION: u32 = 68`.

In `message.rs`, after `TspEvent` in `Request`:

```rust
    /// A workspace's meetings, newest first, without segments (spec 2026-12-23 section 11).
    #[serde(rename = "meeting.list")]
    MeetingList(MeetingListParams),
    /// One [`MeetingDetail`].
    #[serde(rename = "meeting.get")]
    MeetingGet(MeetingRef),
    /// The live meeting, if any ([`MeetingStatus`]).
    #[serde(rename = "meeting.status")]
    MeetingStatus,
    /// [`AudioDevices`] of this computer and whether a key is stored.
    #[serde(rename = "meeting.devices")]
    MeetingDevices,
    /// Loudness only: nothing is sent or saved. A lease of 10 s.
    #[serde(rename = "meeting.probe")]
    MeetingProbe(MeetingProbeParams),
    #[serde(rename = "meeting.set_key")]
    MeetingSetKey(MeetingSetKeyParams),
    #[serde(rename = "meeting.test_key")]
    MeetingTestKey,
    /// Returns the new [`Meeting`]; `invalid_state` while another one is live.
    #[serde(rename = "meeting.start")]
    MeetingStart(MeetingStartParams),
    #[serde(rename = "meeting.set")]
    MeetingSet(MeetingSetParams),
    /// Returns the ended [`Meeting`] once the last text arrived.
    #[serde(rename = "meeting.stop")]
    MeetingStop,
    #[serde(rename = "meeting.update_info")]
    MeetingUpdateInfo(MeetingInfoParams),
    #[serde(rename = "meeting.remove")]
    MeetingRemove(MeetingRef),
    #[serde(rename = "glossary.get")]
    GlossaryGet(GlossaryRef),
    #[serde(rename = "glossary.save")]
    GlossarySave(GlossarySaveParams),
```

In `impl Request`, and a new `impl Event`:

```rust
    /// A `meeting.*` or `glossary.*` request. `mk web` refuses them.
    pub fn is_meeting(&self) -> bool {
        matches!(
            self,
            Request::MeetingList(_)
                | Request::MeetingGet(_)
                | Request::MeetingStatus
                | Request::MeetingDevices
                | Request::MeetingProbe(_)
                | Request::MeetingSetKey(_)
                | Request::MeetingTestKey
                | Request::MeetingStart(_)
                | Request::MeetingSet(_)
                | Request::MeetingStop
                | Request::MeetingUpdateInfo(_)
                | Request::MeetingRemove(_)
                | Request::GlossaryGet(_)
                | Request::GlossarySave(_)
        )
    }
```

```rust
impl Event {
    /// Meeting text and state, which `mk web` never forwards.
    pub fn is_meeting(&self) -> bool {
        matches!(
            self,
            Event::MeetingUpdate(_) | Event::MeetingStatus(_) | Event::MeetingLevel(_)
        )
    }
}
```

In `Event`:

```rust
    #[serde(rename = "meeting.update")]
    MeetingUpdate(MeetingUpdate),
    #[serde(rename = "meeting.status")]
    MeetingStatus(MeetingStatus),
    #[serde(rename = "meeting.level")]
    MeetingLevel(MeetingLevel),
```

- [ ] **Step 4: Update the exhaustive matches and the relay**

`relay.rs`, after the `is_db` arm, and in `for_browser`:

```rust
        Ok(Message::Request { request, .. }) if request.is_meeting() => {
            refuse("the web client has no meetings".into())
        }
```

```rust
fn for_browser(frame: &Frame) -> bool {
    !matches!(frame, Frame::Message(Message::Event(e))
        if e.is_meeting() || matches!(e, Event::TspUpdate(_)))
}
```

`redraw.rs` (plan B gives them a pane) and the two `Event` matches of `sidebar.rs` at about lines 629 to 673, in the arms that list events the sidebar does not draw:

```rust
        // No view draws meetings yet.
        Event::MeetingUpdate(_) | Event::MeetingStatus(_) | Event::MeetingLevel(_) => false,
```

```rust
            | Event::MeetingUpdate(_)
            | Event::MeetingStatus(_)
            | Event::MeetingLevel(_)
```

- [ ] **Step 5: Run the tests**

Run: `cargo test -p mkrew-protocol -j 4`, `cargo test -p mkrew-cli -j 4 relay`, `cargo clippy -p mkrew-protocol -p mkrew-cli -p mkrew-ui --all-targets -j 4 -- -D warnings`

Expected: all pass, clippy clean.

- [ ] **Step 6: Commit**

```bash
git commit -m "feat(protocol): meeting and glossary messages (protocol 68)"
```

---

### Task 2: Pure meeting rules

**Files:**
- Create: `crates/mkrew-core/src/meeting.rs`, `crates/mkrew-core/src/meeting/tests.rs`
- Modify: `crates/mkrew-core/src/lib.rs` (`pub mod meeting;`)

**Interfaces:**
- Consumes: `Glossary`, `Term`, `GLOSSARY_CHARS_MAX` from Task 1.
- Produces:
  - `Token`, `Reply` (serde types of the provider), `Reply::done_ms(&self) -> u64`
  - `Segmenter::new(offset_ms: i64, skip_until_ms: i64)`, `Segmenter::step(&mut self, &[Token]) -> Step`
  - `Step { changed: Vec<(u32, Draft)>, pending: Vec<(Option<String>, String)> }`
  - `Draft { speaker, start_ms, end_ms, text, translation }`
  - `start_request(source_is_client: bool, translate: bool, &Glossary) -> String`
  - `glossary_size(&Glossary) -> usize`, `clean_glossary(Glossary) -> Result<Glossary, String>`, `parse_terms(&str) -> Vec<Term>`

- [ ] **Step 1: Write the failing tests**

`crates/mkrew-core/src/meeting/tests.rs`:

```rust
use super::*;

fn word(text: &str, start: u64, end: u64, speaker: &str) -> Token {
    Token {
        text: text.into(),
        is_final: true,
        start_ms: Some(start),
        end_ms: Some(end),
        speaker: Some(speaker.into()),
        translation_status: Some("original".into()),
    }
}

fn vi(text: &str) -> Token {
    Token {
        text: text.into(),
        is_final: true,
        start_ms: None,
        end_ms: None,
        speaker: None,
        translation_status: Some("translation".into()),
    }
}

fn end() -> Token {
    Token { text: "<end>".into(), ..vi("") }
}

#[test]
fn phrases_and_their_translations_join_in_one_segment() {
    let mut s = Segmenter::new(1_000, i64::MIN);
    s.step(&[word("We need", 0, 300, "1"), word(" it.", 300, 500, "1"), vi("Chúng tôi cần nó.")]);
    let step = s.step(&[word(" Today.", 600, 900, "1"), vi(" Hôm nay."), end()]);
    assert_eq!(step.changed.len(), 1);
    let (index, draft) = &step.changed[0];
    assert_eq!((*index, draft.start_ms, draft.end_ms), (0, 1_000, 1_900));
    assert_eq!(draft.text, "We need it. Today.");
    assert_eq!(draft.translation.as_deref(), Some("Chúng tôi cần nó. Hôm nay."));
}

#[test]
fn an_endpoint_and_a_new_speaker_open_a_new_segment() {
    let mut s = Segmenter::new(0, i64::MIN);
    s.step(&[word("Yes.", 0, 200, "1"), end()]);
    let step = s.step(&[word(" Good.", 400, 600, "1"), word(" And you?", 700, 900, "2")]);
    let texts: Vec<_> = step.changed.iter().map(|(i, d)| (*i, d.text.as_str())).collect();
    assert_eq!(texts, [(1, "Good."), (2, "And you?")]);
}

#[test]
fn a_translation_after_the_endpoint_still_reaches_its_words() {
    let mut s = Segmenter::new(0, i64::MIN);
    s.step(&[word("Yes.", 0, 200, "1"), end()]);
    let step = s.step(&[vi("Vâng.")]);
    assert_eq!(step.changed[0].0, 0);
    assert_eq!(step.changed[0].1.translation.as_deref(), Some("Vâng."));
}

#[test]
fn long_speech_splits_at_a_sentence_end() {
    let mut s = Segmenter::new(0, i64::MIN);
    s.step(&[word(&"a".repeat(241), 0, 100, "1")]);
    // Long, but not at a sentence end: still the same segment.
    assert_eq!(s.step(&[word(" b.", 100, 200, "1")]).changed[0].0, 0);
    assert_eq!(s.step(&[word(" Next", 200, 300, "1")]).changed[0].0, 1);
}

#[test]
fn text_that_is_not_final_is_only_pending() {
    let mut s = Segmenter::new(0, i64::MIN);
    let open = Token { is_final: false, ..word("And the", 0, 200, "2") };
    let step = s.step(&[open]);
    assert!(step.changed.is_empty());
    assert_eq!(step.pending, [(Some("2".into()), "And the".to_owned())]);
    assert!(s.step(&[]).pending.is_empty());
}

#[test]
fn words_repeated_by_a_replacement_stream_are_dropped_with_their_translation() {
    // The old stream ended at 5,000 ms; the new one starts again at 4,000 ms.
    let mut s = Segmenter::new(4_000, 5_000);
    let step = s.step(&[
        word("old", 500, 1_000, "1"),
        vi("cũ"),
        word(" new", 1_100, 1_500, "1"),
        vi("mới"),
    ]);
    assert_eq!(step.changed.len(), 1);
    assert_eq!(step.changed[0].1.text, "new");
    assert_eq!(step.changed[0].1.translation.as_deref(), Some("mới"));
}

#[test]
fn audio_is_done_when_no_text_is_open() {
    let reply = |json: &str| serde_json::from_str::<Reply>(json).unwrap();
    let quiet = reply(r#"{"tokens":[],"final_audio_proc_ms":1000,"total_audio_proc_ms":9000}"#);
    // Two seconds stay in the buffer: words there may not have appeared yet.
    assert_eq!(quiet.done_ms(), 7_000);
    let open = reply(
        r#"{"tokens":[{"text":"a","is_final":false,"start_ms":1,"end_ms":2}],
            "final_audio_proc_ms":1000,"total_audio_proc_ms":9000}"#,
    );
    assert_eq!(open.done_ms(), 1_000);
}

#[test]
fn keywords_reach_the_start_request() {
    let glossary = Glossary {
        description: "Payment service".into(),
        terms: vec![
            Term { source: "rollback plan".into(), target: Some("kế hoạch khôi phục".into()) },
            Term { source: "staging".into(), target: None },
        ],
    };
    let client: serde_json::Value =
        serde_json::from_str(&start_request(true, true, &glossary)).unwrap();
    assert_eq!(client["translation"]["target_language"], "vi");
    assert_eq!(client["enable_speaker_diarization"], true);
    assert_eq!(client["enable_reconnect"], true);
    assert_eq!(client["context"]["text"], "Payment service");
    assert_eq!(client["context"]["terms"][1], "staging");
    assert_eq!(client["context"]["translation_terms"][1]["target"], "staging");
    let me: serde_json::Value = serde_json::from_str(&start_request(false, true, &glossary)).unwrap();
    assert!(me.get("translation").is_none() && me.get("enable_speaker_diarization").is_none());
    let plain: serde_json::Value =
        serde_json::from_str(&start_request(true, false, &Glossary::default())).unwrap();
    assert!(plain.get("context").is_none() && plain.get("translation").is_none());
}

#[test]
fn pasted_lines_become_terms() {
    let terms = parse_terms("rollback = khôi phục\n\n staging \nA=B=C\n = nothing\nkeep =");
    let pairs: Vec<_> = terms.iter().map(|t| (t.source.as_str(), t.target.as_deref())).collect();
    assert_eq!(
        pairs,
        [("rollback", Some("khôi phục")), ("staging", None), ("A", Some("B=C")), ("keep", None)]
    );
}

#[test]
fn a_glossary_is_trimmed_and_checked() {
    let term = |s: &str, t: Option<&str>| Term { source: s.into(), target: t.map(Into::into) };
    let clean = clean_glossary(Glossary {
        description: " d ".into(),
        terms: vec![term(" API ", Some(" ")), term("  ", None)],
    })
    .unwrap();
    assert_eq!(clean.description, "d");
    assert_eq!(clean.terms, [term("API", None)]);
    let twice = Glossary { terms: vec![term("API", None), term("api", None)], ..Default::default() };
    assert!(clean_glossary(twice).unwrap_err().contains("api"));
    let big = Glossary { description: "x".repeat(8_001), ..Default::default() };
    assert!(clean_glossary(big).unwrap_err().contains("8000"));
}
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-core -j 4 meeting`

Expected: compile errors, nothing is defined.

- [ ] **Step 3: Write the module**

`crates/mkrew-core/src/meeting.rs`:

```rust
//! Pure rules of a meeting (spec 2026-12-23): the provider's messages, segments, keywords.

use std::collections::{BTreeMap, HashSet};

use mkrew_protocol::{GLOSSARY_CHARS_MAX, Glossary, Term};
use serde::Deserialize;
use serde_json::json;

#[cfg(test)]
mod tests;

/// A segment longer than this ends at the next sentence end.
const SEGMENT_CHARS: usize = 240;
/// Audio kept behind the provider's position while no text is open.
const DONE_MARGIN_MS: u64 = 2_000;

#[derive(Debug, Clone, Deserialize)]
pub struct Token {
    pub text: String,
    #[serde(default)]
    pub is_final: bool,
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
    pub speaker: Option<String>,
    pub translation_status: Option<String>,
}

impl Token {
    fn is_translation(&self) -> bool {
        self.translation_status.as_deref() == Some("translation")
    }

    fn is_marker(&self) -> bool {
        matches!(self.text.as_str(), "<end>" | "<fin>")
    }
}

/// Any message of the provider; absent fields keep their default.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Reply {
    /// `reconnect`, `reconnected` or `pong`; absent for transcription.
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub tokens: Vec<Token>,
    pub finished: bool,
    pub final_audio_proc_ms: u64,
    pub total_audio_proc_ms: u64,
    pub seq: Option<u64>,
    pub reconnect_token: Option<String>,
    pub reconnect_url: Option<String>,
    pub last_request: Option<u64>,
    pub error_type: Option<String>,
    pub error_message: Option<String>,
}

impl Reply {
    /// Audio before this needs no second look: its text is final, or it held none.
    pub fn done_ms(&self) -> u64 {
        if self.tokens.iter().any(|t| !t.is_final) {
            self.final_audio_proc_ms
        } else {
            (self.total_audio_proc_ms.saturating_sub(DONE_MARGIN_MS)).max(self.final_audio_proc_ms)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub speaker: Option<String>,
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub translation: Option<String>,
}

#[derive(Debug, Default)]
pub struct Step {
    /// New and changed segments, by their number within the stream.
    pub changed: Vec<(u32, Draft)>,
    /// Text that is not final, one entry per speaker run.
    pub pending: Vec<(Option<String>, String)>,
}

/// Turns the tokens of one stream into segments.
pub struct Segmenter {
    /// Meeting time of the stream's first audio.
    offset_ms: i64,
    /// Words that end at or before this are already in the transcript.
    skip_until_ms: i64,
    current: Option<Draft>,
    index: u32,
    closed: bool,
    /// The last final word was skipped, so its translation is too.
    skipping: bool,
}

impl Segmenter {
    pub fn new(offset_ms: i64, skip_until_ms: i64) -> Self {
        Self {
            offset_ms,
            skip_until_ms,
            current: None,
            index: 0,
            closed: false,
            skipping: false,
        }
    }

    pub fn step(&mut self, tokens: &[Token]) -> Step {
        let mut changed = BTreeMap::new();
        let mut pending: Vec<(Option<String>, String)> = Vec::new();
        for token in tokens {
            if token.is_marker() {
                self.closed = true;
            } else if !token.is_final {
                if token.is_translation() || self.known(token) {
                    continue;
                }
                match pending.last_mut() {
                    Some((speaker, text)) if *speaker == token.speaker => text.push_str(&token.text),
                    _ => pending.push((token.speaker.clone(), token.text.trim_start().to_owned())),
                }
            } else if token.is_translation() {
                if let (false, Some(draft)) = (self.skipping, self.current.as_mut()) {
                    match &mut draft.translation {
                        Some(text) => text.push_str(&token.text),
                        None => draft.translation = Some(token.text.trim_start().to_owned()),
                    }
                    changed.insert(self.index, draft.clone());
                }
            } else {
                self.skipping = self.known(token);
                if !self.skipping {
                    self.word(token);
                    if let Some(draft) = &self.current {
                        changed.insert(self.index, draft.clone());
                    }
                }
            }
        }
        Step {
            changed: changed.into_iter().collect(),
            pending,
        }
    }

    fn at(&self, ms: u64) -> i64 {
        self.offset_ms.saturating_add_unsigned(ms)
    }

    fn known(&self, token: &Token) -> bool {
        token.end_ms.is_some_and(|end| self.at(end) <= self.skip_until_ms)
    }

    fn word(&mut self, token: &Token) {
        let last_end = self.current.as_ref().map_or(self.offset_ms, |d| d.end_ms);
        let start = token.start_ms.map_or(last_end, |ms| self.at(ms));
        let end = token.end_ms.map_or(start, |ms| self.at(ms));
        let continues = self.current.as_ref().is_some_and(|d| {
            !self.closed && d.speaker == token.speaker && !(is_long(&d.text) && ends_sentence(&d.text))
        });
        self.closed = false;
        match &mut self.current {
            Some(draft) if continues => {
                draft.text.push_str(&token.text);
                draft.end_ms = end;
            }
            current => {
                if current.is_some() {
                    self.index += 1;
                }
                *current = Some(Draft {
                    speaker: token.speaker.clone(),
                    start_ms: start,
                    end_ms: end,
                    text: token.text.trim_start().to_owned(),
                    translation: None,
                });
            }
        }
    }
}

fn is_long(text: &str) -> bool {
    text.chars().count() > SEGMENT_CHARS
}

fn ends_sentence(text: &str) -> bool {
    text.trim_end().ends_with(['.', '?', '!'])
}

/// The first message of a stream.
pub fn start_request(client: bool, translate: bool, glossary: &Glossary) -> String {
    let translate = client && translate;
    let mut request = json!({
        "model": "stt-rt-v6",
        "audio_format": "pcm_s16le",
        "sample_rate": 16_000,
        "num_channels": 1,
        "language_hints": ["en"],
        "enable_endpoint_detection": true,
        "enable_reconnect": true,
    });
    if client {
        request["enable_speaker_diarization"] = json!(true);
    }
    if translate {
        request["translation"] = json!({"type": "one_way", "target_language": "vi"});
    }
    let mut context = serde_json::Map::new();
    if !glossary.description.is_empty() {
        context.insert("text".into(), json!(glossary.description));
    }
    if !glossary.terms.is_empty() {
        let terms: Vec<&str> = glossary.terms.iter().map(|t| t.source.as_str()).collect();
        context.insert("terms".into(), json!(terms));
        if translate {
            let pairs: Vec<_> = (glossary.terms.iter())
                .map(|t| json!({"source": t.source, "target": target(t)}))
                .collect();
            context.insert("translation_terms".into(), json!(pairs));
        }
    }
    if !context.is_empty() {
        request["context"] = context.into();
    }
    request.to_string()
}

fn target(term: &Term) -> &str {
    term.target.as_deref().unwrap_or(&term.source)
}

/// Characters sent to the provider: a term goes out for recognition and for translation.
pub fn glossary_size(glossary: &Glossary) -> usize {
    let count = |s: &str| s.chars().count();
    count(&glossary.description)
        + (glossary.terms.iter())
            .map(|t| 2 * count(&t.source) + count(target(t)))
            .sum::<usize>()
}

/// Trims, drops empty rows, and refuses duplicates and oversize. The messages are user copy.
pub fn clean_glossary(glossary: Glossary) -> Result<Glossary, String> {
    let mut seen = HashSet::new();
    let mut terms = Vec::with_capacity(glossary.terms.len());
    for term in glossary.terms {
        let source = term.source.trim().to_owned();
        if source.is_empty() {
            continue;
        }
        if !seen.insert(source.to_lowercase()) {
            return Err(format!("The keyword \"{source}\" is listed twice."));
        }
        let target = (term.target.map(|t| t.trim().to_owned())).filter(|t| !t.is_empty());
        terms.push(Term { source, target });
    }
    let clean = Glossary {
        description: glossary.description.trim().to_owned(),
        terms,
    };
    let size = glossary_size(&clean);
    if size > GLOSSARY_CHARS_MAX {
        return Err(format!(
            "The keywords need {size} characters; at most {GLOSSARY_CHARS_MAX} fit."
        ));
    }
    Ok(clean)
}

/// One term per line: `term = meaning`, or `term` alone to keep it in English.
pub fn parse_terms(text: &str) -> Vec<Term> {
    text.lines()
        .filter_map(|line| {
            let (source, target) = line.split_once('=').unwrap_or((line, ""));
            let (source, target) = (source.trim(), target.trim());
            (!source.is_empty()).then(|| Term {
                source: source.to_owned(),
                target: (!target.is_empty()).then(|| target.to_owned()),
            })
        })
        .collect()
}
```

- [ ] **Step 4: Run the tests**

Run: `cargo test -p mkrew-core -j 4 meeting`, `cargo clippy -p mkrew-core --all-targets -j 4 -- -D warnings`

Expected: 10 passed, clippy clean.

- [ ] **Step 5: Commit**

```bash
git commit -m "feat(core): meeting segments, keywords and provider messages"
```

---

### Task 3: Store and migration 0026

**Files:**
- Create: `crates/mkrew-store/migrations/0026_meeting.sql`, `crates/mkrew-store/src/meeting.rs`
- Modify: `crates/mkrew-store/src/lib.rs` (migration list, `mod meeting;`, two `StoreError` variants), `crates/mkrew-store/src/tests.rs`

**Interfaces:**
- Consumes: the types of Task 1; `corrupt(column: &'static str, value: String) -> StoreError` in `lib.rs`.
- Produces on `Store`: `add_meeting(&Meeting)`, `meeting(Ulid) -> Meeting`, `meetings(Ulid, Option<&str>) -> Vec<Meeting>`, `meeting_detail(Ulid) -> MeetingDetail`, `save_segments(Ulid, &[Segment])`, `set_meeting_info(Ulid, Option<&str>, Option<&str>)`, `end_meeting(Ulid, i64) -> Meeting`, `interrupt_live_meetings() -> usize`, `remove_meeting(Ulid)`, `glossary(Ulid) -> Glossary`, `save_glossary(Ulid, &Glossary)`; `StoreError::{MeetingNotFound(Ulid), MeetingLive(Ulid)}`.

- [ ] **Step 1: Write the failing tests**

Append to `crates/mkrew-store/src/tests.rs`, and add the new types to its imports:

```rust
fn store_with_project() -> (tempfile::TempDir, Store, Ulid) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
    let project = Ulid::new();
    (store.conn)
        .execute(
            "INSERT INTO project (id, name, path, created_at) VALUES (?1, 'p', '/p', 0)",
            [project.to_string()],
        )
        .unwrap();
    (dir, store, project)
}
fn meeting(project_id: Ulid, title: &str, started_at: i64) -> Meeting {
    Meeting {
        id: Ulid::new(),
        project_id,
        title: title.into(),
        started_at,
        ended_at: None,
        state: MeetingState::Live,
    }
}

fn segment(seq: u32, start_ms: i64, text: &str, translation: Option<&str>) -> Segment {
    Segment {
        seq,
        kind: SegmentKind::Speech,
        source: MeetingSource::Client,
        speaker: Some("1".into()),
        start_ms,
        end_ms: start_ms + 500,
        text: text.into(),
        translation: translation.map(Into::into),
    }
}

#[test]
fn a_meeting_keeps_its_segments_in_spoken_order() {
    let (_dir, store, project) = store_with_project();
    let m = meeting(project, "Weekly", 1_000);
    store.add_meeting(&m).unwrap();
    store.save_segments(m.id, &[segment(0, 900, "later", None), segment(1, 100, "first", None)]).unwrap();
    // The same row again with its translation: replaced, not added.
    store.save_segments(m.id, &[segment(1, 100, "first", Some("đầu tiên"))]).unwrap();
    store.set_meeting_info(m.id, None, Some("my note")).unwrap();
    let detail = store.meeting_detail(m.id).unwrap();
    assert_eq!(detail.notes, "my note");
    let rows: Vec<_> = detail.segments.iter().map(|s| (s.seq, s.translation.as_deref())).collect();
    assert_eq!(rows, [(1, Some("đầu tiên")), (0, None)]);
}

#[test]
fn meetings_are_found_by_title_text_translation_and_notes() {
    let (_dir, store, project) = store_with_project();
    let (a, b) = (meeting(project, "Budget 100%", 1), meeting(project, "Weekly", 2));
    store.add_meeting(&a).unwrap();
    store.add_meeting(&b).unwrap();
    store.save_segments(b.id, &[segment(0, 0, "the rollback plan", Some("kế hoạch khôi phục"))]).unwrap();
    store.set_meeting_info(b.id, None, Some("call Anna")).unwrap();
    let found = |q: &str| -> Vec<Ulid> {
        store.meetings(project, Some(q)).unwrap().into_iter().map(|m| m.id).collect()
    };
    assert_eq!(store.meetings(project, None).unwrap()[0].id, b.id, "newest first");
    assert_eq!(found("100%"), [a.id]);
    assert_eq!(found("rollback"), [b.id]);
    assert_eq!(found("khôi phục"), [b.id]);
    assert_eq!(found("anna"), [b.id]);
    assert!(found("%").contains(&a.id) && !found("%").contains(&b.id), "% is plain text");
}

#[test]
fn a_live_meeting_is_interrupted_at_its_last_segment() {
    let (_dir, store, project) = store_with_project();
    let (a, b) = (meeting(project, "A", 10_000), meeting(project, "B", 20_000));
    store.add_meeting(&a).unwrap();
    store.add_meeting(&b).unwrap();
    store.save_segments(a.id, &[segment(0, 1_000, "x", None)]).unwrap();
    assert_eq!(store.interrupt_live_meetings().unwrap(), 2);
    let (a, b) = (store.meeting(a.id).unwrap(), store.meeting(b.id).unwrap());
    assert_eq!((a.state, a.ended_at), (MeetingState::Interrupted, Some(11_500)));
    assert_eq!((b.state, b.ended_at), (MeetingState::Interrupted, Some(20_000)));
}

#[test]
fn a_live_meeting_is_not_removed_and_an_ended_one_goes_with_its_rows() {
    let (_dir, store, project) = store_with_project();
    let m = meeting(project, "A", 0);
    store.add_meeting(&m).unwrap();
    store.save_segments(m.id, &[segment(0, 0, "x", None)]).unwrap();
    assert!(matches!(store.remove_meeting(m.id), Err(StoreError::MeetingLive(_))));
    assert_eq!(store.end_meeting(m.id, 5).unwrap().ended_at, Some(5));
    store.remove_meeting(m.id).unwrap();
    assert!(matches!(store.meeting(m.id), Err(StoreError::MeetingNotFound(_))));
    let left: i64 = store.conn
        .query_row("SELECT COUNT(*) FROM meeting_segment", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn a_glossary_is_replaced_in_order() {
    let (_dir, store, project) = store_with_project();
    assert_eq!(store.glossary(project).unwrap(), Glossary::default());
    let term = |s: &str| Term { source: s.into(), target: None };
    let first = Glossary { description: "d".into(), terms: vec![term("b"), term("a")] };
    store.save_glossary(project, &first).unwrap();
    assert_eq!(store.glossary(project).unwrap(), first);
    let second = Glossary { description: String::new(), terms: vec![term("c")] };
    store.save_glossary(project, &second).unwrap();
    assert_eq!(store.glossary(project).unwrap(), second);
}

#[test]
fn migration_0026_adds_the_meeting_tables_to_a_populated_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mkrew.db");
    let project = Ulid::new();
    {
        let conn = Connection::open(&path).unwrap();
        for sql in &MIGRATIONS[..25] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 25).unwrap();
        conn.execute(
            "INSERT INTO project (id, name, path, created_at) VALUES (?1, 'old', '/old', 0)",
            [project.to_string()],
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len());
    assert!(store.meetings(project, None).unwrap().is_empty());
}
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-store -j 4 meeting`

Expected: compile errors, the methods do not exist.

- [ ] **Step 3: Write the migration**

`0026_meeting.sql`, and its `include_str!` line at the end of `MIGRATIONS`:

```sql
-- SPEC §5, ADR 0129. Never edit: schema changes go in a new numbered migration.
CREATE TABLE meeting (
  id         TEXT PRIMARY KEY,              -- ulid
  project_id TEXT NOT NULL REFERENCES project(id),
  title      TEXT NOT NULL,
  started_at INTEGER NOT NULL,              -- unix ms
  ended_at   INTEGER,                       -- NULL while live
  state      TEXT NOT NULL,                 -- live | ended | interrupted
  notes      TEXT NOT NULL DEFAULT ''
);
CREATE INDEX meeting_project ON meeting(project_id, started_at);
CREATE TABLE meeting_segment (
  meeting_id  TEXT NOT NULL REFERENCES meeting(id) ON DELETE CASCADE,
  seq         INTEGER NOT NULL,
  kind        TEXT NOT NULL,                -- speech | gap | speakers_reset
  source      TEXT NOT NULL,                -- client | me
  speaker     TEXT,
  start_ms    INTEGER NOT NULL,             -- from the start of the meeting
  end_ms      INTEGER NOT NULL,
  text        TEXT NOT NULL,
  translation TEXT,
  PRIMARY KEY (meeting_id, seq)
);
CREATE TABLE glossary (
  project_id  TEXT PRIMARY KEY REFERENCES project(id),
  description TEXT NOT NULL DEFAULT ''
);
CREATE TABLE glossary_term (
  project_id TEXT NOT NULL REFERENCES project(id),
  position   INTEGER NOT NULL,
  source     TEXT NOT NULL COLLATE NOCASE,
  target     TEXT,                          -- NULL = keep the English word
  PRIMARY KEY (project_id, source)
);
```

- [ ] **Step 4: Write the queries**

In `lib.rs`: `mod meeting;` and

```rust
    #[error("meeting not found: {0}")]
    MeetingNotFound(Ulid),
    #[error("meeting {0} is still live; end it first")]
    MeetingLive(Ulid),
```

`crates/mkrew-store/src/meeting.rs`:

```rust
//! Meetings, their segments and project keywords (ADR 0129).

use mkrew_protocol::{
    Glossary, Meeting, MeetingDetail, MeetingSource, MeetingState, Segment, SegmentKind, Term,
};
use rusqlite::{OptionalExtension, Row, params};
use ulid::Ulid;

use crate::{Result, Store, StoreError, corrupt};

const COLUMNS: &str = "id, project_id, title, started_at, ended_at, state";

type RawMeeting = (String, String, String, i64, Option<i64>, String);

fn raw(row: &Row<'_>) -> rusqlite::Result<RawMeeting> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?))
}

fn ulid(column: &'static str, text: &str) -> Result<Ulid> {
    Ulid::from_string(text).map_err(|_| corrupt(column, text.into()))
}

fn into_meeting((id, project, title, started_at, ended_at, state): RawMeeting) -> Result<Meeting> {
    Ok(Meeting {
        id: ulid("meeting.id", &id)?,
        project_id: ulid("meeting.project_id", &project)?,
        title,
        started_at,
        ended_at,
        state: match state.as_str() {
            "live" => MeetingState::Live,
            "ended" => MeetingState::Ended,
            "interrupted" => MeetingState::Interrupted,
            other => return Err(corrupt("meeting.state", other.into())),
        },
    })
}

fn state_text(state: MeetingState) -> &'static str {
    match state {
        MeetingState::Live => "live",
        MeetingState::Ended => "ended",
        MeetingState::Interrupted => "interrupted",
    }
}

fn kind_text(kind: SegmentKind) -> &'static str {
    match kind {
        SegmentKind::Speech => "speech",
        SegmentKind::Gap => "gap",
        SegmentKind::SpeakersReset => "speakers_reset",
    }
}

fn source_text(source: MeetingSource) -> &'static str {
    match source {
        MeetingSource::Client => "client",
        MeetingSource::Me => "me",
    }
}

impl Store {
    pub fn add_meeting(&self, m: &Meeting) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meeting (id, project_id, title, started_at, ended_at, state)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                m.id.to_string(),
                m.project_id.to_string(),
                m.title,
                m.started_at,
                m.ended_at,
                state_text(m.state)
            ],
        )?;
        Ok(())
    }

    pub fn meeting(&self, id: Ulid) -> Result<Meeting> {
        let sql = format!("SELECT {COLUMNS} FROM meeting WHERE id = ?1");
        let found = self.conn.query_row(&sql, [id.to_string()], raw).optional()?;
        into_meeting(found.ok_or(StoreError::MeetingNotFound(id))?)
    }

    /// Newest first; `query` is plain text looked for in the title, notes, text and translation.
    // ponytail: LIKE scans every segment of the workspace; add FTS5 if the search gets slow.
    pub fn meetings(&self, project: Ulid, query: Option<&str>) -> Result<Vec<Meeting>> {
        let like = query.map(str::trim).filter(|q| !q.is_empty()).map(|q| {
            let escaped = q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
            format!("%{escaped}%")
        });
        let sql = format!(
            "SELECT {COLUMNS} FROM meeting m
             WHERE project_id = ?1 AND (?2 IS NULL
                OR title LIKE ?2 ESCAPE '\\' OR notes LIKE ?2 ESCAPE '\\'
                OR EXISTS (SELECT 1 FROM meeting_segment s WHERE s.meeting_id = m.id
                    AND (s.text LIKE ?2 ESCAPE '\\' OR s.translation LIKE ?2 ESCAPE '\\')))
             ORDER BY started_at DESC, id DESC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![project.to_string(), like], raw)?;
        rows.map(|row| into_meeting(row?)).collect()
    }

    pub fn meeting_detail(&self, id: Ulid) -> Result<MeetingDetail> {
        let meeting = self.meeting(id)?;
        let key = id.to_string();
        let notes = (self.conn)
            .query_row("SELECT notes FROM meeting WHERE id = ?1", [&key], |r| r.get(0))?;
        let mut stmt = self.conn.prepare(
            "SELECT seq, kind, source, speaker, start_ms, end_ms, text, translation
             FROM meeting_segment WHERE meeting_id = ?1 ORDER BY start_ms, seq",
        )?;
        let rows = stmt.query_map([&key], |r| {
            Ok((
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                Segment {
                    seq: r.get(0)?,
                    kind: SegmentKind::Speech,
                    source: MeetingSource::Client,
                    speaker: r.get(3)?,
                    start_ms: r.get(4)?,
                    end_ms: r.get(5)?,
                    text: r.get(6)?,
                    translation: r.get(7)?,
                },
            ))
        })?;
        let mut segments = Vec::new();
        for row in rows {
            let (kind, source, mut segment) = row?;
            segment.kind = match kind.as_str() {
                "speech" => SegmentKind::Speech,
                "gap" => SegmentKind::Gap,
                "speakers_reset" => SegmentKind::SpeakersReset,
                other => return Err(corrupt("meeting_segment.kind", other.into())),
            };
            segment.source = match source.as_str() {
                "client" => MeetingSource::Client,
                "me" => MeetingSource::Me,
                other => return Err(corrupt("meeting_segment.source", other.into())),
            };
            segments.push(segment);
        }
        Ok(MeetingDetail {
            meeting,
            notes,
            segments,
        })
    }

    /// Adds rows, or replaces those with the same `seq`.
    pub fn save_segments(&self, id: Ulid, segments: &[Segment]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO meeting_segment
                   (meeting_id, seq, kind, source, speaker, start_ms, end_ms, text, translation)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (meeting_id, seq) DO UPDATE SET
                   end_ms = excluded.end_ms, text = excluded.text,
                   translation = excluded.translation",
            )?;
            for s in segments {
                stmt.execute(params![
                    id.to_string(),
                    s.seq,
                    kind_text(s.kind),
                    source_text(s.source),
                    s.speaker,
                    s.start_ms,
                    s.end_ms,
                    s.text,
                    s.translation
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// `None` leaves a field as it is.
    pub fn set_meeting_info(&self, id: Ulid, title: Option<&str>, notes: Option<&str>) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE meeting SET title = COALESCE(?2, title), notes = COALESCE(?3, notes)
             WHERE id = ?1",
            params![id.to_string(), title, notes],
        )?;
        if changed == 0 {
            return Err(StoreError::MeetingNotFound(id));
        }
        Ok(())
    }

    pub fn end_meeting(&self, id: Ulid, at: i64) -> Result<Meeting> {
        self.conn.execute(
            "UPDATE meeting SET state = 'ended', ended_at = ?2 WHERE id = ?1",
            params![id.to_string(), at],
        )?;
        self.meeting(id)
    }

    /// At daemon start: meetings a previous run left live end at their last segment.
    pub fn interrupt_live_meetings(&self) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE meeting SET state = 'interrupted',
               ended_at = started_at + COALESCE(
                 (SELECT MAX(end_ms) FROM meeting_segment WHERE meeting_id = meeting.id), 0)
             WHERE state = 'live'",
            [],
        )?)
    }

    pub fn remove_meeting(&self, id: Ulid) -> Result<()> {
        if self.meeting(id)?.state == MeetingState::Live {
            return Err(StoreError::MeetingLive(id));
        }
        // The segments go with it (ON DELETE CASCADE).
        (self.conn).execute("DELETE FROM meeting WHERE id = ?1", [id.to_string()])?;
        Ok(())
    }

    pub fn glossary(&self, project: Ulid) -> Result<Glossary> {
        let key = project.to_string();
        let description = (self.conn)
            .query_row("SELECT description FROM glossary WHERE project_id = ?1", [&key], |r| {
                r.get(0)
            })
            .optional()?
            .unwrap_or_default();
        let mut stmt = self.conn.prepare(
            "SELECT source, target FROM glossary_term WHERE project_id = ?1 ORDER BY position",
        )?;
        let terms = stmt
            .query_map([&key], |r| {
                Ok(Term {
                    source: r.get(0)?,
                    target: r.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Glossary { description, terms })
    }

    pub fn save_glossary(&self, project: Ulid, glossary: &Glossary) -> Result<()> {
        let key = project.to_string();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO glossary (project_id, description) VALUES (?1, ?2)
             ON CONFLICT (project_id) DO UPDATE SET description = excluded.description",
            params![key, glossary.description],
        )?;
        tx.execute("DELETE FROM glossary_term WHERE project_id = ?1", [&key])?;
        for (position, term) in glossary.terms.iter().enumerate() {
            tx.execute(
                "INSERT INTO glossary_term (project_id, position, source, target)
                 VALUES (?1, ?2, ?3, ?4)",
                params![key, position as i64, term.source, term.target],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
```

- [ ] **Step 5: Run the tests**

Run: `cargo test -p mkrew-store -j 4`, `cargo clippy -p mkrew-store --all-targets -j 4 -- -D warnings`

Expected: all pass, clippy clean.

- [ ] **Step 6: Commit**

```bash
git commit -m "feat(store): meetings, segments and glossary (migration 0026)"
```

---

### Task 4: One secret store for passwords and the provider key

**Files:**
- Modify: `crates/mkrew-daemon/src/db/secret.rs`, `crates/mkrew-daemon/src/db/mod.rs`, `crates/mkrew-daemon/src/db/hub.rs`, `crates/mkrew-daemon/src/server/db.rs`, `crates/mkrew-daemon/src/server.rs` (`Daemon::new`)

**Interfaces:**
- Produces: `trait SecretStore { available(&self) -> bool; get(&self, account: &str) -> Result<Option<Secret>, DbError>; set(&self, account: &str, &Secret) -> Result<(), DbError>; delete(&self, account: &str) -> Result<(), DbError> }`; `secret::db_account(Ulid) -> String` (`db/<id>`, unchanged on disk); `secret::SONIOX: &str = "soniox"`; `secret::open() -> Arc<dyn SecretStore>`; `MemoryStore` in every build.

- [ ] **Step 1: Change the tests first**

In `secret.rs` tests, use accounts, and add the environment rule:

```rust
    #[test]
    fn the_memory_store_keeps_replaces_and_deletes() {
        let store = MemoryStore::default();
        assert!(store.available());
        assert_eq!(store.get("a").unwrap(), None);
        store.set("a", &Secret("1".into())).unwrap();
        store.set("a", &Secret("2".into())).unwrap();
        store.set("b", &Secret("3".into())).unwrap();
        assert_eq!(store.get("a").unwrap(), Some(Secret("2".into())));
        store.delete("a").unwrap();
        store.delete("a").unwrap(); // an absent entry is not an error
        assert_eq!(store.get("a").unwrap(), None);
        assert_eq!(store.get("b").unwrap(), Some(Secret("3".into())));
    }

    #[test]
    fn stored_database_passwords_keep_their_account_name() {
        let id = Ulid::new();
        assert_eq!(db_account(id), format!("db/{id}"));
        assert_ne!(SONIOX, db_account(id));
    }
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-daemon -j 4 --lib secret`

Expected: compile errors, `get` takes a `Ulid` and `db_account` does not exist.

- [ ] **Step 3: Change the store**

In `secret.rs`: replace every `id: Ulid` parameter of the trait and of both implementations by `account: &str`; `KeyringStore::entry(account: &str)` calls `keyring::Entry::new("mkrew", account)`; remove `#[cfg(test)]` from `MemoryStore`, its impls and the `HashMap` / `Mutex` imports; its map becomes `HashMap<String, Secret>`. Add:

```rust
/// Set to `memory` by the e2e tests, so they never touch the real credential store.
const ENV_SECRETS: &str = "MKREW_SECRETS";
/// The speech provider's API key (ADR 0129).
pub const SONIOX: &str = "soniox";

/// The keyring user of a database password; existing entries depend on it.
pub fn db_account(id: Ulid) -> String {
    format!("db/{id}")
}

pub fn open() -> Arc<dyn SecretStore> {
    if std::env::var_os(ENV_SECRETS).is_some_and(|v| v == "memory") {
        tracing::warn!("secrets are kept in memory only ({ENV_SECRETS})");
        return Arc::new(MemoryStore::default());
    }
    Arc::new(KeyringStore)
}
```

Update the module doc to "Where secrets live". Update the callers: `server/db.rs` (`db_list`, `keyring_after_save`, `db_remove`), `db/mod.rs` (`resolve_postgres`) and the unit tests in `db/mod.rs`, `db/hub.rs` and `server/db.rs` pass `&db_account(id)`. In `Daemon::new`:

```rust
        let secrets = crate::db::secret::open();
        // in the struct literal:
            db: Arc::new(crate::db::DbHub::new(Arc::clone(&secrets))),
```

- [ ] **Step 4: Run the tests**

Run: `cargo test -p mkrew-daemon -j 4 --lib`, `cargo clippy -p mkrew-daemon --all-targets -j 4 -- -D warnings`

Expected: all pass, clippy clean.

- [ ] **Step 5: Commit**

```bash
git commit -m "refactor(daemon): secrets by account name"
```

---

### Task 5: Audio devices and the meeting clock

**Files:**
- Create: `crates/mkrew-daemon/src/meeting/mod.rs`, `meeting/audio.rs`, `meeting/windows.rs`
- Modify: `crates/mkrew-daemon/src/lib.rs` (`mod meeting;`), `crates/mkrew-daemon/Cargo.toml`

**Interfaces:**
- Produces:
  - `audio::Block { at_ms: i64, samples: Vec<i16> }` (100 ms), `Block::bytes(&self) -> Vec<u8>`, `audio::BLOCK_MS: i64 = 100`
  - `audio::Track::new(started: Instant)`, `Track::blocks(&mut self, now: Instant, fresh: &[f32]) -> Vec<Block>`
  - `trait audio::Audio: Send { fn take(&mut self) -> Result<Vec<f32>, String>; }` (16 kHz mono since the last call; an error means the device is gone)
  - `trait audio::Devices: Send + Sync { fn available(&self) -> bool; fn list(&self) -> Result<(Vec<String>, Vec<String>), String>; fn open(&self, source: MeetingSource, name: &str) -> Result<Box<dyn Audio>, String>; }`
  - `audio::open_devices() -> Arc<dyn Devices>`, `audio::rms(&[i16]) -> f32`

- [ ] **Step 1: Write the failing tests**

At the end of `audio.rs`:

```rust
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
        assert!(track.blocks(start + Duration::from_millis(150), &[]).is_empty());
        let blocks = track.blocks(start + Duration::from_millis(160), &[0.5; 1_600]);
        assert_eq!(blocks.len(), 1);
        assert!(blocks[0].samples.iter().all(|s| *s > 0));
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
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-daemon -j 4 --lib meeting::audio`

Expected: compile errors, nothing is defined.

- [ ] **Step 3: Write `audio.rs`**

```rust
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
/// `fake`: a tone instead of real devices (e2e tests).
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

/// An open device.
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
pub struct Resampler {
    rate: u32,
    position: u32,
    sum: f32,
    count: f32,
}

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

    pub fn blocks(&mut self, now: Instant, fresh: &[f32]) -> Vec<Block> {
        let elapsed = now.saturating_duration_since(self.started).as_millis() as u64;
        let clock = elapsed * u64::from(RATE) / 1_000;
        let behind = clock.saturating_sub(self.produced + fresh.len() as u64);
        let silence = if behind > SLACK { behind } else { 0 };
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
        Ok((vec!["Fake headphones".into()], vec!["Fake microphone".into()]))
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
```

- [ ] **Step 4: Write `windows.rs`**

```rust
//! Real devices: WASAPI loopback of an output, or a microphone, through cpal.

use std::sync::{Arc, Mutex, PoisonError};

use cpal::FromSample;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use mkrew_protocol::MeetingSource;

use super::audio::{Audio, Devices, RATE, Resampler};

pub struct WindowsDevices;

#[derive(Default)]
struct Shared {
    samples: Vec<f32>,
    error: Option<String>,
}

struct Open {
    _stream: cpal::Stream,
    shared: Arc<Mutex<Shared>>,
}

impl Audio for Open {
    fn take(&mut self) -> Result<Vec<f32>, String> {
        let mut shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        match shared.error.take() {
            Some(error) => Err(error),
            None => Ok(std::mem::take(&mut shared.samples)),
        }
    }
}

/// Whether the device stopped delivering. A glitch or a refused priority only costs quality.
fn stops(kind: cpal::ErrorKind) -> bool {
    use cpal::ErrorKind::{DeviceChanged, RealtimeDenied, Xrun};
    !matches!(kind, DeviceChanged | RealtimeDenied | Xrun)
}

fn text(error: cpal::Error) -> String {
    error.to_string()
}

fn names(devices: impl Iterator<Item = cpal::Device>) -> Vec<String> {
    devices
        .filter_map(|d| Some(d.description().ok()?.name().to_owned()))
        .collect()
}

impl Devices for WindowsDevices {
    fn available(&self) -> bool {
        true
    }

    fn list(&self) -> Result<(Vec<String>, Vec<String>), String> {
        let host = cpal::default_host();
        Ok((
            names(host.output_devices().map_err(text)?),
            names(host.input_devices().map_err(text)?),
        ))
    }

    fn open(&self, source: MeetingSource, name: &str) -> Result<Box<dyn Audio>, String> {
        let host = cpal::default_host();
        let device = match (source, name) {
            (MeetingSource::Client, "") => host.default_output_device(),
            (MeetingSource::Me, "") => host.default_input_device(),
            (MeetingSource::Client, _) => named(host.output_devices().map_err(text)?, name),
            (MeetingSource::Me, _) => named(host.input_devices().map_err(text)?, name),
        }
        .ok_or_else(|| match name {
            "" => "No audio device found.".to_owned(),
            _ => format!("The device \"{name}\" is not connected."),
        })?;
        // An input stream on an output device is a loopback of what it plays.
        let supported = match source {
            MeetingSource::Client => device.default_output_config(),
            MeetingSource::Me => device.default_input_config(),
        }
        .map_err(text)?;
        if supported.sample_rate() < RATE {
            return Err(format!(
                "The device runs at {} Hz; at least {RATE} Hz is needed.",
                supported.sample_rate()
            ));
        }
        let shared = Arc::new(Mutex::new(Shared::default()));
        let config = supported.config();
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&device, config, &shared),
            cpal::SampleFormat::I16 => build::<i16>(&device, config, &shared),
            cpal::SampleFormat::I32 => build::<i32>(&device, config, &shared),
            other => return Err(format!("Unsupported sample format {other:?}.")),
        }
        .map_err(text)?;
        stream.play().map_err(text)?;
        Ok(Box::new(Open {
            _stream: stream,
            shared,
        }))
    }
}

fn named(mut devices: impl Iterator<Item = cpal::Device>, name: &str) -> Option<cpal::Device> {
    devices.find(|d| d.description().is_ok_and(|d| d.name() == name))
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
    let (sink, failed) = (Arc::clone(shared), Arc::clone(shared));
    let channels = usize::from(config.channels.max(1));
    let mut resampler = Resampler::new(config.sample_rate);
    device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            let mut shared = sink.lock().unwrap_or_else(PoisonError::into_inner);
            for frame in data.chunks(channels) {
                let sum: f32 = frame.iter().map(|&s| f32::from_sample_(s)).sum();
                resampler.push(sum / frame.len() as f32, &mut shared.samples);
            }
        },
        move |error| {
            if stops(error.kind()) {
                failed.lock().unwrap_or_else(PoisonError::into_inner).error =
                    Some(error.to_string());
            }
        },
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::stops;

    #[test]
    fn a_glitch_does_not_stop_the_capture() {
        assert!(!stops(cpal::ErrorKind::Xrun));
        assert!(!stops(cpal::ErrorKind::RealtimeDenied));
        assert!(stops(cpal::ErrorKind::StreamInvalidated));
        assert!(stops(cpal::ErrorKind::DeviceNotAvailable));
    }
}
```

`meeting/mod.rs`:

```rust
//! Live meetings (ADR 0129): capture, provider streams, segments.

pub mod audio;
#[cfg(windows)]
mod windows;
```

`Cargo.toml`, under `[target.'cfg(windows)'.dependencies]`:

```toml
# Meetings (ADR 0129): the output device's loopback and the microphone. Same version as mkrew-ui.
cpal = "0.18.2"
```

Until Task 7 uses it, put `#[allow(dead_code)]` on `mod meeting;` in `lib.rs`; Task 8 removes it.

- [ ] **Step 5: Run the tests**

Run: `cargo test -p mkrew-daemon -j 4 --lib meeting`, `cargo clippy -p mkrew-daemon --all-targets -j 4 -- -D warnings`

Expected: 5 passed, clippy clean.

- [ ] **Step 6: Commit**

```bash
git commit -m "feat(daemon): meeting audio devices and clock"
```

---

### Task 6: One provider stream with reconnect

**Files:**
- Create: `crates/mkrew-daemon/src/meeting/stream.rs`, `crates/mkrew-daemon/src/meeting/stream/tests.rs`
- Modify: `crates/mkrew-daemon/src/meeting/mod.rs`, `crates/mkrew-daemon/Cargo.toml`

**Interfaces:**
- Consumes: `Block`, `BLOCK_MS` (Task 5), `Reply` (Task 2).
- Produces:
  - `enum Input { Block(Block), End }`
  - `enum Output { Open, Reply(Reply), Reconnecting, Lost { audio: Vec<Block>, reason: String }, Failed(String), Finished }`
  - `struct Spec { id: u32, url: String, key: Secret, request: String }`
  - `async fn run(spec: Spec, input: UnboundedReceiver<Input>, output: UnboundedSender<(u32, Output)>)`: ends after `Lost`, `Failed` or `Finished`
  - `fn provider_url() -> String`
  - `async fn test_key(url: &str, key: &Secret) -> Result<(), String>`

- [ ] **Step 1: Write the failing tests**

`stream/tests.rs` has a scripted provider: each accepted connection runs one closure.

```rust
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{WebSocketStream, accept_async};

use super::*;

type Socket = WebSocketStream<TcpStream>;

async fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    (listener, url)
}

async fn accept(listener: &TcpListener) -> Socket {
    accept_async(listener.accept().await.unwrap().0).await.unwrap()
}

async fn text(socket: &mut Socket) -> serde_json::Value {
    loop {
        if let Message::Text(text) = socket.next().await.unwrap().unwrap()
            && !text.contains("\"ping\"")
        {
            return serde_json::from_str(text.as_str()).unwrap();
        }
    }
}

/// The first sample of the next audio message, which the tests use as its number.
async fn audio(socket: &mut Socket) -> i16 {
    loop {
        if let Message::Binary(bytes) = socket.next().await.unwrap().unwrap() {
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

fn start(url: &str) -> (mpsc::UnboundedSender<Input>, mpsc::UnboundedReceiver<(u32, Output)>) {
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
        let wait = tokio::time::timeout(Duration::from_secs(10), output.recv());
        match wait.await.unwrap().unwrap().1 {
            Output::Open | Output::Reconnecting => {}
            other => return other,
        }
    }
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
    assert_eq!((&resume["reconnect_token"], &resume["last_seq"]), (&"t1".into(), &1.into()));
    // The provider got only the first two blocks: 3 and 4 come again, then new ones.
    say(&mut second, r#"{"type":"reconnected","reconnect_token":"t2","last_request":2}"#.into()).await;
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
    say(&mut second, r#"{"error_type":"reconnect_failed","error_message":"expired"}"#.into()).await;
    match next(&mut output).await {
        Output::Lost { audio, .. } => {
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
    say(&mut socket, r#"{"error_type":"unauthenticated","error_message":"Incorrect API key."}"#.into()).await;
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
    loop {
        if matches!(socket.next().await.unwrap().unwrap(), Message::Text(t) if t.is_empty()) {
            break;
        }
    }
    say(&mut socket, r#"{"tokens":[],"finished":true}"#.into()).await;
    assert!(matches!(next(&mut output).await, Output::Reply(_)));
    assert!(matches!(next(&mut output).await, Output::Finished));
}

#[test]
fn only_a_local_address_replaces_the_provider() {
    assert_eq!(checked_url(None), PROVIDER);
    assert_eq!(checked_url(Some("ws://127.0.0.1:99")), "ws://127.0.0.1:99");
    for other in ["wss://evil.example", "ws://127.0.0.1.evil.example:1", "ws://127.0.0.1:x@evil"] {
        assert_eq!(checked_url(Some(other)), PROVIDER, "{other}");
    }
}

#[test]
fn tls_has_a_crypto_provider() {
    // The call tokio-tungstenite makes; it panics when no provider is compiled in.
    #[allow(deprecated)]
    let _ = rustls::ClientConfig::builder();
}
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-daemon -j 4 --lib meeting::stream`

Expected: compile errors, nothing is defined.

- [ ] **Step 3: Write `stream.rs`**

`Cargo.toml`:

```toml
# Meetings (ADR 0129): the speech provider's WebSocket, over the rustls already here. Same version
# as mkrew-cli.
tokio-tungstenite = { version = "0.30", features = ["rustls-tls-webpki-roots"] }
```

```rust
//! One stream to the speech provider (Soniox), kept alive across dropped connections
//! (https://docs.soniox.com/stt/rt/stream-reconnect).

use std::collections::VecDeque;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use mkrew_core::meeting::Reply;
use mkrew_protocol::Secret;
use serde_json::json;
use tokio::net::TcpStream;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::{Instant, timeout};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async_with_config};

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

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub enum Input {
    Block(Block),
    End,
}

#[derive(Debug)]
pub enum Output {
    /// The provider accepted the connection.
    Open,
    Reply(Reply),
    Reconnecting,
    /// The stream is over; `audio` is what a new stream must send again.
    Lost { audio: Vec<Block>, reason: String },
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
        self.blocks.get(usize::try_from(self.sent - self.done).ok()?)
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
    Finished,
}

struct Stream {
    spec: Spec,
    input: UnboundedReceiver<Input>,
    output: UnboundedSender<(u32, Output)>,
    outbox: Outbox,
    /// Token and URL of the provider's last `reconnect` or `reconnected`.
    resume: Option<(String, String)>,
    last_seq: u64,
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
        ending: None,
        end_sent: false,
    };
    let last = match stream.live().await {
        End::Finished => Output::Finished,
        End::Failed(reason) => Output::Failed(reason),
        End::Dropped(reason) | End::Over(reason) => Output::Lost {
            audio: stream.rest(),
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
        self.tell(Output::Open);
        loop {
            let reason = match self.connection(socket).await {
                End::Dropped(reason) => reason,
                end => return end,
            };
            self.tell(Output::Reconnecting);
            socket = match self.reconnect(reason).await {
                Ok(socket) => socket,
                Err(end) => return end,
            };
            self.tell(Output::Open);
        }
    }

    /// Runs one connection until it ends.
    async fn connection(&mut self, mut socket: Socket) -> End {
        let mut ping = tokio::time::interval(PING);
        let mut unanswered = false;
        loop {
            while let Some(block) = self.outbox.next() {
                let bytes = Message::Binary(block.bytes().into());
                if let Err(reason) = send(&mut socket, bytes).await {
                    return End::Dropped(reason);
                }
                self.outbox.sent += 1;
            }
            if self.ending.is_some() && !self.end_sent {
                if let Err(reason) = send(&mut socket, Message::Text(String::new().into())).await {
                    return End::Dropped(reason);
                }
                self.end_sent = true;
            }
            tokio::select! {
                // An error message is read before a send fails on the closed connection.
                biased;
                message = socket.next() => match message {
                    Some(Ok(Message::Text(text))) => match serde_json::from_str::<Reply>(text.as_str()) {
                        Ok(reply) if reply.kind.as_deref() == Some("pong") => unanswered = false,
                        Ok(reply) => if let Some(end) = self.reply(reply) {
                            return end;
                        },
                        // Never the text: it may hold what was said.
                        Err(e) => tracing::warn!("unreadable speech provider message: {e}"),
                    },
                    Some(Ok(_)) => {}
                    Some(Err(e)) => return End::Dropped(e.to_string()),
                    None => return End::Dropped("the connection closed".into()),
                },
                _ = ping.tick() => {
                    if self.ending.is_some_and(|at| at.elapsed() > FINISH_WAIT) {
                        return End::Finished;
                    }
                    if unanswered {
                        return End::Dropped("the speech provider does not answer".into());
                    }
                    if let Err(reason) = send(&mut socket, Message::Text(r#"{"type":"ping"}"#.into())).await {
                        return End::Dropped(reason);
                    }
                    // Pongs count once the stream runs, which `reconnect` shows.
                    unanswered = self.resume.is_some();
                }
                input = self.input.recv(), if self.ending.is_none() => match input {
                    Some(Input::Block(block)) => self.outbox.blocks.push_back(block),
                    Some(Input::End) => self.ending = Some(Instant::now()),
                    // The meeting is gone: no one waits for more text.
                    None => return End::Finished,
                },
            }
        }
    }

    fn reply(&mut self, reply: Reply) -> Option<End> {
        if let Some(end) = refusal(&reply) {
            return Some(end);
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
        finished.then_some(End::Finished)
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
        let mut socket = open(url, &self.spec.key).await?;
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
                Some(Err(e)) => return Err(End::Dropped(e.to_string())),
                None => return Err(End::Dropped("the connection closed".into())),
            };
            let reply: Reply = serde_json::from_str(text.as_str())
                .map_err(|e| End::Dropped(format!("unreadable answer: {e}")))?;
            if let Some(end) = refusal(&reply) {
                return Err(end);
            }
            if let (Some("reconnected"), Some(token), Some(got)) =
                (reply.kind.as_deref(), reply.reconnect_token, reply.last_request)
            {
                self.resume = Some((token, url.to_owned()));
                // The end frame counts as a message after the last block.
                self.end_sent = got > self.outbox.all();
                self.outbox.sent = got.clamp(self.outbox.done, self.outbox.all());
                return Ok(socket);
            }
        }
    }

    /// Everything the provider has not finished, including blocks still waiting in the channel.
    fn rest(&mut self) -> Vec<Block> {
        self.input.close();
        while let Ok(input) = self.input.try_recv() {
            if let Input::Block(block) = input {
                self.outbox.blocks.push_back(block);
            }
        }
        std::mem::take(&mut self.outbox.blocks).into()
    }
}

fn refusal(reply: &Reply) -> Option<End> {
    let kind = reply.error_type.as_deref()?;
    let message = reply.error_message.clone().unwrap_or_else(|| kind.to_owned());
    let for_good = kind.ends_with("_exhausted")
        || matches!(
            kind,
            "unauthenticated" | "permission_denied" | "invalid_request" | "model_not_available"
        );
    Some(if for_good {
        End::Failed(message)
    } else {
        End::Over(message)
    })
}

async fn open(url: &str, key: &Secret) -> Result<Socket, End> {
    let mut request = (url.into_client_request()).map_err(|e| End::Failed(e.to_string()))?;
    let mut bearer = HeaderValue::from_str(&format!("Bearer {}", key.0))
        .map_err(|_| End::Failed("The API key has characters a key cannot have.".into()))?;
    bearer.set_sensitive(true);
    request.headers_mut().insert("Authorization", bearer);
    // `true` turns Nagle's algorithm off, so small audio blocks leave at once.
    match timeout(PING, connect_async_with_config(request, None, true)).await {
        Ok(Ok((socket, _))) => Ok(socket),
        Ok(Err(WsError::Http(r))) if matches!(r.status().as_u16(), 401 | 403) => {
            Err(End::Failed("Soniox refused the API key.".into()))
        }
        Ok(Err(e)) => Err(End::Dropped(e.to_string())),
        Err(_) => Err(End::Dropped("Soniox does not answer".into())),
    }
}

/// A dead connection can block a send, so it has a limit.
async fn send(socket: &mut Socket, message: Message) -> Result<(), String> {
    match timeout(PING, socket.send(message)).await {
        Ok(result) => result.map_err(|e| e.to_string()),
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
```

- [ ] **Step 4: Run the tests**

Add `pub mod stream;` to `meeting/mod.rs`. Run: `cargo test -p mkrew-daemon -j 4 --lib meeting::stream`, clippy as before.

Expected: 7 passed, clippy clean.

- [ ] **Step 5: Commit**

```bash
git commit -m "feat(daemon): speech provider stream with reconnect"
```

---

### Task 7: The live meeting

**Files:**
- Create: `crates/mkrew-daemon/src/meeting/live.rs`, `crates/mkrew-daemon/src/meeting/live/tests.rs`
- Modify: `crates/mkrew-daemon/src/meeting/mod.rs`

**Interfaces:**
- Consumes: Tasks 2, 3, 5, 6.
- Produces:
  - `trait Sink: Send + 'static { fn glossary(&self) -> Glossary; fn save(&self, &[Segment]) -> bool; fn event(&self, Event); }`: the store and the broadcast, faked in tests
  - `struct Setup { meeting: Meeting, started: Instant, translate: bool, output: String, input: String, client: Box<dyn Audio>, me: Box<dyn Audio>, devices: Arc<dyn Devices>, url: String, key: Secret }`
  - `enum Command { Set(MeetingSetParams), Stop(oneshot::Sender<()>) }`
  - `async fn run<S: Sink>(setup: Setup, sink: S, commands: UnboundedReceiver<Command>)`: returns after `Stop` or when the sender is dropped

- [ ] **Step 1: Write the failing tests**

`live/tests.rs`. The provider answers each connection from a script and counts audio; the sink records.

```rust
use std::sync::Mutex;

use futures_util::{SinkExt, StreamExt};
use mkrew_protocol::MeetingState;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;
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
    /// Says it, then drops the connection without a way to resume.
    SayAndDrop(&'static str),
}

/// Serves every connection. The user's own stream ("Me") only gets its end answered.
async fn provider(acts: Vec<Act>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let acts = Arc::new(Mutex::new(acts.into_iter()));
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let acts = Arc::clone(&acts);
            tokio::spawn(async move {
                let mut socket = accept_async(tcp).await.unwrap();
                let start = socket.next().await.unwrap().unwrap().into_text().unwrap();
                let client = start.contains("diarization");
                let mut act = if client { acts.lock().unwrap().next() } else { None };
                while let Some(Ok(message)) = socket.next().await {
                    match message {
                        Message::Binary(_) => match act.take() {
                            Some(Act::Say(text)) => {
                                socket.send(Message::Text(text.into())).await.unwrap();
                            }
                            Some(Act::SayAndDrop(text)) => {
                                socket.send(Message::Text(text.into())).await.unwrap();
                                // Closing with unread audio resets the connection, which can
                                // discard a message the client has not read yet.
                                tokio::time::sleep(Duration::from_millis(200)).await;
                                return;
                            }
                            None => {}
                        },
                        Message::Text(text) if text.is_empty() => {
                            let _ = socket
                                .send(Message::Text(r#"{"tokens":[],"finished":true}"#.into()))
                                .await;
                            return;
                        }
                        Message::Text(_) => {
                            let _ = socket.send(Message::Text(r#"{"type":"pong"}"#.into())).await;
                        }
                        _ => {}
                    }
                }
            });
        }
    });
    url
}

struct Running {
    log: Log,
    devices: FakeDevices,
    commands: mpsc::UnboundedSender<Command>,
}

fn begin(url: &str) -> Running {
    let (log, devices) = (Log::default(), FakeDevices::default());
    let (commands, rx) = mpsc::unbounded_channel();
    let open = |source| devices.open(source, "").unwrap();
    let setup = Setup {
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
    };
    tokio::spawn(run(setup, log.clone(), rx));
    Running { log, devices, commands }
}

async fn stop(running: &Running) {
    let (done, stopped) = oneshot::channel();
    running.commands.send(Command::Stop(done)).ok().unwrap();
    tokio::time::timeout(Duration::from_secs(15), stopped).await.unwrap().unwrap();
}

const HELLO: &str = r#"{"tokens":[
    {"text":"Hello","is_final":true,"start_ms":0,"end_ms":80,"speaker":"1","translation_status":"original"},
    {"text":"Xin chào","is_final":true,"translation_status":"translation"}],
    "final_audio_proc_ms":80,"total_audio_proc_ms":100}"#;

#[tokio::test]
async fn speech_is_saved_with_its_translation() {
    let running = begin(&provider(vec![Act::Say(HELLO)]).await);
    running.log.until("the segment", |l| !l.saved().is_empty()).await;
    stop(&running).await;
    let saved = running.log.saved();
    assert_eq!((saved[0].text.as_str(), saved[0].translation.as_deref()), ("Hello", Some("Xin chào")));
    assert_eq!(saved[0].speaker.as_deref(), Some("1"));
    let log = running.log.0.lock().unwrap();
    let revs: Vec<u64> = (log.1.iter())
        .filter_map(|e| if let Event::MeetingUpdate(u) = e { Some(u.rev) } else { None })
        .collect();
    assert!(revs.windows(2).all(|w| w[1] == w[0] + 1), "{revs:?}");
    assert!(log.1.iter().any(|e| matches!(e, Event::MeetingLevel(l) if l.client > 0.05)));
}

#[tokio::test]
async fn a_lost_stream_is_replaced_without_repeating_words() {
    let again = r#"{"tokens":[
        {"text":"Hello","is_final":true,"start_ms":0,"end_ms":80,"speaker":"1"},
        {"text":" again","is_final":true,"start_ms":300,"end_ms":500,"speaker":"1"}],
        "final_audio_proc_ms":500,"total_audio_proc_ms":600}"#;
    let running = begin(&provider(vec![Act::SayAndDrop(HELLO), Act::Say(again)]).await);
    running.log.until("the second stream", |l| l.saved().iter().any(|s| s.text == "again")).await;
    stop(&running).await;
    let hellos = running.log.saved().iter().filter(|s| s.text.contains("Hello")).count();
    assert_eq!(hellos, 1);
    assert!(running.log.states(MeetingSource::Client).iter().any(|s| s.0 == SourceState::Reconnecting));
}

#[tokio::test]
async fn a_refused_key_stops_sending_and_shows_why() {
    let refused = r#"{"error_type":"organization_balance_exhausted","error_message":"No funds."}"#;
    let running = begin(&provider(vec![Act::Say(refused), Act::Say(HELLO)]).await);
    let failed = (SourceState::Failed, Some("No funds.".to_owned()));
    running.log.until("the reason", |l| l.states(MeetingSource::Client).contains(&failed)).await;
    // Any change tries again.
    running.commands.send(Command::Set(MeetingSetParams::default())).ok().unwrap();
    running.log.until("text after the retry", |l| {
        l.saved().iter().any(|s| s.text == "Hello")
    }).await;
    stop(&running).await;
    // What was said while nothing was sent is marked.
    assert!(running.log.saved().iter().any(|s| s.kind == SegmentKind::Gap));
}

#[tokio::test]
async fn a_lost_default_device_is_opened_again() {
    let running = begin(&provider(vec![]).await);
    running.log.until("live", |l| l.states(MeetingSource::Client).iter().any(|s| s.0 == SourceState::Live)).await;
    running.devices.unplug();
    running.log.until("the device loss", |l| {
        l.states(MeetingSource::Client).iter().any(|s| s.0 == SourceState::DeviceLost)
    }).await;
    running.log.until("the new device", |l| {
        l.states(MeetingSource::Client).last().is_some_and(|s| s.0 == SourceState::Live)
    }).await;
    stop(&running).await;
}

#[tokio::test]
async fn turning_translation_off_opens_a_new_stream_and_marks_it() {
    let running = begin(&provider(vec![Act::Say(HELLO), Act::Say(HELLO)]).await);
    running.log.until("the first text", |l| l.saved().len() == 1).await;
    let off = MeetingSetParams { translate: Some(false), ..Default::default() };
    running.commands.send(Command::Set(off)).ok().unwrap();
    running.log.until("the second text", |l| l.saved().len() == 3).await;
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
        backlog.push(Block { at_ms: n * 100, samples: Vec::new() });
    }
    assert_eq!(backlog.blocks.len(), 3_000);
    assert_eq!(backlog.take_gap(), Some((0, 1_000)));
    assert_eq!(backlog.take_gap(), None);
    // Returned audio goes in front, and the limit still holds.
    backlog.give_back(vec![Block { at_ms: 900, samples: Vec::new() }]);
    assert_eq!(backlog.blocks.len(), 3_000);
    assert_eq!(backlog.take_gap(), Some((900, 1_000)));
}
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-daemon -j 4 --lib meeting::live`

Expected: compile errors, nothing is defined.

- [ ] **Step 3: Write `live.rs`**

```rust
//! The live meeting: two sources, their provider streams, and the segments they produce.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use mkrew_core::meeting::{Segmenter, start_request};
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
    /// Answered when the last text is saved.
    Stop(oneshot::Sender<()>),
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

    fn send(&mut self, block: Block) {
        if self.link == SourceState::Failed {
            return;
        }
        let refused = match &self.stream {
            Some((_, _, input)) => match input.send(Input::Block(block)) {
                Err(tokio::sync::mpsc::error::SendError(Input::Block(block))) => Some(block),
                _ => None,
            },
            None => Some(block),
        };
        // The stream just ended: its own unfinished audio goes in front of this later.
        if let Some(block) = refused {
            self.backlog.push(block);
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
    let (inner, mut inner_rx) = unbounded_channel();
    let (streams, mut streams_rx) = unbounded_channel();
    let started = setup.started;
    let mut live = Live {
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
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let (mut level_at, mut save_at) = (started, started);
    let mut stopping: Option<(Instant, oneshot::Sender<()>)> = None;
    loop {
        tokio::select! {
            command = commands.recv(), if stopping.is_none() => match command {
                Some(Command::Set(params)) => live.set(params),
                Some(Command::Stop(done)) => {
                    live.end_audio();
                    stopping = Some((Instant::now() + STOP_WAIT, done));
                }
                // The daemon is stopping: keep what is final and leave.
                None => {
                    live.save();
                    return;
                }
            },
            Some(message) = inner_rx.recv() => live.inner(message),
            Some((id, output)) = streams_rx.recv() => live.inner(Inner::Stream(id, output)),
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
        live.show_status();
        if let Some((deadline, done)) = stopping.take() {
            if live.feeds.is_empty() || Instant::now() >= deadline {
                live.save();
                let _ = done.send(());
                return;
            }
            stopping = Some((deadline, done));
        }
    }
}

impl<S: Sink> Live<S> {
    fn lane(&mut self, source: MeetingSource) -> &mut Lane {
        match source {
            MeetingSource::Client => &mut self.lanes[0],
            MeetingSource::Me => &mut self.lanes[1],
        }
    }

    /// Moves audio from the devices to the streams.
    fn pull(&mut self, now: Instant) {
        for source in [MeetingSource::Client, MeetingSource::Me] {
            let lane = self.lane(source);
            let fresh = match lane.audio.as_mut().map(|audio| audio.take()) {
                Some(Ok(samples)) => samples,
                Some(Err(error)) => {
                    lane.audio = None;
                    lane.device_error = Some(error);
                    lane.reopen_at = now;
                    Vec::new()
                }
                None => Vec::new(),
            };
            let blocks = lane.track.blocks(now, &fresh);
            if let Some(block) = blocks.last() {
                lane.level = rms(&block.samples);
            }
            for block in blocks {
                lane.send(block);
            }
            // Only the system default is looked for again; a named device needs the user.
            if lane.audio.is_none() && lane.device.is_empty() && !lane.opening && now >= lane.reopen_at {
                self.open_device(source);
            }
            let lane = self.lane(source);
            let at_ms = lane.backlog.blocks.back().map(|b| b.at_ms);
            let old = lane.stream.as_ref().is_some_and(|(_, began, _)| {
                now.saturating_duration_since(lane.track.started()).as_millis() as i64 - began
                    > STREAM_MAX_MS
            });
            if old {
                self.switch(source, now);
            } else if lane.stream.is_none()
                && lane.link != SourceState::Failed
                && at_ms.is_some()
                && now >= lane.retry_at
            {
                self.open_stream(source);
            }
        }
    }

    fn open_device(&mut self, source: MeetingSource) {
        let (devices, inner) = (Arc::clone(&self.devices), self.inner.clone());
        let lane = self.lane(source);
        lane.opening = true;
        let (name, serial) = (lane.device.clone(), lane.serial);
        tokio::task::spawn_blocking(move || {
            let _ = inner.send(Inner::Opened(source, serial, devices.open(source, &name)));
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
        for block in lane.backlog.blocks.drain(..) {
            // The receiver is alive in this function, so the send cannot fail.
            let _ = input.send(Input::Block(block));
        }
        let known_ms = lane.known_ms;
        lane.stream = Some((id, began, input));
        self.feeds.insert(
            id,
            Feed {
                source,
                segmenter: Segmenter::new(began, known_ms),
                seqs: HashMap::new(),
            },
        );
        tokio::spawn(stream::run(spec, input_rx, self.streams.clone()));
        if let Some((start_ms, end_ms)) = gap {
            self.mark(source, SegmentKind::Gap, start_ms, end_ms);
        }
    }

    /// Replaces a source's stream while it works; speaker numbers may start again.
    fn switch(&mut self, source: MeetingSource, now: Instant) {
        let spoke = self.lane(source).known_ms > i64::MIN;
        self.lane(source).switch(now);
        if source == MeetingSource::Client && spoke {
            // The new stream starts with the next block.
            let at = self.lane(source).track.next_ms();
            self.mark(source, SegmentKind::SpeakersReset, at, at);
        }
    }

    fn set(&mut self, params: MeetingSetParams) {
        let now = Instant::now();
        for (source, name) in [
            (MeetingSource::Client, params.output),
            (MeetingSource::Me, params.input),
        ] {
            if let Some(name) = name {
                let lane = self.lane(source);
                lane.device = name;
                lane.serial += 1;
                lane.audio = None;
                lane.device_error = None;
                self.open_device(source);
            }
        }
        let translate = params.translate.filter(|on| *on != self.translate);
        if let Some(on) = translate {
            self.translate = on;
        }
        if translate.is_some() || params.apply_keywords {
            self.switch(MeetingSource::Client, now);
        }
        if params.apply_keywords {
            self.switch(MeetingSource::Me, now);
        }
        for source in [MeetingSource::Client, MeetingSource::Me] {
            let lane = self.lane(source);
            let failed = lane.failed_ms.take();
            let at = lane.track.next_ms();
            if lane.link == SourceState::Failed {
                lane.switch(now);
            }
            if let Some(since) = failed {
                self.mark(source, SegmentKind::Gap, since, at);
            }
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
        let current = self.lane(source).stream.as_ref().is_some_and(|(now, ..)| *now == id);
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
            Output::Lost { audio, reason } => {
                tracing::info!(?source, "speech stream lost: {reason}");
                self.feeds.remove(&id);
                if current {
                    let lane = self.lane(source);
                    lane.stream = None;
                    lane.link = SourceState::Reconnecting;
                    lane.backlog.give_back(audio);
                    lane.retry_at = Instant::now() + lane.retry_wait;
                    lane.retry_wait = (lane.retry_wait * 2).min(RETRY_MAX);
                    lane.pending.clear();
                }
            }
            Output::Failed(reason) => {
                self.feeds.remove(&id);
                if current {
                    let lane = self.lane(source);
                    lane.stream = None;
                    lane.link = SourceState::Failed;
                    lane.error = Some(reason);
                    lane.failed_ms = Some(lane.known_ms.max(0));
                    lane.backlog = Backlog::default();
                    lane.pending.clear();
                }
            }
        }
    }

    fn text(
        &mut self,
        id: u32,
        source: MeetingSource,
        current: bool,
        tokens: &[mkrew_core::meeting::Token],
    ) {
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

    fn end_audio(&mut self) {
        for lane in &mut self.lanes {
            lane.audio = None;
            if let Some((_, _, input)) = lane.stream.take() {
                let _ = input.send(Input::End);
            }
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
```

`Track` needs two accessors, in `audio.rs`:

```rust
    pub fn started(&self) -> Instant {
        self.started
    }

    /// Where the next block begins.
    pub fn next_ms(&self) -> i64 {
        self.next_ms
    }
```

While `stopping`, `show_status` would report `DeviceLost` because the devices are closed; skip it then: `if stopping.is_none() { live.show_status(); }`.

- [ ] **Step 4: Run the tests**

Add `pub mod live;` to `meeting/mod.rs`. Run: `cargo test -p mkrew-daemon -j 4 --lib meeting::live`, clippy as before.

Expected: 6 passed, clippy clean.

- [ ] **Step 5: Commit**

```bash
git commit -m "feat(daemon): live meeting with two sources"
```

---

### Task 8: Requests, daemon lifecycle, e2e and docs

**Files:**
- Create: `crates/mkrew-daemon/src/meeting/hub.rs`, `crates/mkrew-daemon/src/server/meeting.rs`, `crates/mkrew-daemon/tests/daemon/meetings.rs`, `docs/decisions/0129-meetings.md`
- Modify: `crates/mkrew-daemon/src/lib.rs`, `server.rs`, `server/db.rs` (`Job` stays there), `awake.rs`, `tests/daemon/main.rs` (`mod meetings;` and imports), `docs/SPEC.md`, the spec, `docs/HUMAN_CHECKS.md`, `docs/PROGRESS.md`

**Interfaces:**
- Consumes: everything above.
- Produces: `Meetings::{new(hub, secrets), status, devices, probe, set_key, test_key, start, set, stop, shutdown}`; `Daemon.meetings: Arc<Meetings>`; `Daemon::meeting_job(Request) -> Result<Job, Request>`.

- [ ] **Step 1: Write the failing e2e tests**

`tests/daemon/meetings.rs`:

```rust
//! Meetings against a fake provider and a fake audio device (spec 2026-12-23 section 12).

use std::net::TcpListener;
use std::path::Path;

use futures_util::{SinkExt, StreamExt};
use mkrew_protocol::{
    Glossary, GlossarySaveParams, Meeting, MeetingDetail, MeetingInfoParams, MeetingListParams,
    MeetingRef, MeetingSetKeyParams, MeetingStartParams, MeetingState, MeetingStatus, Secret, Term,
};
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message as Ws;

use super::*;

const SPOKEN: &str = "zebra-rollback";
const KEY: &str = "secret-key-123";

/// Says one translated sentence on every client stream.
fn provider() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async move {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            while let Ok((tcp, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut socket = accept_async(tcp).await.unwrap();
                    let start = socket.next().await.unwrap().unwrap().into_text().unwrap();
                    let mut say = start.contains("diarization").then(|| {
                        format!(
                            r#"{{"tokens":[{{"text":"{SPOKEN}","is_final":true,"start_ms":0,"end_ms":90,
                            "speaker":"1"}},{{"text":"khôi phục","is_final":true,
                            "translation_status":"translation"}}]}}"#
                        )
                    });
                    while let Some(Ok(message)) = socket.next().await {
                        let answer = match message {
                            Ws::Binary(_) => match say.take() {
                                Some(text) => text,
                                None => continue,
                            },
                            Ws::Text(t) if t.is_empty() => r#"{"finished":true}"#.into(),
                            _ => r#"{"type":"pong"}"#.into(),
                        };
                        let _ = socket.send(Ws::Text(answer.into())).await;
                    }
                });
            }
        });
    });
    url
}

fn start(env: &Env, url: &str) -> (Daemon, Client) {
    env.start_with(&[
        ("MKREW_MEETING_URL", Path::new(url)),
        ("MKREW_MEETING_AUDIO", Path::new("fake")),
        ("MKREW_SECRETS", Path::new("memory")),
    ])
}

fn ask<T: serde::de::DeserializeOwned>(client: &mut Client, request: Request) -> T {
    client.call(request).into_result().unwrap()
}

fn begin(client: &mut Client, project: &Project) -> Meeting {
    let _: () = ask(client, Request::MeetingSetKey(MeetingSetKeyParams { key: Secret(KEY.into()) }));
    ask(client, Request::MeetingStart(start_params(project)))
}

fn start_params(project: &Project) -> MeetingStartParams {
    MeetingStartParams {
        project_id: project.id,
        title: "Weekly".into(),
        output: String::new(),
        input: String::new(),
        translate: true,
    }
}

fn wait_text(client: &mut Client) {
    client.wait_event_where(
        |e| matches!(e, Event::MeetingUpdate(u) if u.segments.iter().any(|s| s.text == SPOKEN)),
    );
}

#[test]
fn a_meeting_is_transcribed_translated_and_kept() {
    let env = Env::new();
    let (mut daemon, mut client) = start(&env, &provider());
    let project = client.add_project(&env.repo());
    let glossary = Glossary {
        description: String::new(),
        terms: vec![Term { source: "rollback".into(), target: None }],
    };
    let _: Glossary = ask(&mut client, Request::GlossarySave(GlossarySaveParams {
        project_id: project.id,
        glossary: glossary.clone(),
    }));
    let meeting = begin(&mut client, &project);
    wait_text(&mut client);
    let _: () = ask(&mut client, Request::MeetingUpdateInfo(MeetingInfoParams {
        id: meeting.id,
        title: None,
        notes: Some("private-note".into()),
    }));
    let ended: Meeting = ask(&mut client, Request::MeetingStop);
    assert_eq!(ended.state, MeetingState::Ended);
    let status: MeetingStatus = ask(&mut client, Request::MeetingStatus);
    assert!(status.live.is_none());

    client.stop();
    daemon.wait_exit();
    let (_daemon, mut client) = env.start();
    let detail: MeetingDetail = ask(&mut client, Request::MeetingGet(MeetingRef { id: meeting.id }));
    assert_eq!(detail.notes, "private-note");
    assert_eq!(detail.segments[0].translation.as_deref(), Some("khôi phục"));
    let found: Vec<Meeting> = ask(&mut client, Request::MeetingList(MeetingListParams {
        project_id: project.id,
        query: Some("zebra".into()),
    }));
    assert_eq!(found.len(), 1);

    // Neither the key nor anything said or written is in the first daemon's logs.
    for file in env.data_dir().join("logs").read_dir().unwrap() {
        let text = std::fs::read_to_string(file.unwrap().path()).unwrap_or_default();
        for private in [KEY, SPOKEN, "khôi phục", "private-note"] {
            assert!(!text.contains(private), "{private} is in a log");
        }
    }
}

#[test]
fn only_one_meeting_is_live() {
    let env = Env::new();
    let (_daemon, mut client) = start(&env, &provider());
    let project = client.add_project(&env.repo());
    let mut other = Client::connect(&env.socket).unwrap();
    other.hello().unwrap();
    let meeting = begin(&mut client, &project);
    let refused = other.call(Request::MeetingStart(start_params(&project)));
    let error = refused.into_result::<Meeting>().unwrap_err().to_string();
    assert!(error.contains("Weekly"), "{error}");
    let removed = other.call(Request::MeetingRemove(MeetingRef { id: meeting.id }));
    assert!(removed.into_result::<()>().is_err());
    let status: MeetingStatus = ask(&mut other, Request::MeetingStatus);
    assert_eq!(status.live.unwrap().meeting.id, meeting.id);
}

#[test]
fn a_meeting_goes_on_without_its_window_and_is_interrupted_with_the_daemon() {
    let env = Env::new();
    let (mut daemon, mut client) = start(&env, &provider());
    let project = client.add_project(&env.repo());
    let meeting = begin(&mut client, &project);
    drop(client);
    let mut client = Client::connect(&env.socket).unwrap();
    client.hello().unwrap();
    let status: MeetingStatus = ask(&mut client, Request::MeetingStatus);
    assert_eq!(status.live.unwrap().meeting.id, meeting.id);
    client.stop();
    daemon.wait_exit();
    let (_daemon, mut client) = start(&env, &provider());
    let detail: MeetingDetail = ask(&mut client, Request::MeetingGet(MeetingRef { id: meeting.id }));
    assert_eq!(detail.meeting.state, MeetingState::Interrupted);
    let status: MeetingStatus = ask(&mut client, Request::MeetingStatus);
    assert!(status.live.is_none(), "recording never starts by itself");
}

#[test]
fn a_meeting_needs_a_key() {
    let env = Env::new();
    let (_daemon, mut client) = start(&env, &provider());
    let project = client.add_project(&env.repo());
    let refused = client.call(Request::MeetingStart(start_params(&project)));
    let error = refused.into_result::<Meeting>().unwrap_err().to_string();
    assert!(error.contains("API key"), "{error}");
}
```

Run: `cargo test -p mkrew-daemon --test daemon -j 2 meetings`

Expected: they fail with "meeting.set_key is not implemented yet".

- [ ] **Step 2: Write `meeting/hub.rs`**

```rust
//! The one live meeting of this daemon, the loudness probe and the provider key.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use mkrew_protocol::{
    AudioDevices, Event, Glossary, LiveMeeting, Meeting, MeetingLevel, MeetingProbeParams,
    MeetingSetParams, MeetingSource, MeetingStartParams, MeetingState, MeetingStatus, Secret,
    Segment,
};
use mkrew_store::StoreError;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use tokio::task::{AbortHandle, JoinHandle};
use ulid::Ulid;

use super::audio::{self, Audio, Devices};
use super::live::{self, Command, Setup, Sink};
use super::stream;
use crate::db::secret::{SONIOX, SecretStore};
use crate::session::Hub;

const PROBE_LEASE: Duration = Duration::from_secs(10);
const PROBE_EVERY: Duration = Duration::from_millis(200);

#[derive(Debug, thiserror::Error)]
pub enum MeetingError {
    /// The request does not fit the state now. User copy.
    #[error("{0}")]
    State(String),
    #[error(transparent)]
    Store(#[from] StoreError),
}

struct Running {
    meeting: Meeting,
    commands: UnboundedSender<Command>,
    task: JoinHandle<()>,
}

struct Probe {
    output: String,
    input: String,
    until: Arc<Mutex<Instant>>,
    task: AbortHandle,
}

#[derive(Default)]
struct State {
    /// A start is opening devices, or a stop waits for the last text: no other start may run.
    busy: bool,
    running: Option<Running>,
    status: MeetingStatus,
    probe: Option<Probe>,
}

pub struct Meetings {
    hub: Arc<Hub>,
    secrets: Arc<dyn SecretStore>,
    devices: Arc<dyn Devices>,
    url: String,
    state: Arc<Mutex<State>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The store and the broadcast, for the live task.
struct Out {
    hub: Arc<Hub>,
    state: Arc<Mutex<State>>,
    meeting: Ulid,
    project: Ulid,
}

impl Sink for Out {
    fn glossary(&self) -> Glossary {
        let read = self.hub.store().glossary(self.project);
        read.unwrap_or_else(|e| {
            tracing::warn!("keywords not read: {e}");
            Glossary::default()
        })
    }

    fn save(&self, segments: &[Segment]) -> bool {
        let saved = self.hub.store().save_segments(self.meeting, segments);
        saved
            .inspect_err(|e| tracing::error!("meeting text not saved, trying again: {e}"))
            .is_ok()
    }

    fn event(&self, event: Event) {
        if let Event::MeetingStatus(status) = &event {
            lock(&self.state).status = status.clone();
        }
        let _ = self.hub.events.send(event);
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, MeetingError> {
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => result.map_err(MeetingError::State),
        Err(e) => Err(MeetingError::State(format!("the audio device failed: {e}"))),
    }
}

/// Clears `busy` however the start or stop ends.
struct Busy<'a>(&'a Mutex<State>);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        lock(self.0).busy = false;
    }
}

impl Meetings {
    pub fn new(hub: Arc<Hub>, secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            hub,
            secrets,
            devices: audio::open_devices(),
            url: stream::provider_url(),
            state: Arc::default(),
        }
    }

    pub fn status(&self) -> MeetingStatus {
        lock(&self.state).status.clone()
    }

    async fn key(&self) -> Result<Option<Secret>, MeetingError> {
        let secrets = Arc::clone(&self.secrets);
        blocking(move || secrets.get(SONIOX).map_err(|e| e.to_string())).await
    }

    pub async fn devices(&self) -> Result<AudioDevices, MeetingError> {
        let devices = Arc::clone(&self.devices);
        let available = devices.available();
        let (outputs, inputs) = blocking(move || devices.list()).await?;
        Ok(AudioDevices {
            available,
            outputs,
            inputs,
            has_key: self.key().await?.is_some(),
        })
    }

    pub async fn set_key(&self, key: Secret) -> Result<(), MeetingError> {
        let secrets = Arc::clone(&self.secrets);
        let key = Secret(key.0.trim().to_owned());
        blocking(move || {
            let result = if key.0.is_empty() {
                secrets.delete(SONIOX)
            } else {
                secrets.set(SONIOX, &key)
            };
            result.map_err(|e| e.to_string())
        })
        .await
    }

    async fn needed_key(&self) -> Result<Secret, MeetingError> {
        (self.key().await?)
            .ok_or_else(|| MeetingError::State("Add the Soniox API key first.".into()))
    }

    pub async fn test_key(&self) -> Result<(), MeetingError> {
        let key = self.needed_key().await?;
        (stream::test_key(&self.url, &key).await).map_err(MeetingError::State)
    }

    /// The microphone first: opening it can switch Bluetooth headphones to their call mode,
    /// which replaces the output device.
    async fn open(
        &self,
        output: &str,
        input: &str,
    ) -> Result<(Box<dyn Audio>, Box<dyn Audio>), MeetingError> {
        let devices = Arc::clone(&self.devices);
        let (output, input) = (output.to_owned(), input.to_owned());
        blocking(move || {
            let me = devices.open(MeetingSource::Me, &input)?;
            let client = devices.open(MeetingSource::Client, &output)?;
            Ok((client, me))
        })
        .await
    }

    pub async fn start(&self, params: MeetingStartParams) -> Result<Meeting, MeetingError> {
        if !self.devices.available() {
            return Err(MeetingError::State("Meetings work on Windows only.".into()));
        }
        {
            let mut state = lock(&self.state);
            if let Some(running) = &state.running {
                return Err(MeetingError::State(format!(
                    "The meeting \"{}\" is still live. End it first.",
                    running.meeting.title
                )));
            }
            if state.busy {
                return Err(MeetingError::State("A meeting is starting or ending.".into()));
            }
            state.busy = true;
            if let Some(probe) = state.probe.take() {
                probe.task.abort();
            }
        }
        let _busy = Busy(&self.state);
        let key = self.needed_key().await?;
        let (client, me) = self.open(&params.output, &params.input).await?;
        let title = params.title.trim();
        let meeting = Meeting {
            id: Ulid::new(),
            project_id: params.project_id,
            title: if title.is_empty() { "Meeting" } else { title }.to_owned(),
            started_at: crate::server::now_ms(),
            ended_at: None,
            state: MeetingState::Live,
        };
        self.hub.store().add_meeting(&meeting)?;
        let (commands, commands_rx) = unbounded_channel();
        let out = Out {
            hub: Arc::clone(&self.hub),
            state: Arc::clone(&self.state),
            meeting: meeting.id,
            project: meeting.project_id,
        };
        let setup = Setup {
            meeting: meeting.clone(),
            started: Instant::now(),
            translate: params.translate,
            output: params.output.clone(),
            input: params.input.clone(),
            client,
            me,
            devices: Arc::clone(&self.devices),
            url: self.url.clone(),
            key,
        };
        let mut state = lock(&self.state);
        state.status.live = Some(LiveMeeting {
            meeting: meeting.clone(),
            translate: params.translate,
            output: params.output,
            input: params.input,
            sources: Vec::new(),
        });
        state.running = Some(Running {
            meeting: meeting.clone(),
            commands,
            task: tokio::spawn(live::run(setup, out, commands_rx)),
        });
        Ok(meeting)
    }

    pub fn set(&self, params: MeetingSetParams) -> Result<(), MeetingError> {
        let state = lock(&self.state);
        let running = (state.running.as_ref())
            .ok_or_else(|| MeetingError::State("No meeting is live.".into()))?;
        let _ = running.commands.send(Command::Set(params));
        Ok(())
    }

    pub async fn stop(&self) -> Result<Meeting, MeetingError> {
        let running = {
            let mut state = lock(&self.state);
            let running = (state.running.take())
                .ok_or_else(|| MeetingError::State("No meeting is live.".into()))?;
            state.busy = true;
            running
        };
        let _busy = Busy(&self.state);
        let (done, stopped) = oneshot::channel();
        let _ = running.commands.send(Command::Stop(done));
        // An error means the task ended early; what it saved is still there.
        let _ = stopped.await;
        lock(&self.state).status = MeetingStatus::default();
        let ended = (self.hub.store()).end_meeting(running.meeting.id, crate::server::now_ms());
        let _ = (self.hub.events).send(Event::MeetingStatus(MeetingStatus::default()));
        Ok(ended?)
    }

    /// The daemon stops: final text is saved, and the next start marks the meeting interrupted.
    pub async fn shutdown(&self) {
        let running = lock(&self.state).running.take();
        if let Some(Running { commands, task, .. }) = running {
            drop(commands);
            if tokio::time::timeout(Duration::from_secs(2), task).await.is_err() {
                tracing::warn!("the live meeting did not stop in time");
            }
        }
    }

    pub async fn probe(&self, params: MeetingProbeParams) -> Result<(), MeetingError> {
        {
            let mut state = lock(&self.state);
            let live = state.busy || state.running.is_some();
            let same = state.probe.as_ref().is_some_and(|p| {
                p.output == params.output && p.input == params.input && !p.task.is_finished()
            });
            if let Some(probe) = &state.probe
                && params.on
                && same
                && !live
            {
                *lock(&probe.until) = Instant::now() + PROBE_LEASE;
                return Ok(());
            }
            if let Some(probe) = state.probe.take() {
                probe.task.abort();
            }
            if !params.on || live {
                return Ok(());
            }
        }
        let (mut client, mut me) = self.open(&params.output, &params.input).await?;
        let until = Arc::new(Mutex::new(Instant::now() + PROBE_LEASE));
        let (hub, lease) = (Arc::clone(&self.hub), Arc::clone(&until));
        let task = tokio::spawn(async move {
            let mut tick = tokio::time::interval(PROBE_EVERY);
            while Instant::now() < *lock(&lease) {
                tick.tick().await;
                let (Ok(client), Ok(me)) = (client.take(), me.take()) else {
                    return;
                };
                let _ = hub.events.send(Event::MeetingLevel(MeetingLevel {
                    client: loudness(&client),
                    me: loudness(&me),
                }));
            }
        });
        let probe = Probe {
            output: params.output,
            input: params.input,
            until,
            task: task.abort_handle(),
        };
        let mut state = lock(&self.state);
        if state.busy || state.running.is_some() {
            probe.task.abort();
        } else if let Some(old) = state.probe.replace(probe) {
            old.task.abort();
        }
        Ok(())
    }
}

fn loudness(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}
```

`meeting/mod.rs` gets `pub mod hub;`. Remove the `#[allow(dead_code)]` of Task 5.

- [ ] **Step 3: Write the handlers**

`server/meeting.rs`:

```rust
//! `meeting.*` and `glossary.*` handlers (ADR 0129). Those that wait for a device, the network
//! or the keyring are jobs beside the connection's read loop.

use std::sync::Arc;

use mkrew_protocol::{ErrorCode, GlossarySaveParams, MeetingInfoParams, Outcome, Request};
use serde::Serialize;

use super::db::Job;
use super::{Daemon, ok, store_outcome};
use crate::meeting::hub::MeetingError;

fn outcome<T: Serialize>(result: Result<T, MeetingError>) -> Outcome {
    match result {
        Ok(value) => ok(&value),
        Err(MeetingError::State(message)) => Outcome::error(ErrorCode::InvalidState, message),
        Err(MeetingError::Store(e)) => store_outcome::<()>(Err(e)),
    }
}

impl Daemon {
    pub(super) fn meeting_job(&self, request: Request) -> Result<Job, Request> {
        let meetings = Arc::clone(&self.meetings);
        Ok(match request {
            Request::MeetingDevices => Box::pin(async move { outcome(meetings.devices().await) }),
            Request::MeetingProbe(params) => {
                Box::pin(async move { outcome(meetings.probe(params).await) })
            }
            Request::MeetingSetKey(params) => {
                Box::pin(async move { outcome(meetings.set_key(params.key).await) })
            }
            Request::MeetingTestKey => Box::pin(async move { outcome(meetings.test_key().await) }),
            Request::MeetingStart(params) => {
                Box::pin(async move { outcome(meetings.start(params).await) })
            }
            Request::MeetingStop => Box::pin(async move { outcome(meetings.stop().await) }),
            other => return Err(other),
        })
    }

    pub(super) fn meeting_set(&self, params: mkrew_protocol::MeetingSetParams) -> Outcome {
        outcome(self.meetings.set(params))
    }

    pub(super) fn meeting_update_info(&self, params: MeetingInfoParams) -> Outcome {
        let title = params.title.as_deref().map(str::trim);
        if title == Some("") {
            return Outcome::error(ErrorCode::InvalidRequest, "Title is required.");
        }
        store_outcome((self.store()).set_meeting_info(params.id, title, params.notes.as_deref()))
    }

    /// Answers the glossary as it was saved (trimmed).
    pub(super) fn glossary_save(&self, params: GlossarySaveParams) -> Outcome {
        let glossary = match mkrew_core::meeting::clean_glossary(params.glossary) {
            Ok(glossary) => glossary,
            Err(message) => return Outcome::error(ErrorCode::InvalidRequest, message),
        };
        let saved = self.store().save_glossary(params.project_id, &glossary);
        store_outcome(saved.map(|()| glossary))
    }
}
```

In `server.rs`:

- `mod meeting;`; the field `/// The live meeting and its key (ADR 0129).` `meetings: Arc<crate::meeting::hub::Meetings>,`; in `Daemon::new`: `meetings: Arc::new(crate::meeting::hub::Meetings::new(Arc::clone(&hub), secrets)),` placed before `hub` moves into the struct.
- In `connection()`, chain the jobs: `match self.db_job(request).or_else(|request| self.meeting_job(request)) {`, and change the text `"db request failed: {e}"` to `"request failed: {e}"`.
- In `handle`:

```rust
            Request::MeetingList(p) => (
                store_outcome(self.store().meetings(p.project_id, p.query.as_deref())),
                After::Continue,
            ),
            Request::MeetingGet(p) => (store_outcome(self.store().meeting_detail(p.id)), After::Continue),
            Request::MeetingStatus => (ok(&self.meetings.status()), After::Continue),
            Request::MeetingSet(p) => (self.meeting_set(p), After::Continue),
            Request::MeetingUpdateInfo(p) => (self.meeting_update_info(p), After::Continue),
            Request::MeetingRemove(p) => (store_outcome(self.store().remove_meeting(p.id)), After::Continue),
            Request::GlossaryGet(p) => (store_outcome(self.store().glossary(p.project_id)), After::Continue),
            Request::GlossarySave(p) => (self.glossary_save(p), After::Continue),
```

- In `store_outcome`: `StoreError::MeetingNotFound(_)` joins `NotFound`, `StoreError::MeetingLive(_)` joins `InvalidState`.
- In `serve`, before `self.hub.shutdown().await`: `self.meetings.shutdown().await;`.
- In `crates/mkrew-daemon/src/main.rs`, where the `EnvFilter` of the log is built, add the directives `tungstenite=info` and `tokio_tungstenite=info` after the user's own: at `trace` the library writes whole messages, which hold the transcript and the key header.

In `lib.rs` `serve`, after the stale sessions:

```rust
    let interrupted = store
        .interrupt_live_meetings()
        .context("mark interrupted meetings")?;
    if interrupted > 0 {
        tracing::info!(interrupted, "a meeting was live when the daemon stopped");
    }
```

- [ ] **Step 4: Keep the computer awake**

In `awake.rs`, `let mut meeting = false;` beside `working`; the wish becomes:

```rust
            // A live meeting holds whatever `[awake]` says: sleep would end the recording.
            let want = meeting || (!working.is_empty() && settings.current().awake.keep_awake);
```

and a new arm before `Ok(_) => {}`:

```rust
                    Ok(Event::MeetingStatus(status)) => meeting = status.live.is_some(),
```

Add a test beside the existing ones, with their `Fake` inhibitor and paused clock: send `Event::MeetingStatus` with a live meeting while `keep_awake = false`, expect `acquire`; send the default status, advance past `LINGER`, expect `release`.

- [ ] **Step 5: Run the tests**

Run: `cargo build -p mkrew-cli -p mkrew-fakeagent --bins -j 4`, `cargo test -p mkrew-daemon -j 4 --lib`, `cargo test -p mkrew-daemon --test daemon -j 2 meetings`

Expected: all pass, 4 e2e tests among them.

- [ ] **Step 6: Try the real devices and the real provider once**

The user has a key in the account variable `SONIOX_API_KEY` and allowed its use for measuring.
Write a throwaway `#[ignore]` e2e test that starts the daemon without the two fake variables but with `MKREW_SECRETS=memory`, sets that key, starts a meeting with the default devices, lets Windows speech read two sentences (`System.Speech`, as in the probe), stops, and prints how many segments have a translation.
Run it once, then delete it.
The microphone is live for these seconds: ask the user before running it.

Expected: at least two segments, each with a translation.

- [ ] **Step 7: Documents**

- `docs/decisions/0129-meetings.md`: context (user goal, no GPU, ADR 0045), options (daemon, UI, separate process; hosted or local), decision, the measured latency, consequences (client audio goes to Soniox, cost about $0.30 per hour, Windows only, no audio on disk).
- `docs/SPEC.md`: §1 (hosted speech for meetings), §4 (daemon: cpal, tokio-tungstenite), §5 (migration 0026), §7 (requests, events, protocol 68), §8 (live meeting, shutdown, keep awake), and a new §20 section "Meetings" with the next free letter, marked "UI follows in plan B".
- The spec: copy "Planning amendments" of this plan into a new last section.
- `docs/HUMAN_CHECKS.md`: "2026-12-23 Meetings engine" with the real-call checks of spec section 12, to run when plan B is done.
- `docs/PROGRESS.md`: one note line with branch, spec, plan, ADR, protocol and migration.

- [ ] **Step 8: Verify and commit**

Run: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -j 4 -- -D warnings`, `cargo test --workspace -j 2`

Expected: clean and green.

```bash
git commit -m "feat(daemon): meetings over the socket (ADR 0129)"
```
