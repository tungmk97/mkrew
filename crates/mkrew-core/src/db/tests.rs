use super::*;
use mkrew_protocol::{
    DB_CELL_BYTES_MAX, DbColumn, DbEdit, DbFilter, DbPageParams, DbSort, DbTable, DbTableRef,
    DbTarget,
};
use ulid::Ulid;

fn col(name: &str, type_name: &str) -> DbColumn {
    DbColumn {
        name: name.into(),
        type_name: type_name.into(),
        key: false,
        foreign: false,
        number: false,
        blob: false,
    }
}

fn key(name: &str, type_name: &str) -> DbColumn {
    DbColumn {
        key: true,
        ..col(name, type_name)
    }
}

fn table(schema: Option<&str>, name: &str, columns: Vec<DbColumn>) -> DbTable {
    DbTable {
        table: DbTableRef {
            schema: schema.map(str::to_owned),
            name: name.into(),
        },
        view: false,
        columns,
        rowid: false,
        editable: true,
    }
}

/// `users(id key, name, age, avatar blob)`.
fn users() -> DbTable {
    table(
        None,
        "users",
        vec![
            key("id", "integer"),
            col("name", "text"),
            col("age", "integer"),
            DbColumn {
                blob: true,
                ..col("avatar", "bytea")
            },
        ],
    )
}

fn page(table: &DbTable) -> DbPageParams {
    DbPageParams {
        target: DbTarget {
            pane: Ulid::from_parts(1, 1),
            connection: Ulid::from_parts(1, 2),
        },
        table: table.table.clone(),
        offset: 0,
        limit: 500,
        filters: vec![],
        global: String::new(),
        sort: None,
    }
}

fn filter(column: &str, text: &str) -> DbFilter {
    DbFilter {
        column: column.into(),
        text: text.into(),
    }
}

// ---- filter parser ----

#[test]
fn filters_parse_by_their_first_characters() {
    let cases = [
        ("abc", Filter::Contains("abc".into())),
        ("  abc  ", Filter::Contains("abc".into())),
        ("a b", Filter::Contains("a b".into())),
        ("nullable", Filter::Contains("nullable".into())),
        ("=x", Filter::Cmp(Op::Eq, "x".into())),
        ("!=x", Filter::Cmp(Op::Ne, "x".into())),
        (">5", Filter::Cmp(Op::Gt, "5".into())),
        ("<5", Filter::Cmp(Op::Lt, "5".into())),
        (">=5", Filter::Cmp(Op::Ge, "5".into())),
        ("<=5", Filter::Cmp(Op::Le, "5".into())),
        (">= 5", Filter::Cmp(Op::Ge, "5".into())),
        (">abc", Filter::Cmp(Op::Gt, "abc".into())),
        ("a~b", Filter::Between("a".into(), "b".into())),
        ("1 ~ 9", Filter::Between("1".into(), "9".into())),
        ("a~b~c", Filter::Between("a".into(), "b~c".into())),
        ("NULL", Filter::Null),
        ("null", Filter::Null),
        ("  Null ", Filter::Null),
        ("!NULL", Filter::NotNull),
        ("!null", Filter::NotNull),
    ];
    for (input, expected) in cases {
        assert_eq!(parse_filter(input), Some(expected), "{input:?}");
    }
}

#[test]
fn blank_filters_are_nothing() {
    for input in ["", " ", "\t \n"] {
        assert_eq!(parse_filter(input), None, "{input:?}");
    }
}

#[test]
fn a_half_range_or_a_bare_operator_is_a_plain_search() {
    for input in [
        "a~", "~b", "~", "=", "!=", ">", "<", ">=", "<=", "!", "!x", "%", "_",
    ] {
        assert_eq!(
            parse_filter(input),
            Some(Filter::Contains(input.into())),
            "{input:?}"
        );
    }
    // Spaces around a bare operator are trimmed like any other input.
    assert_eq!(parse_filter(" = "), Some(Filter::Contains("=".into())));
    assert_eq!(parse_filter(" ~ "), Some(Filter::Contains("~".into())));
}

// ---- identifiers ----

#[test]
fn identifiers_are_quoted_and_inner_quotes_doubled() {
    let cases = [
        ("users", "\"users\""),
        ("Order Items", "\"Order Items\""),
        ("select", "\"select\""),
        ("a\"b", "\"a\"\"b\""),
        ("\"", "\"\"\"\""),
        ("", "\"\""),
        ("UserAccounts", "\"UserAccounts\""),
        ("bảng", "\"bảng\""),
        ("a;b--c", "\"a;b--c\""),
        ("x\"; DROP TABLE t; --", "\"x\"\"; DROP TABLE t; --\""),
    ];
    for (name, quoted) in cases {
        assert_eq!(quote_ident(name), quoted, "{name:?}");
    }
}

#[test]
fn a_table_is_schema_qualified_only_when_it_has_a_schema() {
    let plain = DbTableRef {
        schema: None,
        name: "t".into(),
    };
    assert_eq!(table_sql(&plain), "\"t\"");
    let qualified = DbTableRef {
        schema: Some("Sales".into()),
        name: "Order \"Items\"".into(),
    };
    assert_eq!(table_sql(&qualified), "\"Sales\".\"Order \"\"Items\"\"\"");
}

// ---- text_cell ----

#[test]
fn a_text_up_to_the_limit_stays_text() {
    assert_eq!(text_cell(String::new()), Cell::Text(String::new()));
    let exact = "a".repeat(DB_CELL_BYTES_MAX);
    assert_eq!(text_cell(exact.clone()), Cell::Text(exact));
}

#[test]
fn a_longer_text_is_cut_to_the_limit_as_long() {
    let over = "a".repeat(DB_CELL_BYTES_MAX + 1);
    assert_eq!(text_cell(over), Cell::Long("a".repeat(DB_CELL_BYTES_MAX)));
}

