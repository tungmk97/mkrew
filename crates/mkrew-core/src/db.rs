//! The Database pane's pure rules (spec 2026-12-02, ADR 0123): the filter language, the SQL of a
//! Browse page, its count and a cell update for both dialects, the statement splitter of
//! Execute, and the text helpers the daemon shares. No I/O.

use std::ops::Range;

use mkrew_protocol::{
    Cell, DB_CELL_BYTES_MAX, DB_PAGE_ROWS, DbColumn, DbEdit, DbPageParams, DbSort, DbTable,
    DbTableRef,
};

/// How a filter field's text compares a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Eq,
    Ne,
    Gt,
    Lt,
    Ge,
    Le,
}

impl Op {
    /// The operator in SQL (`!=` is `<>`).
    fn sql(self) -> &'static str {
        match self {
            Op::Eq => "=",
            Op::Ne => "<>",
            Op::Gt => ">",
            Op::Lt => "<",
            Op::Ge => ">=",
            Op::Le => "<=",
        }
    }
}

/// What a filter field's text means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Filter {
    /// Case-insensitive substring.
    Contains(String),
    Cmp(Op, String),
    /// Inclusive on both ends.
    Between(String, String),
    Null,
    NotNull,
}

/// `None` for blank text.
/// Syntax: `abc` (contains), `=x`, `!=x`, `>x`, `<x`, `>=x`, `<=x`, `a~b` (between), `NULL`, `!NULL`
/// (any case); surrounding spaces are trimmed.
/// An operator or `~` without its operand (`=`, `a~`, `~b`, `~`) is a plain search for the whole text.
pub fn parse_filter(text: &str) -> Option<Filter> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.eq_ignore_ascii_case("null") {
        return Some(Filter::Null);
    }
    if text.eq_ignore_ascii_case("!null") {
        return Some(Filter::NotNull);
    }
    // Two-character operators first, or `>=` would read as `>` of `=x`.
    let ops = [
        ("!=", Op::Ne),
        (">=", Op::Ge),
        ("<=", Op::Le),
        ("=", Op::Eq),
        (">", Op::Gt),
        ("<", Op::Lt),
    ];
    for (prefix, op) in ops {
        if let Some(rest) = text.strip_prefix(prefix) {
            let rest = rest.trim();
            return Some(if rest.is_empty() {
                Filter::Contains(text.to_owned())
            } else {
                Filter::Cmp(op, rest.to_owned())
            });
        }
    }
    if let Some((from, to)) = text.split_once('~') {
        let (from, to) = (from.trim(), to.trim());
        if !from.is_empty() && !to.is_empty() {
            return Some(Filter::Between(from.to_owned(), to.to_owned()));
        }
    }
    Some(Filter::Contains(text.to_owned()))
}

