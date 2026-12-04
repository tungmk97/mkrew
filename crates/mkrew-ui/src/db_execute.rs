//! Pure helpers of the Database pane's Execute area (SPEC §20N): which text runs, the log, the rows shown, SQL tab titles.

use std::ops::Range;

use mkrew_core::db::statement_at;
use mkrew_protocol::{Cell, DbOutcome, DbQueryReply};

use crate::db_grid::{clip, count_text};
use crate::db_view::{DbPane, SqlTab, cell_chars};
use crate::editor::Pos;

/// What a double click on a result cell says: the results are a read-only view of a statement.
pub const RESULT_READ_ONLY: &str = "Query results are read only";

/// The byte offset of `pos` in `lines.join("\n")`; a position past its line or past the text is the end.
pub fn offset_of(lines: &[String], pos: Pos) -> usize {
    let total = lines.iter().map(String::len).sum::<usize>() + lines.len().saturating_sub(1);
    let before: usize = lines.iter().take(pos.line).map(|line| line.len() + 1).sum();
    let col = lines
        .get(pos.line)
        .map_or(0, |line| pos.col.min(line.len()));
    (before + col).min(total)
}

/// The text one Execute sends and the editor line it starts on (1-based), so a failing statement's
/// line can be reported in editor lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub sql: String,
    pub first_line: u32,
}

/// What Execute (`line_only` false) or Execute line sends. `text` is the editor's lines joined with
/// `\n`; `selection` and `caret` are byte offsets in it. A non-empty selection wins in both modes;
/// else Execute line sends the statement holding the caret and Execute sends everything.
/// `None`: nothing but blanks.
pub fn sql_to_run(
    text: &str,
    selection: Option<Range<usize>>,
    caret: usize,
    line_only: bool,
) -> Option<Run> {
    let range = match selection.filter(|range| range.start < range.end) {
        Some(range) => range,
        None if line_only => statement_at(text, caret.min(text.len()))?.range,
        None => 0..text.len(),
    };
    let slice = text.get(range.clone())?;
    let sql = slice.trim();
    if sql.is_empty() {
        return None;
    }
    // `trim_start` only removes whole chars, so `start` is on a char boundary.
    let start = range.start + (slice.len() - slice.trim_start().len());
    let first_line = 1 + text.get(..start)?.matches('\n').count();
    Some(Run {
        sql: sql.to_owned(),
        first_line: u32::try_from(first_line).unwrap_or(u32::MAX),
    })
}

/// The log strip: a left bar in success (`ok`), danger or, for a neutral note, muted color, and its lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Log {
    pub ok: bool,
    /// Not an outcome of the SQL (the user pressed Stop): the bar is muted.
    pub neutral: bool,
    pub lines: Vec<String>,
}

impl Log {
    /// A request that failed as a whole (connection lost).
    pub fn failed(message: &str) -> Log {
        Log {
            ok: false,
            neutral: false,
            lines: vec![message.to_owned()],
        }
    }

    /// The user stopped the run.
    pub fn stopped() -> Log {
        Log {
            ok: true,
            neutral: true,
            lines: vec!["Stopped.".to_owned()],
        }
    }
}

/// `1 row`, `8 rows`, `10,000 rows`.
pub fn rows_label(n: u64) -> String {
    if n == 1 {
        "1 row".to_owned()
    } else {
        format!("{} rows", count_text(n))
    }
}

/// The first line of `sql`, cut to 80 characters.
fn head(sql: &str) -> String {
    clip(sql.lines().next().unwrap_or(""), 80)
}