#[test]
fn the_cut_never_splits_a_character() {
    // "é" is 2 bytes and starts at the odd offsets 1, 3, ...: the limit (even) falls inside one.
    let text = format!("a{}", "é".repeat(DB_CELL_BYTES_MAX));
    let Cell::Long(head) = text_cell(text.clone()) else {
        panic!("a long text");
    };
    assert_eq!(head.len(), DB_CELL_BYTES_MAX - 1);
    assert!(text.starts_with(&head));
    assert!(head.ends_with('é'));
}

#[test]
fn json_len_counts_what_a_json_string_body_takes() {
    let cases = [
        ("", 0),
        ("abc", 3),
        ("é", 2),
        ("bảng", 6),
        ("😀", 4),
        ("\"", 2),
        ("\\", 2),
        ("\n\r\t\u{8}\u{c}", 10),
        ("\u{1}", 6),
        ("\u{1f}", 6),
        ("\u{0}", 6),
        (" ", 1),
        ("\u{7f}", 1),
        ("a\"b\\c\nd\u{2}", 1 + 2 + 1 + 2 + 1 + 2 + 1 + 6),
    ];
    for (text, len) in cases {
        assert_eq!(json_len(text), len, "{text:?}");
    }
}

#[test]
fn json_len_matches_serde_json_for_every_char_below_a_threshold() {
    let mut all = String::new();
    for code in 0u32..0x250 {
        all.extend(char::from_u32(code));
    }
    all.push('😀');
    // `to_string` adds the two quotes.
    assert_eq!(
        json_len(&all) + 2,
        serde_json::to_string(&all).unwrap().len()
    );
    for c in all.chars() {
        let one = c.to_string();
        assert_eq!(
            json_len(&one) + 2,
            serde_json::to_string(&one).unwrap().len(),
            "{c:?}"
        );
    }
}

// ---- redact_url ----

// ---- page and count SQL ----

fn text(s: &str) -> Param {
    Param::Text(s.into())
}

const PG_USERS: &str = r#"SELECT "id"::text, left("id"::text, 16385), left("name"::text, 16385), left("age"::text, 16385), octet_length("avatar") FROM "users""#;
const LITE_USERS: &str = r#"SELECT "id", "id", "name", "age", "avatar" FROM "users""#;