/// `"name"` with inner quotes doubled; safe for any text, in both dialects.
pub fn quote_ident(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 2);
    out.push('"');
    for c in name.chars() {
        if c == '"' {
            out.push('"');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// `"schema"."name"`, or `"name"` without a schema.
pub fn table_sql(table: &DbTableRef) -> String {
    match &table.schema {
        Some(schema) => format!("{}.{}", quote_ident(schema), quote_ident(&table.name)),
        None => quote_ident(&table.name),
    }
}

/// Cuts `text` to at most [`DB_CELL_BYTES_MAX`] bytes on a char boundary:
/// [`Cell::Long`] when it was cut, else [`Cell::Text`].
pub fn text_cell(mut text: String) -> Cell {
    if text.len() <= DB_CELL_BYTES_MAX {
        return Cell::Text(text);
    }
    let mut cut = DB_CELL_BYTES_MAX;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    text.truncate(cut);
    Cell::Long(text)
}

/// The length in bytes of `text` as the body of a JSON string (without the quotes), as
/// `serde_json` writes it: `"` and `\` take 2, `\n \r \t \b \f` take 2, any other control
/// character below 0x20 takes 6 (`\u0001`), everything else its UTF-8 length.
/// Engines add this for every cell against `DB_REPLY_BYTES_MAX`, so a reply of control
/// characters (the worst case, 6 times the text) still fits a frame.
pub fn json_len(text: &str) -> usize {
    text.chars()
        .map(|c| match c {
            '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
            c if c < ' ' => 6,
            c => c.len_utf8(),
        })
        .sum()
}

/// A declared type as a CAST target: numeric modifiers removed (`character varying(5)` ->
/// `character varying`), because an explicit cast to `varchar(n)` truncates and `numeric(p,s)`
/// rounds; `character` and `bit` become `bpchar` and `bit varying`. An empty name reads as `text`.
fn cast_type(type_name: &str) -> String {
    if type_name.is_empty() {
        return "text".to_owned();
    }
    let mut out = String::with_capacity(type_name.len());
    let mut rest = type_name;
    while let Some(at) = rest.find('(') {
        out.push_str(&rest[..at]);
        match modifier_len(&rest[at..]) {
            Some(len) => rest = &rest[at + len..],
            None => {
                out.push('(');
                rest = &rest[at + 1..];
            }
        }
    }
    out.push_str(rest);
    // Bare `character` and `bit` mean `char(1)` and `bit(1)` as a cast target, which cut a longer
    // value: `bpchar` and `bit varying` take any length (the column's own length is checked on
    // assignment).
    let base = out.trim_end_matches("[]");
    let replacement = match base {
        "character" => "bpchar",
        "bit" => "bit varying",
        _ => return out,
    };
    format!("{replacement}{}", &out[base.len()..])
}

/// The length of a leading `(digits)` or `(digits, digits)` (spaces allowed), if `s` starts with one.
fn modifier_len(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut j = 1;
    let skip = |j: &mut usize, pred: fn(&u8) -> bool| {
        let from = *j;
        while *j < b.len() && pred(&b[*j]) {
            *j += 1;
        }
        *j > from
    };
    skip(&mut j, u8::is_ascii_whitespace);
    if !skip(&mut j, u8::is_ascii_digit) {
        return None;
    }
    skip(&mut j, u8::is_ascii_whitespace);
    if b.get(j) == Some(&b',') {
        j += 1;
        skip(&mut j, u8::is_ascii_whitespace);
        if !skip(&mut j, u8::is_ascii_digit) {
            return None;
        }
        skip(&mut j, u8::is_ascii_whitespace);
    }
    (b.get(j) == Some(&b')')).then_some(j + 1)
}

/// Hides a connection string that could not be parsed, for any input: nothing after a secret
/// can be printed, so this keeps only the shape.
/// If the text before the first `://` is shaped like a scheme (`[A-Za-z][A-Za-z0-9+.-]*`), the
/// output is `<scheme>://***`, with the scheme as typed.
/// Anything else (a `jdbc:` prefix, `key=value` text, a secret before the `://`) takes the branch
/// below.
/// The text is split on whitespace: a `key=value` token (spaces around `=` and a quoted value are
/// allowed) whose key matches `[A-Za-z0-9_]+` prints as `key=***`, and every other token prints
/// as `***`; keys stay as typed.
/// Empty text or text of only spaces is returned as it is.
pub fn redact_url(text: &str) -> String {
    if let Some((scheme, _)) = text.split_once("://")
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    {
        return format!("{scheme}://***");
    }
    if text.trim().is_empty() {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        if !out.is_empty() {
            out.push(' ');
        }
        let key_end = rest
            .find(|c: char| c == '=' || c.is_whitespace())
            .unwrap_or(rest.len());
        let (key, after) = rest.split_at(key_end);
        rest = match after.trim_start().strip_prefix('=') {
            Some(value) => {
                let value = value.trim_start();
                if !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    out.push_str(key);
                    out.push_str("=***");
                } else {
                    out.push_str("***");
                }
                value[libpq_value_len(value)..].trim_start()
            }
            None => {
                out.push_str("***");
                after.trim_start()
            }
        };
    }
    out
}

/// The length of a libpq value at the start of `value`: a `'..'` string (backslash escapes), else
/// up to the first space that no backslash escapes.
fn libpq_value_len(value: &str) -> usize {
    if value.starts_with('\'') {
        let b = value.as_bytes();
        let mut j = 1;
        while j < b.len() && b[j] != b'\'' {
            j += if b[j] == b'\\' { 2 } else { 1 };
        }
        return (j + 1).min(b.len());
    }
    let mut escaped = false;
    for (i, c) in value.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c.is_whitespace() {
            return i;
        }
    }
    value.len()
}