/// The log of a reply. The first line is `Execution finished without errors.` or the error;
/// then one line per statement: `Result: N rows returned in Mms`, `N rows affected in Mms`, or for
/// the failing one `At line L:` and its head. `first_line`: the editor line the sent text began on.
/// A statement the reply's byte budget cut says so (`showing first N rows`, or `rows not sent`).
pub fn log(reply: &DbQueryReply, first_line: u32) -> Log {
    let failed = reply
        .statements
        .iter()
        .find_map(|statement| match &statement.outcome {
            DbOutcome::Error(message) => Some(message.as_str()),
            _ => None,
        });
    let mut lines = vec![failed.map_or_else(
        || "Execution finished without errors.".to_owned(),
        str::to_owned,
    )];
    for statement in &reply.statements {
        match &statement.outcome {
            // The reply's shared byte budget was spent before this statement: no row came.
            DbOutcome::Rows {
                rows,
                truncated: true,
                ..
            } if rows.is_empty() => lines.push(format!(
                "Result: rows not sent (reply size limit) in {}ms",
                statement.millis
            )),
            DbOutcome::Rows {
                rows, truncated, ..
            } => {
                let mut line = format!(
                    "Result: {} returned in {}ms",
                    rows_label(rows.len() as u64),
                    statement.millis
                );
                if *truncated {
                    line.push_str(&format!(", {}", truncated_note(rows.len())));
                }
                lines.push(line);
            }
            DbOutcome::Affected(count) => lines.push(format!(
                "{} affected in {}ms",
                rows_label(*count),
                statement.millis
            )),
            DbOutcome::Error(_) => {
                lines.push(format!(
                    "At line {}:",
                    statement.line + first_line.saturating_sub(1)
                ));
                lines.push(head(&statement.sql));
            }
        }
    }
    Log {
        ok: failed.is_none(),
        neutral: false,
        lines,
    }
}

/// `Results`, or `Results · 8 rows` once a result is shown.
pub fn results_title(count: Option<usize>) -> String {
    match count {
        None => "Results".to_owned(),
        Some(count) => format!("Results · {}", rows_label(count as u64)),
    }
}

/// `showing first 10,000 rows`.
pub fn truncated_note(shown: usize) -> String {
    format!("showing first {} rows", count_text(shown as u64))
}

/// The rows the results grid draws.
#[derive(Debug, Clone, Copy)]
pub struct ShownRows<'a> {
    pub columns: &'a [String],
    pub rows: &'a [Vec<Cell>],
    pub truncated: bool,
}

/// The last statement of `reply` that sent rows: what a later `UPDATE` or error leaves on screen.
/// A statement the reply's byte budget left without any row is skipped.
pub fn shown_rows(reply: &DbQueryReply) -> Option<ShownRows<'_>> {
    reply
        .statements
        .iter()
        .rev()
        .find_map(|statement| match &statement.outcome {
            DbOutcome::Rows {
                rows, truncated, ..
            } if rows.is_empty() && *truncated => None,
            DbOutcome::Rows {
                columns,
                rows,
                truncated,
            } => Some(ShownRows {
                columns,
                rows,
                truncated: *truncated,
            }),
            _ => None,
        })
}

/// Rows of a result that decide a column's width.
const WIDTH_SAMPLE: usize = 100;

/// Characters per result column: the header or the widest of the first rows, from 4 to `max_chars`.
pub fn result_widths(columns: &[String], rows: &[Vec<Cell>], max_chars: usize) -> Vec<usize> {
    (columns.iter().enumerate())
        .map(|(col, name)| {
            let widest = (rows.iter().take(WIDTH_SAMPLE))
                .filter_map(|row| row.get(col))
                .map(|cell| cell_chars(cell, max_chars))
                .max()
                .unwrap_or(0);
            name.chars().count().max(widest).clamp(4, max_chars)
        })
        .collect()
}

/// The number of the next tab (`SQL n`): one above the highest `SQL k` among `titles`.
pub fn next_tab_number(titles: &[&str]) -> usize {
    let highest = (titles.iter())
        .filter_map(|title| title.strip_prefix("SQL ")?.parse::<usize>().ok())
        .max()
        .unwrap_or(0);
    highest + 1
}

/// Per column, whether the first rows hold numbers (and NULLs) only: its header sits right.
pub fn number_columns(columns: usize, rows: &[Vec<Cell>]) -> Vec<bool> {
    (0..columns)
        .map(|col| {
            let mut cells = (rows.iter().take(WIDTH_SAMPLE))
                .filter_map(|row| row.get(col))
                .filter(|cell| !matches!(cell, Cell::Null))
                .peekable();
            cells.peek().is_some() && cells.all(|cell| matches!(cell, Cell::Number(_)))
        })
        .collect()
}

fn fresh_tab(pane: &DbPane) -> SqlTab {
    let titles: Vec<&str> = pane.tabs.iter().map(|tab| tab.title.as_str()).collect();
    SqlTab::numbered(next_tab_number(&titles))
}

