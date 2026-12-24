# Meetings UI Implementation Plan (part 1, plan B)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Meeting pane in Mkrew: list and search, setup, a live transcript with English on the left and Vietnamese on the right, own notes, and keywords per workspace.

**Architecture:** Two pure modules hold all state and rules (`meeting_view`, `meeting_keywords`) and are tested without a window.
`shell/meeting.rs` sends the requests of plan A and routes its events; `shell/meeting_pane.rs` and `shell/meeting_keywords.rs` draw.
The wiring follows the Database pane.
A meeting event redraws only the Meeting panes, never the terminals.

**Tech Stack:** Rust, GPUI (gpui-pre 0.3.7), the daemon requests of `mkrew-protocol::meeting`.

**Spec:** `docs/superpowers/specs/2026-12-23-meetings-live-design.md`, sections 8, 9 and 14.

## Global Constraints

- Every color, spacing, radius, font size and duration comes from `theme.rs`; clickable elements are widgets of `shell/widgets.rs` or use `.pressable(..)` with `.on_press(..)`.
- Motion only through `shell/motion.rs`; nothing loops; the transcript never animates.
- App text is English. No em dash in code, text or documents.
- Transcript, translation, notes, keywords and the API key never reach a log, a toast or a `Debug` that is logged. A provider's or daemon's error message may be shown.
- `mkrew-ui` never opens an audio device for a meeting: devices and loudness come from the daemon.
- The pane is offered only on Windows and never in a remote machine's window: `meetings_available()` below is the one check.
- No test opens a window, a device, the network or the keyring.
- Paths below are relative to `crates/mkrew-ui/src` unless they start with `crates/` or `docs/`. Line numbers are of `master` at `392f3bc7`: search for the quoted name.
- No new dependency.
- The user asked for a beautiful interface with good UX (2026-12-24): it is a requirement, not a wish.
  Every task that draws is looked at on the real screen (`scripts/smoke.ps1`, dark and light, wide and half width) before its commit, and gets a UI review besides the code review.
  `docs/SPEC.md` §14 and the skill `mkrew-ui-design` are the rules.

## Decisions this plan adds to the spec

- **Saved leaf:** `{"meeting": "<meeting id or empty>", "id": "<pane id>"}`. The key is always present: with an optional key, every broken Web or Database leaf would read as a Meeting leaf.
- **Selecting text:** a click or double click in a transcript cell makes that cell selectable (one cell at a time, through the existing `caret_text` and `caret_mouse`). `Add keyword` appears while text is selected.
- **Quit and update:** ending a meeting is asked on Quit, on closing the last window when that ends the app, and before an update. A log-out cannot ask; the daemon goes on recording, and the title bar shows it at the next start.
- **One title per meeting pane tab:** the meeting's title, or `Meetings` for the list.

## Review Focus

1. The UI reconnects during a live meeting: the transcript is complete, and nothing is there twice (Task 1 `an_update_during_a_load_is_kept`, Task 4).
2. The user reads an old line while new text arrives: the page does not move (Task 4, `ListState` follow rules; smoke).
3. Typing notes and closing the pane at once: the last words are saved (Task 5).
4. The final `meeting.status` is lost: the pane does not show a meeting as live for ever (Task 1 `a_silent_live_meeting_is_asked_about`).
5. Vietnamese typing with an input method in the notes and keyword fields (Tasks 5 and 6: fields go through `Shell::typing`; HUMAN_CHECKS).

## File Structure

| File | Responsibility |
|---|---|
| Create `meeting_view.rs` | Pure: transcript rows, live status, pane pages, setup form, notes save rule, labels |
| Create `meeting_keywords.rs` | Pure: the keyword dialog's rows, paste, size |
| Create `shell/meeting.rs` | Shell state, requests, events, commands, closing |
| Create `shell/meeting_pane.rs` | Draws the list, setup, live and finished pages, and the title bar chip |
| Create `shell/meeting_keywords.rs` | Draws the keyword dialog |
| Modify | `split.rs`, `tabs.rs`, `plus_row.rs`, `keymap.rs`, `palette.rs`, `detached.rs`, `redraw.rs`, `icons.rs`, `theme.rs`, `shell/{pane_render,pane_drop,hosts,detached_render,detached_actions,focus,tabs,plus_row,chrome,navigation,sessions,connection,attention,files,update,space_render}.rs`, `crates/mkrew-core/src/settings.rs`, `crates/mkrew-ui/Cargo.toml` (only if `mkrew-core` is missing) |

---

### Task 0: Bring master into the branch

The UI rules this plan uses (`shell/motion.rs`, `.on_press(..)`, `fork-into-pane`) are on `master`, not yet on `feat/meetings` (branched at `42a0209c`).
This merges `master` into the feature branch only; `master` itself is not changed and nothing is pushed.

**Files:**
- Modify: `docs/HUMAN_CHECKS.md` and `docs/PROGRESS.md` (conflicts: keep both sides), `crates/mkrew-protocol/src/lib.rs`, and each document that names protocol 68 for meetings

- [ ] **Step 1: Merge**

In the worktree: `git merge --no-commit master`.
Keep both sides of the two document conflicts.

- [ ] **Step 2: Raise the protocol**

Master's fork feature already uses 68, and git reports no conflict for it.
Set `PROTOCOL_VERSION` to 69 and keep both change notes: 68 for the fork, 69 for `meeting.*` and `glossary.*`.
Change 68 to 69 for meetings in `docs/SPEC.md`, ADR 0132, the spec and `docs/PROGRESS.md`.
Check that no other migration is numbered 0026.

- [ ] **Step 3: Verify and commit**

Run: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -j 4 -- -D warnings`, `cargo test --workspace -j 2`

Expected: clean and green.

```bash
git commit -m "chore: merge master into feat/meetings (protocol 69)"
```

---

### Task 1: The pure meeting model

**Files:**
- Create: `meeting_view.rs`, `meeting_view/tests.rs`
- Modify: `lib.rs` (`pub mod meeting_view;`)

**Interfaces:**
- Consumes: `mkrew_protocol::{LiveMeeting, Meeting, MeetingDetail, MeetingLevel, MeetingSource, MeetingStatus, MeetingUpdate, PendingText, Segment, SegmentKind}`, `tsp::RowChange`, `text_box::{Input, TextBox}`.
- Produces: `Transcript::{default, start_load, loaded, apply, rows, pending, has_translation}`, `Applied { changes, gap }`, `LiveState::{status, level, connected, ask_again}`, `Page`, `Setup`, `Notes`, `speaker_label`, `clock_label`, `stamp`, `default_title`, `is_narrow`.

- [ ] **Step 1: Write the failing tests**

`meeting_view/tests.rs`:

```rust
use std::time::{Duration, Instant};

use super::*;

fn segment(seq: u32, start_ms: i64, text: &str) -> Segment {
    Segment {
        seq,
        kind: SegmentKind::Speech,
        source: MeetingSource::Client,
        speaker: Some("1".into()),
        start_ms,
        end_ms: start_ms + 500,
        text: text.into(),
        translation: None,
    }
}

fn update(rev: u64, segments: Vec<Segment>) -> MeetingUpdate {
    MeetingUpdate {
        id: Ulid::nil(),
        rev,
        segments,
        pending: Vec::new(),
    }
}

fn texts(t: &Transcript) -> Vec<&str> {
    t.rows().iter().map(|s| s.text.as_str()).collect()
}

#[test]
fn rows_stay_in_spoken_order_and_a_known_row_is_replaced() {
    let mut t = Transcript::default();
    t.start_load();
    t.loaded(vec![segment(0, 0, "a"), segment(1, 2_000, "c")]);
    let added = t.apply(update(1, vec![segment(2, 1_000, "b")]));
    assert_eq!(added.changes, [RowChange::Splice { range: 1..1, count: 1 }]);
    let changed = t.apply(update(2, vec![segment(1, 2_000, "c!")]));
    assert_eq!(changed.changes, [RowChange::Remeasure(2)]);
    assert_eq!(texts(&t), ["a", "b", "c!"]);
}

