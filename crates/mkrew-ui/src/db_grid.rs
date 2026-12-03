//! Pure helpers of the Database pane's header, Browse grid and footer (SPEC §20N).

use gpui::Keystroke;
use mkrew_protocol::{
    Cell, DB_PAGE_ROWS, DbColumn, DbConnection, DbKind, DbSecret, DbSort, DbTable, DbTableRef,
    ErrorCode,
};

use crate::db_view::{CellAt, ConnState, DbPane, Focus, Load, cell_label};
use crate::task_dialog::{DialogKey, dialog_key};
use crate::theme;
use crate::tsp_picker::group_thousands;

/// Rows in one page, as the offsets are counted.
const PAGE: u64 = DB_PAGE_ROWS as u64;

/// Only this many characters of a cell are drawn (the row is one line high).
const CELL_CHARS_MAX: usize = 256;

/// The header's muted prefix (`host:port/` or the SQLite file's folder) and the database or file name.
pub fn prefix_label(connection: &DbConnection) -> (String, String) {
    match connection.kind {
        DbKind::Sqlite => match connection.path.as_deref().filter(|path| !path.is_empty()) {
            // `/` and `\` are one byte, so the cut is on a char boundary.
            Some(path) => match path.rfind(['/', '\\']) {
                Some(at) => (path[..=at].to_owned(), path[at + 1..].to_owned()),
                None => (String::new(), path.to_owned()),
            },
            None => (String::new(), connection.name.clone()),
        },
        DbKind::Postgres => {
            // A whole URL from an env var leaves no host or database fields to show.
            if connection.secret == DbSecret::EnvUrl {
                return (String::new(), connection.name.clone());
            }
            let host = connection
                .host
                .as_deref()
                .filter(|host| !host.is_empty())
                .unwrap_or("localhost");
            let name = connection
                .database
                .as_deref()
                .filter(|database| !database.is_empty())
                .unwrap_or(&connection.name);
            (
                format!("{host}:{}/", connection.port.unwrap_or(5432)),
                name.to_owned(),
            )
        }
    }
}

/// `schema.name`, or the name alone.
pub fn table_label(table: &DbTableRef) -> String {
    match table.schema.as_deref() {
        Some(schema) if !schema.is_empty() => format!("{schema}.{}", table.name),
        _ => table.name.clone(),
    }
}

/// `12480` as `12,480`.
pub fn count_text(n: u64) -> String {
    group_thousands(i64::try_from(n).unwrap_or(i64::MAX))
}

/// The footer's `1 - 500 of 12,480`. `total` is `None` when the count timed out
/// (PostgreSQL): `of many`, unless the page is short, which means it is the end.
pub fn footer_label(offset: u64, shown: usize, total: Option<u64>, truncated: bool) -> String {
    let last = offset + shown as u64;
    let total = match total {
        Some(total) => Some(total),
        None if !truncated && (shown as u64) < PAGE => Some(last),
        None => None,
    };
    let of = total.map_or_else(|| "many".to_owned(), count_text);
    if shown == 0 {
        return format!("0 of {of}");
    }
    format!("{} - {} of {of}", count_text(offset + 1), count_text(last))
}

/// Which paging buttons can act.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paging {
    pub first: bool,
    pub prev: bool,
    pub next: bool,
    pub last: bool,
}

/// The buttons that can act on the page at `offset` showing `shown` rows of `total`.
pub fn paging(offset: u64, shown: usize, total: Option<u64>, truncated: bool) -> Paging {
    let next = match total {
        Some(total) => offset + if truncated { shown as u64 } else { PAGE } < total,
        None => truncated || shown as u64 >= PAGE,
    };
    Paging {
        first: offset > 0,
        prev: offset > 0,
        next,
        last: next && total.is_some(),
    }
}

/// A footer button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jump {
    First,
    Prev,
    Next,
    Last,
}

/// The offset of the last page of `total` rows.
pub fn last_offset(total: u64) -> u64 {
    if total == 0 {
        0
    } else {
        (total - 1) / PAGE * PAGE
    }
}

