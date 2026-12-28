//! Headless terminal emulator per session (SPEC §8): the real screen text for state detection
//! and the screen snapshot sent on attach. Adapted from `spike-term/src/emulator.rs`.

use std::sync::{Arc, Mutex, PoisonError};

use alacritty_terminal::Term;
use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{Config, TermMode};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Processor, StdSyncHandler};
use mkrew_protocol::{CellRun, CursorSnapshot, ScreenSnapshot, TermColor, TermModes};

/// Bounded: long history lives in the session log file (SPEC §8). Attach snapshots carry all
/// of it, so a re-attached pane can scroll back (ADR 0030, 0082).
pub const SCROLLBACK_LINES: usize = 1_000;

/// Characters kept of a terminal title used as a pane name.
pub const TITLE_MAX_CHARS: usize = 60;

/// A terminal title as a pane name (ADR 0031): leading spinner and status glyphs (Claude's
/// `✳ `), omp's `π` logo (`π ⋮ Plan…`; the agent chip already shows it) and blanks dropped,
/// at most [`TITLE_MAX_CHARS`] characters. `None` when nothing usable is left, or for a path
/// (ConPTY and shells title a console with a path).
// ponytail: also drops a leading `(` or `#` of a real title; a glyph list if that bites.
pub fn clean_title(raw: &str) -> Option<String> {
    let glyph = |c: char| !c.is_alphanumeric();
    let mut title = raw.trim_start_matches(glyph);
    if let Some(rest) = title.strip_prefix("π ") {
        title = rest.trim_start_matches(glyph);
    }
    let title = title.trim_end();
    if title.is_empty() || title.contains('\\') {
        return None;
    }
    Some(title.chars().take(TITLE_MAX_CHARS).collect())
}

/// Collects what the terminal reports to its owner: bytes to send back to the program (e.g.
/// DSR replies; ConPTY asks for the cursor position on startup and stalls until it gets an
/// answer) and the last title the program set (OSC 0/2, ADR 0031).
#[derive(Clone, Default)]
struct ReplyListener {
    replies: Arc<Mutex<Vec<u8>>>,
    /// `Some` once the title changed since [`Emulator::take_title`]; `Some(None)` = reset.
    title: Arc<Mutex<Option<Option<String>>>>,
}

impl EventListener for ReplyListener {
    fn send_event(&self, event: Event) {
        match event {
            Event::PtyWrite(text) => {
                let mut replies = self.replies.lock().unwrap_or_else(PoisonError::into_inner);
                replies.extend_from_slice(text.as_bytes());
            }
            Event::Title(title) => {
                *self.title.lock().unwrap_or_else(PoisonError::into_inner) = Some(Some(title));
            }
            Event::ResetTitle => {
                *self.title.lock().unwrap_or_else(PoisonError::into_inner) = Some(None);
            }
            _ => {}
        }
    }
}

pub struct Emulator {
    term: Term<ReplyListener>,
    parser: Processor<StdSyncHandler>,
    listener: ReplyListener,
}

impl Emulator {
    pub fn new(cols: u16, rows: u16) -> Self {
        let listener = ReplyListener::default();
        let config = Config {
            scrolling_history: SCROLLBACK_LINES,
            ..Config::default()
        };
        let size = TermSize::new(usize::from(cols), usize::from(rows));
        Self {
            term: Term::new(config, &size, listener.clone()),
            parser: Processor::new(),
            listener,
        }
    }

