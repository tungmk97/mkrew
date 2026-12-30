//! The rows the Files editor draws (SPEC §12A, ADR 0148): a line wider than the pane is cut
//! into several rows of the same height, so the editor stays a `uniform_list`. The text itself
//! never changes. Pure and tested headlessly.

use std::ops::Range;

use crate::editor::{self, Pos};
use crate::highlight::TAB;

/// One drawn row: bytes `range` of line `line`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub line: usize,
    pub range: Range<usize>,
}

/// Every row of a text, in order. Never empty for a non-empty list of lines.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Rows(Vec<Row>);

impl Rows {
    /// `lines` cut at `cols` screen cells, after a blank where there is one; `None` cuts
    /// nothing. Blanks at a cut stay on the row they end, past its edge if need be.
    pub fn new(lines: &[String], cols: Option<usize>) -> Rows {
        let mut rows = Vec::with_capacity(lines.len());
        for (line, text) in lines.iter().enumerate() {
            let mut start = 0;
            // A char is at least one byte: a short line without tabs fits.
            if let Some(cols) = cols.filter(|cols| text.len() > *cols || text.contains('\t')) {
                let cols = cols.max(1);
                // Cells from `start`; the last place to cut, and the cells up to it.
                let (mut cells, mut cut) = (0, None);
                for (at, c) in text.char_indices() {
                    let width = if c == '\t' { TAB.len() } else { 1 };
                    let blank = c == ' ' || c == '\t';
                    if cells + width > cols && !blank && at > start {
                        let (end, before) = cut.take().unwrap_or((at, cells));
                        rows.push(Row {
                            line,
                            range: start..end,
                        });
                        start = end;
                        cells -= before;
                    }
                    cells += width;
                    if blank {
                        cut = Some((at + c.len_utf8(), cells));
                    }
                }
            }
            rows.push(Row {
                line,
                range: start..text.len(),
            });
        }
        Rows(rows)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, row: usize) -> Option<&Row> {
        self.0.get(row)
    }

    /// The row that shows `pos`; a place where a line is cut is the start of the lower row.
    pub fn row_of(&self, pos: Pos) -> usize {
        self.0
            .partition_point(|row| (row.line, row.range.start) <= (pos.line, pos.col))
            .saturating_sub(1)
    }

    /// Whether `row` is the last one of its line.
    pub fn ends_line(&self, row: usize) -> bool {
        match (self.0.get(row), self.0.get(row + 1)) {
            (Some(this), Some(next)) => this.line != next.line,
            _ => true,
        }
    }

    /// The place nearest to screen cell `cells` of `row` (clamped to the last row). It stays on
    /// that row: the end of a cut row belongs to the row below.
    pub fn pos_at(&self, lines: &[String], row: usize, cells: usize) -> Option<Pos> {
        let index = row.min(self.0.len().checked_sub(1)?);
        let row = self.0.get(index)?;
        let text = lines.get(row.line)?.get(row.range.clone())?;
        let mut col = editor::byte_for_display_col(text, cells);
        if col == text.len() && !self.ends_line(index) {
            col = text.char_indices().next_back().map_or(0, |(at, _)| at);
        }
        Some(Pos::new(row.line, row.range.start + col))
    }

    /// The screen cells of `row` inside `selection` (one past the text for a selected break).
    pub fn selected(
        &self,
        lines: &[String],
        row: usize,
        selection: &Range<Pos>,
    ) -> Option<Range<usize>> {
        let at = self.0.get(row)?;
        let line = lines.get(at.line)?;
        let cells = editor::selected_cells(line, at.line, selection)?;
        let from = editor::display_col(line, at.range.start);
        let to = if self.ends_line(row) {
            usize::MAX
        } else {
            editor::display_col(line, at.range.end)
        };
        let (start, end) = (cells.start.max(from), cells.end.min(to));
        (start < end).then(|| start - from..end - from)
    }
}

/// The part of `ranges` (sorted) inside `window`, counted from its start.
pub fn clip<T: Copy>(
    ranges: &[(Range<usize>, T)],
    window: &Range<usize>,
) -> Vec<(Range<usize>, T)> {
    ranges
        .iter()
        .filter_map(|(range, value)| {
            let (start, end) = (range.start.max(window.start), range.end.min(window.end));
            (start < end).then(|| (start - window.start..end - window.start, *value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.split('\n').map(str::to_owned).collect()
    }

    fn cut(text: &str, cols: usize) -> Vec<String> {
        let lines = lines(text);
        (Rows::new(&lines, Some(cols)).0.iter())
            .map(|row| lines[row.line][row.range.clone()].to_owned())
            .collect()
    }

    #[test]
    fn long_lines_are_cut_after_a_blank_and_long_words_anywhere() {
        assert_eq!(cut("one two three", 8), ["one two ", "three"]);
        assert_eq!(cut("abcdefgh", 3), ["abc", "def", "gh"]);
        assert_eq!(cut("ab cdefgh", 4), ["ab ", "cdef", "gh"]);
        assert_eq!(cut("abcd", 4), ["abcd"], "exactly as wide as the pane");
        assert_eq!(cut("abcd  ef", 4), ["abcd  ", "ef"], "blanks hang");
        assert_eq!(cut("a\n\nb", 4), ["a", "", "b"], "empty lines keep a row");
        assert_eq!(cut("\tab cd", 6), ["\tab ", "cd"], "a tab is four cells");
        assert_eq!(cut("Tiếng Việt có", 11), ["Tiếng Việt ", "có"]);
        assert_eq!(cut("abc", 0), ["a", "b", "c"]);
    }

    #[test]
    fn no_width_cuts_nothing() {
        let lines = lines("a long line of text\nb");
        assert_eq!(Rows::new(&lines, None).len(), 2);
    }

    #[test]
    fn places_map_to_rows_and_back() {
        let lines = lines("one two three\nend");
        let rows = Rows::new(&lines, Some(8));
        assert_eq!(rows.row_of(Pos::new(0, 7)), 0);
        assert_eq!(rows.row_of(Pos::new(0, 8)), 1, "a cut starts the lower row");
        assert_eq!(rows.row_of(Pos::new(0, 13)), 1);
        assert_eq!(rows.row_of(Pos::new(1, 0)), 2);
        assert_eq!(rows.pos_at(&lines, 1, 2), Some(Pos::new(0, 10)));
        assert_eq!(rows.pos_at(&lines, 0, 99), Some(Pos::new(0, 7)));
        assert_eq!(rows.pos_at(&lines, 1, 99), Some(Pos::new(0, 13)));
        assert_eq!(rows.pos_at(&lines, 99, 99), Some(Pos::new(1, 3)));
    }

    #[test]
    fn a_selection_is_cut_with_its_line() {
        let lines = lines("one two three\nend");
        let rows = Rows::new(&lines, Some(8));
        let selection = Pos::new(0, 4)..Pos::new(1, 1);
        assert_eq!(rows.selected(&lines, 0, &selection), Some(4..8));
        assert_eq!(rows.selected(&lines, 1, &selection), Some(0..6));
        assert_eq!(rows.selected(&lines, 2, &selection), Some(0..1));
        let below = Pos::new(0, 9)..Pos::new(0, 10);
        assert_eq!(rows.selected(&lines, 0, &below), None);
    }

    #[test]
    fn colors_are_cut_with_the_row() {
        let spans = [(0..3, 'a'), (6..12, 'b')];
        assert_eq!(clip(&spans, &(2..8)), [(0..1, 'a'), (4..6, 'b')]);
    }
}