#[test]
fn a_missing_update_is_a_gap() {
    let mut t = Transcript::default();
    t.start_load();
    t.loaded(Vec::new());
    assert!(!t.apply(update(7, Vec::new())).gap, "the first one seen starts the count");
    assert!(!t.apply(update(8, Vec::new())).gap);
    assert!(t.apply(update(10, Vec::new())).gap);
}

#[test]
fn an_update_during_a_load_is_kept() {
    let mut t = Transcript::default();
    t.start_load();
    t.apply(update(1, vec![segment(1, 1_000, "new"), segment(0, 0, "a, longer")]));
    // The answer was read before that update.
    t.loaded(vec![segment(0, 0, "a")]);
    assert_eq!(texts(&t), ["a, longer", "new"]);
    // It was replayed once: the next load does not bring it back.
    t.start_load();
    t.loaded(vec![segment(0, 0, "z")]);
    assert_eq!(texts(&t), ["z"]);
}

#[test]
fn a_silent_live_meeting_is_asked_about() {
    let start = Instant::now();
    let mut live = LiveState::default();
    assert!(!live.ask_again(start + Duration::from_secs(9)), "nothing is live");
    live.status(MeetingStatus { live: Some(live_meeting()) }, start);
    live.level(MeetingLevel { client: 0.5, me: 0.0 }, start + Duration::from_secs(1));
    assert!(!live.ask_again(start + Duration::from_millis(2_900)));
    assert!(live.ask_again(start + Duration::from_millis(3_100)));
    assert!(!live.ask_again(start + Duration::from_millis(3_200)), "one question at a time");
    assert!(live.ask_again(start + Duration::from_millis(5_300)), "no answer: again");
}

fn live_meeting() -> LiveMeeting {
    LiveMeeting {
        meeting: Meeting {
            id: Ulid::nil(),
            project_id: Ulid::nil(),
            title: "Weekly".into(),
            started_at: 0,
            ended_at: None,
            state: MeetingState::Live,
        },
        translate: true,
        output: String::new(),
        input: String::new(),
        sources: Vec::new(),
    }
}

#[test]
fn labels_name_the_speaker_and_the_time() {
    let mut s = segment(0, 0, "x");
    assert_eq!(speaker_label(&s), "Client 1");
    s.speaker = None;
    assert_eq!(speaker_label(&s), "Client");
    s.source = MeetingSource::Me;
    assert_eq!(speaker_label(&s), "Me");
    assert_eq!(clock_label(740_000), "12:20");
    assert_eq!(clock_label(3_661_000), "1:01:01");
    assert_eq!(stamp(740_000), "[12:20] ");
}

#[test]
fn notes_are_sent_only_when_they_changed_and_were_loaded() {
    let mut notes = Notes::default();
    notes.field.insert("typed before the answer");
    assert_eq!(notes.take_due(), None, "the stored notes are not known yet");
    notes.loaded("stored".into());
    assert_eq!(notes.field.text(), "typed before the answer\nstored");
    let sent = notes.take_due().unwrap();
    assert_eq!(notes.take_due(), None, "nothing new");
    notes.failed();
    assert_eq!(notes.take_due(), Some(sent), "a failed save is sent again");
}

#[test]
fn a_second_load_does_not_touch_notes_that_wait() {
    let mut notes = Notes::default();
    notes.loaded("a".into());
    notes.field.insert("b");
    notes.loaded("a".into());
    assert_eq!(notes.field.text(), "ab");
}

#[test]
fn a_start_needs_a_title_a_key_and_no_other_meeting() {
    let mut setup = Setup::new("2026-12-24 09:00".into(), &Default::default());
    assert_eq!(setup.refusal(None), Some("Checking the audio devices…".into()));
    setup.devices = Some(Ok(AudioDevices { available: true, has_key: false, ..Default::default() }));
    assert_eq!(setup.refusal(None), Some("Add the Soniox API key first.".into()));
    setup.devices = Some(Ok(AudioDevices { available: true, has_key: true, ..Default::default() }));
    assert_eq!(setup.refusal(None), None);
    assert_eq!(setup.refusal(Some("Weekly")), Some("\"Weekly\" is live. End it first.".into()));
    setup.title.clear();
    assert_eq!(setup.refusal(None), Some("Give the meeting a title.".into()));
}
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-ui -j 4 --lib meeting_view`

Expected: compile errors, nothing is defined.

- [ ] **Step 3: Write `meeting_view.rs`**

```rust
//! The Meeting pane without its window (spec 2026-12-23 section 9): transcript rows, the live
//! status, the setup form and the notes. `shell/meeting*.rs` sends and draws.

use std::time::{Duration, Instant};

use mkrew_protocol::{
    AudioDevices, LiveMeeting, Meeting, MeetingLevel, MeetingSource, MeetingState, MeetingStatus,
    MeetingUpdate, PendingText, Segment, SegmentKind,
};
use ulid::Ulid;

use crate::text_box::{Input, TextBox};
use crate::tsp::RowChange;

#[cfg(test)]
mod tests;

/// Levels come 5 times per second; this long without one, the meeting may have ended unseen.
const SILENT: Duration = Duration::from_secs(2);

/// What an update did to the rows, in the order to tell the list.
#[derive(Debug, Default, PartialEq)]
pub struct Applied {
    pub changes: Vec<RowChange>,
    /// Updates were missed: read the meeting again.
    pub gap: bool,
}

/// The rows of one meeting, by start time, then `seq`.
#[derive(Default)]
pub struct Transcript {
    rows: Vec<Segment>,
    pending: Vec<PendingText>,
    rev: Option<u64>,
    /// Rows that came while a `meeting.get` is out; its answer may be older.
    since_load: Option<Vec<Segment>>,
}

impl Transcript {
    pub fn rows(&self) -> &[Segment] {
        &self.rows
    }

    pub fn pending(&self) -> &[PendingText] {
        &self.pending
    }

    pub fn has_translation(&self) -> bool {
        self.rows.iter().any(|s| s.translation.is_some())
    }

    /// A `meeting.get` goes out.
    pub fn start_load(&mut self) {
        self.since_load = Some(Vec::new());
    }

    /// Its answer. The list is reset by the caller.
    pub fn loaded(&mut self, segments: Vec<Segment>) {
        self.rows = segments;
        for segment in self.since_load.take().unwrap_or_default() {
            self.put(segment);
        }
    }

    pub fn apply(&mut self, update: MeetingUpdate) -> Applied {
        let gap = self.rev.is_some_and(|rev| update.rev != rev + 1);
        self.rev = Some(update.rev);
        self.pending = update.pending;
        if let Some(waiting) = &mut self.since_load {
            waiting.extend(update.segments.iter().cloned());
        }
        let changes = (update.segments.into_iter())
            .map(|segment| self.put(segment))
            .collect();
        Applied { changes, gap }
    }

    /// The meeting ended, or the connection is new: no text is open and the count starts again.
    pub fn settle(&mut self) {
        self.pending.clear();
        self.rev = None;
    }

    fn put(&mut self, segment: Segment) -> RowChange {
        // A changed row is one of the newest.
        if let Some(at) = self.rows.iter().rposition(|s| s.seq == segment.seq) {
            self.rows[at] = segment;
            return RowChange::Remeasure(at);
        }
        let key = (segment.start_ms, segment.seq);
        let at = self.rows.partition_point(|s| (s.start_ms, s.seq) < key);
        self.rows.insert(at, segment);
        RowChange::Splice {
            range: at..at,
            count: 1,
        }
    }
}

/// What the daemon says about the one live meeting.
#[derive(Default)]
pub struct LiveState {
    live: Option<LiveMeeting>,
    level: Option<MeetingLevel>,
    heard: Option<Instant>,
}

impl LiveState {
    pub fn live(&self) -> Option<&LiveMeeting> {
        self.live.as_ref()
    }

