//! The rows of a pull request's diff: the rows of the diff itself and the cards between them.

use std::collections::HashMap;

use mkrew_core::settings::DiffMode;
use mkrew_protocol::{DiffSide, LineRef, PrAnchor, PrDraft, PrThread};
use ulid::Ulid;

use crate::git_view::{DiffRow, Shown, SplitRow};

/// A card under a line of the diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    Thread(String),
    Draft(Ulid),
    /// The field of a new comment.
    Compose,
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

/// Whether a comment at `anchor` belongs to the diff of the file `path`.
pub fn on_path(anchor: &PrAnchor, path: &str) -> bool {
    anchor.new_path == path || anchor.old_path == path
}

/// The rows of the diff with the cards of `path` under their last lines.
pub fn layout(
    shown: &Shown,
    mode: DiffMode,
    path: &str,
    threads: &[PrThread],
    drafts: &[PrDraft],
    compose: Option<LineRef>,
) -> Vec<Row> {
    let place = |end: LineRef| row_of(shown, end).and_then(|row| list_row(shown, mode, row));
    let mut top = Vec::new();
    let mut under: HashMap<usize, Vec<Inline>> = HashMap::new();
    let mut put = |card: Inline, at: Option<usize>| match at {
        Some(at) => under.entry(at).or_default().push(card),
        None => top.push(Row::Outdated(card)),
    };
    for thread in threads {
        if let Some(anchor) = thread.anchor.as_ref().filter(|a| on_path(a, path)) {
            let at = place(anchor.end).filter(|_| !thread.outdated);
            put(Inline::Thread(thread.id.clone()), at);
        }
    }
    for draft in drafts {
        if let Some(anchor) = draft.anchor.as_ref().filter(|a| on_path(a, path)) {
            let at = place(anchor.end).filter(|_| !draft.outdated);
            put(Inline::Draft(draft.id), at);
        }
    }
    if let Some(line) = compose {
        put(Inline::Compose, place(line));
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
            let rows = layout(&shown, mode, "a.rs", &threads, &[], Some(new(4)));
            let cards: Vec<&Row> = (rows.iter())
                .filter(|r| !matches!(r, Row::Diff(_)))
                .collect();
            assert_eq!(
                cards,
                [
                    &Row::Inline(Inline::Thread("t2".into())),
                    &Row::Inline(Inline::Thread("t1".into())),
                    &Row::Inline(Inline::Compose)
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
            "a.rs",
            std::slice::from_ref(&gone),
            &[],
            None,
        );
        assert_eq!(rows[0], Row::Outdated(Inline::Thread("gone".into())));
        gone.outdated = true;
        gone.anchor.as_mut().unwrap().end = new(2);
        let rows = layout(&shown(), DiffMode::Unified, "a.rs", &[gone], &[], None);
        assert_eq!(rows[0], Row::Outdated(Inline::Thread("gone".into())));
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
        let rows = layout(&shown(), DiffMode::Unified, "a.rs", &threads, &[], None);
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
}
