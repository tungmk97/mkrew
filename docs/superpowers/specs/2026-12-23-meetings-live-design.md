# Meetings (part 1: live transcript, translation, notes, keywords) - Design

- Date: 2026-12-23
- Status: approved in chat, waiting for spec review
- ADR: 0132 (0128 to 0131 were taken when the engine was built).
- Protocol and migration: the next free numbers when the plan starts (master has protocol 66 and migration 0024; branch `feat/schedules` may take the next ones).
- SPEC sections to update with the implementation: §1 (non-goal on calling hosted models), §4 (dependencies), new §20 section (Meetings), §5 (store), §7 (protocol), §8 (daemon), §10 (`+` row), §13 (shortcuts), §20.0 (settings).

## 1. Problem

The user is Vietnamese and often meets clients who speak English.
They want Mkrew to help during and after those meetings.

What the user asked for:

- Notes and a transcript of each meeting, with questions and answers, a summary and next actions afterwards.
- Live translation that can be turned on in the meeting: English on the left, Vietnamese on the right.
  Speed matters most: a slow translation makes the meeting ineffective.
- The user's own notes.
- Keywords per project, so that the translation uses the right terms.
- The transcript must also work with headphones on.

Success for part 1: in a real online call with headphones, the user reads what the client says in Vietnamese while the client is still talking, and finds the full transcript and their notes afterwards.

## 2. Decomposition

| Part | Scope | Status |
|---|---|---|
| 1 | Capture, live transcript, live translation, notes, project keywords, saved meetings | This spec |
| 2 | English summary, next actions, questions about a meeting (through the installed agent CLIs), real names for speakers | Spec later |
| 3 | Always-on-top floating window, hidden from screen sharing; optional audio recording with a folder to choose, off by default | Spec later |

## 3. Decisions

| Question | Decision |
|---|---|
| Hosted or local speech model | Hosted; the user accepts that client audio goes to a provider |
| Provider | Soniox real-time (`stt-rt-v6`), after the latency gate in section 5 |
| Where capture and streaming run | In the daemon |
| Meeting type | Online calls on this computer; no bot joins the call |
| The user's own speech | Spoken in English, transcribed as "Me", not translated |
| Translation output | Text only |
| Summary language (part 2) | English |
| Owner of a meeting | A workspace (project) |
| Platform of part 1 | Windows |

Approaches considered for where it runs:

- **A. Daemon (chosen).**
  A UI crash or restart does not lose the meeting, and the daemon already owns SQLite and the keyring.
- B. UI process: it can use `voice.rs` directly, but closing the app ends the meeting.
- C. A separate process: as robust as A, with one more executable to package and update.

Translation is a setting of each audio source, so that translating the user's own speech can be added later without changing the model.

## 4. Evidence

- `cpal` 0.18.2 (already used by `mkrew-ui`) turns on WASAPI loopback when an input stream is built on an output device (`src/host/wasapi/device.rs`).
  Loopback reads what Windows sends to the device, so headphones work like speakers.
  This was read in the source and not yet run with the user's headphones.
