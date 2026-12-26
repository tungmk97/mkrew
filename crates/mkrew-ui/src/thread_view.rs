//! The session panel's Thread section (ADR 0057): turns built by
//! [`mkrew_core::thread::ThreadReader`] from the transcript bytes the daemon returns for
//! `session.transcript`, as the [`Page`] the panel renders. Feeding runs off the UI thread; the
//! caller polls about once a second.

use std::time::Duration;

use mkrew_core::UsageFormat;
use mkrew_core::thread::{Item, PlanStep, Question, SessionMeta, Subagent, ThreadReader, ToolCall};

use crate::docs::Shown;

const CHUNK: usize = 1024 * 1024;

/// What the panel shows: the kept turns, with text parsed as Markdown.
#[derive(Default)]
pub struct Page {
    pub turns: Vec<PageTurn>,
    /// Earlier turns exist but are not shown ("Earlier turns: Open transcript").
    pub truncated: bool,
    /// Key of `turns[0]` (see `ThreadReader::first_turn`), for per-turn UI state.
    pub first_turn: u64,
    /// What the transcript says about the session (model, effort, permission, title, context).
    pub meta: SessionMeta,
}

#[derive(Default)]
pub struct PageTurn {
    pub prompt: String,
    pub items: Vec<PageItem>,
    pub plan: Option<Vec<PlanStep>>,
    pub question: Option<Question>,
    pub subagents: Vec<Subagent>,
    /// See [`mkrew_core::thread::Turn`]: epoch ms, tokens, milliseconds writing.
    pub started_at: Option<i64>,
    pub ended_at: Option<i64>,
    pub output_tokens: u64,
    pub generation_ms: u64,
}

pub enum PageItem {
    Text(Shown),
    /// A thinking block (the Chat view shows it, the Thread section does not).
    Thinking {
        text: String,
        ms: Option<u64>,
    },
    Tools(Vec<ToolCall>),
}

impl Page {
    /// The newest `count` turns, and how many older kept turns that leaves out.
    pub fn newest(&self, count: usize) -> (usize, &[PageTurn]) {
        let skipped = self.turns.len().saturating_sub(count);
        (skipped, &self.turns[skipped..])
    }

    /// Key of the turn that ran at `at` (epoch ms); `None` when it is older than every kept one.
    pub fn turn_at(&self, at: i64) -> Option<u64> {
        let index = (self.turns.iter())
            .rposition(|turn| turn.started_at.is_some_and(|started| started <= at))?;
        Some(self.first_turn + index as u64)
    }
}

/// Whether a page reaches the end of its transcript, so that a turn missing from it is older.
#[derive(Debug, Clone, Copy, Default)]
pub struct Reach {
    parked: bool,
    whole: bool,
    ended: bool,
}

impl Reach {
    /// The pane is out of sight: nothing is read, and the file can grow.
    pub fn park(&mut self, parked: bool) {
        self.parked = parked;
        self.whole &= !parked || self.ended;
    }

    pub fn parked(&self) -> bool {
        self.parked
    }

    /// A read came back; `more`: it stopped before the end. Returns whether the reach changed.
    pub fn read(&mut self, more: bool) -> bool {
        let whole = !more && !self.parked;
        std::mem::replace(&mut self.whole, whole) != whole
    }

    /// The last read of an exited session.
    pub fn end(&mut self) {
        self.ended = true;
    }

    pub fn whole(&self) -> bool {
        self.whole
    }
}

/// How long a Chat pane looks for a turn it was asked to show.
pub const SEEK_FOR: Duration = Duration::from_secs(10);

/// What a Chat pane does about the turn it was asked to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seek {
    /// Its pane or its transcript is not there yet.
    Wait,
    /// Scroll to the turn with this key.
    Show(u64),
    /// The page starts after it.
    Older,
    /// The transcript did not come.
    GiveUp,
}

/// Looks for the turn that ran at `at`; `whole`: `page` reaches the end of the transcript.
pub fn seek(page: Option<&Page>, whole: bool, at: i64, waited: Duration) -> Seek {
    match page.filter(|_| whole) {
        Some(page) => page.turn_at(at).map_or(Seek::Older, Seek::Show),
        None if waited >= SEEK_FOR => Seek::GiveUp,
        None => Seek::Wait,
    }
}

/// The reader of one shown session's transcript, fed with what `session.transcript` returns.
pub struct ThreadFile {
    format: UsageFormat,
    max_turns: usize,
    reader: ThreadReader,
}

// The panel moves the reader to a background executor.
const _: fn() = || {
    fn send<T: Send>() {}
    send::<ThreadFile>();
    send::<Page>();
};

impl ThreadFile {
    pub fn new(format: &UsageFormat, max_turns: usize) -> Result<Self, String> {
        Ok(Self {
            format: format.clone(),
            max_turns,
            reader: ThreadReader::new(format, max_turns)?,
        })
    }