    /// Feeds output bytes; returns bytes that must be written back to the PTY.
    pub fn advance(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.parser.advance(&mut self.term, bytes);
        let mut replies = self
            .listener
            .replies
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *replies)
    }

    /// The title the program set (`Some(Some)`) or reset (`Some(None)`) since the last call;
    /// `None` when it did neither.
    pub fn take_title(&self) -> Option<Option<String>> {
        self.listener
            .title
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Visible lines from the top of the screen down to the cursor row, trailing blanks
    /// trimmed. Every row: only a run session's port scan needs all of it (SPEC §10); the
    /// state machine reads [`Self::tail_to_cursor`] (SPEC §6).
    pub fn lines_to_cursor(&self) -> Vec<String> {
        (0..=self.cursor_row())
            .map(|row| self.row_text(row))
            .collect()
    }

    /// The last `count` non-blank rows from the top of the screen down to the cursor row, top
    /// to bottom, trailing blanks trimmed: what the state machine matches
    /// `needs_input_patterns` against (`PATTERN_TAIL_LINES` rows). Walks up from the cursor and
    /// builds a `String` only for the rows it keeps.
    pub fn tail_to_cursor(&self, count: usize) -> Vec<String> {
        let mut lines: Vec<String> = (0..=self.cursor_row())
            .rev()
            .filter(|&row| !self.row_chars(row).all(char::is_whitespace))
            .take(count)
            .map(|row| self.row_text(row))
            .collect();
        lines.reverse();
        lines
    }

    /// The screen row the cursor is on (clamped to the screen).
    fn cursor_row(&self) -> usize {
        let row = self.term.grid().cursor.point.line.0.max(0);
        usize::try_from(row)
            .unwrap_or(0)
            .min(self.term.screen_lines().saturating_sub(1))
    }

    /// The characters of screen row `row`, one per column.
    fn row_chars(&self, row: usize) -> impl Iterator<Item = char> + '_ {
        let line = &self.term.grid()[Line(i32::try_from(row).unwrap_or(i32::MAX))];
        (0..self.term.columns()).map(move |column| line[Column(column)].c)
    }

    /// Screen row `row` as text, trailing blanks trimmed.
    fn row_text(&self, row: usize) -> String {
        let mut text: String = self.row_chars(row).collect();
        text.truncate(text.trim_end().len());
        text
    }

    /// Hash of the visible screen's characters (no colors, no cursor): unchanged when output
    /// only moved the cursor, set a title or repainted the same text. The whole screen, not
    /// [`Self::lines_to_cursor`]: spinners and status rows can sit below the cursor.
    /// The digits of a clock ([`clock_len`]) do not count: omp's status line shows one that
    /// ticks every second while omp rests (ADR 0015).
    pub fn text_fingerprint(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let grid = self.term.grid();
        let mut hasher = DefaultHasher::new();
        for row in 0..self.term.screen_lines() {
            let line = &grid[Line(i32::try_from(row).unwrap_or(i32::MAX))];
            let columns = self.term.columns();
            let char_at = |column: usize| (column < columns).then(|| line[Column(column)].c);
            let mut clock_end = 0;
            for column in 0..columns {
                let c = line[Column(column)].c;
                if column >= clock_end && c.is_ascii_digit() {
                    clock_end = column + clock_len(char_at, column);
                }
                let c = if column < clock_end && c != ':' {
                    '0'
                } else {
                    c
                };
                c.hash(&mut hasher);
            }
        }
        hasher.finish()
    }

    /// The last `count` non-blank rows of the visible screen as plain text, top to bottom,
    /// trailing blanks trimmed (`session.read`, SPEC §20A).
    pub fn last_lines(&self, count: usize) -> Vec<String> {
        let grid = self.term.grid();
        let mut lines: Vec<String> = (0..self.term.screen_lines())
            .rev()
            .map(|row| {
                let line = &grid[Line(i32::try_from(row).unwrap_or(i32::MAX))];
                let mut text: String = (0..self.term.columns())
                    .map(|c| &line[Column(c)])
                    .filter(|cell| {
                        !cell
                            .flags
                            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                    })
                    .map(|cell| cell.c)
                    .collect();
                text.truncate(text.trim_end().len());
                text
            })
            .filter(|text| !text.is_empty())
            .take(count)
            .collect();
        lines.reverse();
        lines
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        self.term
            .resize(TermSize::new(usize::from(cols), usize::from(rows)));
    }

    /// The program asked for pastes wrapped in `ESC[200~` … `ESC[201~` (mode 2004).
    pub fn bracketed_paste(&self) -> bool {
        self.term.mode().contains(TermMode::BRACKETED_PASTE)
    }

    // ponytail: history rows drop alacritty's WRAPLINE flag (each is painted as its own line), so
    // a wrapped long line copies as two lines and does not re-flow on resize; carry a per-row
    // `wrapped` bit in `ScreenSnapshot` if that matters.
    /// One grid row (screen row ≥ 0, history row < 0) as style runs: wide-char spacers skipped,
    /// trailing default blanks trimmed.
    fn runs(&self, line: Line) -> Vec<CellRun> {
        let row = &self.term.grid()[line];
        let mut runs: Vec<CellRun> = Vec::new();
        for col in 0..self.term.columns() {
            let cell = &row[Column(col)];
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            let (fg, bg, flags) = (color(cell.fg), color(cell.bg), run_flags(cell.flags));
            match runs.last_mut() {
                Some(run) if (run.fg, run.bg, run.flags) == (fg, bg, flags) => {
                    run.text.push(cell.c);
                }
                _ => runs.push(CellRun {
                    text: cell.c.into(),
                    fg,
                    bg,
                    flags,
                }),
            }
            if let (Some(run), Some(zerowidth)) = (runs.last_mut(), cell.zerowidth()) {
                run.text.extend(zerowidth);
            }
        }
        trim_trailing_blanks(&mut runs);
        runs
    }

    /// The visible screen, the history above it, the cursor and the input modes
    /// (`session.attach`, SPEC §7).
    pub fn snapshot(&self) -> ScreenSnapshot {
        let lines = (0..self.term.screen_lines())
            .map(|row| self.runs(Line(i32::try_from(row).unwrap_or(i32::MAX))))
            .collect();
        // Oldest first. On the alternate screen the active grid has no history (alacritty
        // builds it with 0 lines), so this is empty there without a mode check.
        let history = (self.term.topmost_line().0..0)
            .map(|line| self.runs(Line(line)))
            .collect();
        let point = self.term.grid().cursor.point;
        let mode = self.term.mode();
        ScreenSnapshot {
            cols: to_u16(self.term.columns()),
            rows: to_u16(self.term.screen_lines()),
            lines,
            history,
            cursor: CursorSnapshot {
                row: to_u16(usize::try_from(point.line.0).unwrap_or(0)),
                col: to_u16(point.column.0),
                visible: mode.contains(TermMode::SHOW_CURSOR),
            },
            modes: TermModes {
                alt_screen: mode.contains(TermMode::ALT_SCREEN),
                app_cursor: mode.contains(TermMode::APP_CURSOR),
                app_keypad: mode.contains(TermMode::APP_KEYPAD),
                bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
                mouse: mode.intersects(TermMode::MOUSE_MODE),
                sgr_mouse: mode.contains(TermMode::SGR_MOUSE),
                focus_events: mode.contains(TermMode::FOCUS_IN_OUT),
            },
        }
    }
}