/// Where `jump` goes from `offset` (the last page needs a known total).
pub fn jump_offset(
    jump: Jump,
    offset: u64,
    shown: usize,
    total: Option<u64>,
    truncated: bool,
) -> u64 {
    match jump {
        Jump::First => 0,
        Jump::Prev => offset.saturating_sub(PAGE),
        // A page cut by the reply size leaves rows out: the next page starts where it ended.
        Jump::Next if truncated => offset + shown as u64,
        Jump::Next => offset + PAGE,
        Jump::Last => total.map_or(offset, last_offset),
    }
}

/// The 1-based row "Go to row" `text` names (commas and spaces allowed), clamped to `total`.
pub fn row_number(text: &str, total: Option<u64>) -> Option<u64> {
    let digits: String = text.chars().filter(|c| !matches!(c, ',' | ' ')).collect();
    let row: u64 = digits.parse().ok().filter(|row| *row >= 1)?;
    Some(total.map_or(row, |total| row.min(total.max(1))))
}

/// "Go to row" `text` (1-based; commas and spaces allowed): the page offset and the row's
/// index in that page. A row past the end goes to the last one.
pub fn row_target(text: &str, total: Option<u64>) -> Option<(u64, usize)> {
    let row = row_number(text, total)?;
    Some(((row - 1) / PAGE * PAGE, ((row - 1) % PAGE) as usize))
}

/// The sort after a click on `column`'s header: ascending, descending, off; another column starts ascending.
pub fn next_sort(current: Option<&(String, DbSort)>, column: &str) -> Option<(String, DbSort)> {
    match current {
        Some((name, DbSort::Asc)) if name == column => Some((column.to_owned(), DbSort::Desc)),
        Some((name, DbSort::Desc)) if name == column => None,
        _ => Some((column.to_owned(), DbSort::Asc)),
    }
}

/// What a grid cell draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CellView {
    /// `NULL`, muted and italic.
    Null,
    Text(String),
    /// Right-aligned in the mono font.
    Number(String),
    /// `<blob 1.2 KB>`.
    Blob(String),
    /// The head of a long text with a trailing `…`.
    Long(String),
}

fn one_line(text: &str) -> String {
    (text.chars().take(CELL_CHARS_MAX))
        .map(|c| {
            if matches!(c, '\n' | '\r' | '\t') {
                ' '
            } else {
                c
            }
        })
        .collect()
}

/// How `cell` is drawn.
pub fn cell_view(cell: &Cell) -> CellView {
    match cell {
        Cell::Null => CellView::Null,
        Cell::Text(text) => CellView::Text(one_line(text)),
        Cell::Number(text) => CellView::Number(text.clone()),
        Cell::Blob(_) => CellView::Blob(cell_label(cell).into_owned()),
        Cell::Long(head) => CellView::Long(format!("{}…", one_line(head))),
    }
}

/// One arrow-key step of the grid selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
    Left,
    Right,
    RowStart,
    RowEnd,
}

/// The selection after `step` in a grid of `rows` x `cols`. With none, any step selects the
/// first cell; a selection left from a bigger page is pulled back inside first.
pub fn step_selection(at: Option<CellAt>, step: Step, rows: usize, cols: usize) -> Option<CellAt> {
    if rows == 0 || cols == 0 {
        return None;
    }
    let Some(at) = at else {
        return Some(CellAt { row: 0, col: 0 });
    };
    let (row, col) = (at.row.min(rows - 1), at.col.min(cols - 1));
    Some(match step {
        Step::Up => CellAt {
            row: row.saturating_sub(1),
            col,
        },
        Step::Down => CellAt {
            row: (row + 1).min(rows - 1),
            col,
        },
        Step::Left => CellAt {
            row,
            col: col.saturating_sub(1),
        },
        Step::Right => CellAt {
            row,
            col: (col + 1).min(cols - 1),
        },
        Step::RowStart => CellAt { row, col: 0 },
        Step::RowEnd => CellAt { row, col: cols - 1 },
    })
}

/// What a key does while the grid has the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridKey {
    Move(Step),
    PageUp,
    PageDown,
    /// Enter: edit the selected cell.
    Enter,
    /// Ctrl+C (Cmd+C): copy the selected cell.
    Copy,
}