    pub fn is_live(&self, meeting: Ulid) -> bool {
        self.live.as_ref().is_some_and(|l| l.meeting.id == meeting)
    }

    pub fn levels(&self) -> MeetingLevel {
        self.level.unwrap_or(MeetingLevel { client: 0.0, me: 0.0 })
    }

    /// Returns the meeting that is no longer live.
    pub fn status(&mut self, status: MeetingStatus, now: Instant) -> Option<Ulid> {
        let before = self.live.as_ref().map(|l| l.meeting.id);
        self.live = status.live;
        self.heard = Some(now);
        let after = self.live.as_ref().map(|l| l.meeting.id);
        before.filter(|_| before != after)
    }

    pub fn level(&mut self, level: MeetingLevel, now: Instant) {
        self.level = Some(level);
        self.heard = Some(now);
    }

    /// Whether to send `meeting.status`: the final event may be lost. Counts as asked.
    pub fn ask_again(&mut self, now: Instant) -> bool {
        let silent = self.live.is_some()
            && (self.heard).is_none_or(|at| now.saturating_duration_since(at) > SILENT);
        if silent {
            self.heard = Some(now);
        }
        silent
    }
}

/// What a Meeting pane shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    List,
    Setup,
    /// A live or finished meeting.
    Meeting(Ulid),
}

/// Which field of the pane has the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Focus {
    #[default]
    None,
    Search,
    SetupTitle,
    Key,
    Title,
    Notes,
}

/// The last choices, saved in `[meeting]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choices {
    pub output: String,
    pub input: String,
    pub translate: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            output: String::new(),
            input: String::new(),
            translate: true,
        }
    }
}

/// The New meeting form.
pub struct Setup {
    pub title: Input,
    pub choices: Choices,
    pub key: Input,
    /// `meeting.devices`; `None` while it is out.
    pub devices: Option<Result<AudioDevices, String>>,
    /// The answer of `meeting.test_key`.
    pub tested: Option<Result<(), String>>,
    /// A start, a key save or a key test is out.
    pub busy: bool,
    pub error: Option<String>,
}

impl Setup {
    pub fn new(title: String, choices: &Choices) -> Self {
        Self {
            title: Input::from(title),
            choices: choices.clone(),
            key: Input::default(),
            devices: None,
            tested: None,
            busy: false,
            error: None,
        }
    }

    /// Why Start does not work now; `live` is the title of the live meeting.
    pub fn refusal(&self, live: Option<&str>) -> Option<String> {
        if let Some(live) = live {
            return Some(format!("\"{live}\" is live. End it first."));
        }
        if self.title.as_str().trim().is_empty() {
            return Some("Give the meeting a title.".into());
        }
        match &self.devices {
            None => Some("Checking the audio devices…".into()),
            Some(Err(error)) => Some(error.clone()),
            Some(Ok(d)) if !d.available => Some("Meetings work on Windows only.".into()),
            Some(Ok(d)) if !d.has_key => Some("Add the Soniox API key first.".into()),
            Some(Ok(_)) => None,
        }
    }
}

/// The user's notes of one meeting and what the daemon holds of them.
#[derive(Default)]
pub struct Notes {
    pub field: TextBox,
    /// `None` until the meeting was read: a save before would erase the stored notes.
    saved: Option<String>,
}

impl Notes {
    /// The stored notes. Words typed while they were on the way stay above them.
    pub fn loaded(&mut self, stored: String) {
        if self.saved.is_some() {
            return;
        }
        if self.field.text().is_empty() {
            self.field = TextBox::from(stored.as_str());
        } else if !stored.is_empty() {
            let typed = format!("{}\n{stored}", self.field.text());
            self.field = TextBox::from(typed.as_str());
        }
        self.saved = Some(stored);
    }

    /// The text to send, once per change.
    pub fn take_due(&mut self) -> Option<String> {
        let saved = self.saved.as_mut()?;
        if saved == self.field.text() {
            return None;
        }
        *saved = self.field.text().to_owned();
        Some(saved.clone())
    }

    /// The last save was refused or lost: it is due again.
    pub fn failed(&mut self) {
        // A NUL cannot be typed, so this never equals the field.
        self.saved = Some("\0".into());
    }
}

pub fn speaker_label(segment: &Segment) -> String {
    label(segment.source, segment.speaker.as_deref())
}

pub fn label(source: MeetingSource, speaker: Option<&str>) -> String {
    match (source, speaker) {
        (MeetingSource::Me, _) => "Me".into(),
        (MeetingSource::Client, Some(n)) => format!("Client {n}"),
        (MeetingSource::Client, None) => "Client".into(),
    }
}

/// What a row that is not speech says.
pub fn mark_text(kind: SegmentKind) -> Option<&'static str> {
    match kind {
        SegmentKind::Speech => None,
        SegmentKind::Gap => Some("Not transcribed"),
        SegmentKind::SpeakersReset => Some("Speaker numbers start again"),
    }
}