/// A new empty tab, shown.
pub fn add_tab(pane: &mut DbPane) {
    let tab = fresh_tab(pane);
    pane.tabs.push(tab);
    pane.current = pane.tabs.len() - 1;
}

/// Closes tab `index`. The last tab never goes: an empty one takes its place.
pub fn close_tab(pane: &mut DbPane, index: usize) {
    if index >= pane.tabs.len() {
        return;
    }
    pane.tabs.remove(index);
    if pane.tabs.is_empty() {
        let tab = fresh_tab(pane);
        pane.tabs.push(tab);
        pane.current = 0;
        return;
    }
    if index < pane.current {
        pane.current -= 1;
    }
    pane.current = pane.current.min(pane.tabs.len() - 1);
}

/// Shows tab `index`. `false`: no such tab, or it is shown already.
pub fn select_tab(pane: &mut DbPane, index: usize) -> bool {
    if index >= pane.tabs.len() || index == pane.current {
        return false;
    }
    pane.current = index;
    true
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::{Cell, DbOutcome, DbPaneState, DbQueryReply, DbSqlTab, DbStatement};
    use ulid::Ulid;

    use super::*;
    use crate::db_view::DbPane;
    use crate::editor::Pos;

    fn statement(line: u32, sql: &str, millis: u64, outcome: DbOutcome) -> DbStatement {
        DbStatement {
            line,
            sql: sql.into(),
            millis,
            outcome,
        }
    }

    fn rows(n: usize) -> DbOutcome {
        DbOutcome::Rows {
            columns: vec!["a".into()],
            rows: (0..n).map(|i| vec![Cell::Number(i.to_string())]).collect(),
            truncated: false,
        }
    }

    fn pane_with_tabs(titles: &[&str], current: usize) -> DbPane {
        let tabs = titles
            .iter()
            .map(|title| DbSqlTab {
                title: (*title).into(),
                sql: format!("select '{title}'"),
            })
            .collect();
        DbPane::new(
            Ulid::new(),
            DbPaneState {
                tabs,
                current,
                ..DbPaneState::default()
            },
        )
    }

    fn titles(pane: &DbPane) -> Vec<&str> {
        pane.tabs.iter().map(|tab| tab.title.as_str()).collect()
    }

    #[test]
    fn a_new_tab_is_numbered_after_the_highest_sql_n() {
        assert_eq!(next_tab_number(&[]), 1);
        assert_eq!(next_tab_number(&["SQL 1", "SQL 2"]), 3);
        // A closed tab leaves a gap: the number is not reused under a higher one.
        assert_eq!(next_tab_number(&["SQL 2"]), 3);
        // A title the user typed is not a number.
        assert_eq!(next_tab_number(&["Report", "SQL x"]), 1);
    }

    #[test]
    fn tabs_add_select_and_close_keep_the_current_one_sensible() {
        let mut pane = pane_with_tabs(&["SQL 1", "SQL 2"], 0);
        add_tab(&mut pane);
        assert_eq!(titles(&pane), ["SQL 1", "SQL 2", "SQL 3"]);
        assert_eq!(pane.current, 2);
        assert_eq!(pane.tabs[2].editor.text(), "", "a new tab is empty");

        assert!(select_tab(&mut pane, 0));
        assert!(!select_tab(&mut pane, 0), "already shown");
        assert!(!select_tab(&mut pane, 9), "no such tab");

        // Closing a tab before the current one keeps the same tab current.
        pane.current = 2;
        close_tab(&mut pane, 0);
        assert_eq!(titles(&pane), ["SQL 2", "SQL 3"]);
        assert_eq!(pane.current, 1);
        // Closing the current last tab shows the one before it.
        close_tab(&mut pane, 1);
        assert_eq!((titles(&pane), pane.current), (vec!["SQL 2"], 0));
        // The last tab never goes: a fresh empty one takes its place.
        close_tab(&mut pane, 0);
        assert_eq!(titles(&pane), ["SQL 1"]);
        assert_eq!(pane.tabs[0].editor.text(), "");
        assert_eq!(pane.current, 0);
        close_tab(&mut pane, 7);
        assert_eq!(pane.tabs.len(), 1);
    }

    #[test]
    fn the_log_says_what_ran_and_how_long() {
        let reply = DbQueryReply {
            statements: vec![statement(1, "select 1", 0, rows(8))],
        };
        let log = log(&reply, 1);
        assert!(log.ok);
        assert_eq!(
            log.lines,
            [
                "Execution finished without errors.",
                "Result: 8 rows returned in 0ms"
            ]
        );

        let single = DbQueryReply {
            statements: vec![
                statement(1, "select 1", 2, rows(1)),
                statement(2, "update t set a = 1", 4, DbOutcome::Affected(1)),
                statement(3, "update t set a = 2", 5, DbOutcome::Affected(3)),
            ],
        };
        assert_eq!(
            self::log(&single, 1).lines[1..],
            [
                "Result: 1 row returned in 2ms",
                "1 row affected in 4ms",
                "3 rows affected in 5ms"
            ]
        );
    }

    #[test]
    fn a_failed_statement_names_its_editor_line_and_head() {
        let reply = DbQueryReply {
            statements: vec![
                statement(1, "update t set a = 1", 1, DbOutcome::Affected(2)),
                statement(
                    3,
                    "select * from x\nwhere 1",
                    0,
                    DbOutcome::Error("no such table: x".into()),
                ),
            ],
        };
        // The text that ran began on editor line 5, so statement line 3 is editor line 7.
        let log = log(&reply, 5);
        assert!(!log.ok);
        assert_eq!(
            log.lines,
            [
                "no such table: x",
                "2 rows affected in 1ms",
                "At line 7:",
                "select * from x"
            ]
        );
        // A long first line is cut.
        let long = DbQueryReply {
            statements: vec![statement(
                1,
                &"x".repeat(300),
                0,
                DbOutcome::Error("bad".into()),
            )],
        };
        let head = &self::log(&long, 1).lines[2];
        assert!(head.ends_with('…') && head.chars().count() <= 81, "{head}");
        assert_eq!(Log::failed("cancelled").lines, ["cancelled"]);
        assert!(!Log::failed("cancelled").ok);
    }

    #[test]
    fn the_results_show_the_last_statement_that_has_rows() {
        let reply = |statements| DbQueryReply { statements };
        let both = reply(vec![
            statement(1, "select 1", 0, rows(1)),
            statement(2, "select 2", 0, rows(3)),
        ]);
        assert_eq!(shown_rows(&both).unwrap().rows.len(), 3);
        // Rows from before a later statement that only counts or fails stay on screen.
        let after = reply(vec![
            statement(1, "select 1", 0, rows(2)),
            statement(2, "update t set a = 1", 0, DbOutcome::Affected(1)),
            statement(3, "oops", 0, DbOutcome::Error("bad".into())),
        ]);
        assert_eq!(shown_rows(&after).unwrap().rows.len(), 2);
        let none = reply(vec![statement(
            1,
            "update t set a = 1",
            0,
            DbOutcome::Affected(1),
        )]);
        assert!(shown_rows(&none).is_none());
        assert!(shown_rows(&reply(vec![])).is_none());
    }

    #[test]
    fn a_statement_the_byte_budget_left_without_rows_hides_nothing() {
        let starved = DbOutcome::Rows {
            columns: vec!["n".into()],
            rows: vec![],
            truncated: true,
        };
        let reply = DbQueryReply {
            statements: vec![
                statement(1, "select * from big", 3, rows(2)),
                statement(2, "select count(*) from t", 4, starved),
            ],
        };
        assert_eq!(shown_rows(&reply).unwrap().rows.len(), 2);
        assert_eq!(
            log(&reply, 1).lines[1..],
            [
                "Result: 2 rows returned in 3ms",
                "Result: rows not sent (reply size limit) in 4ms"
            ]
        );
        // Cut but with rows: still shown, with its note.
        let cut = DbQueryReply {
            statements: vec![statement(
                1,
                "select 1",
                1,
                DbOutcome::Rows {
                    columns: vec!["a".into()],
                    rows: vec![vec![Cell::Number("1".into())]],
                    truncated: true,
                },
            )],
        };
        assert!(shown_rows(&cut).unwrap().truncated);
        assert_eq!(
            log(&cut, 1).lines[1],
            "Result: 1 row returned in 1ms, showing first 1 rows"
        );
    }

    #[test]
    fn a_column_of_numbers_is_right_aligned_and_a_stopped_run_is_not_an_error() {
        let table = vec![
            vec![Cell::Number("1".into()), Cell::Text("a".into()), Cell::Null],
            vec![Cell::Null, Cell::Number("2".into()), Cell::Null],
        ];
        assert_eq!(number_columns(3, &table), [true, false, false]);
        assert_eq!(number_columns(1, &[]), [false]);
        assert!(Log::stopped().ok && Log::stopped().neutral);
        assert_eq!(Log::stopped().lines, ["Stopped."]);
    }

    #[test]
    fn the_results_header_counts_rows_and_says_when_it_is_cut() {
        assert_eq!(results_title(None), "Results");
        assert_eq!(results_title(Some(0)), "Results · 0 rows");
        assert_eq!(results_title(Some(1)), "Results · 1 row");
        assert_eq!(results_title(Some(10_000)), "Results · 10,000 rows");
        assert_eq!(truncated_note(10_000), "showing first 10,000 rows");
        assert_eq!(rows_label(1), "1 row");
    }

    #[test]
    fn a_caret_position_becomes_a_byte_offset_of_the_joined_text() {
        let lines = ["ab".to_owned(), "cde".to_owned()];
        assert_eq!(offset_of(&lines, Pos { line: 0, col: 2 }), 2);
        assert_eq!(offset_of(&lines, Pos { line: 1, col: 0 }), 3);
        assert_eq!(offset_of(&lines, Pos { line: 1, col: 2 }), 5);
        // Past the line or the text: the end of the text.
        assert_eq!(offset_of(&lines, Pos { line: 1, col: 99 }), 6);
        assert_eq!(offset_of(&lines, Pos { line: 5, col: 0 }), 6);
        assert_eq!(lines.join("\n").len(), 6);
    }

    #[test]
    fn execute_runs_the_editor_the_selection_or_the_statement_at_the_caret() {
        let text = "select 1;\nselect 2;\n\nselect 3;";
        let at = |needle: &str| text.find(needle).unwrap();

        let all = sql_to_run(text, None, 0, false).unwrap();
        assert_eq!((all.sql.as_str(), all.first_line), (text, 1));

        let second = sql_to_run(text, None, at("select 2") + 3, true).unwrap();
        assert_eq!(second.sql.trim_end_matches(';'), "select 2");
        assert_eq!(second.first_line, 2);
        let third = sql_to_run(text, None, at("select 3"), true).unwrap();
        assert_eq!(third.sql.trim_end_matches(';'), "select 3");
        assert_eq!(third.first_line, 4, "the blank line counts");

        // A selection wins, in both modes.
        let start = at("select 2");
        let picked = sql_to_run(text, Some(start..start + 8), 0, true).unwrap();
        assert_eq!((picked.sql.as_str(), picked.first_line), ("select 2", 2));
        let picked = sql_to_run(text, Some(start..start + 8), 0, false).unwrap();
        assert_eq!(picked.sql, "select 2");
        // An empty selection is none.
        assert_eq!(sql_to_run(text, Some(3..3), 0, false).unwrap().sql, text);

        // Blank lines before the statement count as editor lines.
        let lead = sql_to_run("\n\nselect 1", None, 0, false).unwrap();
        assert_eq!((lead.sql.as_str(), lead.first_line), ("select 1", 3));
        assert!(sql_to_run("  \n ", None, 0, false).is_none());
        assert!(sql_to_run("  \n ", None, 2, true).is_none());
    }

    #[test]
    fn result_columns_fit_their_header_and_their_first_rows() {
        let columns = ["id".to_owned(), "name".to_owned(), "b".to_owned()];
        let table = vec![
            vec![
                Cell::Number("1".into()),
                Cell::Text("Alexander".into()),
                Cell::Blob(12),
            ],
            vec![
                Cell::Number("22".into()),
                Cell::Text("Bo".into()),
                Cell::Null,
            ],
        ];
        // At least 4; the longest of header and cells; a blob counts its label (`<blob 12 B>`).
        assert_eq!(result_widths(&columns, &table, 40), [4, 9, 11]);
        assert_eq!(result_widths(&columns, &table, 6), [4, 6, 6]);
        assert_eq!(result_widths(&columns, &[], 40), [4, 4, 4]);
    }
}