/// The SQL dialect of a statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Sqlite,
    Postgres,
}

/// A bound value.
#[derive(Debug, Clone, PartialEq)]
pub enum Param {
    Null,
    Text(String),
    Int(i64),
    Real(f64),
}

/// A statement with its bound values: `$1..` (PostgreSQL) or `?1..` (SQLite) in `text`.
#[derive(Debug, Clone, PartialEq)]
pub struct Sql {
    pub text: String,
    pub params: Vec<Param>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BuildError {
    #[error("no column {0}")]
    UnknownColumn(String),
    #[error("this table cannot be edited")]
    NotEditable,
}

/// Numbers the placeholders of one statement.
struct Builder {
    dialect: Dialect,
    params: Vec<Param>,
}

impl Builder {
    fn new(dialect: Dialect) -> Builder {
        Builder {
            dialect,
            params: Vec::new(),
        }
    }

    /// Binds `param` and returns its placeholder.
    fn bind(&mut self, param: Param) -> String {
        self.params.push(param);
        let n = self.params.len();
        match self.dialect {
            Dialect::Postgres => format!("${n}"),
            Dialect::Sqlite => format!("?{n}"),
        }
    }

    /// The operand for `param` against `column`: PostgreSQL casts the bound text to the column's
    /// declared type (an empty one reads as `text`), SQLite compares the bound value as it is.
    fn operand(&mut self, column: &DbColumn, param: Param) -> String {
        let placeholder = self.bind(param);
        match self.dialect {
            Dialect::Postgres => {
                format!(
                    "CAST({placeholder}::text AS {})",
                    cast_type(&column.type_name)
                )
            }
            Dialect::Sqlite => placeholder,
        }
    }

    /// One filter on one column.
    fn condition(&mut self, column: &DbColumn, filter: Filter) -> String {
        let name = quote_ident(&column.name);
        match filter {
            Filter::Contains(text) => {
                let placeholder = self.bind(Param::Text(like_pattern(&text)));
                contains_sql(self.dialect, &name, &placeholder)
            }
            Filter::Null => format!("{name} IS NULL"),
            Filter::NotNull => format!("{name} IS NOT NULL"),
            Filter::Cmp(op, text) => {
                let value = self.operand(column, typed_text(self.dialect, &text));
                format!("{name} {} {value}", op.sql())
            }
            Filter::Between(from, to) => {
                let from = self.operand(column, typed_text(self.dialect, &from));
                let to = self.operand(column, typed_text(self.dialect, &to));
                format!("{name} BETWEEN {from} AND {to}")
            }
        }
    }

    /// The WHERE conditions of a page (without the word): column filters in order, then the
    /// global filter. `None` when there is nothing to filter.
    fn where_sql(
        &mut self,
        table: &DbTable,
        page: &DbPageParams,
    ) -> Result<Option<String>, BuildError> {
        let mut parts = Vec::new();
        for f in &page.filters {
            let Some(filter) = parse_filter(&f.text) else {
                continue;
            };
            let column = column(table, &f.column)?;
            parts.push(self.condition(column, filter));
        }
        let global = page.global.trim();
        let searchable: Vec<&DbColumn> = table.columns.iter().filter(|c| !c.blob).collect();
        if !global.is_empty() && !searchable.is_empty() {
            let placeholder = self.bind(Param::Text(like_pattern(global)));
            let dialect = self.dialect;
            let any: Vec<String> = searchable
                .iter()
                .map(|c| contains_sql(dialect, &quote_ident(&c.name), &placeholder))
                .collect();
            parts.push(format!("({})", any.join(" OR ")));
        }
        Ok((!parts.is_empty()).then(|| parts.join(" AND ")))
    }
}

fn column<'a>(table: &'a DbTable, name: &str) -> Result<&'a DbColumn, BuildError> {
    table
        .columns
        .iter()
        .find(|c| c.name == name)
        .ok_or_else(|| BuildError::UnknownColumn(name.to_owned()))
}