    /// Where the next `session.transcript` read starts.
    pub fn offset(&self) -> u64 {
        self.reader.offset()
    }

    /// Feeds `data`, which starts at `start` in the file; true if the turns changed. A chunk
    /// that does not continue where the reader stands (the file was rewritten, or the first
    /// look starts mid-file) starts the reader over at `start`.
    pub fn apply(&mut self, start: u64, data: &[u8]) -> bool {
        let mut changed = false;
        if start != self.reader.offset() {
            // The format was accepted in `new`.
            if let Ok(reader) = ThreadReader::new(&self.format, self.max_turns) {
                self.reader = reader;
                changed = true;
            }
            if start > 0 {
                self.reader.start_mid_file(start);
            }
        }
        for chunk in data.chunks(CHUNK) {
            changed |= self.reader.feed(chunk);
        }
        changed
    }

    /// The turns as the panel shows them.
    // ponytail: re-parses every kept turn's Markdown and clones every kept call on each change.
    // Bound: <= 50 turns x 50 detailed calls x ~12 KB (the reader's `DETAILED_CALLS`) copied
    // per build, off the UI thread. Upgrade path: a revision per turn in the reader and
    // `Arc<PageTurn>` reuse of the turns that did not change.
    pub fn page(&self) -> Page {
        Page {
            turns: self
                .reader
                .turns()
                .iter()
                .map(|turn| PageTurn {
                    prompt: clamp_prompt(&turn.prompt),
                    items: turn
                        .items
                        .iter()
                        .map(|item| match item {
                            Item::Text(text) => PageItem::Text(Shown::from_text(text)),
                            Item::Thinking { text, ms } => PageItem::Thinking {
                                text: text.clone(),
                                ms: *ms,
                            },
                            Item::Tools(calls) => PageItem::Tools(calls.clone()),
                        })
                        .collect(),
                    plan: turn.plan.clone(),
                    question: turn.question.clone(),
                    subagents: turn.subagents.clone(),
                    started_at: turn.started_at,
                    ended_at: turn.ended_at,
                    output_tokens: turn.output_tokens,
                    generation_ms: turn.generation_ms,
                })
                .collect(),
            truncated: self.reader.truncated(),
            first_turn: self.reader.first_turn(),
            meta: self.reader.meta().clone(),
        }
    }
}

/// Characters of a prompt shown on a card.
const PROMPT_MAX: usize = 500;