/// `12:20`, or `1:01:01` from one hour on.
pub fn clock_label(ms: i64) -> String {
    let s = ms.max(0) / 1_000;
    let (h, m, s) = (s / 3_600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// What `Ctrl+;` types into the notes.
pub fn stamp(ms: i64) -> String {
    format!("[{}] ", clock_label(ms))
}

/// Time since the start, or the length of a finished meeting.
pub fn length_ms(meeting: &Meeting, now: i64) -> i64 {
    let end = match meeting.state {
        MeetingState::Live => now,
        _ => meeting.ended_at.unwrap_or(meeting.started_at),
    };
    end - meeting.started_at
}

/// Below this width the notes become a tab beside the transcript.
pub fn is_narrow(pane_width: f32) -> bool {
    pane_width < crate::theme::MEETING_WIDE_MIN
}
```

In `text_box.rs` add `impl From<&str> for TextBox { fn from(text: &str) -> Self { Self { input: Input::from(text) } } }`.
In `theme.rs` add `/// A Meeting pane shows the notes beside the transcript from this width on.` `pub const MEETING_WIDE_MIN: f32 = 900.0;`.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p mkrew-ui -j 4 --lib meeting_view`, `cargo clippy -p mkrew-ui --all-targets -j 4 -- -D warnings`

Expected: 8 passed, clippy clean.

- [ ] **Step 5: Commit**

```bash
git commit -m "feat(ui): meeting transcript, setup and notes model"
```

---

### Task 2: The pane, its list and a finished meeting

**Files:**
- Create: `shell/meeting.rs`, `shell/meeting_pane.rs`
- Modify: every file of the wiring table below

**Interfaces:**
- Consumes: Task 1.
- Produces:
  - `PaneKey::Meeting(Ulid)`, `Leaf::Meeting { meeting: Option<Ulid>, id: Ulid }`, `Leaf::meeting(Option<Ulid>)`
  - `struct MeetingUi { project, page: Page, focus: FocusHandle, field: Focus, search: Input, search_serial: u64, list: Option<Result<Vec<Meeting>, String>>, setup: Option<Setup>, open: Option<OpenMeeting> }` in `Shell.meetings: HashMap<Ulid, MeetingUi>`
  - `struct OpenMeeting { meeting: Meeting, transcript: Transcript, notes: Notes, notes_serial: u64, notes_scroll: ScrollHandle, rows: gpui::ListState, title: Option<Input>, notes_tab: bool, selecting: Option<(u32, bool, Input)>, error: Option<String> }` (`selecting`: row `seq`, Vietnamese column, the cell's text)
  - `Shell::{meetings_available, new_meeting_pane, sync_meetings, load_meeting_list, open_meeting, notify_meeting_panes, close_meeting_pane, focused_meeting, meeting_title}`

- [ ] **Step 1: Write the failing tests**

`split.rs`, beside the Database leaf tests:

```rust
    #[test]
    fn a_meeting_leaf_round_trips_with_and_without_a_meeting() {
        let meeting = Ulid::new();
        for shown in [None, Some(meeting)] {
            let leaf = Leaf::meeting(shown);
            let json = serde_json::to_value(&leaf).unwrap();
            assert_eq!(json["meeting"], shown.map(|id| id.to_string()).unwrap_or_default());
            let back: Leaf = serde_json::from_value(json).unwrap();
            assert_eq!(back, leaf);
            assert!(back.has_key(&back.key()));
            assert!(matches!(back.key(), PaneKey::Meeting(_)));
        }
        // Without the key it is no Meeting leaf, so broken Web and Database leaves stay broken.
        let id = Ulid::new().to_string();
        assert!(serde_json::from_value::<Leaf>(json!({"id": id})).is_err());
        assert!(serde_json::from_value::<Leaf>(json!({"db": 5, "id": id})).is_err());
        assert!(serde_json::from_value::<Leaf>(json!({"meeting": "x", "id": id})).is_err());
    }
```

`plus_row.rs` (`plus_row_items` gets a fifth argument `meetings: bool`; existing calls in tests pass `false`):

```rust
    #[test]
    fn the_meeting_item_comes_after_database_where_meetings_work() {
        let items = plus_row_items(None, None, true, false, true);
        let at = items.iter().position(|i| *i == RowItem::Meeting).unwrap();
        assert_eq!(items[at - 1], RowItem::Database);
        assert_eq!(items[at + 1], RowItem::More);
        assert!(!plus_row_items(None, None, true, false, false).contains(&RowItem::Meeting));
        assert_eq!(RowItem::Meeting.kind(), Some(NewKind::Meeting));
        assert_eq!(RowItem::Meeting.label(true), "New meeting pane");
    }
```

`palette/tests.rs`:

```rust
#[test]
fn meeting_commands_are_offered_only_where_meetings_work() {
    let mut context = context(View::Terminals);
    context.meetings = true;
    assert!(commands(&context).contains(&Command::MeetingOpen));
    assert!(commands(&context).contains(&Command::MeetingToggle));
    context.meetings = false;
    assert!(!commands(&context).contains(&Command::MeetingOpen));
    assert_eq!(title(Command::MeetingOpen), "Meeting: Open");
    assert_eq!(title(Command::MeetingToggle), "Meeting: Start / end");
}
```

`tabs/tests.rs`: copy `a_tab_whose_focused_pane_is_a_database_is_named_by_it` as `a_tab_whose_focused_pane_is_a_meeting_is_named_by_it` with `Leaf::meeting(None)`, `PaneKey::Meeting` and `meeting_label`.

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-ui -j 4 --lib meeting`

Expected: compile errors.

- [ ] **Step 3: Add the leaf**

```rust
    /// A Meeting pane (ADR 0132): the meeting it shows, empty for the list. The key is always
    /// written: without it a broken leaf of another kind would read as this one.
    Meeting {
        #[serde(with = "shown_meeting")]
        meeting: Option<Ulid>,
        id: Ulid,
    },
```

```rust
/// `""` for none.
mod shown_meeting {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    use ulid::Ulid;

    pub fn serialize<S: Serializer>(id: &Option<Ulid>, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&id.map(|id| id.to_string()).unwrap_or_default())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Ulid>, D::Error> {
        let text = String::deserialize(d)?;
        if text.is_empty() {
            return Ok(None);
        }
        Ulid::from_string(&text).map(Some).map_err(D::Error::custom)
    }
}
```

`Leaf::meeting(meeting: Option<Ulid>) -> Leaf` makes a new pane id.

- [ ] **Step 4: Wire the pane**

Each row copies what the Database pane does at that place.
Rows marked `!` give no compile error when forgotten.

| Place | Add |
|---|---|
| `split.rs` `session`, `key`, `chat_of`, `tsp_of` | the `Meeting` arm |
| ! `split.rs` `has_key` | `(Leaf::Meeting { id, .. }, PaneKey::Meeting(key)) => id == key,` |
| `tabs.rs` `PaneIcon`, `tab_icons` | `PaneIcon::Meeting` |
| `tabs.rs` | `meeting_label(tab) -> Option<Ulid>`, like `db_label` |
| `icons.rs` | `Icon::Captions => "captions"`; add the Lucide SVG beside the others |
| `plus_row.rs` | `NewKind::Meeting`, `RowItem::Meeting`, the fifth argument |
| `shell/plus_row.rs` | the icon; the argument `self.meetings_available()`; `(NewKind::Meeting, at) => self.new_meeting_pane(None, at, window, cx)` |
| ! `shell/chrome.rs` `new_menu_rows` | a `Meeting` row after `Database`, when available |
| `shell/pane_render.rs` | icon arm; `PaneKey::Meeting(id) => self.render_meeting_pane(*id, theme, window, cx)`; ! `.key_context(MEETING_CONTEXT)` |
| ! `shell/pane_render.rs` (2), `shell/hosts.rs`, `shell/detached_render.rs` title chains | `.or_else(|| meeting_label(tab).map(|id| self.meeting_title(id)))` |
| `shell/pane_drop.rs` | title and `drop_leaf` arms |
| ! `shell/focus.rs` `focus_pane` | focus `ui.focus` of a Meeting pane |
| ! `shell/focus.rs` `sync_panes` | `self.sync_meetings(window, cx);` after `sync_dbs` |
| `shell/tabs.rs` `close_focused_pane` | `close_meeting_pane` |
| `keymap.rs` | `MEETING_CONTEXT = "Meeting"`; commands `MeetingOpen`, `MeetingToggle` (context `None`, no key) and `MeetingStamp` (`ctrl-;`, macOS `cmd-;`, context `MEETING_CONTEXT`) in every step of the list: enum, ! `all()`, `name()` (`meeting_open`, `meeting_toggle`, `meeting_stamp`), `pc_keys`, ! `mac_keys`, ! `context`, ! `shares_context` (exclusive, like `DB_CONTEXT`) |
| `palette.rs` | `Context.meetings`, titles (`MeetingStamp` = "Meeting: Insert the time in the notes"), conditions; the value in `shell/navigation.rs` and `palette/tests.rs` |
| `shell/sessions.rs` | the three commands to `self.meeting_command(*command, window, cx)` |
| ! `detached.rs` `handles`, `shell/detached_actions.rs` | the three commands |

`meetings_available`:

```rust
    /// Meetings need this computer's sound: Windows, and not a remote machine's window.
    pub(crate) fn meetings_available(&self) -> bool {
        cfg!(windows) && !self.target.is_machine()
    }
```

A Meeting leaf that is saved in the layout of such a window draws `message(theme, None, "Meetings work on this computer's own window, on Windows.".into(), None)`.

- [ ] **Step 5: State and requests in `shell/meeting.rs`**

`sync_meetings` follows `sync_dbs`: collect the Meeting leaves, skip workspaces in `loading_tabs`, drop panes with `db_view::pane_is_gone` (send due notes first), insert new ones, and load the page the leaf names.

```rust
    /// Reads the list of the pane's workspace; a newer search drops this answer.
    pub(crate) fn load_meeting_list(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else { return };
        let Some(ui) = self.meetings.get_mut(&id) else { return };
        ui.search_serial += 1;
        let serial = ui.search_serial;
        let query = ui.search.as_str().trim();
        let call = connection.call::<Vec<Meeting>>(Request::MeetingList(MeetingListParams {
            project_id: ui.project,
            query: (!query.is_empty()).then(|| query.to_owned()),
        }));
        cx.spawn_in(window, async move |this, cx| {
            let listed = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                if let Some(ui) = (shell.meetings.get_mut(&id)).filter(|ui| ui.search_serial == serial) {
                    ui.list = Some(listed);
                    shell.notify_meeting_panes(cx);
                }
            });
        })
        .detach();
    }

    /// Reads a meeting into the pane; also after a gap in its updates.
    pub(crate) fn load_meeting(&mut self, id: Ulid, meeting: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else { return };
        let Some(open) = self.meetings.get_mut(&id).and_then(|ui| ui.open.as_mut()) else { return };
        open.transcript.start_load();
        let call = connection.call::<MeetingDetail>(Request::MeetingGet(MeetingRef { id: meeting }));
        cx.spawn_in(window, async move |this, cx| {
            let detail = call.await;
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                let open = (shell.meetings.get_mut(&id)).and_then(|ui| ui.open.as_mut());
                let Some(open) = open.filter(|open| open.meeting.id == meeting) else { return };
                match detail {
                    Ok(detail) => {
                        open.error = None;
                        open.meeting = detail.meeting;
                        open.notes.loaded(detail.notes);
                        open.transcript.loaded(detail.segments);
                        open.reset_rows();
                    }
                    Err(error) => open.error = Some(format!("{error:#}")),
                }
                shell.notify_meeting_panes(cx);
            });
        })
        .detach();
    }

    /// Redraws the Meeting panes only: levels come 5 times per second, and a notify of `Shell`
    /// would paint every terminal with them (ADR 0118).
    pub(crate) fn notify_meeting_panes(&self, cx: &mut Context<'_, Self>) {
        let views: Vec<_> = (self.pane_views.borrow().iter())
            .filter(|(slot, _)| matches!(slot.key, PaneKey::Meeting(_)))
            .map(|(_, view)| view.clone())
            .collect();
        for view in views {
            view.update(cx, |_, cx| cx.notify());
        }
    }
