//! The rows of a pull request's diff: the rows of the diff itself and the cards between them.

use std::collections::HashMap;
use std::ops::Range;

use mkrew_core::forge::quote_of;
use mkrew_core::settings::DiffMode;
use mkrew_protocol::files::{ChangeKind, ChangedFile, DiffLine, FileDiff};
use mkrew_protocol::{DiffSide, LineRef, PrAnchor, PrDraft, PrThread};
use ulid::Ulid;

use crate::git_view::{DiffRow, Shown, SplitRow};

/// The lines picked for a comment: on one side, `start` above `end`, in one hunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick {
    pub start: LineRef,
    pub end: LineRef,
}

impl Pick {
    /// Whether a line with these numbers is picked on `side`.
    pub fn holds(self, side: DiffSide, old: Option<u32>, new: Option<u32>) -> bool {
        let number = match side {
            DiffSide::Old => old,
            DiffSide::New => new,
        };
        side == self.start.side()
            && number.is_some_and(|n| (self.start.number()..=self.end.number()).contains(&n))
    }

    /// Whether `line` is one of the picked ones, on whichever half of a Split row it was hit.
    pub fn covers(self, line: LineRef) -> bool {
        self.holds(self.start.side(), line.old, line.new)
    }
}

/// The pick after a click on `line`; with `extend` it reaches from the pick there is to `line`.
/// One that would leave its side or its hunk starts anew at `line`.
pub fn pick(diff: &FileDiff, now: Option<Pick>, line: LineRef, extend: bool) -> Pick {
    let alone = Pick {
        start: line,
        end: line,
    };
    let Some(now) = now.filter(|p| extend && p.start.side() == line.side()) else {
        return alone;
    };
    let (start, end) = if line.number() < now.start.number() {
        (line, now.end)
    } else {
        (now.start, line)
    };
    // `None`: not in one hunk.
    if quote_of(diff, start, end).is_some() {
        Pick { start, end }
    } else {
        alone
    }
}

/// A card under a line of the diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    Thread(String),
    Draft(Ulid),
}

/// One row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// A card whose line the diff does not show: above the first line.
    Outdated(Inline),
    /// The row `.0` of the diff, counted as [`Shown::list_len`] does.
    Diff(usize),
    Inline(Inline),
}

/// The index in [`Shown::rows`] of the line `line` names.
pub fn row_of(shown: &Shown, line: LineRef) -> Option<usize> {
    shown.rows.iter().position(|row| match row {
        DiffRow::Line(l) => match line.side() {
            DiffSide::New => l.new_line == line.new,
            DiffSide::Old => l.old_line.is_some() && l.old_line == line.old,
        },
        _ => false,
    })
}

/// The list row that draws `row` of [`Shown::rows`].
fn list_row(shown: &Shown, mode: DiffMode, row: usize) -> Option<usize> {
    match mode {
        DiffMode::Unified => Some(row),
        DiffMode::Split => shown.split.iter().position(|split| match *split {
            SplitRow::Span(at) | SplitRow::Same(at) => at == row,
            SplitRow::Change { old, new } => old == Some(row) || new == Some(row),
        }),
    }
}

/// The row of the list that draws the line `line` names.
pub fn diff_row(shown: &Shown, mode: DiffMode, line: LineRef) -> Option<Row> {
    let at = list_row(shown, mode, row_of(shown, line)?)?;
    Some(Row::Diff(at))
}

/// The listed file whose diff shows the comments at `anchor`: the one under its new path, else
/// the one listed under its old path (removed, or the old name of a rename).
pub fn file_of<'a>(anchor: &PrAnchor, files: &'a [ChangedFile]) -> Option<&'a str> {
    let renamed = |f: &&ChangedFile| {
        f.kind == ChangeKind::Renamed && f.old_path.as_deref() == Some(&anchor.old_path)
    };
    let removed = |f: &&ChangedFile| f.kind == ChangeKind::Deleted && f.path == anchor.old_path;
    (files.iter().find(|f| f.path == anchor.new_path))
        .or_else(|| files.iter().find(renamed))
        .or_else(|| files.iter().find(removed))
        .map(|f| f.path.as_str())
}