#[test]
fn a_plain_page_selects_the_key_first_and_orders_by_it() {
    let t = users();
    let pg = page_sql(Dialect::Postgres, &t, &page(&t)).unwrap();
    assert_eq!(
        pg.text,
        format!(r#"{PG_USERS} ORDER BY "users"."id" LIMIT $1 OFFSET $2"#)
    );
    assert_eq!(pg.params, [Param::Int(500), Param::Int(0)]);
    let lite = page_sql(Dialect::Sqlite, &t, &page(&t)).unwrap();
    assert_eq!(
        lite.text,
        format!(r#"{LITE_USERS} ORDER BY "id" LIMIT ?1 OFFSET ?2"#)
    );
    assert_eq!(lite.params, [Param::Int(500), Param::Int(0)]);
}

#[test]
fn filters_sort_and_paging_come_in_that_order_with_numbered_params() {
    let t = users();
    let mut p = page(&t);
    p.filters = vec![filter("name", "ann"), filter("age", "18~65")];
    p.sort = Some(("name".into(), DbSort::Desc));
    p.offset = 1000;
    let pg = page_sql(Dialect::Postgres, &t, &p).unwrap();
    assert_eq!(
        pg.text,
        format!(
            r#"{PG_USERS} WHERE "name"::text ILIKE $1 AND "age" BETWEEN CAST($2::text AS integer) AND CAST($3::text AS integer) ORDER BY "users"."name" DESC, "users"."id" LIMIT $4 OFFSET $5"#
        )
    );
    assert_eq!(
        pg.params,
        [
            text("%ann%"),
            text("18"),
            text("65"),
            Param::Int(500),
            Param::Int(1000)
        ]
    );
    let lite = page_sql(Dialect::Sqlite, &t, &p).unwrap();
    assert_eq!(
        lite.text,
        format!(
            r#"{LITE_USERS} WHERE "name" LIKE ?1 ESCAPE '\' AND "age" BETWEEN ?2 AND ?3 ORDER BY "name" DESC, "id" LIMIT ?4 OFFSET ?5"#
        )
    );
    assert_eq!(
        lite.params,
        [
            text("%ann%"),
            Param::Int(18),
            Param::Int(65),
            Param::Int(500),
            Param::Int(1000)
        ]
    );
}

#[test]
fn the_count_uses_the_same_where_and_params_without_order_or_paging() {
    let t = users();
    let mut p = page(&t);
    p.filters = vec![filter("name", "ann"), filter("age", ">=18")];
    p.global = "x".into();
    p.sort = Some(("name".into(), DbSort::Asc));
    p.offset = 500;
    let pg = count_sql(Dialect::Postgres, &t, &p).unwrap();
    assert_eq!(
        pg.text,
        r#"SELECT count(*) FROM "users" WHERE "name"::text ILIKE $1 AND "age" >= CAST($2::text AS integer) AND ("id"::text ILIKE $3 OR "name"::text ILIKE $3 OR "age"::text ILIKE $3)"#
    );
    assert_eq!(pg.params, [text("%ann%"), text("18"), text("%x%")]);
    let lite = count_sql(Dialect::Sqlite, &t, &p).unwrap();
    assert_eq!(
        lite.text,
        r#"SELECT count(*) FROM "users" WHERE "name" LIKE ?1 ESCAPE '\' AND "age" >= ?2 AND ("id" LIKE ?3 ESCAPE '\' OR "name" LIKE ?3 ESCAPE '\' OR "age" LIKE ?3 ESCAPE '\')"#
    );
    assert_eq!(lite.params, [text("%ann%"), Param::Int(18), text("%x%")]);
    // No filter at all: no WHERE.
    let all = count_sql(Dialect::Sqlite, &t, &page(&t)).unwrap();
    assert_eq!(all.text, r#"SELECT count(*) FROM "users""#);
    assert!(all.params.is_empty());
}

#[test]
fn the_global_filter_is_one_param_over_every_column_but_blobs() {
    let t = users();
    let mut p = page(&t);
    p.global = "  a_b  ".into();
    let pg = count_sql(Dialect::Postgres, &t, &p).unwrap();
    assert_eq!(
        pg.text,
        r#"SELECT count(*) FROM "users" WHERE ("id"::text ILIKE $1 OR "name"::text ILIKE $1 OR "age"::text ILIKE $1)"#
    );
    assert_eq!(pg.params, [text("%a\\_b%")]);
    // A table of nothing but blobs has nothing to search: no WHERE.
    let blobs = table(
        None,
        "b",
        vec![DbColumn {
            blob: true,
            ..col("x", "bytea")
        }],
    );
    let mut p = page(&blobs);
    p.global = "x".into();
    assert_eq!(
        count_sql(Dialect::Postgres, &blobs, &p).unwrap().text,
        r#"SELECT count(*) FROM "b""#
    );
}

#[test]
fn every_comparison_operator_casts_its_value_to_the_column_type() {
    let t = users();
    for (input, op) in [
        ("=18", "="),
        ("!=18", "<>"),
        (">18", ">"),
        ("<18", "<"),
        (">=18", ">="),
        ("<=18", "<="),
    ] {
        let mut p = page(&t);
        p.filters = vec![filter("age", input)];
        let pg = count_sql(Dialect::Postgres, &t, &p).unwrap();
        assert_eq!(
            pg.text,
            format!(r#"SELECT count(*) FROM "users" WHERE "age" {op} CAST($1::text AS integer)"#)
        );
        assert_eq!(pg.params, [text("18")]);
        let lite = count_sql(Dialect::Sqlite, &t, &p).unwrap();
        assert_eq!(
            lite.text,
            format!(r#"SELECT count(*) FROM "users" WHERE "age" {op} ?1"#)
        );
        assert_eq!(lite.params, [Param::Int(18)]);
    }
}

#[test]
fn null_filters_bind_nothing() {
    let t = users();
    let mut p = page(&t);
    p.filters = vec![filter("name", "NULL"), filter("age", "!null")];
    for dialect in [Dialect::Postgres, Dialect::Sqlite] {
        let sql = count_sql(dialect, &t, &p).unwrap();
        assert_eq!(
            sql.text,
            r#"SELECT count(*) FROM "users" WHERE "name" IS NULL AND "age" IS NOT NULL"#
        );
        assert!(sql.params.is_empty());
    }
}

#[test]
fn sqlite_binds_numbers_only_when_they_print_back_the_same() {
    let t = users();
    let bound = |input: &str| {
        let mut p = page(&t);
        p.filters = vec![filter("age", &format!("={input}"))];
        count_sql(Dialect::Sqlite, &t, &p).unwrap().params
    };
    assert_eq!(bound("42"), [Param::Int(42)]);
    assert_eq!(bound("-7"), [Param::Int(-7)]);
    assert_eq!(bound("1.5"), [Param::Real(1.5)]);
    // These stay text: the column's affinity reads them, and a TEXT column keeps them as typed.
    for input in ["007", "+5", "1e3", "1.50", "abc", "NaN", "inf", "-0"] {
        assert_eq!(bound(input), [text(input)], "{input}");
    }
}

#[test]
fn like_patterns_escape_percent_underscore_and_backslash() {
    let t = users();
    let cases = [
        ("%", "%\\%%"),
        ("_", "%\\_%"),
        ("\\", "%\\\\%"),
        ("50%_\\", "%50\\%\\_\\\\%"),
        ("plain", "%plain%"),
    ];
    for (input, pattern) in cases {
        let mut p = page(&t);
        p.filters = vec![filter("name", input)];
        for dialect in [Dialect::Postgres, Dialect::Sqlite] {
            let sql = count_sql(dialect, &t, &p).unwrap();
            assert_eq!(sql.text.contains(r"ESCAPE '\'"), dialect == Dialect::Sqlite);
            assert_eq!(sql.params, [text(pattern)], "{input:?} {dialect:?}");
        }
    }
}

#[test]
fn a_value_is_never_written_into_the_sql() {
    let t = users();
    let evil = "'; DROP TABLE users; --";
    let mut p = page(&t);
    p.filters = vec![filter("name", evil), filter("age", &format!("={evil}"))];
    p.global = evil.into();
    for dialect in [Dialect::Postgres, Dialect::Sqlite] {
        let sql = page_sql(dialect, &t, &p).unwrap();
        assert!(!sql.text.contains("DROP"), "{}", sql.text);
        assert!(sql.params.contains(&text(&format!("%{evil}%"))));
    }
}

#[test]
fn blank_filters_are_ignored_even_for_a_column_that_is_gone() {
    let t = users();
    let mut p = page(&t);
    p.filters = vec![filter("nope", "  "), filter("name", "")];
    let sql = count_sql(Dialect::Postgres, &t, &p).unwrap();
    assert_eq!(sql.text, r#"SELECT count(*) FROM "users""#);
}

#[test]
fn a_composite_key_orders_every_key_column_after_the_sort_column() {
    let lines = table(
        None,
        "lines",
        vec![key("a", "integer"), key("b", "integer"), col("c", "text")],
    );
    let mut p = page(&lines);
    p.sort = Some(("c".into(), DbSort::Asc));
    let pg = page_sql(Dialect::Postgres, &lines, &p).unwrap();
    assert_eq!(
        pg.text,
        r#"SELECT "a"::text, "b"::text, left("a"::text, 16385), left("b"::text, 16385), left("c"::text, 16385) FROM "lines" ORDER BY "lines"."c" ASC, "lines"."a", "lines"."b" LIMIT $1 OFFSET $2"#
    );
    // Sorting on a key column does not list it twice.
    p.sort = Some(("a".into(), DbSort::Desc));
    let lite = page_sql(Dialect::Sqlite, &lines, &p).unwrap();
    assert_eq!(
        lite.text,
        r#"SELECT "a", "b", "a", "b", "c" FROM "lines" ORDER BY "a" DESC, "b" LIMIT ?1 OFFSET ?2"#
    );
}

#[test]
fn a_rowid_table_selects_and_orders_by_rowid() {
    let log = DbTable {
        rowid: true,
        ..table(None, "log", vec![col("msg", "text")])
    };
    let mut p = page(&log);
    let plain = page_sql(Dialect::Sqlite, &log, &p).unwrap();
    assert_eq!(
        plain.text,
        r#"SELECT rowid, "msg" FROM "log" ORDER BY rowid LIMIT ?1 OFFSET ?2"#
    );
    p.sort = Some(("msg".into(), DbSort::Desc));
    let sorted = page_sql(Dialect::Sqlite, &log, &p).unwrap();
    assert_eq!(
        sorted.text,
        r#"SELECT rowid, "msg" FROM "log" ORDER BY "msg" DESC, rowid LIMIT ?1 OFFSET ?2"#
    );
}

#[test]
fn a_view_without_a_key_has_no_order_unless_sorted() {
    let view = DbTable {
        view: true,
        editable: false,
        ..table(None, "v", vec![col("a", "text")])
    };
    let mut p = page(&view);
    assert_eq!(
        page_sql(Dialect::Postgres, &view, &p).unwrap().text,
        r#"SELECT left("a"::text, 16385) FROM "v" LIMIT $1 OFFSET $2"#
    );
    assert_eq!(
        page_sql(Dialect::Sqlite, &view, &p).unwrap().text,
        r#"SELECT "a" FROM "v" LIMIT ?1 OFFSET ?2"#
    );
    p.sort = Some(("a".into(), DbSort::Asc));
    assert_eq!(
        page_sql(Dialect::Sqlite, &view, &p).unwrap().text,
        r#"SELECT "a" FROM "v" ORDER BY "a" ASC LIMIT ?1 OFFSET ?2"#
    );
}

#[test]
fn the_limit_is_capped_at_one_page() {
    let t = users();
    let mut p = page(&t);
    p.limit = 10_000;
    p.offset = 100;
    assert_eq!(
        page_sql(Dialect::Sqlite, &t, &p).unwrap().params,
        [Param::Int(500), Param::Int(100)]
    );
    p.limit = 50;
    assert_eq!(
        page_sql(Dialect::Sqlite, &t, &p).unwrap().params,
        [Param::Int(50), Param::Int(100)]
    );
}

#[test]
fn hostile_names_are_quoted_in_every_clause() {
    let items = table(
        None,
        "Order Items",
        vec![key("select", "integer"), col("a\"b", "text")],
    );
    let mut p = page(&items);
    p.filters = vec![filter("a\"b", "x")];
    p.sort = Some(("a\"b".into(), DbSort::Asc));
    let pg = page_sql(Dialect::Postgres, &items, &p).unwrap();
    assert_eq!(
        pg.text,
        r#"SELECT "select"::text, left("select"::text, 16385), left("a""b"::text, 16385) FROM "Order Items" WHERE "a""b"::text ILIKE $1 ORDER BY "Order Items"."a""b" ASC, "Order Items"."select" LIMIT $2 OFFSET $3"#
    );
    assert_eq!(pg.params, [text("%x%"), Param::Int(500), Param::Int(0)]);
    let lite = page_sql(Dialect::Sqlite, &items, &p).unwrap();
    assert_eq!(
        lite.text,
        r#"SELECT "select", "select", "a""b" FROM "Order Items" WHERE "a""b" LIKE ?1 ESCAPE '\' ORDER BY "a""b" ASC, "select" LIMIT ?2 OFFSET ?3"#
    );
}

#[test]
fn mixed_case_and_non_ascii_names_keep_their_exact_spelling() {
    let accounts = table(
        Some("Sales"),
        "UserAccounts",
        vec![key("UserId", "integer"), col("DisplayName", "text")],
    );
    assert_eq!(
        page_sql(Dialect::Postgres, &accounts, &page(&accounts))
            .unwrap()
            .text,
        r#"SELECT "UserId"::text, left("UserId"::text, 16385), left("DisplayName"::text, 16385) FROM "Sales"."UserAccounts" ORDER BY "Sales"."UserAccounts"."UserId" LIMIT $1 OFFSET $2"#
    );
    let viet = table(None, "bảng", vec![key("mã", "integer"), col("tên", "text")]);
    let mut p = page(&viet);
    p.filters = vec![filter("tên", "ạ")];
    let pg = page_sql(Dialect::Postgres, &viet, &p).unwrap();
    assert_eq!(
        pg.text,
        r#"SELECT "mã"::text, left("mã"::text, 16385), left("tên"::text, 16385) FROM "bảng" WHERE "tên"::text ILIKE $1 ORDER BY "bảng"."mã" LIMIT $2 OFFSET $3"#
    );
    assert_eq!(pg.params[0], text("%ạ%"));
    let lite = page_sql(Dialect::Sqlite, &viet, &p).unwrap();
    assert_eq!(
        lite.text,
        r#"SELECT "mã", "mã", "tên" FROM "bảng" WHERE "tên" LIKE ?1 ESCAPE '\' ORDER BY "mã" LIMIT ?2 OFFSET ?3"#
    );
}

#[test]
fn an_unknown_column_is_refused_not_guessed() {
    let t = users();
    let mut p = page(&t);
    p.filters = vec![filter("nope", "x")];
    for dialect in [Dialect::Postgres, Dialect::Sqlite] {
        assert_eq!(
            page_sql(dialect, &t, &p),
            Err(BuildError::UnknownColumn("nope".into()))
        );
        assert_eq!(
            count_sql(dialect, &t, &p),
            Err(BuildError::UnknownColumn("nope".into()))
        );
    }
    p.filters = vec![];
    p.sort = Some(("gone".into(), DbSort::Asc));
    assert_eq!(
        page_sql(Dialect::Sqlite, &t, &p),
        Err(BuildError::UnknownColumn("gone".into()))
    );
}

// ---- update SQL ----

fn edit(key: Vec<(&str, Cell)>, column: &str, old: Cell, new: Cell) -> DbEdit {
    DbEdit {
        table: DbTableRef {
            schema: None,
            name: "users".into(),
        },
        key: key.into_iter().map(|(n, c)| (n.to_owned(), c)).collect(),
        column: column.into(),
        old,
        new,
    }
}

fn number(s: &str) -> Cell {
    Cell::Number(s.into())
}

fn cell_text(s: &str) -> Cell {
    Cell::Text(s.into())
}

#[test]
fn an_update_is_guarded_by_the_key_and_the_old_value() {
    let t = users();
    let e = edit(
        vec![("id", number("7"))],
        "name",
        cell_text("Ann"),
        cell_text("Anna"),
    );
    let pg = update_sql(Dialect::Postgres, &t, &e).unwrap();
    assert_eq!(
        pg.text,
        r#"UPDATE "users" SET "name" = CAST($1::text AS text) WHERE "id" = CAST($2::text AS integer) AND "name"::text IS NOT DISTINCT FROM $3"#
    );
    assert_eq!(pg.params, [text("Anna"), text("7"), text("Ann")]);
    let lite = update_sql(Dialect::Sqlite, &t, &e).unwrap();
    assert_eq!(
        lite.text,
        r#"UPDATE "users" SET "name" = ?1 WHERE "id" = ?2 AND "name" IS ?3"#
    );
    assert_eq!(lite.params, [text("Anna"), Param::Int(7), text("Ann")]);
}

#[test]
fn null_old_and_new_values_are_bound_as_null() {
    let t = users();
    let set_null = edit(
        vec![("id", number("7"))],
        "name",
        cell_text("Ann"),
        Cell::Null,
    );
    let pg = update_sql(Dialect::Postgres, &t, &set_null).unwrap();
    assert_eq!(pg.params, [Param::Null, text("7"), text("Ann")]);
    assert!(
        pg.text
            .starts_with(r#"UPDATE "users" SET "name" = CAST($1::text AS text)"#)
    );
    let was_null = edit(
        vec![("id", number("7"))],
        "name",
        Cell::Null,
        cell_text("x"),
    );
    let lite = update_sql(Dialect::Sqlite, &t, &was_null).unwrap();
    assert_eq!(
        lite.text,
        r#"UPDATE "users" SET "name" = ?1 WHERE "id" = ?2 AND "name" IS ?3"#
    );
    assert_eq!(lite.params, [text("x"), Param::Int(7), Param::Null]);
    let pg = update_sql(Dialect::Postgres, &t, &was_null).unwrap();
    assert_eq!(pg.params, [text("x"), text("7"), Param::Null]);
}

#[test]
fn sqlite_numbers_keep_their_type_and_text_keeps_its_text() {
    let t = users();
    let e = edit(
        vec![("id", number("7"))],
        "age",
        number("41"),
        number("42.5"),
    );
    let lite = update_sql(Dialect::Sqlite, &t, &e).unwrap();
    assert_eq!(
        lite.params,
        [Param::Real(42.5), Param::Int(7), Param::Int(41)]
    );
    // Text that only looks like a number is compared and written as text.
    let e = edit(
        vec![("id", number("7"))],
        "name",
        cell_text("007"),
        cell_text("008"),
    );
    let lite = update_sql(Dialect::Sqlite, &t, &e).unwrap();
    assert_eq!(lite.params, [text("008"), Param::Int(7), text("007")]);
}

#[test]
fn a_composite_key_is_matched_by_name_in_table_order() {
    let lines = table(
        None,
        "lines",
        vec![key("a", "integer"), key("b", "uuid"), col("c", "text")],
    );
    let e = edit(
        vec![("b", cell_text("x")), ("a", number("1"))],
        "c",
        cell_text("o"),
        cell_text("n"),
    );
    let pg = update_sql(Dialect::Postgres, &lines, &e).unwrap();
    assert_eq!(
        pg.text,
        r#"UPDATE "lines" SET "c" = CAST($1::text AS text) WHERE "a" = CAST($2::text AS integer) AND "b" = CAST($3::text AS uuid) AND "c"::text IS NOT DISTINCT FROM $4"#
    );
    assert_eq!(pg.params, [text("n"), text("1"), text("x"), text("o")]);
}

#[test]
fn a_rowid_table_is_keyed_by_rowid() {
    let log = DbTable {
        rowid: true,
        ..table(None, "log", vec![col("msg", "text")])
    };
    let e = edit(
        vec![("rowid", number("5"))],
        "msg",
        cell_text("a"),
        cell_text("b"),
    );
    let lite = update_sql(Dialect::Sqlite, &log, &e).unwrap();
    assert_eq!(
        lite.text,
        r#"UPDATE "log" SET "msg" = ?1 WHERE rowid = ?2 AND "msg" IS ?3"#
    );
    assert_eq!(lite.params, [text("b"), Param::Int(5), text("a")]);
    let wrong = edit(
        vec![("msg", cell_text("a"))],
        "msg",
        cell_text("a"),
        cell_text("b"),
    );
    assert_eq!(
        update_sql(Dialect::Sqlite, &log, &wrong),
        Err(BuildError::NotEditable)
    );
}

#[test]
fn a_postgres_cast_uses_the_declared_type_or_text() {
    let events = table(
        None,
        "events",
        vec![
            key("id", "bigint"),
            col("at", "timestamp with time zone"),
            col("raw", ""),
        ],
    );
    let at = edit(
        vec![("id", number("1"))],
        "at",
        Cell::Null,
        cell_text("2026-01-01"),
    );
    assert_eq!(
        update_sql(Dialect::Postgres, &events, &at).unwrap().text,
        r#"UPDATE "events" SET "at" = CAST($1::text AS timestamp with time zone) WHERE "id" = CAST($2::text AS bigint) AND "at"::text IS NOT DISTINCT FROM $3"#
    );
    let raw = edit(
        vec![("id", number("1"))],
        "raw",
        cell_text("a"),
        cell_text("b"),
    );
    assert_eq!(
        update_sql(Dialect::Postgres, &events, &raw).unwrap().text,
        r#"UPDATE "events" SET "raw" = CAST($1::text AS text) WHERE "id" = CAST($2::text AS bigint) AND "raw"::text IS NOT DISTINCT FROM $3"#
    );
}

#[test]
fn update_names_are_quoted_like_everywhere_else() {
    let items = table(
        None,
        "Order Items",
        vec![key("select", "integer"), col("a\"b", "text")],
    );
    let e = edit(
        vec![("select", number("3"))],
        "a\"b",
        cell_text("o"),
        cell_text("n"),
    );
    let pg = update_sql(Dialect::Postgres, &items, &e).unwrap();
    assert_eq!(
        pg.text,
        r#"UPDATE "Order Items" SET "a""b" = CAST($1::text AS text) WHERE "select" = CAST($2::text AS integer) AND "a""b"::text IS NOT DISTINCT FROM $3"#
    );
}

#[test]
fn what_cannot_be_edited_is_refused() {
    let t = users();
    let ok = edit(
        vec![("id", number("1"))],
        "name",
        cell_text("a"),
        cell_text("b"),
    );
    for dialect in [Dialect::Postgres, Dialect::Sqlite] {
        // A view, and a table without a key.
        let view = DbTable {
            view: true,
            editable: false,
            ..users()
        };
        assert_eq!(
            update_sql(dialect, &view, &ok),
            Err(BuildError::NotEditable)
        );
        let keyless = table(
            None,
            "users",
            vec![col("id", "integer"), col("name", "text")],
        );
        assert_eq!(
            update_sql(dialect, &keyless, &ok),
            Err(BuildError::NotEditable)
        );
        // A blob column, and a blob or a long text as old or new value.
        let blob = edit(vec![("id", number("1"))], "avatar", Cell::Null, Cell::Null);
        assert_eq!(update_sql(dialect, &t, &blob), Err(BuildError::NotEditable));
        let long = edit(
            vec![("id", number("1"))],
            "name",
            Cell::Long("x".into()),
            cell_text("b"),
        );
        assert_eq!(update_sql(dialect, &t, &long), Err(BuildError::NotEditable));
        let sent_blob = edit(
            vec![("id", number("1"))],
            "name",
            cell_text("a"),
            Cell::Blob(3),
        );
        assert_eq!(
            update_sql(dialect, &t, &sent_blob),
            Err(BuildError::NotEditable)
        );
        // A key that is missing, partial, extra or not a key.
        for key in [
            vec![],
            vec![("name", cell_text("a"))],
            vec![("id", number("1")), ("name", cell_text("a"))],
        ] {
            let bad = edit(key, "name", cell_text("a"), cell_text("b"));
            assert_eq!(update_sql(dialect, &t, &bad), Err(BuildError::NotEditable));
        }
    }
}

#[test]
fn an_edit_of_an_unknown_column_or_key_names_it() {
    let t = users();
    let column = edit(
        vec![("id", number("1"))],
        "nope",
        cell_text("a"),
        cell_text("b"),
    );
    assert_eq!(
        update_sql(Dialect::Sqlite, &t, &column),
        Err(BuildError::UnknownColumn("nope".into()))
    );
    let key = edit(
        vec![("zzz", number("1"))],
        "name",
        cell_text("a"),
        cell_text("b"),
    );
    assert_eq!(
        update_sql(Dialect::Postgres, &t, &key),
        Err(BuildError::UnknownColumn("zzz".into()))
    );
}

// ---- statement splitter ----

/// Each statement's text and line.
fn parts(sql: &str) -> Vec<(&str, u32)> {
    split_statements(sql)
        .into_iter()
        .map(|s| (&sql[s.range], s.line))
        .collect()
}

#[test]
fn statements_split_on_semicolons_and_keep_their_lines() {
    assert_eq!(
        parts("select 1; select 2;"),
        [("select 1", 1), ("select 2", 1)]
    );
    assert_eq!(
        parts("select 1;\nselect 2"),
        [("select 1", 1), ("select 2", 2)]
    );
    assert_eq!(
        parts("\n\n  select 1;\n\n\tselect 2 ;"),
        [("select 1", 3), ("select 2", 5)]
    );
    assert_eq!(
        parts("select 1;\r\nselect 2"),
        [("select 1", 1), ("select 2", 2)]
    );
    assert_eq!(
        parts("select 1 - 2; select 4 / 2"),
        [("select 1 - 2", 1), ("select 4 / 2", 1)]
    );
}

#[test]
fn blank_statements_are_dropped() {
    assert!(parts("").is_empty());
    assert!(parts("  \n ; ;; -- only a comment").is_empty());
    assert!(parts("/* a */ ; /* b */").is_empty());
    assert_eq!(parts("select 1; -- done"), [("select 1", 1)]);
    assert_eq!(parts(";;select 1;;"), [("select 1", 1)]);
}

#[test]
fn a_semicolon_inside_quotes_does_not_split() {
    assert_eq!(
        parts("select 'a;b'; select \"c;d\""),
        [("select 'a;b'", 1), ("select \"c;d\"", 1)]
    );
    assert_eq!(
        parts("select 'it''s; ok'; select 2"),
        [("select 'it''s; ok'", 1), ("select 2", 1)]
    );
    assert_eq!(
        parts("select 'é;'; select 'ü'"),
        [("select 'é;'", 1), ("select 'ü'", 1)]
    );
    // An unterminated quote runs to the end.
    assert_eq!(
        parts("select 'abc; select 2"),
        [("select 'abc; select 2", 1)]
    );
}

#[test]
fn backslashes_escape_only_in_postgres_e_strings() {
    assert_eq!(
        parts("select E'it\\'s; ok'; select 2"),
        [("select E'it\\'s; ok'", 1), ("select 2", 1)]
    );
    // A plain string ends at the quote after the backslash.
    assert_eq!(
        parts("select 'a\\'; select 2"),
        [("select 'a\\'", 1), ("select 2", 1)]
    );
}

#[test]
fn comments_hide_semicolons_and_do_not_count_as_statements() {
    assert_eq!(
        parts("select 1; -- x; y\nselect 2"),
        [("select 1", 1), ("select 2", 2)]
    );
    assert_eq!(
        parts("select 1 -- a;b\n; select 2"),
        [("select 1 -- a;b", 1), ("select 2", 2)]
    );
    assert_eq!(
        parts("select /* ; */ 1; /* only a comment */ ; select 2"),
        [("select /* ; */ 1", 1), ("select 2", 1)]
    );
    assert_eq!(
        parts("/* a\nb */\nselect 1;\n\nselect 2"),
        [("select 1", 3), ("select 2", 5)]
    );
    // A leading comment is not part of the statement: its line is the first token's.
    assert_eq!(parts("-- note\nselect 1"), [("select 1", 2)]);
}

#[test]
fn dollar_quoted_bodies_hide_semicolons() {
    assert_eq!(
        parts(
            "create function f() returns int as $$ begin return 1; end $$ language plpgsql; select 2"
        ),
        [
            (
                "create function f() returns int as $$ begin return 1; end $$ language plpgsql",
                1
            ),
            ("select 2", 1)
        ]
    );
    assert_eq!(
        parts("do $body$ begin; select ';'; end; $body$; select 2"),
        [
            ("do $body$ begin; select ';'; end; $body$", 1),
            ("select 2", 1)
        ]
    );
    // Another tag inside a body is just text.
    assert_eq!(
        parts("select $a$ $b$ ; $b$ $a$; select 2"),
        [("select $a$ $b$ ; $b$ $a$", 1), ("select 2", 1)]
    );
    // Parameters and identifiers with a dollar are not quotes.
    assert_eq!(
        parts("select $1; select $2"),
        [("select $1", 1), ("select $2", 1)]
    );
    assert_eq!(
        parts("select a$b; select 2"),
        [("select a$b", 1), ("select 2", 1)]
    );
    // An unterminated body runs to the end.
    assert_eq!(
        parts("select $$ abc; select 2"),
        [("select $$ abc; select 2", 1)]
    );
}

#[test]
fn the_statement_at_the_caret_is_the_one_holding_it_or_the_last_before_it() {
    // "select 1;" is 0..9 (`;` at 8), "select 2;" is 11..20 (`;` at 19), "select 3" starts at 21.
    let sql = "select 1;\n\nselect 2;\nselect 3";
    let at = |caret| {
        let s = statement_at(sql, caret).unwrap();
        (&sql[s.range.clone()], s.line)
    };
    for caret in [0, 3, 8, 9, 10] {
        assert_eq!(at(caret), ("select 1", 1), "caret {caret}");
    }
    for caret in [11, 15, 19, 20] {
        assert_eq!(at(caret), ("select 2", 3), "caret {caret}");
    }
    for caret in [21, 25, 1000] {
        assert_eq!(at(caret), ("select 3", 4), "caret {caret}");
    }
    // Before the first statement: the first one.
    let lead = "  \nselect 1";
    assert_eq!(&lead[statement_at(lead, 0).unwrap().range], "select 1");
    assert_eq!(statement_at("", 0), None);
    assert_eq!(statement_at(" ; -- c", 3), None);
}

#[test]
fn a_cast_drops_the_length_and_precision_of_the_declared_type() {
    for (declared, cast) in [
        ("integer", "integer"),
        ("", "text"),
        ("character varying(5)", "character varying"),
        ("numeric(10,2)", "numeric"),
        ("numeric( 10 , 2 )", "numeric"),
        ("timestamp(0) with time zone", "timestamp with time zone"),
        ("character varying(5)[]", "character varying[]"),
        ("bit varying(x)", "bit varying(x)"),
        ("character(5)", "bpchar"),
        ("character(5)[]", "bpchar[]"),
        ("bit(8)", "bit varying"),
    ] {
        assert_eq!(cast_type(declared), cast, "{declared:?}");
    }
}

#[test]
fn a_length_limited_column_is_not_truncated_by_its_own_cast() {
    let codes = table(
        None,
        "codes",
        vec![key("id", "integer"), col("code", "character varying(5)")],
    );
    let mut p = page(&codes);
    p.filters = vec![filter("code", "=abcdefgh")];
    assert_eq!(
        count_sql(Dialect::Postgres, &codes, &p).unwrap().text,
        r#"SELECT count(*) FROM "codes" WHERE "code" = CAST($1::text AS character varying)"#
    );
    let e = edit(
        vec![("id", number("1"))],
        "code",
        cell_text("a"),
        cell_text("b"),
    );
    assert_eq!(
        update_sql(Dialect::Postgres, &codes, &e).unwrap().text,
        r#"UPDATE "codes" SET "code" = CAST($1::text AS character varying) WHERE "id" = CAST($2::text AS integer) AND "code"::text IS NOT DISTINCT FROM $3"#
    );
}

#[test]
fn a_url_shows_only_its_scheme() {
    for (url, shown) in [
        (
            "postgres://me:hunter2@db.local:5432/app?sslmode=require",
            "postgres://***",
        ),
        ("postgres://me:p@ss@h/db", "postgres://***"),
        ("postgres://me:p/ss@h/db", "postgres://***"),
        ("postgres://me:pa?ss@h/db", "postgres://***"),
        ("postgres://me:a#b@h/db", "postgres://***"),
        ("postgres://h/db?password=hunt&er2", "postgres://***"),
        ("postgres://h/db?password=hunt#er2", "postgres://***"),
        (
            "postgres://h/db?%70assword=s3cret&bogus=1",
            "postgres://***",
        ),
        (
            "postgres://h/db?user=me@corp&password=s3cret",
            "postgres://***",
        ),
        ("POSTGRES://me:pw@h/db", "POSTGRES://***"),
        (
            "postgresql+psycopg2://app:s3cret@db/app",
            "postgresql+psycopg2://***",
        ),
        ("jdbc:postgresql://me:pw@h/db?password=x", "***"),
        ("jdbc:sqlserver://h;user=me;password=s3cret", "***"),
        (
            "host=db password=pw url=postgres://u:s3cret@h/d",
            "host=*** password=*** url=***",
        ),
        ("://s3cret", "***"),
        ("user:secret://x", "***"),
        ("me:s3cret@localhost/db?sslmode=require", "***"),
    ] {
        assert_eq!(redact_url(url), shown, "{url}");
    }
}

#[test]
fn key_value_text_shows_only_its_keys() {
    for (text, shown) in [
        (
            "host=db password=s3cret port=5432",
            "host=*** password=*** port=***",
        ),
        ("host=db PASSWORD=s3cret", "host=*** PASSWORD=***"),
        ("password='a b c' host=db", "password=*** host=***"),
        ("password='it\\'s é' host=db", "password=*** host=***"),
        ("password=a\\ b host=db", "password=*** host=***"),
        ("user='me'password=s3cret", "user=*** password=***"),
        ("user= 'a b' password=s3cret", "user=*** password=***"),
        (
            "host=db password = s3cret port=1",
            "host=*** password=*** port=***",
        ),
        ("password= 's 3' host=db", "password=*** host=***"),
        ("password ='x'", "password=***"),
        ("Server=db;User Id=me;Password=s3cret;", "Server=*** Id=***"),
        ("me:pw@localhost/db", "***"),
        ("password s3cret", "*** ***"),
    ] {
        assert_eq!(redact_url(text), shown, "{text}");
    }
    for text in ["", "   "] {
        assert_eq!(redact_url(text), text);
    }
}

#[test]
fn no_password_character_survives_redaction() {
    for (text, secrets) in [
        ("postgres://h/db?password=hunt&er2", &["hunt", "er2"][..]),
        ("postgres://h/db?password=hunt#er2", &["hunt", "er2"]),
        ("postgres://me:pa?ss@h/db", &["pa?ss"]),
        ("jdbc:sqlserver://h;user=me;password=s3cret", &["s3cret"]),
        ("host=db PASSWORD=s3cret", &["s3cret"]),
        ("Server=db;User Id=me;Password=s3cret;", &["s3cret"]),
        ("me:s3cret@localhost/db", &["s3cret"]),
        ("me:s3cret@localhost/db?sslmode=require", &["s3cret"]),
        ("user:secret://x", &["secret"]),
        (
            "host=db password=pw url=postgres://u:s3cret@h/d",
            &["pw", "s3cret"],
        ),
        ("password='a b' host=db", &["a b"]),
        ("password = s3cret", &["s3cret"]),
    ] {
        let out = redact_url(text);
        for secret in secrets {
            assert!(!out.contains(secret), "{text} -> {out}");
        }
    }
}

#[test]
fn the_conflict_select_uses_the_key_of_the_update_and_reads_the_cell_as_a_page_does() {
    let t = users();
    let e = edit(
        vec![("id", number("7"))],
        "name",
        cell_text("Ann"),
        cell_text("Anna"),
    );
    let pg = current_sql(Dialect::Postgres, &t, &e).unwrap();
    assert_eq!(
        pg.text,
        format!(
            r#"SELECT left("name"::text, {}) FROM "users" WHERE "id" = CAST($1::text AS integer)"#,
            DB_CELL_BYTES_MAX + 1
        )
    );
    assert_eq!(pg.params, [text("7")]);
    let lite = current_sql(Dialect::Sqlite, &t, &e).unwrap();
    assert_eq!(lite.text, r#"SELECT "name" FROM "users" WHERE "id" = ?1"#);
    // A number binds as a number, as in the UPDATE, so an untyped key column matches.
    assert_eq!(lite.params, [Param::Int(7)]);
    let nope = edit(vec![("id", number("7"))], "nope", Cell::Null, Cell::Null);
    assert!(matches!(
        current_sql(Dialect::Sqlite, &t, &nope),
        Err(BuildError::UnknownColumn(_))
    ));
}