```

`OpenMeeting`'s list has one item per row and one tail item for the text that is not final:

```rust
    fn new_rows(follow: bool) -> gpui::ListState {
        let rows = gpui::ListState::new(1, gpui::ListAlignment::Top, px(theme::TSP_LIST_OVERDRAW));
        if follow {
            rows.set_follow_mode(gpui::FollowMode::Tail);
        }
        rows
    }

    /// After a full read; a reader who scrolled up stays at the row on top.
    fn reset_rows(&mut self) {
        let count = self.transcript.rows().len() + 1;
        let (top, following) = (self.rows.logical_scroll_top(), self.rows.is_following_tail());
        self.rows.reset(count);
        if following {
            self.rows.set_follow_mode(gpui::FollowMode::Tail);
        } else if top.item_ix < count {
            self.rows.scroll_to(top);
        }
    }

    fn tell_rows(&self, changes: Vec<RowChange>) {
        for change in changes {
            match change {
                RowChange::Splice { range, count } => self.rows.splice(range, count),
                RowChange::Remeasure(ix) => self.rows.remeasure_items(ix..ix + 1),
            }
        }
        let tail = self.transcript.rows().len();
        self.rows.remeasure_items(tail..tail + 1);
    }
```

A meeting opens with `follow` only while it is live.
`open_meeting(pane, meeting)` sends due notes of the one shown before, sets `Page::Meeting`, writes the leaf (`Leaf::Meeting { meeting: Some(..), id }`) and saves the layout the way a Browser pane saves its page, then calls `load_meeting`.
Deleting asks with `window.prompt(PromptLevel::Critical, "Delete the meeting \"…\"?", Some("Its transcript and notes go with it. Daily backups keep them until they rotate out."), &task_dialog::DELETE_ANSWERS, cx)`, then sends `Request::MeetingRemove` and goes back to the list.

- [ ] **Step 6: Draw the list and the finished meeting in `shell/meeting_pane.rs`**

List page: a header row with `search_box` over `caret_field_bare("meeting-search", …, "Search titles, words and notes", …)`, a `secondary_button("meeting-keywords", "Keywords", theme)` and `primary_button("meeting-new", "New meeting", None, theme)`; then `list_row`s with title, and a `meta_line` of local date and `clock_label(length_ms(..))` (`Interrupted` is added for that state; a live one has `status_dot(theme.status_exited, false)` and `Live`).
A search runs `DB_FILTER_DELAY` after typing stops, with the serial above.
Empty: `empty_state(theme, Some(Icon::Captions), Some("No meetings yet"), "Transcribe a call and read it in Vietnamese while it runs.".into(), None)` with the New meeting button; with a search: `message(theme, None, "No meeting matches.".into(), None)`.

Transcript row, for the live and the finished page:

```rust
    fn meeting_row(&self, pane: Ulid, ix: usize, two: bool, theme: &Theme, cx: &mut Context<'_, Self>) -> gpui::AnyElement {
        let Some(open) = self.meetings.get(&pane).and_then(|ui| ui.open.as_ref()) else {
            return div().into_any_element();
        };
        let Some(s) = open.transcript.rows().get(ix) else {
            return self.meeting_tail(open, two, theme);
        };
        let time = meeting_view::clock_label(s.start_ms);
        if let Some(mark) = meeting_view::mark_text(s.kind) {
            return meta_line(theme, format!("{time} · {mark}").into())
                .px(px(space::L))
                .py(px(space::S))
                .into_any_element();
        }
        let color = match s.source {
            MeetingSource::Me => theme.accent,
            MeetingSource::Client => theme.text_muted,
        };
        let head = div()
            .text_size(font_size::META)
            .text_color(rgb(color))
            .child(format!("{} · {time}", meeting_view::speaker_label(s)));
        let cell = |vietnamese: bool, text: &str, cx: &mut Context<'_, Self>| {
            div().flex_1().min_w_0().child(self.meeting_text(pane, s.seq, vietnamese, text, theme, cx))
        };
        div()
            .px(px(space::L))
            .py(px(space::S))
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .text_size(font_size::BODY)
            .text_color(rgb(theme.text))
            .child(head)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(space::L))
                    .child(cell(false, &s.text, cx))
                    // An empty cell keeps the columns of a "Me" row.
                    .when(two, |el| el.child(cell(true, s.translation.as_deref().unwrap_or(""), cx))),
            )
            .into_any_element()
    }
```

`meeting_tail` draws `transcript.pending()` the same way in `theme.text_subtle`, English column only: the provider sends no unfinished translation.
`meeting_text` draws `caret_text(text, cursor, selection, "", false, theme)` with `caret_mouse`, whose callback sets `selecting = Some((seq, vietnamese, Input::from(text)))` when the cell is another one, then `input.click(at, extend, clicks)`; the caret itself is never shown (`focused = false`).
Ctrl+C in the pane copies `selecting`'s `selected_text`.
Give the element ids `("meeting-text", seq, vietnamese)`.
`two` is `translate || transcript.has_translation()`.

The page draws the list as `tsp_view.rs` does (`gpui::list` with a weak `Shell`, the zero-size canvas that asks for one more frame, and the button while not following); the button is `secondary_button("meeting-back-to-live", "Back to live", theme)` on a live meeting and `scroll_end_button` on a finished one.
Column heads `English` and `Vietnamese` stand above the list in `font_size::OVERLINE`.
The finished header: back arrow, title (click edits it, Enter saves with `Request::MeetingUpdateInfo`, Esc cancels), date and length, `Keywords`, `⋯`-free `danger_button("meeting-delete", "Delete", theme)`.

- [ ] **Step 7: Run and commit**

Run: `cargo test -p mkrew-ui -j 4 --lib`, clippy, `cargo fmt --all --check`

Expected: clean and green.

```bash
git commit -m "feat(ui): meeting pane with its list and finished meetings"
```

---

### Task 3: Setup and start

**Files:**
- Modify: `crates/mkrew-core/src/settings.rs`, `shell/meeting.rs`, `shell/meeting_pane.rs`, `shell/connection.rs` (reads the settings)

**Interfaces:**
- Consumes: `Setup`, `Choices` (Task 1).
- Produces: `MeetingSettings { output_device: String, input_device: String, translate: bool }` as `Settings.meeting`; `write_meeting(path, &MeetingSettings)`; `Shell::{open_meeting_setup, start_meeting, save_meeting_key, test_meeting_key, keep_probe}`.

- [ ] **Step 1: Write the failing settings test**

```rust
    #[test]
    fn meeting_choices_are_written_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "[ui]\nfont_size = 14\n").unwrap();
        let wanted = MeetingSettings {
            output_device: "Headphones \"WF\"".into(),
            input_device: String::new(),
            translate: false,
        };
        write_meeting(&path, &wanted).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let settings = parse(&path, &text).unwrap();
        assert_eq!(settings.meeting, wanted);
        assert!(text.contains("font_size = 14"));
        assert!(parse(&path, "").unwrap().meeting.translate, "on by default");
        assert!(parse_err("[meeting]\napi_key = \"x\"\n").contains("api_key"));
    }