/// The line the row `row` of the list draws, on either side.
fn line_at<'a>(shown: &'a Shown, mode: DiffMode, row: &Row) -> Option<&'a DiffLine> {
    let &Row::Diff(at) = row else {
        return None;
    };
    let at = match mode {
        DiffMode::Unified => at,
        DiffMode::Split => match *shown.split.get(at)? {
            SplitRow::Same(at) => at,
            SplitRow::Change { old, new } => new.or(old)?,
            SplitRow::Span(_) => return None,
        },
    };
    match shown.rows.get(at)? {
        DiffRow::Line(line) => Some(line),
        _ => None,
    }
}

/// Where reading goes on after another diff of the file replaced `old`: the row of `new` whose
/// line number is nearest to the one of the row `top` on top of `old`. `None` at the top.
pub fn keep_place(
    (old, old_rows): (&Shown, &[Row]),
    top: usize,
    (new, new_rows): (&Shown, &[Row]),
    mode: DiffMode,
) -> Option<usize> {
    if top == 0 {
        return None;
    }
    let was = (old_rows.get(top..)?.iter()).find_map(|row| line_at(old, mode, row))?;
    (new_rows.iter().enumerate())
        .filter_map(|(at, row)| {
            let line = line_at(new, mode, row)?;
            let apart = match was.new_line {
                Some(number) => line.new_line?.abs_diff(number),
                None => line.old_line?.abs_diff(was.old_line?),
            };
            Some((apart, at))
        })
        .min()
        .map(|(_, at)| at)
}

/// What changed between two lists of rows, and where the row on top went.
#[derive(Debug, PartialEq, Eq)]
pub struct Splice {
    /// The rows of the old list to replace with `new` of the new one.
    pub old: Range<usize>,
    pub new: Range<usize>,
    /// The new place of the row that was on top; `None` when it is gone.
    pub top: Option<usize>,
}

/// The row to put on top so that the card at `at` shows with the lines over it: up to three of
/// them. Never another card, which can be tall and push this one out of the view.
pub fn card_top(rows: &[Row], at: usize) -> usize {
    let lines = (rows[..at].iter().rev().take(3))
        .take_while(|row| matches!(row, Row::Diff(_)))
        .count();
    at - lines
}

/// The one stretch in which `new` differs from `old`, whose row `top` is on top of the list.
pub fn splice<T: PartialEq>(old: &[T], new: &[T], top: usize) -> Splice {
    let same = |(a, b): &(&T, &T)| a == b;
    let head = old.iter().zip(new).take_while(same).count();
    let tail = (old[head..].iter().rev())
        .zip(new[head..].iter().rev())
        .take_while(same)
        .count();
    Splice {
        old: head..old.len() - tail,
        new: head..new.len() - tail,
        top: (old.get(top)).and_then(|row| new.iter().position(|r| r == row)),
    }
}

/// The rows of the diff at `head` with the cards of `path` under their last lines. A draft of
/// another head is not put on a line: its numbers may name another one now.
pub fn layout(
    shown: &Shown,
    mode: DiffMode,
    files: &[ChangedFile],
    path: &str,
    head: &str,
    threads: &[PrThread],
    drafts: &[PrDraft],
) -> Vec<Row> {
    let place = |end: LineRef| row_of(shown, end).and_then(|row| list_row(shown, mode, row));
    let mut top = Vec::new();
    let mut under: HashMap<usize, Vec<Inline>> = HashMap::new();
    let mut put = |card: Inline, at: Option<usize>| match at {
        Some(at) => under.entry(at).or_default().push(card),
        None => top.push(Row::Outdated(card)),
    };
    let here = |a: &&PrAnchor| file_of(a, files) == Some(path);
    for thread in threads {
        if let Some(anchor) = thread.anchor.as_ref().filter(here) {
            let at = place(anchor.end).filter(|_| !thread.outdated);
            put(Inline::Thread(thread.id.clone()), at);
        }
    }
    for draft in drafts {
        if let Some(anchor) = draft.anchor.as_ref().filter(here) {
            let at = place(anchor.end).filter(|_| !draft.outdated && draft.head == head);
            put(Inline::Draft(draft.id), at);
        }
    }
    let mut rows = top;
    for at in 0..shown.list_len(mode) {
        rows.push(Row::Diff(at));
        rows.extend(under.remove(&at).into_iter().flatten().map(Row::Inline));
    }
    rows
}