/// The grid meaning of `keystroke`: Copy and plain navigation keys, so window shortcuts go on to the keymap.
pub fn grid_key(keystroke: &Keystroke) -> Option<GridKey> {
    if dialog_key(keystroke) == Some(DialogKey::Copy) {
        return Some(GridKey::Copy);
    }
    let m = keystroke.modifiers;
    if m.control || m.alt || m.platform || m.shift {
        return None;
    }
    Some(match keystroke.key.as_str() {
        "up" => GridKey::Move(Step::Up),
        "down" => GridKey::Move(Step::Down),
        "left" => GridKey::Move(Step::Left),
        "right" => GridKey::Move(Step::Right),
        "home" => GridKey::Move(Step::RowStart),
        "end" => GridKey::Move(Step::RowEnd),
        "pageup" => GridKey::PageUp,
        "pagedown" => GridKey::PageDown,
        "enter" => GridKey::Enter,
        _ => return None,
    })
}

/// The buttons of the Revert question.
pub const DISCARD_ANSWERS: [&str; 2] = ["Discard", "Cancel"];

/// `Discard 3 unsaved changes?`
pub fn discard_message(count: usize) -> String {
    if count == 1 {
        "Discard 1 unsaved change?".to_owned()
    } else {
        format!("Discard {count} unsaved changes?")
    }
}

/// The text Copy puts on the clipboard: `NULL` for NULL, a blob as its label, a long text as its head.
pub fn copy_text(cell: &Cell) -> String {
    match cell {
        Cell::Text(text) | Cell::Number(text) | Cell::Long(text) => text.clone(),
        Cell::Null | Cell::Blob(_) => cell_label(cell).into_owned(),
    }
}

/// `text` cut to `max` characters, with a trailing `…` when it was cut.
pub(crate) fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    text.chars().take(max).chain(std::iter::once('…')).collect()
}

/// The tooltip of a conflicting cell: the value the database holds now (`None`: the row is gone).
pub fn conflict_tip(current: &Option<Cell>) -> String {
    match current {
        Some(cell) => format!("Changed since loaded: now {}", clip(&copy_text(cell), 100)),
        None => "This row no longer exists.".to_owned(),
    }
}

/// Why the cell cannot be edited, or `None`. The first reason that applies wins.
pub fn read_only_reason(
    connection: &DbConnection,
    table: &DbTable,
    column: &DbColumn,
    cell: &Cell,
) -> Option<&'static str> {
    if connection.read_only {
        return Some("This connection is read-only.");
    }
    if table.view {
        return Some("Views cannot be edited.");
    }
    if !table.editable {
        return Some("This table has no key, so its rows cannot be told apart.");
    }
    match cell {
        Cell::Blob(_) => Some("Binary values cannot be edited."),
        _ if column.blob => Some("Binary values cannot be edited."),
        Cell::Long(_) => Some("Long text cannot be edited here."),
        Cell::Text(text) if text.contains(['\n', '\r']) => {
            Some("Multi-line text cannot be edited here.")
        }
        _ => None,
    }
}

/// The text the inline editor starts with.
pub fn edit_start_text(cell: &Cell) -> String {
    match cell {
        Cell::Null | Cell::Blob(_) => String::new(),
        other => copy_text(other),
    }
}

/// What Enter stages from the editor: `None` (nothing) when a NULL cell was opened and left
/// empty, so a stray Enter does not turn NULL into an empty string.
pub fn edit_text(was_null: bool, text: &str) -> Option<String> {
    (!(was_null && text.is_empty())).then(|| text.to_owned())
}

/// The position in `pane.pending` (the order the edits are written) of the edit on cell `at`.
pub fn pending_index(pane: &DbPane, at: CellAt) -> Option<usize> {
    let Load::Ready(page) = &pane.page else {
        return None;
    };
    let table = pane.table.as_ref()?;
    let row = page.rows.get(at.row)?;
    let column = page.columns.get(at.col)?;
    pane.pending
        .iter()
        .position(|(edit, _)| edit.table == *table && edit.column == *column && edit.key == row.key)
}

/// The pane state a failed load becomes. `cache_loaded`: `Shell.db_connections` has been
/// filled, so a connection missing from it is really gone.
pub fn conn_failure(
    code: Option<ErrorCode>,
    message: String,
    connection: Option<&DbConnection>,
    cache_loaded: bool,
) -> ConnState {
    match (code, connection) {
        (Some(ErrorCode::NotFound), None) if cache_loaded => ConnState::Removed,
        (Some(ErrorCode::NotFound), Some(connection)) if connection.secret == DbSecret::Keyring => {
            ConnState::NeedsPassword
        }
        _ => ConnState::Failed(message),
    }
}