```

- [ ] **Step 2: Run it**

Run: `cargo test -p mkrew-core -j 4 meeting_choices`

Expected: compile error.

- [ ] **Step 3: Add the settings**

```rust
/// `[meeting]` (ADR 0132): the last choices of the New meeting form. The API key is in the OS
/// keyring, never here.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct MeetingSettings {
    /// Device names; empty = the Windows default.
    pub output_device: String,
    pub input_device: String,
    pub translate: bool,
}

impl Default for MeetingSettings {
    fn default() -> Self {
        Self {
            output_device: String::new(),
            input_device: String::new(),
            translate: true,
        }
    }
}

/// Saves `[meeting]`; see [`write_value`].
pub fn write_meeting(path: &Path, meeting: &MeetingSettings) -> Result<(), SettingsError> {
    let text = |value: &str| toml::Value::from(value).to_string();
    write_value(path, "meeting", "output_device", &text(&meeting.output_device))?;
    write_value(path, "meeting", "input_device", &text(&meeting.input_device))?;
    write_value(path, "meeting", "translate", &meeting.translate.to_string())
}
```

Add the commented `[meeting]` block to the settings template.

- [ ] **Step 4: Requests**

- `open_meeting_setup(pane)`: `Page::Setup`, `Setup::new(local "YYYY-MM-DD HH:MM", choices)`, `meeting.devices`, then the probe.
- `keep_probe(pane)`: sends `Request::MeetingProbe { output, input, on: true }`, and 5 s after its answer sends it again while the page is `Setup` and `choices` are the same; a change of device sends at once. Leaving the page, closing the pane or starting sends `on: false`. A serial in `MeetingUi` ends the older loop. An error shows under the device fields.
- `save_meeting_key`: `Request::MeetingSetKey`, clears the field, reads `meeting.devices` again. The field draws dots and refuses Copy and Cut, like `db_password_key`.
- `test_meeting_key`: `Request::MeetingTestKey`, answer in `setup.tested`.
- `start_meeting`: does nothing while `busy` or when `refusal(live title)` is some (shown as `error`); saves the choices with `write_meeting`; sends `Request::MeetingStart`; on success `open_meeting(pane, meeting.id)`; an error goes to `setup.error`.

- [ ] **Step 5: Draw**

One centered column of `DIALOG_WIDTH`: title field; `Client sound` and `Microphone` as `dropdown_trigger` with `render_menu` (first row `Windows default`), each with `voice_meter(&voice::bars(voice::meter(level), None), ..)` beside it; `toggle` `Translate to Vietnamese`; the key block when `has_key` is false (else a quiet `Replace API key`); `error_note`; `primary_button("meeting-start", "Start", Some("↵"), theme)`, or `disabled_button` with the refusal below it.
Two hints with `dialog_hint`: `Use headphones: with loudspeakers the microphone hears the client too.` and `Everything this device plays is transcribed, also music and notifications. The sound goes to Soniox.`
When another meeting is live, a `secondary_button("meeting-open-live", "Open it", theme)` opens it.

- [ ] **Step 6: Run and commit**

Run: `cargo test -p mkrew-core -p mkrew-ui -j 4 --lib`, clippy, fmt.

```bash
git commit -m "feat(ui): set up and start a meeting"
```

---

### Task 4: The live meeting

**Files:**
- Modify: `redraw.rs`, `shell/connection.rs`, `shell/meeting.rs`, `shell/meeting_pane.rs`, `shell/chrome.rs`

**Interfaces:**
- Consumes: Tasks 1 to 3.
- Produces: `Shell.live: LiveState`, `Shell::{meeting_event, refresh_meeting_status, end_meeting, render_meeting_chip}`.

- [ ] **Step 1: Write the failing test**

In `meeting_view/tests.rs`:

```rust
#[test]
fn a_status_says_which_meeting_ended() {
    let now = Instant::now();
    let mut live = LiveState::default();
    assert_eq!(live.status(MeetingStatus { live: Some(live_meeting()) }, now), None);
    assert!(live.is_live(Ulid::nil()));
    assert_eq!(live.status(MeetingStatus::default(), now), Some(Ulid::nil()));
    assert_eq!(live.status(MeetingStatus::default(), now), None);
}
```

- [ ] **Step 2: Route the events**

`redraw.rs` keeps `false` for the three events: `Shell` decides itself.
In `dispatch`, beside `Event::ScheduleChanged`:

```rust
                if event.is_meeting() {
                    self.meeting_event(event, window, cx);
                }
```

```rust
    /// `meeting.*` events. Only the Meeting panes are drawn again; the title bar chip shows
    /// minutes and seconds, which the 500 ms tick draws.
    pub(crate) fn meeting_event(&mut self, event: &Event, window: &mut Window, cx: &mut Context<'_, Self>) {
        let now = Instant::now();
        match event {
            Event::MeetingLevel(level) => self.live.level(*level, now),
            Event::MeetingStatus(status) => self.set_meeting_status(status.clone(), window, cx),
            Event::MeetingUpdate(update) => {
                let mut again = Vec::new();
                for (pane, ui) in &mut self.meetings {
                    let Some(open) = ui.open.as_mut().filter(|open| open.meeting.id == update.id) else {
                        continue;
                    };
                    let applied = open.transcript.apply(update.clone());
                    open.tell_rows(applied.changes);
                    if applied.gap {
                        again.push(*pane);
                    }
                }
                for pane in again {
                    self.load_meeting(pane, update.id, window, cx);
                }
            }
            _ => return,
        }
        self.notify_meeting_panes(cx);
    }

    fn set_meeting_status(&mut self, status: MeetingStatus, window: &mut Window, cx: &mut Context<'_, Self>) {
        let ended = self.live.status(status, Instant::now());
        if let Some(ended) = ended {
            let panes: Vec<Ulid> = (self.meetings.iter_mut())
                .filter_map(|(pane, ui)| {
                    let open = ui.open.as_mut().filter(|open| open.meeting.id == ended)?;
                    open.transcript.settle();
                    Some(*pane)
                })
                .collect();
            // The last updates may be lost, and no later one would show it.
            for pane in panes {
                self.load_meeting(pane, ended, window, cx);
            }
        }
        // The chip and the lists of every window.
        cx.notify();
    }
```

`refresh_meeting_status` sends `Request::MeetingStatus` and hands the answer to `set_meeting_status`.
Call it in `refresh` after `refresh_db_connections`, and on the 500 ms tick when `self.live.ask_again(Instant::now())`.
After a reconnect every open meeting is settled and read again (`restart_meeting_panes` beside `restart_db_panes`).
On the tick, while a meeting is live, `cx.notify()` once when the shown second changed (`now / 1000 != last / 1000`): add `meeting_due` to `due`.

- [ ] **Step 3: Header, commands and the title bar**

Live header: `status_dot(theme.status_exited, false)`, title, `clock_label(length_ms(..))`, a `voice_meter` for `Client` and one for `Me`, the translate `toggle` (sends `Request::MeetingSet { translate }`), `Keywords (N)`, `danger_button("meeting-end", "End", theme)`.
Under it one `notice` per source that is not `Live`: `Client: Reconnecting…`, `Me: Microphone lost. Looking for it…`, `Client: <error>` with a `Try again` button for `Failed` (sends an empty `MeetingSetParams`), and for `DeviceLost` of a named device a device dropdown (sends `output` or `input`).
The dot and the red of `Failed` are paired with text.

`end_meeting`: sends due notes first, then `Request::MeetingStop`; the button is disabled while it is out (the daemon waits up to 12 s) and says `Ending…`; an error is a toast, and `refresh_meeting_status` follows in every case, because an error does not say whether the meeting ended.
`MeetingToggle` ends the live meeting, or opens a pane on the setup.
`MeetingOpen` focuses an open Meeting pane of the workspace, else opens one.

Title bar, right after the voice status and outside `if main`, so that it shows in every window and workspace:

```rust
        right.extend(self.render_meeting_chip(theme, cx));