fn to_u16(n: usize) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX)
}

/// ANSI colors 0–15 (and their dim variants) become indexed; theme colors are `Default`.
fn color(color: Color) -> TermColor {
    match color {
        Color::Spec(rgb) => TermColor::Rgb([rgb.r, rgb.g, rgb.b]),
        Color::Indexed(i) => TermColor::Indexed(i),
        Color::Named(named) => {
            let n = named as usize;
            let dim_black = NamedColor::DimBlack as usize;
            let index = match n {
                0..16 => n,
                _ if (dim_black..dim_black + 8).contains(&n) => n - dim_black,
                _ => return TermColor::Default,
            };
            u8::try_from(index).map_or(TermColor::Default, TermColor::Indexed)
        }
    }
}

fn run_flags(flags: Flags) -> u16 {
    [
        (Flags::BOLD, CellRun::BOLD),
        (Flags::DIM, CellRun::DIM),
        (Flags::ITALIC, CellRun::ITALIC),
        (Flags::ALL_UNDERLINES, CellRun::UNDERLINE),
        (Flags::INVERSE, CellRun::INVERSE),
        (Flags::HIDDEN, CellRun::HIDDEN),
        (Flags::STRIKEOUT, CellRun::STRIKEOUT),
        (Flags::WIDE_CHAR, CellRun::WIDE),
    ]
    .into_iter()
    .filter(|(cell, _)| flags.intersects(*cell))
    .fold(0, |acc, (_, bit)| acc | bit)
}

/// Drops trailing spaces that would render as nothing (default background, no decoration).
fn trim_trailing_blanks(runs: &mut Vec<CellRun>) {
    const VISIBLE_ON_BLANK: u16 = CellRun::INVERSE | CellRun::UNDERLINE | CellRun::STRIKEOUT;
    while let Some(run) = runs.last_mut() {
        if run.bg != TermColor::Default || run.flags & VISIBLE_ON_BLANK != 0 {
            return;
        }
        let trimmed = run.text.trim_end_matches(' ').len();
        run.text.truncate(trimmed);
        if !run.text.is_empty() {
            return;
        }
        runs.pop();
    }
}