/// Where Tab (or Shift+Tab) takes the keyboard from a Browse field: Global, then the column
/// filters left to right, then the grid.
pub fn tab_field(current: Focus, forward: bool, filters: usize) -> Focus {
    match (current, forward) {
        (Focus::Global, true) => {
            if filters > 0 {
                Focus::Filter(0)
            } else {
                Focus::Grid
            }
        }
        (Focus::Filter(at), true) => {
            if at + 1 < filters {
                Focus::Filter(at + 1)
            } else {
                Focus::Grid
            }
        }
        (Focus::Filter(0), false) => Focus::Global,
        (Focus::Filter(at), false) => Focus::Filter(at - 1),
        (other, _) => other,
    }
}

// The password field reuses Task 8's `db_connect::{mask, unmask_at}` (bullets with the caret
// where it is, and a click on the bullets mapped back to the real text).

/// Width of a column of `chars` mono characters, with its cell padding.
pub fn column_px(chars: usize, cell_width: f32) -> f32 {
    chars as f32 * cell_width + 2.0 * theme::DB_CELL_PAD
}

/// Width of the whole grid: the gutter and every column.
pub fn grid_width(widths: &[usize], cell_width: f32) -> f32 {
    theme::DB_GUTTER_WIDTH
        + widths
            .iter()
            .map(|chars| column_px(*chars, cell_width))
            .sum::<f32>()
}

// The table list and the open table enter the model only through `DbPane::set_tables` and
// `DbPane::select_table` (Task 8): they size the filter fields and restore saved filters.

/// Empties every filter field and the global one; the sort stays.
pub fn clear_filters(pane: &mut DbPane) {
    for filter in &mut pane.filters {
        filter.clear();
    }
    pane.global.clear();
}

/// Any filter text typed.
pub fn has_filters(pane: &DbPane) -> bool {
    !pane.global.as_str().trim().is_empty()
        || (pane.filters.iter()).any(|filter| !filter.as_str().trim().is_empty())
}

#[cfg(test)]
mod tests {
    use gpui::Keystroke;
    use mkrew_protocol::{
        Cell, DbColumn, DbConnection, DbKind, DbPage, DbPaneState, DbRow, DbSecret, DbSort, DbSsl,
        DbTable, DbTableRef, ErrorCode,
    };
    use ulid::Ulid;

    use super::*;
    use crate::db_view::{CellAt, ConnState, DbPane, Focus};

    fn connection(kind: DbKind) -> DbConnection {
        DbConnection {
            id: Ulid::new(),
            project_id: Ulid::new(),
            name: "shop".into(),
            kind,
            path: None,
            host: None,
            port: None,
            database: None,
            user: None,
            ssl: DbSsl::default(),
            read_only: false,
            secret: DbSecret::default(),
            env_file: None,
            env_key: None,
            has_password: false,
        }
    }

    fn table_ref(name: &str) -> DbTableRef {
        DbTableRef {
            schema: None,
            name: name.into(),
        }
    }

    fn table(name: &str, columns: &[&str]) -> DbTable {
        DbTable {
            table: table_ref(name),
            view: false,
            columns: columns
                .iter()
                .map(|column| DbColumn {
                    name: (*column).into(),
                    type_name: "TEXT".into(),
                    key: false,
                    foreign: false,
                    number: false,
                    blob: false,
                })
                .collect(),
            rowid: true,
            editable: true,
        }
    }

    fn key(keys: &str) -> Option<GridKey> {
        grid_key(&Keystroke::parse(keys).unwrap())
    }