/// The thread a row shows.
pub fn thread_of(row: &Row) -> Option<&str> {
    match row {
        Row::Outdated(Inline::Thread(id)) | Row::Inline(Inline::Thread(id)) => Some(id),
        _ => None,
    }
}

/// The first open thread of `rows` from the row `from` on, or (`back`) the last one before it.
pub fn next_open(rows: &[Row], threads: &[PrThread], from: usize, back: bool) -> Option<usize> {
    let open = |row: &Row| {
        thread_of(row).is_some_and(|id| threads.iter().any(|t| t.id == id && !t.resolved))
    };
    let from = from.min(rows.len());
    if back {
        rows[..from].iter().rposition(open)
    } else {
        rows[from..].iter().position(open).map(|at| from + at)
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::files::{DiffLine, DiffLineKind, FileDiff, Hunk};

    use super::*;

    #[test]
    fn a_card_is_shown_with_its_lines_and_no_card_over_it() {
        let card = Row::Inline(Inline::Thread("t".into()));
        let rows = [
            Row::Diff(0),
            Row::Diff(1),
            Row::Diff(2),
            Row::Diff(3),
            Row::Diff(4),
            card.clone(),
        ];
        assert_eq!(card_top(&rows, 5), 2);
        assert_eq!(card_top(&rows, 1), 0);
        // A thread two rows over the draft: the list starts under it.
        let under = [Row::Diff(0), card.clone(), Row::Diff(1), card];
        assert_eq!(card_top(&under, 3), 2);
    }

    /// Lines: context 1/1, removed 2, added 2, added 3, context 3/4.
    fn shown() -> Shown {
        let line = |kind, old_line, new_line| DiffLine {
            kind,
            text: "x".into(),
            old_line,
            new_line,
            no_newline: false,
            crlf: false,
        };
        use DiffLineKind::{Add, Context, Del};
        Shown::new(FileDiff {
            path: "a.rs".into(),
            old_path: None,
            binary: false,
            too_large: false,
            added: 2,
            removed: 1,
            hunks: vec![Hunk {
                old_start: 1,
                old_lines: 3,
                new_start: 1,
                new_lines: 4,
                header: String::new(),
                lines: vec![
                    line(Context, Some(1), Some(1)),
                    line(Del, Some(2), None),
                    line(Add, None, Some(2)),
                    line(Add, None, Some(3)),
                    line(Context, Some(3), Some(4)),
                ],
            }],
        })
    }

    fn old(n: u32) -> LineRef {
        LineRef {
            old: Some(n),
            new: None,
        }
    }

    fn new(n: u32) -> LineRef {
        LineRef {
            old: None,
            new: Some(n),
        }
    }

    #[test]
    fn a_push_keeps_the_place_at_the_nearest_line() {
        let old_diff = shown();
        let rows = |shown: &Shown| (0..shown.rows.len()).map(Row::Diff).collect::<Vec<_>>();
        let old_rows = rows(&old_diff);
        let place = |new: &Shown, top| {
            keep_place(
                (&old_diff, &old_rows),
                top,
                (new, &rows(new)),
                DiffMode::Unified,
            )
        };
        // At the top the list stays there.
        assert_eq!(place(&old_diff, 0), None);
        // The hunk header, then context 1, removed 2, added 2: the row with new line 2.
        assert_eq!(place(&old_diff, 3), Some(3));
        // A removed line on top goes by its old number.
        assert_eq!(place(&old_diff, 2), Some(2));
        // Only lines up to 1 are left: the nearest one.
        let mut less = old_diff.diff.clone();
        less.hunks[0].lines.truncate(1);
        assert_eq!(place(&Shown::new(less), 5), Some(1));
    }

    fn thread(id: &str, path: &str, start: LineRef, end: LineRef) -> PrThread {
        PrThread {
            id: id.into(),
            anchor: Some(PrAnchor {
                old_path: path.into(),
                new_path: path.into(),
                start,
                end,
                start_at: None,
                end_at: None,
            }),
            outdated: false,
            resolvable: true,
            resolved: false,
            comments: Vec::new(),
        }
    }

    #[test]
    fn a_range_stays_on_one_side_and_in_one_hunk() {
        let diff = shown().diff;
        let first = pick(&diff, None, new(2), false);
        assert_eq!(
            first,
            Pick {
                start: new(2),
                end: new(2)
            }
        );
        let both = Pick {
            start: new(2),
            end: new(3),
        };
        assert_eq!(pick(&diff, Some(first), new(3), true), both);
        // Upwards too.
        let last = pick(&diff, None, new(3), false);
        assert_eq!(pick(&diff, Some(last), new(2), true), both);
        // Another side starts a new pick.
        assert_eq!(
            pick(&diff, Some(first), old(2), true),
            Pick {
                start: old(2),
                end: old(2)
            }
        );
    }

    #[test]
    fn a_line_is_found_by_the_number_on_its_side() {
        let shown = shown();
        let text = |line| match &shown.rows[row_of(&shown, line).unwrap()] {
            DiffRow::Line(l) => (l.old_line, l.new_line),
            other => panic!("{other:?}"),
        };
        assert_eq!(text(old(2)), (Some(2), None));
        assert_eq!(text(new(2)), (None, Some(2)));
        // A host names an unchanged line by one number only.
        assert_eq!(text(new(4)), (Some(3), Some(4)));
        assert_eq!(row_of(&shown, new(9)), None);
    }

    #[test]
    fn cards_stand_under_the_last_line_in_both_layouts() {
        let shown = shown();
        let threads = [
            thread("t1", "a.rs", new(2), new(3)),
            thread("t2", "a.rs", old(2), old(2)),
            thread("other", "b.rs", new(2), new(2)),
        ];
        for mode in [DiffMode::Unified, DiffMode::Split] {
            let rows = layout(
                &shown,
                mode,
                &[listed("a.rs", None, ChangeKind::Modified)],
                "a.rs",
                "h1",
                &threads,
                &[draft(new(4))],
            );
            let cards: Vec<&Row> = (rows.iter())
                .filter(|r| !matches!(r, Row::Diff(_)))
                .collect();
            assert_eq!(
                cards,
                [
                    &Row::Inline(Inline::Thread("t2".into())),
                    &Row::Inline(Inline::Thread("t1".into())),
                    &Row::Inline(Inline::Draft(Ulid::from_parts(1, 1)))
                ],
                "{mode:?}"
            );
            let diff = rows.iter().filter(|r| matches!(r, Row::Diff(_))).count();
            assert_eq!(diff, shown.list_len(mode));
        }
    }

    #[test]
    fn a_card_without_its_line_goes_to_the_top_and_none_is_lost() {
        let mut gone = thread("gone", "a.rs", new(9), new(9));
        let rows = layout(
            &shown(),
            DiffMode::Unified,
            &[listed("a.rs", None, ChangeKind::Modified)],
            "a.rs",
            "h1",
            std::slice::from_ref(&gone),
            &[],
        );
        assert_eq!(rows[0], Row::Outdated(Inline::Thread("gone".into())));
        gone.outdated = true;
        gone.anchor.as_mut().unwrap().end = new(2);
        let rows = layout(
            &shown(),
            DiffMode::Unified,
            &[listed("a.rs", None, ChangeKind::Modified)],
            "a.rs",
            "h1",
            &[gone],
            &[],
        );
        assert_eq!(rows[0], Row::Outdated(Inline::Thread("gone".into())));
    }

    fn draft(end: LineRef) -> PrDraft {
        PrDraft {
            id: Ulid::from_parts(1, 1),
            author: "user".into(),
            body: String::new(),
            finished: false,
            anchor: thread("", "a.rs", end, end).anchor,
            quote: "x".into(),
            head: "h1".into(),
            diff_hash: None,
            outdated: false,
        }
    }

    #[test]
    fn a_draft_of_another_head_or_an_outdated_one_is_not_put_on_a_line() {
        let files = [listed("a.rs", None, ChangeKind::Modified)];
        let at = |draft: PrDraft, head: &str| {
            let shown = shown();
            let drafts = [draft];
            let rows = layout(
                &shown,
                DiffMode::Unified,
                &files,
                "a.rs",
                head,
                &[],
                &drafts,
            );
            rows[0].clone()
        };
        let card = Inline::Draft(Ulid::from_parts(1, 1));
        assert_eq!(at(draft(new(2)), "h1"), Row::Diff(0));
        assert_eq!(at(draft(new(2)), "h2"), Row::Outdated(card.clone()));
        let mut outdated = draft(new(2));
        outdated.outdated = true;
        assert_eq!(at(outdated, "h1"), Row::Outdated(card));
    }

    #[test]
    fn the_next_open_thread_is_found_both_ways_over_resolved_ones() {
        let mut done = thread("done", "a.rs", new(2), new(2));
        done.resolved = true;
        let threads = [
            thread("first", "a.rs", old(2), old(2)),
            done,
            thread("last", "a.rs", new(4), new(4)),
        ];
        let rows = layout(
            &shown(),
            DiffMode::Unified,
            &[listed("a.rs", None, ChangeKind::Modified)],
            "a.rs",
            "h1",
            &threads,
            &[],
        );
        let at = |id: &str| {
            (rows.iter())
                .position(|row| *row == Row::Inline(Inline::Thread(id.into())))
                .unwrap()
        };
        let next = |from, back| next_open(&rows, &threads, from, back);
        assert_eq!(next(0, false), Some(at("first")));
        assert_eq!(next(at("first") + 1, false), Some(at("last")));
        assert_eq!(next(at("last"), true), Some(at("first")));
        assert_eq!(next(rows.len(), true), Some(at("last")));
        assert_eq!(next(at("last") + 1, false), None);
        assert_eq!(next(at("first"), true), None);
    }

    fn listed(path: &str, old_path: Option<&str>, kind: ChangeKind) -> ChangedFile {
        ChangedFile {
            path: path.into(),
            old_path: old_path.map(Into::into),
            kind,
            added: Some(1),
            removed: Some(0),
        }
    }

    fn anchor(old: &str, new_path: &str) -> PrAnchor {
        PrAnchor {
            old_path: old.into(),
            new_path: new_path.into(),
            start: new(1),
            end: new(1),
            start_at: None,
            end_at: None,
        }
    }

    #[test]
    fn a_thread_belongs_to_one_listed_file() {
        use ChangeKind::{Added, Deleted, Renamed};
        // `a.rs` became `b.rs`, and a new file took its name.
        let files = [
            listed("b.rs", Some("a.rs"), Renamed),
            listed("a.rs", None, Added),
        ];
        assert_eq!(file_of(&anchor("a.rs", "b.rs"), &files), Some("b.rs"));
        assert_eq!(file_of(&anchor("a.rs", "a.rs"), &files), Some("a.rs"));
        // Written before the rename.
        let renamed = [listed("b.rs", Some("a.rs"), Renamed)];
        assert_eq!(file_of(&anchor("a.rs", "a.rs"), &renamed), Some("b.rs"));
        let removed = [listed("a.rs", None, Deleted)];
        assert_eq!(file_of(&anchor("a.rs", "a.rs"), &removed), Some("a.rs"));
        assert_eq!(file_of(&anchor("c.rs", "c.rs"), &files), None);
    }

    #[test]
    fn a_renamed_file_shows_its_threads_once() {
        use ChangeKind::{Added, Renamed};
        let files = [
            listed("b.rs", Some("a.rs"), Renamed),
            listed("a.rs", None, Added),
        ];
        let threads = [thread("moved", "b.rs", new(2), new(2))];
        let mut threads = threads.to_vec();
        threads[0].anchor.as_mut().unwrap().old_path = "a.rs".into();
        let shown = shown();
        let cards = |path: &str| {
            layout(&shown, DiffMode::Unified, &files, path, "h1", &threads, &[])
                .iter()
                .filter(|r| !matches!(r, Row::Diff(_)))
                .count()
        };
        assert_eq!((cards("b.rs"), cards("a.rs")), (1, 0));
    }

    #[test]
    fn two_cards_on_one_line_keep_their_order() {
        let files = [listed("a.rs", None, ChangeKind::Modified)];
        let threads = [
            thread("first", "a.rs", new(2), new(2)),
            thread("second", "a.rs", new(2), new(2)),
        ];
        for mode in [DiffMode::Unified, DiffMode::Split] {
            let rows = layout(&shown(), mode, &files, "a.rs", "h1", &threads, &[]);
            let at = (rows.iter())
                .position(|r| thread_of(r) == Some("first"))
                .unwrap();
            assert_eq!(thread_of(&rows[at + 1]), Some("second"), "{mode:?}");
        }
    }

    #[test]
    fn a_diff_without_lines_has_its_cards_alone() {
        let files = [listed("a.rs", None, ChangeKind::Modified)];
        let empty = Shown::new(FileDiff {
            path: "a.rs".into(),
            old_path: None,
            binary: true,
            too_large: false,
            added: 0,
            removed: 0,
            hunks: Vec::new(),
        });
        let threads = [thread("t", "a.rs", new(2), new(2))];
        let rows = layout(&empty, DiffMode::Split, &files, "a.rs", "h1", &threads, &[]);
        assert_eq!(rows, [Row::Outdated(Inline::Thread("t".into()))]);
    }

    #[test]
    fn new_and_gone_cards_are_spliced_and_the_top_row_stays() {
        let card = |id: &str| Row::Inline(Inline::Thread(id.into()));
        let old = [Row::Diff(0), Row::Diff(1), Row::Diff(2)];
        let new = [Row::Diff(0), card("t"), Row::Diff(1), Row::Diff(2)];
        let got = splice(&old, &new, 2);
        assert_eq!(
            got,
            Splice {
                old: 1..1,
                new: 1..2,
                top: Some(3)
            }
        );
        let back = splice(&new, &old, 3);
        assert_eq!(
            back,
            Splice {
                old: 1..2,
                new: 1..1,
                top: Some(2)
            }
        );
        // The card on top went away: the list decides.
        assert_eq!(splice(&new, &old, 1).top, None);
        // Equal neighbours are not counted from both ends.
        let twice = [Row::Diff(0), card("t"), card("t"), Row::Diff(1)];
        let once = [Row::Diff(0), card("t"), Row::Diff(1)];
        let got = splice(&twice, &once, 0);
        assert_eq!((got.old, got.new), (2..3, 2..2));
    }

    #[test]
    fn an_unchanged_line_is_in_a_pick_from_both_halves() {
        let at = |old, new| LineRef { old, new };
        let pick = Pick {
            start: at(None, Some(3)),
            end: at(Some(5), Some(6)),
        };
        // The "+" of the left half names the same line.
        assert!(pick.covers(at(Some(4), Some(5))));
        assert!(!pick.covers(at(Some(4), None)));
        assert!(!pick.covers(at(Some(6), Some(7))));
    }
}