```

The chip copies `render_need_you_chip` without its menu: `status_dot(theme.status_exited, false)` and the running time in `theme.text`, tooltip `Meeting "…" is live. Click to open it.`; a click goes to the meeting's workspace and opens it in a pane.

- [ ] **Step 4: Run and commit**

Run: `cargo test -p mkrew-ui -j 4 --lib`, clippy, fmt.

```bash
git commit -m "feat(ui): live meeting with both languages side by side"
```

---

### Task 5: Notes

**Files:**
- Modify: `shell/meeting.rs`, `shell/meeting_pane.rs`, `shell/hosts.rs`, `theme.rs`

**Interfaces:**
- Consumes: `Notes::{loaded, take_due, failed}`, `stamp`, `is_narrow`.
- Produces: `Shell::{meeting_notes_edited, save_meeting_notes, flush_meeting_notes, meeting_command}`.

- [ ] **Step 1: Save**

`theme.rs`: `/// Meeting notes are saved this long after typing stops.` `pub const MEETING_NOTES_DELAY: Duration = Duration::from_millis(500);`

```rust
    /// After every edit of the notes: they are saved when typing stops.
    pub(crate) fn meeting_notes_edited(&mut self, pane: Ulid, cx: &mut Context<'_, Self>) {
        let Some(open) = self.meetings.get_mut(&pane).and_then(|ui| ui.open.as_mut()) else { return };
        open.notes_serial += 1;
        let serial = open.notes_serial;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(theme::MEETING_NOTES_DELAY).await;
            let _ = this.update(cx, |shell, cx| {
                let newest = (shell.meetings.get(&pane))
                    .and_then(|ui| ui.open.as_ref())
                    .is_some_and(|open| open.notes_serial == serial);
                if newest {
                    shell.save_meeting_notes(pane, cx);
                }
            });
        })
        .detach();
    }

    /// Sends the notes of `pane` if they changed.
    pub(crate) fn save_meeting_notes(&mut self, pane: Ulid, cx: &mut Context<'_, Self>) {
        // Without a connection they stay due; the next edit or the reconnect sends them.
        let Some(connection) = self.connection.clone() else { return };
        let Some(open) = self.meetings.get_mut(&pane).and_then(|ui| ui.open.as_mut()) else { return };
        let Some(notes) = open.notes.take_due() else { return };
        let meeting = open.meeting.id;
        let call = connection.call::<()>(Request::MeetingUpdateInfo(MeetingInfoParams {
            id: meeting,
            title: None,
            notes: Some(notes),
        }));
        cx.spawn(async move |this, cx| {
            let Err(error) = call.await else { return };
            let _ = this.update(cx, |shell, cx| {
                let open = (shell.meetings.get_mut(&pane)).and_then(|ui| ui.open.as_mut());
                if let Some(open) = open.filter(|open| open.meeting.id == meeting) {
                    open.notes.failed();
                }
                shell.toast_error(format!("Cannot save the notes: {error:#}"), cx);
            });
        })
        .detach();
    }
```

`flush_meeting_notes` sends the due notes of every pane and keeps the tasks in `db_flushes`, so that `on_app_quit` waits for them.
Call it beside each `flush_db_saves` (`hosts.rs`, `space_view.rs`, `detached_view.rs`), and `save_meeting_notes` on End, when the pane closes, when another meeting opens in it, and after a reconnect.
Two panes may show one meeting: when one saves, set the other's field if it has nothing due.

- [ ] **Step 2: Draw and type**

`caret_field("meeting-notes", notes.field.input(), "Your notes…", focused, theme, cx, ..)` with `overflow_y_scroll`, filling a third column (`flex_none`, a third of the pane), or the `Notes` tab of a `segmented` `Transcript | Notes` when `is_narrow(pane width)`.
Keys follow `ask_dialog.rs:48`: Paste inserts, Copy and Cut write the clipboard, `Outcome::Edited` calls `meeting_notes_edited`, Esc gives the keyboard back to the pane.
The field holds `self.typing(&ui.focus, Self::meeting_key_down, cx)`, so that input methods and voice input work.
`MeetingStamp` inserts `stamp(length_ms(..))` at the caret while the notes have the keyboard.

- [ ] **Step 3: Run and commit**

Run: `cargo test -p mkrew-ui -j 4 --lib`, clippy, fmt.

```bash
git commit -m "feat(ui): notes beside the meeting"
```

---

### Task 6: Keywords

**Files:**
- Create: `meeting_keywords.rs`, `shell/meeting_keywords.rs`
- Modify: `lib.rs`, `shell/focus.rs` (`modal_open`), `shell/space_render.rs`, `shell/meeting.rs`, `shell/connection.rs` (`reset_connection_state` closes it)

**Interfaces:**
- Consumes: `mkrew_core::meeting::{glossary_size, clean_glossary, parse_terms}`, `GLOSSARY_CHARS_MAX`.
- Produces: `KeywordsDialog::{new, loaded, paste, add, remove, glossary, size, problem, is_dirty}`, `Shell::{open_meeting_keywords(project, prefill: Option<String>, ..), save_meeting_keywords(apply: bool, ..)}`.

- [ ] **Step 1: Write the failing tests**

```rust
    #[test]
    fn pasted_lines_become_rows_and_replace_an_empty_one() {
        let mut d = dialog(vec![]);
        assert!(d.paste("rollback plan = kế hoạch khôi phục\nstaging\n"));
        let g = d.glossary();
        assert_eq!(g.terms.len(), 2);
        assert_eq!(g.terms[0].target.as_deref(), Some("kế hoạch khôi phục"));
        assert_eq!(g.terms[1].target, None);
        assert!(!d.paste("one word"), "a single line goes into the field");
    }

    #[test]
    fn a_term_listed_twice_or_too_much_text_cannot_be_saved() {
        let mut d = dialog(vec![term("API")]);
        assert_eq!(d.problem(), None);
        d.add("api");
        assert!(d.problem().unwrap().contains("listed twice"));
        let mut d = dialog(vec![]);
        d.add(&"x".repeat(GLOSSARY_CHARS_MAX));
        assert!(d.problem().is_some());
    }

    #[test]
    fn a_selected_text_is_added_as_the_last_row_and_edits_are_dirty() {
        let mut d = dialog(vec![term("a")]);
        assert!(!d.is_dirty());
        d.add("  sprint goal ");
        assert_eq!(d.glossary().terms[1].source, "sprint goal");
        assert!(d.is_dirty());
        d.remove(1);
        assert!(!d.is_dirty());
    }
```

with `fn term(s: &str) -> Term { Term { source: s.into(), target: None } }` and `fn dialog(terms: Vec<Term>) -> KeywordsDialog`, which calls `KeywordsDialog::new(Ulid::nil())` and `loaded(Ok(Glossary { description: String::new(), terms }))`.

- [ ] **Step 2: Write the model**