    #[test]
    fn the_header_prefix_is_the_folder_or_host_and_the_name_is_the_file_or_database() {
        let mut sqlite = connection(DbKind::Sqlite);
        sqlite.path = Some("data/shop.db".into());
        assert_eq!(prefix_label(&sqlite), ("data/".into(), "shop.db".into()));
        sqlite.path = Some(r"C:\work\shop.db".into());
        assert_eq!(
            prefix_label(&sqlite),
            (r"C:\work\".into(), "shop.db".into())
        );
        sqlite.path = Some("shop.db".into());
        assert_eq!(prefix_label(&sqlite), (String::new(), "shop.db".into()));

        let mut pg = connection(DbKind::Postgres);
        pg.host = Some("db.local".into());
        pg.port = Some(5433);
        pg.database = Some("app".into());
        assert_eq!(prefix_label(&pg), ("db.local:5433/".into(), "app".into()));
        pg.port = None;
        assert_eq!(prefix_label(&pg).0, "db.local:5432/");
        // A URL from an env var hides host, port and database: only the connection's name shows.
        pg.secret = DbSecret::EnvUrl;
        assert_eq!(prefix_label(&pg), (String::new(), "shop".into()));
    }

    #[test]
    fn table_labels_carry_their_schema() {
        assert_eq!(table_label(&table_ref("orders")), "orders");
        let scoped = DbTableRef {
            schema: Some("sales".into()),
            name: "orders".into(),
        };
        assert_eq!(table_label(&scoped), "sales.orders");
    }

    #[test]
    fn the_footer_counts_rows_and_says_many_only_when_the_total_is_unknown() {
        assert_eq!(
            footer_label(0, 500, Some(12_480), false),
            "1 - 500 of 12,480"
        );
        assert_eq!(
            footer_label(500, 500, Some(12_480), false),
            "501 - 1,000 of 12,480"
        );
        assert_eq!(footer_label(0, 500, None, false), "1 - 500 of many");
        // A short page without a count is the end: the total is what is on screen.
        assert_eq!(
            footer_label(1000, 12, None, false),
            "1,001 - 1,012 of 1,012"
        );
        assert_eq!(footer_label(0, 0, Some(0), false), "0 of 0");
        assert_eq!(footer_label(0, 0, None, false), "0 of 0");
    }

    #[test]
    fn the_paging_buttons_follow_the_page_and_the_count() {
        let p = paging(0, 500, Some(1200), false);
        assert_eq!(
            (p.first, p.prev, p.next, p.last),
            (false, false, true, true)
        );
        let p = paging(500, 500, Some(1000), false);
        assert_eq!(
            (p.first, p.prev, p.next, p.last),
            (true, true, false, false)
        );
        // Without a count a full page may have a next one, but "last" is unknown.
        let p = paging(0, 500, None, false);
        assert_eq!((p.next, p.last), (true, false));
        assert!(!paging(0, 40, None, false).next);
    }

    #[test]
    fn jumps_land_on_page_starts() {
        assert_eq!(last_offset(0), 0);
        assert_eq!(last_offset(500), 0);
        assert_eq!(last_offset(501), 500);
        assert_eq!(last_offset(12_480), 12_000);
        assert_eq!(jump_offset(Jump::First, 1500, 500, Some(3000), false), 0);
        assert_eq!(jump_offset(Jump::Prev, 1500, 500, Some(3000), false), 1000);
        assert_eq!(jump_offset(Jump::Prev, 200, 500, Some(3000), false), 0);
        assert_eq!(jump_offset(Jump::Next, 1500, 500, Some(3000), false), 2000);
        assert_eq!(jump_offset(Jump::Last, 0, 500, Some(3000), false), 2500);
        assert_eq!(jump_offset(Jump::Last, 500, 500, None, false), 500);
    }

    #[test]
    fn a_page_cut_by_the_reply_size_continues_where_it_ended_and_is_never_the_end() {
        // 300 rows came, the reply stopped at its size limit.
        assert_eq!(jump_offset(Jump::Next, 500, 300, Some(3000), true), 800);
        assert_eq!(jump_offset(Jump::Prev, 800, 300, Some(3000), true), 300);
        assert!(paging(0, 300, None, true).next);
        assert!(paging(0, 300, Some(3000), true).next);
        assert!(!paging(2700, 300, Some(3000), true).next);
        assert_eq!(footer_label(0, 300, None, true), "1 - 300 of many");
    }

    #[test]
    fn go_to_row_numbers_ignore_separators_and_clamp() {
        assert_eq!(row_number(" 1,300 ", Some(1200)), Some(1200));
        assert_eq!(row_number("42", None), Some(42));
        assert_eq!(row_number("0", None), None);
    }

    #[test]
    fn go_to_row_finds_the_page_and_the_row_in_it() {
        assert_eq!(row_target("1", Some(1200)), Some((0, 0)));
        assert_eq!(row_target("501", Some(1200)), Some((500, 0)));
        assert_eq!(row_target(" 1,000 ", Some(1200)), Some((500, 499)));
        // Past the end goes to the last row.
        assert_eq!(row_target("9999", Some(1200)), Some((1000, 199)));
        assert_eq!(row_target("700", None), Some((500, 199)));
        for bad in ["", "0", "abc", "-3", "1.5"] {
            assert_eq!(row_target(bad, Some(1200)), None, "{bad:?}");
        }
    }

    #[test]
    fn a_header_click_cycles_ascending_descending_off_and_a_new_column_starts_ascending() {
        let asc = next_sort(None, "name");
        assert_eq!(asc, Some(("name".into(), DbSort::Asc)));
        let desc = next_sort(asc.as_ref(), "name");
        assert_eq!(desc, Some(("name".into(), DbSort::Desc)));
        assert_eq!(next_sort(desc.as_ref(), "name"), None);
        assert_eq!(
            next_sort(desc.as_ref(), "age"),
            Some(("age".into(), DbSort::Asc))
        );
    }

    #[test]
    fn cells_show_as_the_grid_draws_them() {
        assert_eq!(cell_view(&Cell::Null), CellView::Null);
        assert_eq!(
            cell_view(&Cell::Number("4.5".into())),
            CellView::Number("4.5".into())
        );
        // A line break would break the fixed row height.
        assert_eq!(
            cell_view(&Cell::Text("a\nb\r\nc\td".into())),
            CellView::Text("a b  c d".into())
        );
        assert_eq!(
            cell_view(&Cell::Blob(12)),
            CellView::Blob("<blob 12 B>".into())
        );
        assert_eq!(
            cell_view(&Cell::Long("abc".into())),
            CellView::Long("abc…".into())
        );
        // Only the start of a long text is drawn.
        let CellView::Text(head) = cell_view(&Cell::Text("x".repeat(5000))) else {
            panic!("text stays text");
        };
        assert!(head.chars().count() <= 256);
        assert_eq!(
            cell_view(&Cell::Blob(1229)),
            CellView::Blob("<blob 1.2 KB>".into())
        );
        assert_eq!(
            cell_view(&Cell::Blob(3 * 1024 * 1024)),
            CellView::Blob("<blob 3.0 MB>".into())
        );
    }

    #[test]
    fn the_selection_moves_inside_the_grid_and_stops_at_its_edges() {
        let at = |row, col| Some(CellAt { row, col });
        assert_eq!(step_selection(None, Step::Down, 3, 2), at(0, 0));
        assert_eq!(step_selection(at(0, 0), Step::Up, 3, 2), at(0, 0));
        assert_eq!(step_selection(at(2, 1), Step::Down, 3, 2), at(2, 1));
        assert_eq!(step_selection(at(1, 0), Step::Right, 3, 2), at(1, 1));
        assert_eq!(step_selection(at(1, 1), Step::Right, 3, 2), at(1, 1));
        assert_eq!(step_selection(at(1, 1), Step::RowStart, 3, 2), at(1, 0));
        assert_eq!(step_selection(at(1, 0), Step::RowEnd, 3, 2), at(1, 1));
        // A selection left over from a bigger page is pulled back inside.
        assert_eq!(step_selection(at(9, 9), Step::Left, 3, 2), at(2, 0));
        assert_eq!(step_selection(at(0, 0), Step::Down, 0, 2), None);
    }

    #[test]
    fn grid_keys_are_plain_navigation_only() {
        assert_eq!(key("down"), Some(GridKey::Move(Step::Down)));
        assert_eq!(key("home"), Some(GridKey::Move(Step::RowStart)));
        assert_eq!(key("pagedown"), Some(GridKey::PageDown));
        assert_eq!(key("pageup"), Some(GridKey::PageUp));
        // Window shortcuts and typing are not the grid's.
        assert_eq!(key("ctrl-down"), None);
        assert_eq!(key("shift-down"), None);
        assert_eq!(key("a"), None);
    }

    #[test]
    fn a_failed_load_becomes_the_state_the_user_can_act_on() {
        let mut keyring = connection(DbKind::Postgres);
        keyring.secret = DbSecret::Keyring;
        let state = |code, connection: Option<&DbConnection>, loaded| {
            conn_failure(code, "boom".into(), connection, loaded)
        };
        // The keyring entry is gone: ask for the password.
        assert!(matches!(
            state(Some(ErrorCode::NotFound), Some(&keyring), true),
            ConnState::NeedsPassword
        ));
        // An env var that is missing cannot be typed in: the error shows.
        let mut env = keyring.clone();
        env.secret = DbSecret::EnvPassword;
        assert!(matches!(
            state(Some(ErrorCode::NotFound), Some(&env), true),
            ConnState::Failed(message) if message == "boom"
        ));
        // The connection left the list: removed. An empty cache says nothing yet.
        assert!(matches!(
            state(Some(ErrorCode::NotFound), None, true),
            ConnState::Removed
        ));
        assert!(matches!(
            state(Some(ErrorCode::NotFound), None, false),
            ConnState::Failed(_)
        ));
        assert!(matches!(
            state(Some(ErrorCode::InvalidState), Some(&keyring), true),
            ConnState::Failed(_)
        ));
        assert!(matches!(
            state(None, Some(&keyring), true),
            ConnState::Failed(_)
        ));
    }

    #[test]
    fn tab_moves_through_the_filter_fields_and_leaves_at_the_ends() {
        assert_eq!(tab_field(Focus::Global, true, 3), Focus::Filter(0));
        assert_eq!(tab_field(Focus::Global, true, 0), Focus::Grid);
        assert_eq!(tab_field(Focus::Filter(0), true, 3), Focus::Filter(1));
        assert_eq!(tab_field(Focus::Filter(2), true, 3), Focus::Grid);
        assert_eq!(tab_field(Focus::Filter(1), false, 3), Focus::Filter(0));
        assert_eq!(tab_field(Focus::Filter(0), false, 3), Focus::Global);
        assert_eq!(tab_field(Focus::Global, false, 3), Focus::Global);
    }

    #[test]
    fn the_grid_is_as_wide_as_its_columns_plus_the_gutter() {
        let width = column_px(10, 8.0);
        assert!(width > 80.0, "padding is added to the characters");
        let total = grid_width(&[10, 4], 8.0);
        assert!((total - (crate::theme::DB_GUTTER_WIDTH + width + column_px(4, 8.0))).abs() < 0.01);
    }

    #[test]
    fn clearing_filters_keeps_the_sort_and_a_new_table_starts_fresh() {
        let mut pane = DbPane::new(Ulid::new(), DbPaneState::default());
        pane.set_tables(vec![table("a", &["x", "y"]), table("b", &["z"])]);
        assert_eq!(pane.table, Some(table_ref("a")));
        assert_eq!(pane.filters.len(), 2, "one filter field per column");

        let _ = pane.filters[1].insert("ab");
        let _ = pane.global.insert("q");
        pane.sort = Some(("x".into(), DbSort::Asc));
        assert!(has_filters(&pane));
        clear_filters(&mut pane);
        assert!(!has_filters(&pane));
        assert!(pane.sort.is_some(), "Clear filters keeps the sort");

        pane.select_table(table_ref("b"));
        assert_eq!(pane.filters.len(), 1);
        assert_eq!(pane.sort, None);
        assert_eq!(pane.offset, 0);
    }

    fn editable_pane() -> DbPane {
        let mut definition = table("t", &["id", "name"]);
        definition.columns[0].key = true;
        definition.rowid = false;
        let mut pane = DbPane::new(Ulid::new(), DbPaneState::default());
        pane.tables = Load::Ready(vec![definition]);
        pane.table = Some(table_ref("t"));
        pane.page = Load::Ready(DbPage {
            columns: vec!["id".into(), "name".into()],
            rows: vec![
                DbRow {
                    key: vec![Cell::Number("1".into())],
                    cells: vec![Cell::Number("1".into()), Cell::Text("ann".into())],
                },
                DbRow {
                    key: vec![Cell::Number("2".into())],
                    cells: vec![Cell::Number("2".into()), Cell::Null],
                },
            ],
            total: Some(2),
            truncated: false,
        });
        pane
    }

    #[test]
    fn copy_text_is_what_the_cell_holds() {
        assert_eq!(copy_text(&Cell::Null), "NULL");
        assert_eq!(copy_text(&Cell::Text("a b".into())), "a b");
        assert_eq!(copy_text(&Cell::Number("1.5".into())), "1.5");
        assert_eq!(copy_text(&Cell::Blob(2048)), "<blob 2.0 KB>");
        // The grid flattens line breaks to draw one line; the clipboard keeps them.
        assert_eq!(copy_text(&Cell::Text("a\nb".into())), "a\nb");
    }

    #[test]
    fn the_conflict_tooltip_names_the_current_value_and_cuts_a_long_one() {
        assert_eq!(
            conflict_tip(&Some(Cell::Text("bob".into()))),
            "Changed since loaded: now bob"
        );
        assert_eq!(
            conflict_tip(&Some(Cell::Null)),
            "Changed since loaded: now NULL"
        );
        assert_eq!(conflict_tip(&None), "This row no longer exists.");
        let long = conflict_tip(&Some(Cell::Text("x".repeat(500))));
        assert!(long.chars().count() < 160, "{long}");
        assert!(long.ends_with('…'));
    }

    #[test]
    fn a_cell_says_why_it_cannot_be_edited() {
        let mut conn = connection(DbKind::Sqlite);
        let mut definition = table("t", &["id", "name"]);
        let name = definition.columns[1].clone();
        let text = Cell::Text("ann".into());
        let reason = |conn: &DbConnection, definition: &DbTable, column: &DbColumn, cell: &Cell| {
            read_only_reason(conn, definition, column, cell)
        };
        assert_eq!(reason(&conn, &definition, &name, &text), None);

        conn.read_only = true;
        assert_eq!(
            reason(&conn, &definition, &name, &text),
            Some("This connection is read-only.")
        );
        conn.read_only = false;

        definition.view = true;
        definition.editable = false;
        assert_eq!(
            reason(&conn, &definition, &name, &text),
            Some("Views cannot be edited.")
        );
        definition.view = false;
        assert_eq!(
            reason(&conn, &definition, &name, &text),
            Some("This table has no key, so its rows cannot be told apart.")
        );
        definition.editable = true;

        let mut blob = name.clone();
        blob.blob = true;
        assert_eq!(
            reason(&conn, &definition, &blob, &Cell::Blob(3)),
            Some("Binary values cannot be edited.")
        );
        assert_eq!(
            reason(&conn, &definition, &blob, &Cell::Null),
            Some("Binary values cannot be edited.")
        );
        assert_eq!(
            reason(&conn, &definition, &name, &Cell::Long("abc".into())),
            Some("Long text cannot be edited here.")
        );
        assert_eq!(
            reason(&conn, &definition, &name, &Cell::Text("a\nb".into())),
            Some("Multi-line text cannot be edited here.")
        );
        assert_eq!(reason(&conn, &definition, &name, &Cell::Null), None);
    }

    #[test]
    fn enter_on_an_untouched_null_cell_stages_nothing() {
        assert_eq!(edit_start_text(&Cell::Null), "");
        assert_eq!(edit_start_text(&Cell::Text("ann".into())), "ann");
        assert_eq!(edit_text(true, ""), None, "NULL stays NULL");
        assert_eq!(edit_text(true, "x"), Some("x".into()));
        assert_eq!(
            edit_text(false, ""),
            Some(String::new()),
            "an empty string is a value"
        );
    }

    #[test]
    fn the_discard_question_counts_the_changes() {
        assert_eq!(discard_message(1), "Discard 1 unsaved change?");
        assert_eq!(discard_message(3), "Discard 3 unsaved changes?");
    }

    #[test]
    fn a_pending_edit_is_found_by_its_cell_and_the_index_follows_a_revert() {
        let mut pane = editable_pane();
        let first = CellAt { row: 0, col: 1 };
        let second = CellAt { row: 1, col: 1 };
        assert_eq!(pending_index(&pane, first), None);
        assert!(pane.stage(first, Some("bob".into())));
        assert!(pane.stage(second, Some("cy".into())));
        assert_eq!(pending_index(&pane, first), Some(0));
        assert_eq!(pending_index(&pane, second), Some(1));
        assert_eq!(pending_index(&pane, CellAt { row: 0, col: 0 }), None);
        pane.revert_cell(first);
        assert_eq!(pending_index(&pane, second), Some(0));
    }

    #[test]
    fn enter_and_copy_are_grid_keys() {
        assert_eq!(key("enter"), Some(GridKey::Enter));
        let copy = if cfg!(target_os = "macos") {
            "cmd-c"
        } else {
            "ctrl-c"
        };
        assert_eq!(key(copy), Some(GridKey::Copy));
        assert_eq!(key("c"), None);
    }
}