- A `cpal` stream does not follow a device change on WASAPI; it reports `StreamInvalidated` and must be rebuilt.
- Soniox sends transcript and translation tokens over [one WebSocket, before the sentence ends](https://docs.soniox.com/translation/stt-translation/rt-translation).
  The two token sequences are not mapped 1 to 1, and translated tokens have no timestamps.
- [Context](https://docs.soniox.com/stt/concepts/context) carries `general`, `text`, `terms` and `translation_terms`, at most 8,000 tokens, and is fixed for the life of a stream.
- A stream lasts [at most 300 minutes](https://docs.soniox.com/api-reference/stt/websocket-api), and its idle timeout is at most 20 s.
- [Stream reconnect](https://docs.soniox.com/stt/rt/stream-reconnect) continues a dropped stream without losing audio, within one idle timeout.
- Soniox states that it [does not store real-time audio or transcripts and does not train on them](https://docs.soniox.com/security-and-privacy).
- [Price](https://soniox.com/pricing): about $0.18 per hour with translation and $0.12 per hour without, so about $0.30 per meeting hour for both sources.
- `tokio-tungstenite` 0.30 is already used by `mkrew-cli`, without TLS; the daemon needs it with TLS through the `rustls` it already has.
- `mkrew-daemon/src/db/secret.rs` stores secrets in the OS keyring, keyed by connection id.

## 5. Latency gate (first task)

A throwaway probe runs before any product code.
It captures loopback and the microphone on the user's computer, streams them to Soniox, and logs times without logging text.
It needs a Soniox API key from the user, and the user runs it with their own headphones.

| Measure | Target |
|---|---|
| English text on screen after the words are spoken | median about 1 s or less |
| Vietnamese text on screen after the words are spoken | median about 2 s or less |

The probe also answers:

- Does loopback capture a real Teams or Zoom call through the user's headphones, wired and Bluetooth?
- How do translated tokens line up with transcript tokens around endpoints and speaker changes? (section 6.3)

If a target is missed, work stops and the user decides about another provider.
The findings go into this spec before the remaining tasks start.

### Results (2026-12-23)

Three runs of 2 minutes, one after another, with two Windows voices reading English, captured by loopback from Bluetooth headphones (WF-1000XM4).

| Run | English median / 90% | Vietnamese, first text, median / 90% | Vietnamese, final text, median / 90% |
|---|---|---|---|
| 1 | 1.10 s / 1.17 s | 1.55 s / 2.35 s | 1.50 s / 2.34 s |
| 2 | 1.10 s / 1.17 s | 1.54 s / 2.32 s | 1.53 s / 2.32 s |
| 3 | 1.10 s / 1.17 s | 1.57 s / 2.37 s | 1.56 s / 2.37 s |

- Both targets are met, and every word got a translation.
- Vietnamese arrives in whole phrases, about 50 ms after the English words of that phrase become final.
  No translated token was ever non-final.
- Every translation came right after its own words, before the endpoint and before the next speaker.
- Not tested: a Teams or Zoom call, headphones in call mode, real accents, noise and people talking over each other.
  HUMAN_CHECKS covers them with the finished feature.

## 6. Architecture

```mermaid
flowchart LR
  OUT[Output device loopback] --> CAP[capture]
  MIC[Microphone] --> CAP
  CAP --> S1[Client stream: transcript + Vietnamese]
  CAP --> S2[Me stream: transcript]
  KW[Project keywords] --> S1
  KW --> S2
  S1 --> SEG[segments]
  S2 --> SEG
  SEG --> DB[(SQLite)]
  SEG -->|meeting.update| UI[Meeting pane]
```

| Unit | Job |
|---|---|
| `mkrew-core::meeting` | Pure: token to segment rules, keyword parsing and size check, Soniox message types. No I/O. |
| `mkrew-store` | The migration and the queries for meetings, segments and keywords. |
| `mkrew-daemon::meeting::capture` | Devices, loopback and microphone streams, conversion to 16 kHz mono 16-bit, loudness, rebuild after a device change. |
| `mkrew-daemon::meeting::soniox` | One provider stream: start, send, ping, reconnect, finish. |
| `mkrew-daemon::meeting` | The one live meeting: owns two captures and two streams, saves segments, broadcasts updates. |
| `mkrew-protocol` | `meeting.*` and `glossary.*` messages. |
| `mkrew-ui::meeting_view` | Pure pane model: list, setup, live and finished states, follow scroll, notes. |
| `shell/meeting.rs` | Draws the pane and its dialogs. |

The daemon mixes to mono while it resamples, so it does not share `push_mono` of `mkrew-ui/src/voice.rs`.
The keyring code in `db/secret.rs` takes an account name instead of a connection id, so that both features share it; existing `db/<id>` entries keep their names.

### 6.1 Capture

- The client source is the chosen output device in loopback; the "Me" source is the chosen microphone.
  Both default to "Windows default", which follows the default device.
- Audio is sent in blocks of about 100 ms.
- Loopback delivers nothing while nothing plays.
  Gaps are filled with silence by the clock, which keeps the stream open and the timestamps right.
- A pause of more than 30 s in the capture itself, such as a sleeping computer, is not filled: the transcript marks a gap and new streams start.
- When a device disappears or the default changes, a "Windows default" source moves to the new default device.
  A source with a named device shows an error and a device picker instead.
- Loopback captures every sound of that device, including music and notifications.
  The setup screen says so.
- With loudspeakers, the microphone can also hear the client and repeat their words as "Me".
  The setup screen recommends headphones; part 1 has no echo cancellation.

### 6.2 Streams

- Both streams use `pcm_s16le`, 16 kHz, mono, endpoint detection and `enable_reconnect`.
- The client stream uses speaker diarization ("Client 1", "Client 2") and one-way translation to `vi` while translation is on.
- The API key goes in the `Authorization` header.
- Turning translation on or off, or applying new keywords, opens a new client stream and switches the audio to it at one sample position.
  The old stream finishes what it has.
  Speaker numbers can start again after the switch, which the transcript marks.
- A stream is replaced the same way after 290 minutes.
- Ending a meeting sends the end frame and waits at most 10 s for the last text.

### 6.3 Segments

- A segment is one stretch of speech by one speaker, with start and end time, English text and optional Vietnamese text.
- Final tokens are appended to the open segment.
  Non-final tokens are shown after them in a muted color and replaced by every new response.
  The daemon says for each unfinished text when it started and which segment it will join, by the same rule as the final tokens.
- A segment closes at an endpoint, at a speaker change, or at the end of a sentence once it holds more than 240 characters.
  That last split waits until the segment's words have their translation, and never cuts inside a word or number.
- Translated tokens belong to the final words just before them in the stream, so they go to the segment of those words.
  The probe in section 5 confirmed this order in all three runs.
- A segment can hold several phrases, each with its own translation, which are joined in order.
- Only final text is saved, at most 500 ms after it arrives.

## 7. Failures

| Event | Behavior |
|---|---|
| Short network drop | Audio stays in memory; the stream reconnects and sends what is missing |
| Long network drop | A new stream starts and gets at most the last 5 minutes of audio; a lost stretch shows as a gap row |
| Wrong key, no credit, no permission | Sending stops, the pane shows the provider's reason; notes keep working |
| Provider limit or outage | Retry with growing waits up to 30 s; the pane shows "Reconnecting" |
| UI closed or crashed | The daemon continues; the pane shows everything when it opens again |
| The user quits Mkrew during a meeting | A dialog asks: End meeting, Keep recording, or Cancel |
| In-app update during a meeting | Not offered until the meeting ends, because it restarts the daemon |
| Daemon stopped or crashed | Saved text stays; at the next start the meeting is marked "interrupted", ends at its last saved segment (or at its start time without one), and recording does not start by itself |
| Computer going to sleep | The existing keep-awake code (`awake.rs`) holds the computer awake while a meeting is live |

Connecting races the provider's addresses (RFC 8305), so an address that does not answer does not use up the time to connect.

## 8. Privacy

- Nothing is captured until the user opens the setup screen, which reads loudness only and sends nothing, or starts a meeting.
- While a meeting is live, a red dot and the running time show in the pane and in the app's title bar, in every workspace.
- The API key lives in the OS keyring under `mkrew` / `soniox`.
  It never appears in settings, SQLite, logs, errors or protocol replies.
- Transcript, translation, notes and keywords never go to the logs.
- Part 1 never writes audio to disk.

## 9. UI

Every color, spacing, radius and font size comes from `theme.rs`; interactive elements use the shared widgets.
App text is in English, like the rest of Mkrew.

### 9.1 Opening

- `RowItem::Meeting` in the `+` row, after Database, opens a meeting pane; the palette lists "Meeting: Open" and "Meeting: Start / end".
- The item is hidden in the window of a remote machine (spec 2026-10-29), whose daemon cannot hear this computer, and on systems other than Windows.
- `Leaf::Meeting { id, meeting }` is the pane: `id` is the pane id, and `meeting` is the meeting it shows, or none for the list.

### 9.2 List and setup

- The list shows the workspace's meetings, newest first, with title, date and duration.
  A search field matches the title, transcript, translation and notes.
- "New meeting" opens the setup: title (default: "Meeting" and the local time, for example "Meeting 15:34"), output device, microphone, a loudness meter for each, the translation switch and Start.
- Without a saved API key, the setup shows a field for it and a Test button.
- Only one meeting is live at a time; Start elsewhere names the live one and offers to open it.

### 9.3 Live meeting

- Header: red dot, title, running time, two loudness meters, translation switch, Keywords (count), End.
- Two columns, English and Vietnamese, with one row per segment, so both texts start at the same height.
  "Me" rows leave the Vietnamese column empty.
- The Vietnamese column is hidden while translation is off and no row has a translation.
- The page follows new text; scrolling up stops that and shows "Back to live".
- Notes sit in a third column.
  In a narrow pane, Transcript and Notes become two tabs.
- Rows are virtual, and an update redraws only this pane.

### 9.4 Notes

- One Markdown field per meeting, saved 500 ms after typing stops, on End and when the pane closes.
- `Ctrl+;` in the field inserts the meeting time, for example `[12:20] `.
- Notes stay editable after the meeting.

### 9.5 Keywords

- Keywords belong to the workspace and open from the meeting header, the list and the palette.
- Each row has an English term and an optional Vietnamese term.
  An empty Vietnamese term keeps the English word in the translation.
- One text field describes the project in a few sentences.
- Pasting lines of the form `term = meaning` adds many rows; a line without `=` adds a term to keep.
- An English term is unique in its workspace, ignoring case.
- Selecting text in a transcript offers "Add keyword".
- During a meeting, "Apply now" switches the client stream to the new keywords; earlier rows do not change.
- Terms and description together hold at most 8,000 characters, which stays under the provider's token limit.
  A counter shows the use, and saving more is refused.

### 9.6 Finished meeting

- The same view without live controls: both columns, notes, title editing and Delete.
- Delete asks first and removes the meeting, its segments and its notes for good.
  The daily database backups still hold them until they rotate out: the newest 7 are kept.
- Archiving a project keeps its meetings.

## 10. Storage

```sql
CREATE TABLE meeting (
  id         TEXT PRIMARY KEY,                -- ulid
  project_id TEXT NOT NULL REFERENCES project(id),
  title      TEXT NOT NULL,
  started_at INTEGER NOT NULL,                -- unix ms
  ended_at   INTEGER,                         -- NULL while live
  state      TEXT NOT NULL,                   -- 'live' | 'ended' | 'interrupted'
  notes      TEXT NOT NULL DEFAULT ''
);
CREATE TABLE meeting_segment (
  meeting_id  TEXT NOT NULL REFERENCES meeting(id) ON DELETE CASCADE,
  seq         INTEGER NOT NULL,
  kind        TEXT NOT NULL,                  -- 'speech' | 'gap' | 'speakers_reset'
  source      TEXT NOT NULL,                  -- 'client' | 'me'
  speaker     TEXT,                           -- provider label, client only
  start_ms    INTEGER NOT NULL,               -- from the start of the meeting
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
  target     TEXT,                            -- NULL = keep the English word
  PRIMARY KEY (project_id, source)
);
```

Rows are shown by `start_ms`, then `seq`, because the two sources finish independently.
Search uses `LIKE`; a full-text index can follow if it gets slow.

New settings in `[meeting]`: `output_device`, `input_device` (empty = Windows default) and `translate` (last choice).

## 11. Protocol

| Request | Reply |
|---|---|
| `meeting.list {project, query?}` | meetings without segments |
| `meeting.get {id}` | meeting, notes and all segments |
| `meeting.devices` | output and input devices, and `has_key` |
| `meeting.probe {output, input, on}` | ok; loudness only, stops when the client disconnects |
| `meeting.set_key {key}` | ok; an empty key deletes it |
| `meeting.test_key` | ok or the provider's error |
| `meeting.start {project, title, output, input, translate}` | the meeting, or `invalid_state` naming the live one |
| `meeting.set {translate?, output?, input?, apply_keywords?}` | ok; the live meeting only |
| `meeting.stop` | the ended meeting |
| `meeting.update_info {id, title?, notes?}` | ok |
| `meeting.remove {id}` | ok; refused for the live meeting |
| `glossary.get {project}` / `glossary.save {project, description, terms}` | the keywords |

| Event | Content |
|---|---|
| `meeting.update` | changed segments with final text; non-final text with its start time and the segment it continues |
| `meeting.status` | live meeting id, state per source, error, translation on or off; sent on change |
| `meeting.level` | loudness of both sources, 5 times per second |

Requests that wait for the network or a device run beside the connection's read loop, so that terminal input never waits.

## 12. Testing

No test calls the real provider, a real audio device or the real keyring.

| Layer | Tests |
|---|---|
| `mkrew-core::meeting` | Segment rules: non-final text replaced, endpoint, speaker change, long speech, translation after its segment closed; keyword paste, duplicates, size limit; the context JSON |
| Capture | Fake device: resampling, silence filling, device lost and replaced, named device lost |
| Provider stream | Fake WebSocket server on `127.0.0.1`: start message, reconnect with resend and no repeated text, late pong, refused reconnect, wrong key, end frame |
| Store | Migration on an empty and a populated database; cascade on delete; search; a live meeting becomes interrupted at start |
| Daemon e2e | Start, translate off and on, UI disconnect and return, stop, second start refused, daemon restart; key and transcript absent from the logs |
| UI (pure) | Row pairing, follow and stop following, narrow layout, notes debounce, `+` item hidden in a remote machine's window, leaf round trip |
| Smoke (Windows) | List, setup, live, finished and keywords, in dark and light |
| HUMAN_CHECKS | Teams and Zoom with wired and Bluetooth headphones; headphones unplugged during a call; Wi-Fi off for 10 s and for 2 minutes; a one-hour call; section 5 targets in a real call |

This is a GPUI app without `e2e/`, so the Playwright e2e kit does not apply.

## 13. Non-goals (part 1)

- Everything listed for parts 2 and 3.
- Translating the user's own speech, or Vietnamese to English.
- Spoken translation, other language pairs, a second provider, local models.
- Echo cancellation, or capturing one application only.
- macOS and Linux.
- Importing recordings, exporting transcripts, calendar links.
- Meetings in `mk` or on the phone page.

## 14. Amendments

These changes were made while planning and building the engine (plan `docs/superpowers/plans/2026-12-23-meetings-engine.md`).
Where they differ from the text above, they are what the code does.

From planning; they refine sections 6, 7 and 11:

- The daemon has no id per client, so it cannot see which client left.
  `meeting.probe` is a lease of 10 s that the UI renews every 5 s.
- `meeting.status` is also a request, because a UI that connects later must learn about a live meeting.
- Broadcast events can be dropped for a slow client.
  `meeting.update` carries `rev`, which grows by one; a gap tells the UI to call `meeting.get`.
- The buffer for a reconnect keeps every block that Soniox has not finished, instead of tracking pongs.
  The same buffer feeds a new stream when a reconnect is refused.
- A word that a replacement stream repeats is dropped by its time.
- `mk web` refuses `meeting.*` and `glossary.*` and never forwards their events: transcripts stay off the phone page.
- The keyword size counts what is sent: each English term goes out twice (recognition and translation).

From the build and its reviews:

- The split of a long segment waits until its translation is there.
- A repeated word is found by the middle of its time, not by its start or end.
- The search of `meeting.list` folds case with a Unicode function, not `LIKE`, because `LIKE` folds ASCII only.
- A source that is more than 200 ms ahead of the clock drops samples only in quiet audio, and audio from before the start is left out.
- A key that is changed during a meeting is used by that meeting, and a failed source tries again.
- The provider's error message can be shown to the user and is never logged.
- When the last text does not come in time, the unfinished audio is marked as a gap.
- A key test succeeds only when the provider finishes the stream.
- `gap` and `speakers_reset` rows are written at the first answer of the next stream, once per outage, so the mark appears when text comes back.
  Time without a device is marked when a device opens again or the meeting ends.
- A settings change during an outage waits for the stream, so no waiting audio is dropped.
- A stop that could not save the last text ends the meeting and answers with an error that says so.
- When the store cannot end a meeting, the user gets the error and the row stays live until the next daemon start marks it interrupted.
- `meeting.get` saves the live meeting's waiting rows before it answers, because `MeetingDetail` has no `rev`.
  Events that arrive while the request is open are applied on top of the answer, by `seq`.
- While a meeting starts or ends, another start, stop or change is refused.
- A daemon stop refuses new starts, and lets a stop that is running finish.
- For plan B: a client can miss the final `meeting.status`.
  While it shows a live meeting, it asks `meeting.status` again when it sees no `meeting.level` for 2 s, and after every reconnect.
- For plan B: read `meeting.get` once when a meeting ends.
- For plan B: renew a probe only after its previous answer.
- For plan B: no event tells that notes changed or that a meeting was removed.
- For plan B: a `meeting.stop` error does not say whether the meeting ended; ask `meeting.status` to tell.
- Connecting races the provider's addresses (RFC 8305): the families take turns, the next address starts after 250 ms or when one fails, and the first that connects is used.
  On one network both IPv6 addresses dropped every packet, and trying the addresses one after the other ran into the 5 s limit before IPv4.
- A device that is away for 1 s or longer leaves a gap row, which does not overlap the gap of a failed provider or of a sleep.
- A stream is replaced for its age only while it is live.
- The daemon's log filter keeps `tungstenite` and `tokio_tungstenite` at `info`, after the user's `MKREW_LOG`.

### Decisions this plan adds to the spec

The UI plan is `docs/superpowers/plans/2026-12-24-meetings-ui.md`.
Where these differ from the text above, they are what the code does.

- **Saved leaf:** `{"meeting": "<meeting id or empty>", "id": "<pane id>"}`. The key is always present: with an optional key, every broken Web or Database leaf would read as a Meeting leaf.
- **Selecting text:** a click or double click in a transcript cell makes that cell selectable, one cell at a time. "Add keyword" takes the place of the Keywords button while English words are selected.
- **Quit and update:** ending a meeting is asked on Quit and on closing the last window when that ends the app, after every other question, because it cannot be taken back.
  An update does not ask: it is refused while a meeting is live, because it restarts the recorder.
  A log-off cannot ask, and on Windows it ends the daemon too.
- **One title per meeting pane tab:** the meeting's title; the list and the form say "Meeting".
- **End asks first** ("End the meeting?"), in the header and in "Meeting: Start / end": a meeting cannot be resumed.
- **Names are grouped:** the speaker and time line shows when the speaker changes, after a mark, and at a new minute (section 9.3 showed one per row).
- **New meeting title:** "Meeting 15:34", without the date; the list shows the date under it.
- **After the final review:** a saved key is tested at once; a search result opens at its first matching row with the matches marked; "Change key" from a live meeting shows the key alone; a workspace with a live meeting cannot be removed; a `meeting.stop` without an answer can be left after 14 s; the app says "transcribing", never "recording".