/// The length of the `HH:MM`, `HH:MM:SS` or `H:MM:SS` that starts at column `at`, else 0. Part
/// of a longer run of digits and colons (`file:10:20`) is not a clock, nor is `H:MM`: that is
/// how a short elapsed time looks (`3:07`).
// ponytail: an elapsed `MM:SS` or `H:MM:SS` looks the same; an agent that changes only that
// while it works would read as idle. Compare with the local time if one ever does.
fn clock_len(char_at: impl Fn(usize) -> Option<char>, at: usize) -> usize {
    let digit = |column| char_at(column).is_some_and(|c| c.is_ascii_digit());
    let colon = |column| char_at(column) == Some(':');
    let pair = |column| digit(column) && digit(column + 1);
    if at > 0 && (digit(at - 1) || colon(at - 1)) {
        return 0;
    }
    let hours = if pair(at) { 2 } else { 1 };
    let minutes = at + hours;
    if !(digit(at) && colon(minutes) && pair(minutes + 1)) {
        return 0;
    }
    let len = if colon(minutes + 3) && pair(minutes + 4) {
        hours + 6
    } else if hours == 2 {
        5
    } else {
        return 0;
    };
    if digit(at + len) || colon(at + len) {
        return 0;
    }
    len
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_stop_at_the_cursor_row() {
        let mut emu = Emulator::new(20, 5);
        emu.advance(b"one\r\ntwo  \r\n\x1b[31mthree\x1b[0m");
        assert_eq!(emu.lines_to_cursor(), ["one", "two", "three"]);
        emu.advance(b"\x1b[1;1H");
        assert_eq!(emu.lines_to_cursor(), ["one"]);
    }

    /// What the state machine took of the old full text: the last `count` non-blank rows
    /// (trailing blanks trimmed), top to bottom.
    fn old_feed(emu: &Emulator, count: usize) -> Vec<String> {
        let mut tail: Vec<String> = emu
            .lines_to_cursor()
            .into_iter()
            .rev()
            .filter(|line| !line.trim_end().is_empty())
            .take(count)
            .collect();
        tail.reverse();
        tail
    }

    #[test]
    fn the_tail_is_what_the_full_text_fed_the_state_machine() {
        let scrolled: String = (0..12).map(|n| format!("line{n}\r\n")).collect();
        let screens: [(&str, &[u8]); 9] = [
            ("empty", b""),
            ("one line", b"hello"),
            ("blank rows between", b"a\r\n\r\n   \r\nb\r\n\r\n\r\nc"),
            ("more than four", b"1\r\n2\r\n3\r\n4\r\n5\r\n6"),
            ("wide char", "形x\r\nok".as_bytes()),
            (
                "cursor above the content",
                b"1\r\n2\r\n3\r\n4\r\n5\r\n\x1b[2;1H",
            ),
            ("scrolled", scrolled.as_bytes()),
            ("whitespace-only rows", b"x\r\n \t \r\ny"),
            (
                "colored prompt with trailing blanks",
                b"\x1b[32mDo you want to proceed? (y/n)\x1b[0m   \r\n",
            ),
        ];
        for (name, bytes) in screens {
            let mut emu = Emulator::new(20, 8);
            emu.advance(bytes);
            for count in [1, 2, mkrew_core::state::PATTERN_TAIL_LINES] {
                assert_eq!(
                    emu.tail_to_cursor(count),
                    old_feed(&emu, count),
                    "{name}, {count}"
                );
            }
        }
    }

    #[test]
    fn last_lines_skip_blank_rows_and_keep_order() {
        let mut emu = Emulator::new(20, 8);
        emu.advance(b"one\r\n\r\n\x1b[32mtwo\x1b[0m  \r\n   \r\n\xe5\xbd\xa2x\r\nthree\r\n\r\n");
        assert_eq!(emu.last_lines(1), ["three"]);
        assert_eq!(emu.last_lines(3), ["two", "形x", "three"]);
        assert_eq!(emu.last_lines(200), ["one", "two", "形x", "three"]);
        assert!(Emulator::new(20, 8).last_lines(5).is_empty());
    }

    /// TUIs at an idle prompt keep sending bytes that change nothing visible (cursor show/hide,
    /// OSC title and progress, synchronized-update markers, identical repaints): those must
    /// not look like work (SPEC §6, ADR 0015).
    #[test]
    fn fingerprint_ignores_invisible_output_and_sees_new_text() {
        let mut emu = Emulator::new(20, 4);
        emu.advance(b"hello");
        let print = emu.text_fingerprint();
        emu.advance(b"\x1b[?25l\x1b[?25h\x1b]0;title\x07\x1b]9;4;3\x07");
        emu.advance(b"\x1b[?2026h\x1b[H\x1b[2Jhello\x1b[?2026l");
        emu.advance(b"\x1b[31m\x1b[H\x1b[1Khello\x1b[0m");
        assert_eq!(emu.text_fingerprint(), print, "nothing visible changed");
        emu.advance(b"!");
        assert_ne!(emu.text_fingerprint(), print);
    }

    #[test]
    fn a_ticking_clock_is_not_a_visible_change_but_other_digits_are() {
        let same = |a: &str, b: &str| {
            let print = |text: &str| {
                let mut emu = Emulator::new(20, 2);
                emu.advance(text.as_bytes());
                emu.text_fingerprint()
            };
            print(a) == print(b)
        };
        assert!(same("\u{f017} 11:48:20 x", "\u{f017} 11:48:21 x"));
        assert!(same("09:59", "10:00"));
        // omp writes the hours before 10:00 with one digit.
        assert!(same("\u{f017} 0:34:59 x", "\u{f017} 0:35:00 x"));
        assert!(same("             9:48:20", "             9:48:21"));
        // Up to the last column.
        assert!(same("            11:48:20", "            11:48:21"));
        assert!(!same("11:48:20 a", "11:48:21 b"), "the text beside it");
        assert!(!same("11:48:20", " 11:48:20"), "a clock that moved");
        assert!(!same("11:48:20", ""), "a clock that went away");
        assert!(!same("12s", "13s"));
        assert!(!same("3:07", "3:08"), "an elapsed time");
        assert!(!same("1:10:201", "1:10:202"));
        assert!(!same("a.rs:1:10:20", "a.rs:1:10:21"));
        assert!(!same("a.rs:10:20", "a.rs:10:21"));
        assert!(!same("11:48:201", "11:48:202"));
    }

    #[test]
    fn osc_titles_are_taken_once_and_the_latest_wins() {
        let mut emu = Emulator::new(20, 4);
        assert_eq!(emu.take_title(), None);
        emu.advance("\x1b]0;✳ Fix login\x07".as_bytes());
        assert_eq!(emu.take_title(), Some(Some("✳ Fix login".to_owned())));
        assert_eq!(emu.take_title(), None, "already taken");
        // On a fresh terminal: push the (unset) title, set one, pop: the program reset it.
        let mut emu = Emulator::new(20, 4);
        emu.advance(b"\x1b[22t\x1b]2;x\x07\x1b[23t");
        assert_eq!(emu.take_title(), Some(None));
    }

    #[test]
    fn clean_titles_drop_leading_glyphs_paths_and_overflow() {
        assert_eq!(clean_title("✳ Fix login").as_deref(), Some("Fix login"));
        assert_eq!(
            clean_title("⠋  Sửa lỗi đăng nhập ").as_deref(),
            Some("Sửa lỗi đăng nhập")
        );
        assert_eq!(clean_title("✳ "), None);
        assert_eq!(
            clean_title("π ⋮ Plan workspace").as_deref(),
            Some("Plan workspace")
        );
        assert_eq!(clean_title("π > Review").as_deref(), Some("Review"));
        assert_eq!(clean_title("π ").as_deref(), None);
        assert_eq!(clean_title("πr² area").as_deref(), Some("πr² area"));
        assert_eq!(clean_title(r"C:\Program Files\nodejs\node.exe"), None);
        let long = "a".repeat(80);
        assert_eq!(
            clean_title(&long).map(|t| t.chars().count()),
            Some(TITLE_MAX_CHARS)
        );
    }

    #[test]
    fn cursor_position_request_is_answered() {
        let mut emu = Emulator::new(10, 5);
        assert_eq!(emu.advance(b"\x1b[2;3H\x1b[6n"), b"\x1b[2;3R");
        assert!(emu.advance(b"x").is_empty());
    }

    fn run(text: &str, fg: TermColor, bg: TermColor, flags: u16) -> CellRun {
        CellRun {
            text: text.into(),
            fg,
            bg,
            flags,
        }
    }

    #[test]
    fn snapshot_groups_styled_runs_and_trims_blanks() {
        let mut emu = Emulator::new(12, 3);
        emu.advance(b"ab\x1b[1;31mcd\x1b[0m \x1b[44mx \x1b[0m  \r\n\x1b[38;2;1;2;3m\x1b[2mz");
        let snap = emu.snapshot();
        assert_eq!((snap.cols, snap.rows), (12, 3));
        let d = TermColor::Default;
        assert_eq!(
            snap.lines[0],
            [
                run("ab", d, d, 0),
                run("cd", TermColor::Indexed(1), d, CellRun::BOLD),
                run(" ", d, d, 0),
                run("x ", d, TermColor::Indexed(4), 0),
            ]
        );
        assert_eq!(
            snap.lines[1],
            [run("z", TermColor::Rgb([1, 2, 3]), d, CellRun::DIM)]
        );
        assert!(snap.lines[2].is_empty());
        assert_eq!(
            snap.cursor,
            CursorSnapshot {
                row: 1,
                col: 1,
                visible: true
            }
        );
    }

    #[test]
    fn snapshot_wide_chars_get_their_own_run() {
        let mut emu = Emulator::new(10, 2);
        emu.advance("a日本b".as_bytes());
        let d = TermColor::Default;
        assert_eq!(
            emu.snapshot().lines[0],
            [
                run("a", d, d, 0),
                run("日本", d, d, CellRun::WIDE),
                run("b", d, d, 0)
            ]
        );
    }

    #[test]
    fn snapshot_reports_modes_and_hidden_cursor() {
        let mut emu = Emulator::new(10, 2);
        assert_eq!(emu.snapshot().modes, TermModes::default());
        emu.advance(b"\x1b[?1049h\x1b[?1h\x1b[?2004h\x1b[?1000h\x1b[?1006h\x1b[?25l");
        let snap = emu.snapshot();
        assert_eq!(
            snap.modes,
            TermModes {
                alt_screen: true,
                app_cursor: true,
                bracketed_paste: true,
                mouse: true,
                sgr_mouse: true,
                ..TermModes::default()
            }
        );
        assert!(!snap.cursor.visible);
    }

    #[test]
    fn resize_changes_the_snapshot_size() {
        let mut emu = Emulator::new(10, 2);
        emu.resize(30, 7);
        let snap = emu.snapshot();
        assert_eq!((snap.cols, snap.rows, snap.lines.len()), (30, 7, 7));
    }

    #[test]
    fn scrolled_output_keeps_the_visible_screen() {
        let mut emu = Emulator::new(10, 2);
        emu.advance(b"a\r\nb\r\nc");
        assert_eq!(emu.lines_to_cursor(), ["b", "c"]);
    }

    /// Attach snapshots carry what scrolled off the main screen, oldest first; the alternate
    /// screen has none (ADR 0030).
    #[test]
    fn snapshot_carries_main_screen_history() {
        let text = |rows: &[Vec<CellRun>]| -> Vec<String> {
            rows.iter()
                .map(|runs| runs.iter().map(|run| run.text.as_str()).collect())
                .collect()
        };
        let mut emu = Emulator::new(10, 2);
        for n in 0..10 {
            emu.advance(format!("line{n}\r\n").as_bytes());
        }
        let snap = emu.snapshot();
        // 10 lines + the cursor's empty row on a 2-row screen: 9 scrolled off.
        assert_eq!(
            text(&snap.history),
            (0..9).map(|n| format!("line{n}")).collect::<Vec<_>>()
        );
        assert_eq!(text(&snap.lines), ["line9", ""]);

        // Home first: alacritty copies the cursor row into the alt grid.
        emu.advance(b"\x1b[?1049h\x1b[Halt");
        let snap = emu.snapshot();
        assert!(snap.history.is_empty(), "{:?}", snap.history);
        assert_eq!(text(&snap.lines), ["alt", ""]);
        // Leaving the alternate screen brings the history back.
        emu.advance(b"\x1b[?1049l");
        assert_eq!(emu.snapshot().history.len(), 9);
    }

    /// The snapshot carries the newest `SCROLLBACK_LINES` rows and drops older ones (ADR 0082).
    #[test]
    fn snapshot_history_is_capped_at_the_scrollback_limit() {
        let mut emu = Emulator::new(10, 2);
        let total = SCROLLBACK_LINES + 50;
        for n in 0..total {
            emu.advance(format!("line{n}\r\n").as_bytes());
        }
        let history = emu.snapshot().history;
        assert_eq!(history.len(), SCROLLBACK_LINES);
        // `total` lines + the cursor's empty row: the oldest kept is the one after the dropped.
        let first: String = history[0].iter().map(|run| run.text.as_str()).collect();
        assert_eq!(first, format!("line{}", total - 1 - SCROLLBACK_LINES));
    }
}