fn contains_sql(dialect: Dialect, name: &str, placeholder: &str) -> String {
    match dialect {
        // Backslash is PostgreSQL's default LIKE escape; `ESCAPE '\'` would not parse with
        // `standard_conforming_strings` off.
        Dialect::Postgres => format!("{name}::text ILIKE {placeholder}"),
        Dialect::Sqlite => format!(r"{name} LIKE {placeholder} ESCAPE '\'"),
    }
}

/// `%text%` with `\`, `%` and `_` taken literally: `\` is the escape of PostgreSQL's LIKE by
/// default, and the SQLite SQL says `ESCAPE '\'`.
fn like_pattern(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('%');
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

/// A user-typed comparison value: PostgreSQL binds the text (the cast reads it), SQLite binds a
/// number when `text` is one.
fn typed_text(dialect: Dialect, text: &str) -> Param {
    match dialect {
        Dialect::Postgres => Param::Text(text.to_owned()),
        Dialect::Sqlite => number_or_text(text),
    }
}

/// An integer or a finite real that prints back exactly as typed binds as a number; anything else
/// (`007`, `+5`, `1e3`, `abc`) binds as text and the column's affinity reads it.
/// So `=007` on a TEXT column still matches `'007'`, and `=5` on a column without type matches 5.
fn number_or_text(text: &str) -> Param {
    if let Ok(n) = text.parse::<i64>() {
        return if n.to_string() == text {
            Param::Int(n)
        } else {
            Param::Text(text.to_owned())
        };
    }
    match text.parse::<f64>() {
        Ok(x) if x.is_finite() && x.to_string() == text => Param::Real(x),
        _ => Param::Text(text.to_owned()),
    }
}

/// The key columns of `table`, in column order.
fn key_columns(table: &DbTable) -> impl Iterator<Item = &DbColumn> {
    table.columns.iter().filter(|c| c.key)
}

/// The select list of a page: the key cells (only when `table.editable`: the rowid for a rowid
/// table, else the key columns; the daemon's `key_len` in Task 5 mirrors this), then every column.
fn select_list(dialect: Dialect, table: &DbTable) -> String {
    let mut items: Vec<String> = Vec::with_capacity(table.columns.len() + 2);
    match dialect {
        Dialect::Postgres => {
            if table.editable {
                items.extend(key_columns(table).map(|c| format!("{}::text", quote_ident(&c.name))));
            }
            items.extend(table.columns.iter().map(|c| column_select(dialect, c)));
        }
        Dialect::Sqlite => {
            if table.editable && table.rowid {
                items.push("rowid".to_owned());
            } else if table.editable {
                items.extend(key_columns(table).map(|c| quote_ident(&c.name)));
            }
            items.extend(table.columns.iter().map(|c| quote_ident(&c.name)));
        }
    }
    items.join(", ")
}

/// One column as a page selects it: PostgreSQL cuts text one char past the limit (which tells
/// `text_cell` the value was cut) and reads a blob as its length; SQLite selects the column.
fn column_select(dialect: Dialect, column: &DbColumn) -> String {
    let name = quote_ident(&column.name);
    match dialect {
        Dialect::Postgres if column.blob => format!("octet_length({name})"),
        Dialect::Postgres => format!("left({name}::text, {})", DB_CELL_BYTES_MAX + 1),
        Dialect::Sqlite => name,
    }
}

/// The ORDER BY items: the sort column, then the key (or `rowid`) so pages are stable.
/// PostgreSQL reads a bare name as the output column first, and the page selects its keys as
/// `"id"::text` (named `id`): the rows would sort as text (1, 10, 2) and miss the key's index.
/// So its columns are qualified with the table.
// ponytail: a table or view without any key and without a sort has no ORDER BY, so its pages may
// repeat or skip rows when it changes meanwhile; order by `ctid` (PostgreSQL) when that shows up.
fn order_sql(
    dialect: Dialect,
    table: &DbTable,
    sort: &Option<(String, DbSort)>,
) -> Result<Option<String>, BuildError> {
    let order_name = |name: &str| match dialect {
        Dialect::Postgres => format!("{}.{}", table_sql(&table.table), quote_ident(name)),
        Dialect::Sqlite => quote_ident(name),
    };
    let mut parts = Vec::new();
    let mut sorted = None;
    if let Some((name, direction)) = sort {
        column(table, name)?;
        let direction = match direction {
            DbSort::Asc => "ASC",
            DbSort::Desc => "DESC",
        };
        parts.push(format!("{} {direction}", order_name(name)));
        sorted = Some(name.as_str());
    }
    if table.rowid {
        parts.push("rowid".to_owned());
    } else {
        parts.extend(
            key_columns(table)
                .filter(|c| Some(c.name.as_str()) != sorted)
                .map(|c| order_name(&c.name)),
        );
    }
    Ok((!parts.is_empty()).then(|| parts.join(", ")))
}

/// The SELECT of a Browse page: key cells first, then every column.
/// PostgreSQL selects `left(col::text, DB_CELL_BYTES_MAX + 1)` (blob columns: `octet_length(col)`);
/// SQLite selects the columns as they are (and `rowid` first for rowid tables).
/// An unknown filter or sort column is an error.
pub fn page_sql(dialect: Dialect, table: &DbTable, page: &DbPageParams) -> Result<Sql, BuildError> {
    let mut builder = Builder::new(dialect);
    let mut text = format!(
        "SELECT {} FROM {}",
        select_list(dialect, table),
        table_sql(&table.table)
    );
    if let Some(conditions) = builder.where_sql(table, page)? {
        text.push_str(" WHERE ");
        text.push_str(&conditions);
    }
    if let Some(order) = order_sql(dialect, table, &page.sort)? {
        text.push_str(" ORDER BY ");
        text.push_str(&order);
    }
    let limit = builder.bind(Param::Int(i64::from(page.limit.min(DB_PAGE_ROWS))));
    let offset = builder.bind(Param::Int(i64::try_from(page.offset).unwrap_or(i64::MAX)));
    text.push_str(" LIMIT ");
    text.push_str(&limit);
    text.push_str(" OFFSET ");
    text.push_str(&offset);
    Ok(Sql {
        text,
        params: builder.params,
    })
}

/// `SELECT count(*)` with the WHERE (and params) of [`page_sql`].
pub fn count_sql(
    dialect: Dialect,
    table: &DbTable,
    page: &DbPageParams,
) -> Result<Sql, BuildError> {
    let mut builder = Builder::new(dialect);
    let mut text = format!("SELECT count(*) FROM {}", table_sql(&table.table));
    if let Some(conditions) = builder.where_sql(table, page)? {
        text.push_str(" WHERE ");
        text.push_str(&conditions);
    }
    Ok(Sql {
        text,
        params: builder.params,
    })
}

/// A cell as a bound value of an edit. Blobs and cut texts are never written.
fn cell_param(dialect: Dialect, cell: &Cell) -> Result<Param, BuildError> {
    Ok(match cell {
        Cell::Null => Param::Null,
        Cell::Text(text) => Param::Text(text.clone()),
        Cell::Number(text) => match dialect {
            Dialect::Postgres => Param::Text(text.clone()),
            Dialect::Sqlite => number_or_text(text),
        },
        Cell::Blob(_) | Cell::Long(_) => return Err(BuildError::NotEditable),
    })
}

/// The `key = value` conditions of an edit: the rowid, or every key column in table order
/// (PostgreSQL casts the bound text to the key's type). A partial or foreign key is
/// `NotEditable`; a name that is not a column is `UnknownColumn`.
fn key_conditions(
    builder: &mut Builder,
    table: &DbTable,
    edit: &DbEdit,
) -> Result<Vec<String>, BuildError> {
    let dialect = builder.dialect;
    let mut conditions = Vec::new();
    if table.rowid {
        match edit.key.as_slice() {
            [(key, cell)] if key == "rowid" => {
                let placeholder = builder.bind(cell_param(dialect, cell)?);
                conditions.push(format!("rowid = {placeholder}"));
            }
            _ => return Err(BuildError::NotEditable),
        }
    } else {
        for (key, _) in &edit.key {
            column(table, key)?;
        }
        let keys: Vec<&DbColumn> = key_columns(table).collect();
        if keys.is_empty() || keys.len() != edit.key.len() {
            return Err(BuildError::NotEditable);
        }
        for key in keys {
            let Some((_, cell)) = edit.key.iter().find(|(n, _)| *n == key.name) else {
                return Err(BuildError::NotEditable);
            };
            let value = builder.operand(key, cell_param(dialect, cell)?);
            conditions.push(format!("{} = {value}", quote_ident(&key.name)));
        }
    }
    Ok(conditions)
}

/// `UPDATE t SET c = <new> WHERE <key = ..> AND c IS NOT DISTINCT FROM <old>` (SQLite: `IS`).
/// PostgreSQL casts the new value and the key with `CAST($n::text AS <base type>)` (the declared
/// type without its length or precision, see `cast_type`) and compares the old value as `c::text`.
/// The key columns are matched by name and written in table order; rowid tables are keyed by a
/// single `("rowid", value)`.
/// A view, a table without a key, a blob column, a blob or cut-text value and a partial key are
/// `NotEditable`; a name that is not a column is `UnknownColumn`.
pub fn update_sql(dialect: Dialect, table: &DbTable, edit: &DbEdit) -> Result<Sql, BuildError> {
    if !table.editable {
        return Err(BuildError::NotEditable);
    }
    let target = column(table, &edit.column)?;
    if target.blob {
        return Err(BuildError::NotEditable);
    }
    let mut builder = Builder::new(dialect);
    let name = quote_ident(&target.name);
    let new = builder.operand(target, cell_param(dialect, &edit.new)?);
    let mut conditions = key_conditions(&mut builder, table, edit)?;
    let old = builder.bind(cell_param(dialect, &edit.old)?);
    conditions.push(match dialect {
        Dialect::Postgres => format!("{name}::text IS NOT DISTINCT FROM {old}"),
        Dialect::Sqlite => format!("{name} IS {old}"),
    });
    Ok(Sql {
        text: format!(
            "UPDATE {} SET {name} = {new} WHERE {}",
            table_sql(&table.table),
            conditions.join(" AND ")
        ),
        params: builder.params,
    })
}

/// `SELECT <column as a page selects it> FROM t WHERE <the key of the edit>`: the cell's current
/// value after a conflict, found by the same key predicate and casts as [`update_sql`].
/// No row means the row is gone.
pub fn current_sql(dialect: Dialect, table: &DbTable, edit: &DbEdit) -> Result<Sql, BuildError> {
    if !table.editable {
        return Err(BuildError::NotEditable);
    }
    let target = column(table, &edit.column)?;
    let mut builder = Builder::new(dialect);
    let conditions = key_conditions(&mut builder, table, edit)?;
    Ok(Sql {
        text: format!(
            "SELECT {} FROM {} WHERE {}",
            column_select(dialect, target),
            table_sql(&table.table),
            conditions.join(" AND ")
        ),
        params: builder.params,
    })
}

/// One statement of an Execute script: its byte range (trimmed, without the `;`) and the 1-based
/// line of its first token (a leading comment is not part of it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Statement {
    pub range: Range<usize>,
    pub line: u32,
}

