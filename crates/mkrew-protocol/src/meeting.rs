//! Meetings (spec 2026-12-23, ADR 0132): `meeting.*` and `glossary.*`.

use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::db::Secret;

#[cfg(test)]
mod tests;

/// What a glossary may hold, counted by `mkrew_core::meeting::glossary_size`.
pub const GLOSSARY_CHARS_MAX: usize = 8_000;
/// The daemon's refusal of a stop or a change when nothing is live: the UI reads it.
pub const NO_MEETING_LIVE: &str = "No meeting is live.";
/// Every refusal of the provider's key names it in these words (in any case): the UI reads
/// them.
pub const API_KEY_WORDS: &str = "API key";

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
    /// Audio that got no text (never sent, or never answered), or time without a device.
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
    /// The agent's minutes, Markdown.
    pub summary: Option<String>,
    /// An agent is writing the summary now.
    pub summarizing: bool,
    /// Full path of the audio file on the daemon's computer.
    pub recording: Option<String>,
}

/// The summary of a meeting is being written, is there, or failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SummaryState {
    Writing,
    /// The Markdown, saved already.
    Done(String),
    /// Why; an older summary stays.
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingSummaryEvent {
    pub id: Ulid,
    pub state: SummaryState,
}

/// Text the provider may still change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingText {
    pub source: MeetingSource,
    pub speaker: Option<String>,
    pub text: String,
    /// Ms from the start of the meeting, of its first word.
    pub start_ms: i64,
    /// The `seq` of the segment this text continues; it keeps its leading space then.
    pub row: Option<u32>,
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
    /// The audio is being saved.
    pub recording: bool,
    /// Why saving the audio stopped; the meeting goes on.
    pub recording_error: Option<String>,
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
    /// Save the audio of both sources in one file.
    #[serde(default)]
    pub record: bool,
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