/// `text` cut to [`PROMPT_MAX`] characters, with `…` when cut.
fn clamp_prompt(text: &str) -> String {
    match text.char_indices().nth(PROMPT_MAX) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mkrew_core::thread::{CHAT_TURNS, THREAD_TURNS};

    const CLAUDE_CHAT: &str =
        include_str!("../../mkrew-core/tests/fixtures/thread/claude_chat.jsonl");
    const OMP_TIMING: &str =
        include_str!("../../mkrew-core/tests/fixtures/thread/omp_timing.jsonl");

    fn prompt(text: &str) -> String {
        format!(
            "{{\"type\":\"message\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"text\",\"text\":\"{text}\"}}]}}}}\n"
        )
    }

    fn file() -> ThreadFile {
        ThreadFile::new(&UsageFormat::OmpJsonl, THREAD_TURNS).unwrap()
    }

    fn prompts(file: &ThreadFile) -> Vec<String> {
        file.page().turns.into_iter().map(|t| t.prompt).collect()
    }

    #[test]
    fn a_parked_read_does_not_reach_the_end_until_it_read_again() {
        let mut reach = Reach::default();
        assert!(!reach.whole());
        assert!(reach.read(false), "it changed");
        assert!(reach.whole() && !reach.read(false));
        reach.park(true);
        assert!(!reach.whole(), "the file can grow meanwhile");
        // A read that was out when the pane went away.
        reach.read(false);
        assert!(!reach.whole());
        reach.park(false);
        assert!(!reach.whole());
        reach.read(true);
        assert!(!reach.whole(), "more to read");
        reach.read(false);
        assert!(reach.whole());
        // The session exited: the file does not grow and nothing reads it again.
        reach.end();
        reach.park(true);
        reach.park(false);
        assert!(reach.whole());
    }

    #[test]
    fn a_wanted_turn_is_shown_or_given_up() {
        let page = Page {
            turns: vec![PageTurn {
                started_at: Some(10),
                ..PageTurn::default()
            }],
            first_turn: 7,
            ..Page::default()
        };
        let soon = Duration::from_secs(1);
        assert_eq!(seek(None, false, 10, soon), Seek::Wait);
        assert_eq!(seek(Some(&page), false, 10, soon), Seek::Wait);
        assert_eq!(seek(Some(&page), true, 10, soon), Seek::Show(7));
        assert_eq!(seek(Some(&page), true, 9, soon), Seek::Older);
        assert_eq!(seek(None, false, 10, SEEK_FOR), Seek::GiveUp);
        assert_eq!(seek(Some(&page), true, 10, SEEK_FOR), Seek::Show(7));
    }

    #[test]
    fn a_moment_belongs_to_the_turn_that_ran_then() {
        let turn = |started_at| PageTurn {
            started_at,
            ..PageTurn::default()
        };
        let page = Page {
            turns: vec![turn(Some(10)), turn(None), turn(Some(30))],
            first_turn: 7,
            ..Page::default()
        };
        assert_eq!(page.turn_at(9), None);
        assert_eq!(page.turn_at(10), Some(7));
        assert_eq!(page.turn_at(29), Some(7));
        assert_eq!(page.turn_at(99), Some(9));
    }

    #[test]
    fn apply_feeds_contiguous_chunks_and_restarts_on_a_gap() {
        let mut file = file();
        assert!(file.apply(0, prompt("one").as_bytes()));
        assert!(!file.apply(file.offset(), b""), "nothing new");
        assert!(file.apply(file.offset(), prompt("two").as_bytes()));
        assert_eq!(prompts(&file), ["one", "two"]);
        // The daemon restarted from 0 (the file was rewritten shorter): start over.
        assert!(file.apply(0, prompt("fresh").as_bytes()));
        assert_eq!(prompts(&file), ["fresh"]);
    }

    #[test]
    fn a_first_chunk_from_the_middle_shows_the_tail_as_truncated() {
        let mut file = file();
        // The first line of a mid-file chunk is the end of a cut line: skipped.
        let cut = format!("end of a cut line\n{}", prompt("new"));
        assert!(file.apply(1234, cut.as_bytes()));
        assert!(file.page().truncated);
        // The next read continues from the end of that chunk: no restart.
        let two = prompt("two");
        assert!(file.apply(file.offset(), two.as_bytes()));
        assert_eq!(prompts(&file), ["new", "two"]);
    }

    #[test]
    fn page_parses_text_as_markdown() {
        let answer = "{\"type\":\"message\",\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"# Done\"}]}}\n";
        let mut file = file();
        file.apply(0, (prompt("go") + answer).as_bytes());
        let page = file.page();
        let PageItem::Text(shown) = &page.turns[0].items[0] else {
            panic!("text expected");
        };
        assert!(!shown.blocks.is_empty());
    }

    #[test]
    fn long_prompts_are_cut_on_a_char_boundary() {
        assert_eq!(clamp_prompt("short"), "short");
        let exact = "é".repeat(PROMPT_MAX);
        assert_eq!(clamp_prompt(&exact), exact);
        let cut = clamp_prompt(&"é".repeat(PROMPT_MAX + 1));
        assert_eq!(cut.chars().count(), PROMPT_MAX + 1);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn the_page_carries_thinking_calls_with_results_and_the_turn_extras() {
        let mut file = ThreadFile::new(&UsageFormat::ClaudeJsonl, CHAT_TURNS).unwrap();
        file.apply(0, CLAUDE_CHAT.as_bytes());
        let page = file.page();
        let turn = &page.turns[0];
        assert!(
            matches!(&turn.items[0], PageItem::Thinking { text, .. } if text == "Check the suite first.")
        );
        let PageItem::Tools(calls) = &turn.items[2] else {
            panic!("tools expected");
        };
        assert_eq!(calls[0].result.as_ref().map(|r| r.is_error), Some(true));
        assert!(turn.plan.is_none() && turn.question.is_none() && turn.subagents.is_empty());
    }

    #[test]
    fn the_page_carries_the_session_meta_and_the_turn_times() {
        let mut file = ThreadFile::new(&UsageFormat::OmpJsonl, CHAT_TURNS).unwrap();
        file.apply(0, OMP_TIMING.as_bytes());
        let page = file.page();
        assert_eq!(page.meta.title.as_deref(), Some("Check it"));
        assert_eq!(page.meta.effort.as_deref(), Some("high"));
        let turn = &page.turns[0];
        assert_eq!((turn.output_tokens, turn.generation_ms), (180, 8_000));
        assert!(matches!(
            &turn.items[0],
            PageItem::Thinking { text, ms: Some(4_000) } if text == "hm"
        ));
    }

    #[test]
    fn newest_leaves_out_the_older_kept_turns() {
        let mut file = ThreadFile::new(&UsageFormat::OmpJsonl, CHAT_TURNS).unwrap();
        for i in 0..25 {
            file.apply(file.offset(), prompt(&format!("p{i}")).as_bytes());
        }
        let page = file.page();
        let (skipped, shown) = page.newest(20);
        assert_eq!(
            (skipped, shown.len(), shown[0].prompt.as_str()),
            (5, 20, "p5")
        );
        let (skipped, shown) = page.newest(100);
        assert_eq!((skipped, shown.len()), (0, 25));
    }
}