/// Splits on `;` outside quotes (`'..'`, `".."`, `E'..'` with backslashes, PostgreSQL
/// `$tag$..$tag$`) and comments (`-- ..`, `/* .. */`); statements holding no token are dropped.
// ponytail: block comments do not nest (PostgreSQL nests them, SQLite does not); count depth when
// a user's script breaks on it.
pub fn split_statements(sql: &str) -> Vec<Statement> {
    let b = sql.as_bytes();
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let mut counted = (0usize, 1u32);
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'-' if b.get(i + 1) == Some(&b'-') => {
                i = b[i..]
                    .iter()
                    .position(|&c| c == b'\n')
                    .map_or(b.len(), |at| i + at);
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i = b[i + 2..]
                    .windows(2)
                    .position(|w| w == b"*/")
                    .map_or(b.len(), |at| i + 2 + at + 2);
            }
            quote @ (b'\'' | b'"') => {
                start.get_or_insert(i);
                i = quoted_end(b, i, quote);
            }
            b'$' => {
                start.get_or_insert(i);
                i = dollar_end(b, i);
            }
            b';' => {
                if let Some(first) = start.take() {
                    out.push(statement(b, first, i, &mut counted));
                }
                i += 1;
            }
            c if c.is_ascii_whitespace() => i += 1,
            _ => {
                start.get_or_insert(i);
                i += 1;
            }
        }
    }
    if let Some(first) = start {
        out.push(statement(b, first, b.len(), &mut counted));
    }
    out
}