```rust
//! The Keywords dialog without its window (spec 2026-12-23 section 9.5).

use mkrew_core::meeting::{clean_glossary, glossary_size, parse_terms};
use mkrew_protocol::{Glossary, Term};
use ulid::Ulid;

use crate::text_box::{Input, TextBox};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Description,
    Source(usize),
    Target(usize),
}

pub struct KeywordsDialog {
    pub project: Ulid,
    pub description: TextBox,
    pub rows: Vec<(Input, Input)>,
    pub focus: Focus,
    /// `glossary.get` or `glossary.save` is out.
    pub busy: bool,
    pub error: Option<String>,
    /// What the daemon holds; `None` until it answered, and nothing can be saved before.
    stored: Option<Glossary>,
}

impl KeywordsDialog {
    pub fn new(project: Ulid) -> Self {
        Self {
            project,
            description: TextBox::default(),
            rows: Vec::new(),
            focus: Focus::Description,
            busy: true,
            error: None,
            stored: None,
        }
    }

    pub fn loaded(&mut self, answer: Result<Glossary, String>) {
        self.busy = false;
        match answer {
            Ok(glossary) => {
                self.description = TextBox::from(glossary.description.as_str());
                self.rows = glossary.terms.iter().map(row).collect();
                self.stored = Some(glossary);
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// The fields as they would be saved; rows without an English term are left out.
    pub fn glossary(&self) -> Glossary {
        let terms = (self.rows.iter())
            .map(|(source, target)| Term {
                source: source.as_str().trim().to_owned(),
                target: Some(target.as_str().trim().to_owned()).filter(|t| !t.is_empty()),
            })
            .filter(|term| !term.source.is_empty())
            .collect();
        Glossary {
            description: self.description.text().trim().to_owned(),
            terms,
        }
    }

    pub fn size(&self) -> usize {
        glossary_size(&self.glossary())
    }

    /// Why Save does not work now.
    pub fn problem(&self) -> Option<String> {
        if self.stored.is_none() {
            return Some("The keywords are not loaded.".into());
        }
        clean_glossary(self.glossary()).err()
    }

    pub fn is_dirty(&self) -> bool {
        self.stored.as_ref().is_some_and(|stored| *stored != self.glossary())
    }

    pub fn add(&mut self, source: &str) {
        self.rows.push((Input::from(source.trim()), Input::default()));
        self.focus = Focus::Target(self.rows.len() - 1);
    }

    /// Many lines, or one with `=`, become rows; anything else belongs in the field.
    pub fn paste(&mut self, text: &str) -> bool {
        if text.trim().lines().count() < 2 && !text.contains('=') {
            return false;
        }
        self.rows.retain(|(s, t)| !s.as_str().trim().is_empty() || !t.as_str().trim().is_empty());
        self.rows.extend(parse_terms(text).iter().map(row));
        true
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.rows.len() {
            self.rows.remove(index);
        }
        self.focus = Focus::Description;
    }
}

fn row(term: &Term) -> (Input, Input) {
    (
        Input::from(term.source.as_str()),
        Input::from(term.target.as_deref().unwrap_or("")),
    )
}
```

- [ ] **Step 3: Draw and send**

A `dialog_frame` like the New connection form: `DialogHead { icon: Icon::Captions, title: "Keywords", sub: workspace name }`; the description field (`What is this project about?`); a scrolling list of rows, each with two fields drawn by `caret_text` and `caret_mouse` (ids `("keyword-source", i)` and `("keyword-target", i)`, because `caret_field` takes a fixed id) and a `row_action` to remove it; `secondary_button` `Add keyword`; `{size} / 8000` with `theme.danger_text` when it is over.
The placeholder of the Vietnamese field is `Keep the English word`.
Hint: `Paste lines like "rollback plan = kế hoạch khôi phục" to add many.`
Tab and Shift+Tab walk Description, then each row's two fields; Enter in the last row adds one.
Foot: `Save`, and while a meeting of this workspace is live, `Save and apply now` as the primary one: it saves, then sends `MeetingSetParams { apply_keywords: true, .. }`.
A failed save keeps the dialog open with the error.
Closing with `is_dirty()` asks `Discard the changes to the keywords?` (Discard / Cancel).
`Add keyword` in the transcript shows as a small `secondary_button` in the header while `selecting` has a non-empty `selected_text` in the English column; it opens the dialog and, after the load, calls `add(selected)`.
`Keywords (N)`: the count is read with `glossary.get` when a pane shows a workspace, and set from every save.

- [ ] **Step 4: Run and commit**

Run: `cargo test -p mkrew-ui -j 4 --lib meeting`, clippy, fmt.

```bash
git commit -m "feat(ui): keywords per workspace for meetings"
```

---

### Task 7: Leaving during a meeting, documents and the real screen

**Files:**
- Modify: `shell/attention.rs`, `shell/files.rs`, `shell/update.rs`, `shell/meeting.rs`, `docs/SPEC.md`, the spec, `docs/HUMAN_CHECKS.md`, `docs/PROGRESS.md`
- Create: `docs/screenshots/meeting-{list,setup,live,finished,keywords}-{dark,light}.png`

**Interfaces:**
- Produces: `Shell::ask_live_meeting(then: AfterSave, window, cx) -> bool`, with the contract of `ask_unsaved`: `true` while a question is open or was just opened.

- [ ] **Step 1: Ask before the app ends**

```rust
    /// A live meeting asks before the app ends: End meeting, Keep recording (the daemon goes on
    /// without a window) or Cancel. `then` runs the whole way out again.
    pub(crate) fn ask_live_meeting(&mut self, then: AfterSave, window: &mut Window, cx: &mut Context<'_, Self>) -> bool {
        let Some(live) = self.live.live().filter(|_| !self.keep_recording) else {
            return false;
        };
        if window.has_active_prompt() {
            return true;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("The meeting \"{}\" is live.", live.meeting.title),
            Some("Mkrew can go on recording without its window."),
            &["End meeting", "Keep recording", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await.ok();
            let _ = Shell::answer(&this, cx, |shell, window, cx| match choice {
                Some(0) => shell.end_meeting_then(then, window, cx),
                Some(1) => {
                    shell.keep_recording = true;
                    then(shell, window, cx);
                }
                _ => {}
            });
        })
        .detach();
        true
    }
```

`end_meeting_then` runs `then` only when `meeting.status` says that nothing is live any more.
Call it right after `ask_unsaved` returned `false` in `quit_ui`, `last_window_should_close` and `close_when_saved`; hiding to the tray asks nothing.
`keep_recording` is reset when a status says that nothing is live, and when the user cancels another question on the way out.

In `start_update`, before `ask_unsaved`: while a meeting is live, `toast_info("End the meeting before the update: the update restarts the recorder.", cx)` and return.
`apply_update` checks the same again before it installs.
The update button and the palette entry stay visible: a hidden button would look like no update.

- [ ] **Step 2: Try it on the real screen**

Build the four binaries, then with `scripts/smoke.ps1` and `MKREW_MEETING_AUDIO=fake`, `MKREW_SECRETS=memory` and a local provider script at `MKREW_MEETING_URL` that says one translated sentence every two seconds (copy the `provider` of `crates/mkrew-daemon/tests/daemon/meetings.rs` into a throwaway binary under `target/`, do not commit it):

- list, setup, live, finished and keywords, in dark and light, at 1400 x 860 and with the pane at half width;
- scroll up while text arrives: the page stands still and `Back to live` shows;
- a terminal beside the live pane is not painted with the levels (`scripts/measure` or the redraw counter);
- type notes and close the pane at once, open the meeting again: the notes are there;
- restart the UI during the meeting: the transcript is complete.

Look at each screenshot closely and fix what is off: row alignment of the two columns, text cut at the edges, contrast of unfinished text.

- [ ] **Step 3: Documents**

- `docs/SPEC.md`: §10 (`+` row, title bar chip), §13 (commands and `Ctrl+;`), §14 (new tokens), §20.0 (`[meeting]`), §20O (the UI; remove "UI follows in plan B").
- The spec: section 14 gets "Decisions this plan adds to the spec".
- `docs/HUMAN_CHECKS.md`, under "Meetings engine": a real Teams and Zoom call with wired and Bluetooth headphones, unplugging during a call, Wi-Fi off for 10 s and for 2 minutes, one hour, typing Vietnamese in notes and keywords, Quit during a meeting.
- `docs/PROGRESS.md`: one note line.

- [ ] **Step 4: Verify and commit**

Run: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -j 4 -- -D warnings`, `cargo test --workspace -j 2`

Expected: clean and green.

```bash
git commit -m "feat(ui): a live meeting asks before Mkrew quits (ADR 0132)"
```
