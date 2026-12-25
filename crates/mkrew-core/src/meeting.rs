//! Pure rules of a meeting (spec 2026-12-23): the provider's messages, segments, keywords.

use std::collections::{BTreeMap, HashSet};

use mkrew_protocol::{GLOSSARY_CHARS_MAX, Glossary, MeetingSource, Segment, SegmentKind, Term};
use serde::Deserialize;
use serde_json::json;

#[cfg(test)]
mod tests;

/// A segment longer than this ends at the next sentence end whose translation, if any, has come.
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
    /// Audio before this is not replayed to a replacement stream: its text is final, or it held
    /// none. A stream replaced between a phrase's final words and their translation (about 50 ms)
    /// loses that translation; an accepted limit.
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
    pub pending: Vec<Unfinished>,
}

/// Words the provider may still change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unfinished {
    pub speaker: Option<String>,
    pub text: String,
    /// Meeting time of its first word.
    pub start_ms: i64,
    /// The segment these words will join, by its number within the stream. Such a text keeps
    /// its leading space.
    pub row: Option<u32>,
}

/// Turns the tokens of one stream into segments.
pub struct Segmenter {
    /// Meeting time of the stream's first audio.
    offset_ms: i64,
    /// Words whose middle is at or before this are already in the transcript.
    skip_until_ms: i64,
    current: Option<Draft>,
    index: u32,
    closed: bool,
    /// The last final word was skipped, so its translation is too.
    skipping: bool,
    /// Words of the current segment wait for their translation, so it cannot split by length.
    untranslated: bool,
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
            untranslated: false,
        }
    }

    pub fn step(&mut self, tokens: &[Token]) -> Step {
        let mut changed = BTreeMap::new();
        let mut open = Vec::new();
        for token in tokens {
            if token.is_marker() {
                self.closed = true;
            } else if !token.is_final {
                if !token.is_translation() && !self.known(token) {
                    open.push(token);
                }
            } else if token.is_translation() {
                if let (false, Some(draft)) = (self.skipping, self.current.as_mut()) {
                    match &mut draft.translation {
                        Some(text) => text.push_str(&token.text),
                        None => draft.translation = Some(token.text.trim_start().to_owned()),
                    }
                    self.untranslated = false;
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
            // Against the segment as the final words of this reply left it.
            pending: self.unfinished(&open),
        }
    }

    /// The runs of `tokens`, divided where [`Self::word`] will divide them.
    fn unfinished(&self, tokens: &[&Token]) -> Vec<Unfinished> {
        let mut runs: Vec<Unfinished> = Vec::new();
        // The length and the sentence end of the segment each token would join.
        let mut chars = 0;
        let mut ended = false;
        let mut last_end = self.current.as_ref().map_or(self.offset_ms, |d| d.end_ms);
        let mut translated = self.untranslated;
        for token in tokens {
            let row = match (&self.current, runs.is_empty()) {
                (Some(d), true) if !self.closed && d.speaker == token.speaker => {
                    chars = d.text.chars().count();
                    ended = ends_sentence(&d.text);
                    Some(self.index)
                }
                _ => None,
            };
            let start_ms = token.start_ms.map_or(last_end, |ms| self.at(ms));
            last_end = token.end_ms.map_or(start_ms, |ms| self.at(ms));
            let splits = !translated && splits(&token.text, ended, chars);
            let joins = !splits && (runs.last()).is_some_and(|run| run.speaker == token.speaker);
            // Over the length limit, words after a sentence end keep their row while a
            // translation is out; if it comes before they are final, they move to a new one.
            let row = row.filter(|_| !splits);
            if splits || (!joins && row.is_none()) {
                chars = 0;
            }
            // Words that are to be translated wait for it before they can split.
            translated |= token.translation_status.as_deref() == Some("original");
            chars += token.text.chars().count();
            ended = ends_sentence(&token.text);
            match runs.last_mut() {
                Some(run) if joins => run.text.push_str(&token.text),
                _ => runs.push(Unfinished {
                    speaker: token.speaker.clone(),
                    text: if row.is_some() {
                        token.text.clone()
                    } else {
                        token.text.trim_start().to_owned()
                    },
                    start_ms,
                    row,
                }),
            }
        }
        runs
    }

    fn at(&self, ms: u64) -> i64 {
        self.offset_ms.saturating_add_unsigned(ms)
    }

    fn known(&self, token: &Token) -> bool {
        // The middle, not the end: a replacement stream times the same word a little differently.
        token.end_ms.is_some_and(|end| {
            let middle = token.start_ms.map_or(end, |start| start.midpoint(end));
            self.at(middle) <= self.skip_until_ms
        })
    }

    fn word(&mut self, token: &Token) {
        let last_end = self.current.as_ref().map_or(self.offset_ms, |d| d.end_ms);
        let start = token.start_ms.map_or(last_end, |ms| self.at(ms));
        let end = token.end_ms.map_or(start, |ms| self.at(ms));
        let continues = self.current.as_ref().is_some_and(|d| {
            let splits = !self.untranslated
                && splits(&token.text, ends_sentence(&d.text), d.text.chars().count());
            !self.closed && d.speaker == token.speaker && !splits
        });
        self.closed = false;
        let original = token.translation_status.as_deref() == Some("original");
        self.untranslated = original || (continues && self.untranslated);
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

/// Whether `next` opens a new segment after one of `chars` characters that `ended` a sentence.
/// A token without a leading space continues a word or number, as in "3." "5".
fn splits(next: &str, ended: bool, chars: usize) -> bool {
    next.starts_with(char::is_whitespace) && ended && chars > SEGMENT_CHARS
}

fn ends_sentence(text: &str) -> bool {
    text.trim_end().ends_with(['.', '?', '!'])
}

/// The first message of a stream.
pub fn start_request(source_is_client: bool, translate: bool, glossary: &Glossary) -> String {
    let translate = source_is_client && translate;
    let mut request = json!({
        "model": "stt-rt-v6",
        "audio_format": "pcm_s16le",
        "sample_rate": 16_000,
        "num_channels": 1,
        "language_hints": ["en"],
        "enable_endpoint_detection": true,
        "enable_reconnect": true,
    });
    if source_is_client {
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

/// Who speaks, as every view and text names them.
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
        SegmentKind::Gap => Some("Some speech was not transcribed"),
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

/// The transcript as plain text, one line per row: `[12:20] Client 1: words`. With
/// `translated`, a row's translation is on a line of its own under it.
pub fn transcript_text(rows: &[Segment], translated: bool) -> String {
    let mut text = String::new();
    for row in rows {
        let time = clock_label(row.start_ms);
        match mark_text(row.kind) {
            Some(mark) => text.push_str(&format!("[{time}] ({mark})\n")),
            None => {
                let who = label(row.source, row.speaker.as_deref());
                text.push_str(&format!("[{time}] {who}: {}\n", row.text.trim()));
            }
        }
        let translation = row.translation.as_deref().map(str::trim);
        if let Some(translation) = translation.filter(|t| translated && !t.is_empty()) {
            text.push_str(&format!("    {translation}\n"));
        }
    }
    text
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