/// The statement holding byte `caret`, or the last one that starts before it
/// (a caret in a gap or after the last `;` runs the statement above).
/// Before the first statement it is the first one; `None` for a script without statements.
pub fn statement_at(sql: &str, caret: usize) -> Option<Statement> {
    let all = split_statements(sql);
    let at = all
        .iter()
        .rposition(|s| s.range.start <= caret)
        .unwrap_or(0);
    all.into_iter().nth(at)
}

/// A letter, digit, `_` or a non-ASCII byte: what an identifier is made of.
fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80
}

fn statement(b: &[u8], start: usize, end: usize, counted: &mut (usize, u32)) -> Statement {
    let mut end = end;
    while end > start && b[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    // Starts only grow, so the newlines are counted once from the previous start.
    let newlines = b[counted.0..start].iter().filter(|&&c| c == b'\n').count();
    counted.1 = counted
        .1
        .saturating_add(u32::try_from(newlines).unwrap_or(u32::MAX));
    counted.0 = start;
    Statement {
        range: start..end,
        line: counted.1,
    }
}

/// The index after the string or identifier that opens at `i` with `quote` (the length when it
/// never closes). A doubled quote is a quote inside; in an `E'..'` string a backslash escapes.
fn quoted_end(b: &[u8], i: usize, quote: u8) -> usize {
    let escapes = quote == b'\''
        && i > 0
        && matches!(b[i - 1], b'e' | b'E')
        && (i < 2 || !is_ident(b[i - 2]));
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'\\' if escapes => j += 2,
            c if c == quote => {
                if b.get(j + 1) == Some(&quote) {
                    j += 2;
                } else {
                    return j + 1;
                }
            }
            _ => j += 1,
        }
    }
    b.len()
}

/// The index after the `$tag$ .. $tag$` body that opens at `i`, or `i + 1` when the `$` opens
/// nothing (a parameter `$1`, or inside an identifier like `a$b`).
fn dollar_end(b: &[u8], i: usize) -> usize {
    if i > 0 && is_ident(b[i - 1]) {
        return i + 1;
    }
    let mut j = i + 1;
    if j < b.len() && (b[j].is_ascii_alphabetic() || b[j] == b'_' || b[j] >= 0x80) {
        while j < b.len() && is_ident(b[j]) {
            j += 1;
        }
    }
    if b.get(j) != Some(&b'$') {
        return i + 1;
    }
    let tag = &b[i..=j];
    b[j + 1..]
        .windows(tag.len())
        .position(|w| w == tag)
        .map_or(b.len(), |at| j + 1 + at + tag.len())
}

#[cfg(test)]
mod tests;
