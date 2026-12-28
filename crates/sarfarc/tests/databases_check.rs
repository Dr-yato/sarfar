//! The statements of a program against its database, before it runs (v0.91,
//! `sarfar db check`, `docs/databases.md`), with the fake server of
//! `support/pg.rs`: what is sent, what is not, what is said of each kind of
//! mistake, and what a server that keeps to nothing can do. The same against
//! a real PostgreSQL is in `databases_real.rs`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use sarfarc::db::check::{DatabaseReport, Status};
use sarfarc::{check_databases, render_human, RunOptions, Severity};

#[path = "support/pg.rs"]
mod pg;

use pg::{cells, columns, columns_from, message, server, Reply, Server, DATE, INT4, NUMERIC, TEXT};

/// The object id of a table, and of a type, that only the fake server has.
const ITEMS: u32 = 16_400;
const STATUS: u32 = 16_500;

fn options(server: &Server) -> RunOptions {
    let mut options = RunOptions::default();
    options.databases.seconds = Some(5);
    options
        .databases
        .grant("--allow-db-read", &server.grant(), false)
        .unwrap();
    options
}

fn check(server: &Server, source: &str) -> DatabaseReport {
    check_databases("t.sfr", source, &options(server))
}

fn shown(report: &DatabaseReport) -> String {
    render_human(&report.diagnostics)
}

/// The answers of a catalogue: the tables a statement locks, the columns
/// that may be `NULL` by their place from 1, and the types of its own.
fn catalogue(sql: &str, locks: &[(&str, &str)], nullable: &[(&str, &str, &str)]) -> Option<Reply> {
    let two = vec![("a", TEXT), ("b", TEXT)];
    if sql.contains("pg_locks") {
        let rows = locks.iter().map(|(table, w)| cells(&[table, w])).collect();
        return Some(Reply::Rows(two, rows));
    }
    if sql.contains("pg_attribute") {
        let rows = nullable.iter().map(|(at, t, c)| cells(&[at, t, c]));
        return Some(Reply::Rows(
            vec![("at", TEXT), ("t", TEXT), ("c", TEXT)],
            rows.collect(),
        ));
    }
    if sql.contains("format_type") {
        let own = [cells(&["16500", "order_status"])];
        return Some(Reply::Rows(two, own.to_vec()));
    }
    None
}

/// The answer to `Parse` and `Describe` of a statement without values.
fn described(rows: Vec<u8>) -> Reply {
    Reply::Described([message(b'1', b""), message(b't', &[0, 0]), rows].concat())
}

const ITEM: &str = "struct Item {\n    id: int,\n    name: string\n}\n\n";

/// A program with one query, in a function that nothing calls.
fn one(declares: &str, more: &str, ty: &str, call: &str) -> String {
    format!("@allow({declares}: \"shop\")\n\n{more}unused() -> Result[{ty}, string] {{\n    return {call}\n}}\n\nmain {{\n}}\n")
}

#[test]
fn every_statement_is_described_in_a_read_only_transaction_and_none_is_run() {
    let shop = server(|sql, _| {
        if let Some(reply) = catalogue(sql, &[], &[]) {
            return reply;
        }
        match sql {
            "select id, name from items where id = $1" => {
                Reply::Rows(vec![("id", INT4), ("name", TEXT)], vec![])
            }
            "select count(*) from items" => Reply::Rows(vec![("count", 20)], vec![]),
            "delete from items where due < $1 and name = $2" => Reply::Done("DELETE 0"),
            other => panic!("{other}"),
        }
    });
    // In a method, a closure, a test, a generic function, and a contract's
    // function; and nothing of it is called.
    let source = format!(
        r#"@allow(db_write: "shop")

{ITEM}struct Shop {{
    x: int
}}

impl Shop {{
    find(self: &Shop, id: int) -> Result[Option[Item], string] {{
        return db_query_optional("shop", "select id, name from items where id = $1", id)
    }}
}}

clear[T](value: T, before: Option[date], name: string) -> Result[int, string] {{
    return db_transaction("shop", fn() -> Result[int, string] {{
        db_execute("shop", "delete from items where due < $1 and name = $2", before, name)
    }})
}}

test "it" {{
    n: Result[int, string] := db_query_one("shop", "select count(*) from items")
}}
"#
    );
    let report = check(&shop, &source);
    assert!(report.ok, "{}", shown(&report));
    assert_eq!(report.exit_code(), 0);
    let all: Vec<_> = report
        .statements
        .iter()
        .map(|s| {
            let at = (s.span.start.line, s.span.start.column);
            (s.function.as_str(), s.builtin.as_str(), at, s.status)
        })
        .collect();
    assert_eq!(
        all,
        [
            ("Shop.find", "db_query_optional", (14, 42), Status::Fits),
            ("clear", "db_execute", (20, 28), Status::Fits),
            ("test \"it\"", "db_query_one", (25, 52), Status::Fits),
        ]
    );
    assert_eq!(report.statements[1].values, ["Option[date]", "string"]);
    let row = report.statements[0].row.as_deref();
    assert_eq!(row, Some(ITEM.trim_end()));
    assert_eq!(report.capabilities.len(), 1);

    // One session. Of the program's statements nothing was bound, which
    // comes before anything runs; the questions to the catalogue were.
    let log = shop.log_with("closed");
    let begins = log.iter().filter(|line| line.starts_with("begin")).count();
    assert_eq!(begins, 3, "{log:?}");
    let mut open = false;
    for line in &log {
        match line.as_str() {
            "connect" | "terminate" | "closed" => assert!(!open, "{log:?}"),
            "rollback" => {
                assert!(open);
                open = false;
            }
            begin if begin.starts_with("begin") => {
                assert!(begin.contains(" read only;"), "{begin}");
                assert!(begin.contains("statement_timeout = 5000"), "{begin}");
                assert!(!open);
                open = true;
            }
            other => {
                assert!(open && other.contains(" pg_catalog."), "{other}");
                assert!(!other.contains("items"), "{other}");
            }
        }
    }
    assert_eq!(log.iter().filter(|line| *line == "connect").count(), 1);
}

#[test]
fn what_the_server_refuses_is_shown_at_its_place_in_the_literal() {
    for (sql, place, under, hint) in [
        // The position counts characters of the text, not of the source.
        ("select 'ü€', prize from items", 14, "prize", ""),
        (
            r#"select \"id\", '\\',\n\t\"Prize\" from items"#,
            20,
            r#"\"Prize\""#,
            "Perhaps you meant to reference the column \"items.price\".",
        ),
        ("select i.prize + 1 from items i", 8, "i.prize", ""),
        ("select id from items where", 27, "\"", ""),
        // A place that is none points at the whole literal.
        ("select id", 99, "\"select id\"", ""),
        ("select id", 0, "\"select id\"", ""),
    ] {
        let shop = server(move |_, _| Reply::Unread("42703", "no column \"prize\"", hint, place));
        let source = one(
            "db_read",
            "",
            "[int]",
            &format!("db_query(\"shop\", \"{sql}\")"),
        );
        let report = check(&shop, &source);
        assert_eq!(report.exit_code(), 1);
        let [found] = &report.diagnostics[..] else {
            panic!("{}", shown(&report));
        };
        assert_eq!(found.id, "SFR-E0133");
        assert_eq!(
            found.message,
            "the database `shop` does not take this statement: SQLSTATE 42703: no column \"prize\""
        );
        let line = source.lines().nth(found.span.start.line as usize - 1);
        let (from, to) = (found.span.start.column, found.span.end.column);
        let at: String = line
            .unwrap()
            .chars()
            .skip(from as usize - 1)
            .take((to - from) as usize)
            .collect();
        assert_eq!(at, under, "{sql}");
        let fix = found.suggested_fix.as_deref().unwrap();
        if !hint.is_empty() {
            assert!(fix.contains(hint), "{fix}");
        }
        assert_eq!(report.statements[0].status, Status::DoesNotFit);
        assert_eq!(report.statements[0].columns, None);
    }
}

#[test]
fn a_value_of_another_type_is_shown_at_the_value() {
    // The first reading has the types the values are sent as, the second
    // leaves them to the server; the next two put one of the two that differ
    // back, and the last has both put right.
    let reads = AtomicUsize::new(0);
    let shop = server(move |sql, _| {
        if let Some(reply) = catalogue(sql, &[], &[]) {
            return reply;
        }
        if [0, 2, 3].contains(&reads.fetch_add(1, Ordering::SeqCst)) {
            return Reply::Unread("42883", "operator does not exist: date = text", "", 40);
        }
        let types: Vec<u8> = [
            &[0, 3][..],
            &DATE.to_be_bytes(),
            &STATUS.to_be_bytes(),
            &[0, 0, 0, 23],
        ]
        .concat();
        Reply::Described(
            [
                message(b'1', b""),
                message(b't', &types),
                columns(&[("id", INT4), ("name", INT4)]),
            ]
            .concat(),
        )
    });
    let report = check(
        &shop,
        &one(
            "db_read",
            ITEM,
            "[Item]",
            "db_query(\"shop\", \"select id, name from items where due = $1 and status = $2 and id = $3\", \"2026-01-01\", 7, 8)",
        ),
    );
    let told: Vec<_> = report
        .diagnostics
        .iter()
        .map(|d| {
            let types = (d.expected_type.as_deref(), d.actual_type.as_deref());
            (d.id.as_str(), types, d.suggested_fix.as_deref().unwrap())
        })
        .collect();
    assert_eq!(
        told,
        [
            (
                "SFR-E0134",
                (Some("string"), Some("integer, read as int")),
                "Declare the field as the column is, `name: int`, or, if the field is right, have the query convert the column, `name::text as name`."
            ),
            (
                "SFR-E0133",
                (Some("date"), Some("string")),
                "Pass a value of the type `date`, or have the SQL convert it, `$1::date`."
            ),
            (
                "SFR-E0133",
                (Some("order_status"), Some("int")),
                "Pass the value as a `string`, and write `$2::order_status` in the SQL: the database then reads the text as a value of that type."
            ),
        ],
        "{}",
        shown(&report)
    );
    let line = &report.diagnostics[1].snippet;
    let at = line.find("\"2026").unwrap() as u32 + 1;
    assert_eq!(report.diagnostics[1].span.start.column, at);
    assert!(report.diagnostics[1].message.ends_with(
        "takes a value of the type date for `$1`, and this one, of the type `string`, is sent as text: SQLSTATE 42883: operator does not exist: date = text"
    ));
}

#[test]
fn the_rows_are_held_against_the_type_with_a_fix_for_each_problem() {
    let shop = server(|sql, _| {
        catalogue(sql, &[], &[("2", "items", "name"), ("3", "items", "note")]).unwrap_or_else(
            || {
                described(columns_from(
                    ITEMS,
                    &[
                        ("id", NUMERIC, 1),
                        ("name", TEXT, 2),
                        ("remark", TEXT, 3),
                        ("status", STATUS, 4),
                        ("made", 1184, 0),
                        ("price_amount", NUMERIC, 5),
                        ("price_currency", TEXT, 6),
                    ],
                ))
            },
        )
    });
    let item = "struct Item {\n    id: int,\n    name: string,\n    note: Option[string],\n    status: string,\n    made: date,\n    price: money[EUR]\n}\n\n";
    let report = check(
        &shop,
        &one(
            "db_read",
            item,
            "[Item]",
            "db_query(\"shop\", \"select * from items\")",
        ),
    );
    let fixes: Vec<_> = report
        .diagnostics
        .iter()
        .map(|d| (d.id.as_str(), d.suggested_fix.as_deref().unwrap()))
        .collect();
    assert_eq!(
        fixes,
        [
            ("SFR-E0134", "Declare the field as the column is, `id: decimal`, or, if the field is right, have the query convert the column, `id::bigint as id`."),
            ("SFR-E0134", "If `remark` is the one, write `remark as note` in the query."),
            ("SFR-E0134", "Have the query give it as a text, `status::text as status`."),
            ("SFR-E0134", "Take the day in the query, `made::date as made`."),
            ("SFR-E0134", "Declare the field, `remark: Option[string]`, or leave the column out of the query."),
            ("SFR-E0135", "Declare the field as an `Option`, `name: Option[string]`, or leave such rows out of the query, `where name is not null`. If the query leaves them out already, nothing is wrong."),
        ],
        "{}",
        shown(&report)
    );
    let messages = shown(&report);
    // The words of the run, and a type of the database's own by its name.
    assert!(messages.contains("the column `status` is of the type order_status, and the field `status` of `Item` is `string`"), "{messages}");
    assert_eq!(report.diagnostics[5].severity, Severity::Warning);
    assert!(messages.contains("whether this query can give such a row is not known"));
    assert_eq!(
        report.statements[0].row.as_deref(),
        Some("struct Item {\n    id: decimal,\n    name: Option[string],\n    remark: Option[string],\n    // a order_status: select `status::text as status`\n    status: string,\n    // a timestamp with time zone: select `made::text as made`\n    made: string,\n    price: money[EUR]\n}")
    );
    let json = serde_json::to_value(&report).unwrap();
    let column = &json["statements"][0]["columns"][1];
    assert_eq!(
        *column,
        serde_json::json!({"name": "name", "type": "text", "may_be_null": true})
    );
    assert_eq!(json["statements"][0]["status"], "does_not_fit");
}

#[test]
fn a_warning_alone_does_not_fail_the_check() {
    let shop = server(|sql, _| {
        catalogue(sql, &[], &[("1", "items", "name")])
            .unwrap_or_else(|| described(columns_from(ITEMS, &[("n", TEXT, 2)])))
    });
    let secret = check(
        &shop,
        &one(
            "db_read",
            "",
            "[secret[string]]",
            "db_query(\"shop\", \"select name as n from items\")",
        ),
    );
    // What the fix says to write is still a secret.
    let fix = secret.diagnostics[0].suggested_fix.as_deref().unwrap();
    assert!(fix.contains("`Option[secret[string]]`"), "{fix}");
    for (ty, warnings) in [("[string]", 1), ("[Option[string]]", 0)] {
        let call = "db_query(\"shop\", \"select name as n from items\")";
        let report = check(&shop, &one("db_read", "", ty, call));
        assert!(report.ok);
        assert_eq!(report.exit_code(), 0);
        assert_eq!(report.diagnostics.len(), warnings, "{}", shown(&report));
        assert_eq!(report.statements[0].status, Status::Fits);
    }
}

#[test]
fn rows_where_none_are_read_and_none_where_some_are() {
    let shop = server(|sql, _| match sql {
        "insert into items values (1)" => described(message(b'n', b"")),
        "delete from items returning id" => described(columns(&[("id", INT4)])),
        "select id, name from items" => described(columns(&[("id", INT4), ("name", TEXT)])),
        "select 1, 2" => described(columns(&[("?column?", INT4), ("?column?", INT4)])),
        _ => catalogue(sql, &[("public.items", "true")], &[]).unwrap(),
    });
    for (ty, call, message, fix) in [
        (
            "Item",
            "db_query_one(\"shop\", \"insert into items values (1)\")",
            "the statement returns no rows for `db_query_one`",
            "Add `returning id, name` at the end",
        ),
        (
            "int",
            "db_execute(\"shop\", \"delete from items returning id\")",
            "`db_execute` gives only their number",
            "a type for their columns, `id`.",
        ),
        (
            "[int]",
            "db_query(\"shop\", \"select id, name from items\")",
            "the query gives 2 columns, and the type is one int",
            "Declare a struct for the row, `struct Row { id: int, name: string }`",
        ),
        // No struct has fields of this name.
        (
            "[int]",
            "db_query(\"shop\", \"select 1, 2\")",
            "2 columns",
            "declare a struct with a field for each",
        ),
    ] {
        let report = check(&shop, &one("db_write", ITEM, ty, call));
        let [found] = &report.diagnostics[..] else {
            panic!("{call}: {}", shown(&report));
        };
        assert_eq!(found.id, "SFR-E0134");
        assert!(found.message.contains(message), "{}", found.message);
        let said = found.suggested_fix.as_deref().unwrap();
        assert!(said.contains(fix), "{said}");
        assert_eq!(report.statements[0].changes, ["public.items"]);
    }
}

#[test]
fn a_statement_that_writes_is_reported_where_the_file_says_it_reads() {
    for (locks, says) in [
        (
            &[("public.items", "true"), ("public.log", "false")][..],
            "changes `public.items`",
        ),
        (&[("public.items", "false")], "locks rows of `public.items`"),
        (&[], ""),
    ] {
        let answer = move |sql: &str, _: &[Option<String>]| {
            catalogue(sql, locks, &[]).unwrap_or_else(|| described(columns(&[("id", INT4)])))
        };
        let shop = server(answer);
        let call = "db_query(\"shop\", \"with x as (select 1) select id from x\")";
        let report = check(&shop, &one("db_read", "", "[int]", call));
        assert_eq!(report.ok, says.is_empty(), "{}", shown(&report));
        if let Some(found) = report.diagnostics.first() {
            assert_eq!(found.id, "SFR-E0136");
            assert!(found.message.contains(says), "{}", found.message);
            assert!(found
                .message
                .contains("every transaction of the program is READ ONLY"));
        }
        assert_eq!(report.statements[0].changes.len(), locks.len());
        // Whoever declares it may.
        assert!(check(&shop, &one("db_write", "", "[int]", call)).ok);
    }
}

#[test]
fn an_imported_file_is_checked_where_it_is() {
    let dir = std::env::temp_dir().join(format!("sarfar-dbcheck-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = "@allow(db_write: \"shop\")\n\nimport \"more.sfr\"\n\nmain {\n}\n";
    std::fs::write(dir.join("more.sfr"), "@allow(db_read: \"shop\")\n\n// é\npub more() -> Result[[int], string] {\n    return db_query(\"shop\", \"with x as (select 1) select prize from x\")\n}\n").unwrap();
    let path = dir.join("main.sfr");
    std::fs::write(&path, main).unwrap();
    let path = path.to_str().unwrap();
    let refuses = server(|_, _| Reply::Unread("42703", "no column", "", 29));
    let report = check_databases(path, main, &options(&refuses));
    let found = &report.diagnostics[0];
    assert!(found.file.ends_with("more.sfr"), "{}", found.file);
    assert_eq!((found.span.start.line, found.span.start.column), (5, 58));
    assert_eq!(
        found.snippet.chars().skip(57).take(5).collect::<String>(),
        "prize"
    );
    assert!(report.statements[0].file.ends_with("more.sfr"));

    // It says that it reads, and the file it is imported by may write.
    let writes = server(|sql, _| {
        catalogue(sql, &[("public.items", "true")], &[])
            .unwrap_or_else(|| described(columns(&[("prize", INT4)])))
    });
    let report = check_databases(path, main, &options(&writes));
    let found = &report.diagnostics[0];
    assert_eq!(found.id, "SFR-E0136");
    assert!(found
        .message
        .contains("tells a reader that it changes nothing"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn what_is_not_granted_or_does_not_check_asks_nobody() {
    let shop = server(|sql, _| panic!("asked: {sql}"));
    let two = "@allow(db_read: \"shop\")\n@allow(db_read: \"ledger\")\n\nmain {\n    a: Result[int, string] := db_query_one(\"shop\", \"select 1\")\n    b: Result[int, string] := db_query_one(\"ledger\", \"select 1\")\n}\n";
    let report = check(&shop, two);
    assert_eq!(report.exit_code(), 1);
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(report.diagnostics[0].id, "SFR-E0076");
    assert_eq!(report.diagnostics[0].span.start.line, 2);
    let fix = report.diagnostics[0].suggested_fix.as_deref().unwrap();
    assert!(fix.contains("`--allow-db-read ledger=postgres://"), "{fix}");

    let report = check(&shop, "main {\n    echo(nope)\n}\n");
    assert_eq!(
        (report.diagnostics[0].id.as_str(), report.exit_code()),
        ("SFR-E0006", 1)
    );
    // Nothing to ask is no reason to connect.
    let report = check(&shop, "main {\n}\n");
    assert!(report.ok && report.statements.is_empty());
    assert!(shop.log().is_empty(), "{:?}", shop.log());
}

#[test]
fn a_server_that_cannot_answer_is_not_the_programs_fault() {
    let five: String = (0..5)
        .map(|n| format!("f{n}() -> Result[int, string] {{\n    return db_query_one(\"shop\", \"select {n}\")\n}}\n\n"))
        .collect();
    let source = format!("@allow(db_read: \"shop\")\n\n{five}");
    // Each answer to the second statement; the first is taken.
    let cases: [(Reply, &str); 5] = [
        (Reply::Gone, "the connection"),
        (Reply::Silence, "took more than 1 second"),
        (
            Reply::Unread("57014", "canceling statement", "", 0),
            "did not read the statement within its time",
        ),
        (
            Reply::Described(message(b'T', &[0, 9, 1])),
            "does not speak PostgreSQL's protocol",
        ),
        (
            Reply::Described(message(b'D', &[0, 0])),
            "does not speak PostgreSQL's protocol",
        ),
    ];
    for (reply, says) in cases {
        let shop = server(move |sql, _| match sql {
            "select 0" => described(columns(&[("n", INT4)])),
            "select 1" => reply.clone(),
            _ => catalogue(sql, &[], &[]).unwrap(),
        });
        let mut options = options(&shop);
        options.databases.seconds = Some(1);
        let started = Instant::now();
        let report = check_databases("t.sfr", &source, &options);
        // One wait, not one for each statement that is left.
        assert!(started.elapsed().as_secs() < 7, "{:?}", started.elapsed());
        assert_eq!(report.exit_code(), 3);
        let [found] = &report.diagnostics[..] else {
            panic!("{}", shown(&report));
        };
        assert_eq!(found.id, "SFR-E0137");
        assert!(found.message.contains(says), "{}", found.message);
        assert!(found.message.contains("the 3 after it were not checked"));
        let checked: Vec<_> = report.statements.iter().map(|s| s.status).collect();
        assert_eq!(checked[0], Status::Fits);
        assert!(checked[1..].iter().all(|s| *s == Status::NotChecked));
    }
    // One statement the server cannot read now: the others are checked.
    let shop = server(|sql, _| match sql {
        "select 1" => Reply::Unread("53200", "out of memory", "", 0),
        sql if sql.contains("pg_catalog") => catalogue(sql, &[], &[]).unwrap(),
        _ => described(columns(&[("n", INT4)])),
    });
    let report = check(&shop, &source);
    assert_eq!((report.exit_code(), report.diagnostics.len()), (3, 1));
    let left = report
        .statements
        .iter()
        .filter(|s| s.status == Status::NotChecked);
    assert_eq!(left.count(), 1);
    // A catalogue that says nothing: the statements are checked, and what
    // it would have told is not passed over in silence.
    let shop = server(|sql, _| {
        if sql.contains("pg_catalog") {
            return Reply::Unread("42501", "permission denied for view pg_locks", "", 0);
        }
        described(columns(&[("n", INT4)]))
    });
    let report = check(&shop, &source);
    assert_eq!((report.exit_code(), report.diagnostics.len()), (0, 1));
    assert_eq!(report.diagnostics[0].severity, Severity::Warning);
    assert!(report.diagnostics[0]
        .message
        .contains("nothing is said of columns that may be NULL"));
}

#[test]
fn the_address_is_in_nothing_that_is_told() {
    let refusal = pg::refusal(
        "28P01",
        "password authentication failed for user \"tester\" at 127.0.0.1",
        "shop_db",
    );
    let source = one("db_read", "", "[int]", "db_query(\"shop\", \"select 1\")");
    for bytes in [
        refusal,
        pg::refusal("3D000", "database \"shop_db\" does not exist", ""),
    ] {
        let shop = pg::raw(bytes);
        let report = check(&shop, &source);
        assert_eq!(report.exit_code(), 3);
        let all = shown(&report) + &serde_json::to_string(&report).unwrap();
        assert!(all.contains("SQLSTATE"), "{all}");
        for hidden in ["tester", "shop_db", "127.0.0.1", &shop.port.to_string()] {
            assert!(!all.contains(hidden), "{hidden}: {all}");
        }
    }
    // One that refuses the user at the first statement, as a pooler does.
    let shop = server(|_, _| {
        let fatal = b"SFATAL\0VFATAL\0C28P01\0Mno password for \"tester\" at 127.0.0.1\0\0";
        Reply::Described(message(b'E', fatal))
    });
    let all = shown(&check(&shop, &source));
    assert!(
        all.contains("SQLSTATE 28P01: the server ended the session"),
        "{all}"
    );
    assert!(
        !all.contains("tester") && !all.contains("127.0.0.1"),
        "{all}"
    );
    // Nobody there.
    let mut options = RunOptions::default();
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let grant = format!("shop=postgres://tester@127.0.0.1:{port}/shop_db");
    options.databases.grant("", &grant, false).unwrap();
    options.databases.seconds = Some(5);
    let all = shown(&check_databases("t.sfr", &source, &options));
    assert!(all.contains("SFR-E0137"), "{all}");
    assert!(
        !all.contains("tester") && !all.contains(&port.to_string()),
        "{all}"
    );
}

#[test]
fn a_flood_of_columns_and_long_words_give_a_report_of_some_size() {
    let many: Vec<String> = (0..60_000).map(|n| format!("c{n}")).collect();
    let many: Vec<(&str, u32)> = many.iter().map(|name| (name.as_str(), STATUS)).collect();
    let flood = columns(&many);
    let long = "x\u{202e}".repeat(200_000);
    let named = columns(&[(long.as_str(), INT4)]);
    let shop = server(move |sql, _| match sql {
        "select 1" | "select 2" => described(flood.clone()),
        "select 3" => described(named.clone()),
        _ => catalogue(sql, &[], &[]).unwrap(),
    });
    let mut source = format!("@allow(db_read: \"shop\")\n\n{ITEM}");
    for n in 1..=3 {
        source.push_str(&format!(
            "f{n}() -> Result[Item, string] {{\n    return db_query_one(\"shop\", \"select {n}\")\n}}\n\n"
        ));
    }
    let report = check(&shop, &source);
    assert_eq!(report.exit_code(), 1);
    // Twenty problems of a statement, and none of the columns listed.
    assert_eq!(report.diagnostics.len(), 43, "{}", shown(&report));
    assert_eq!(report.statements[0].columns, None);
    let all = shown(&report) + &serde_json::to_string(&report).unwrap();
    assert!(all.len() < 200_000, "{}", all.len());
    assert!(!all.contains('\u{202e}'));

    // A message as long as one may be, and one that says it is longer.
    let words: &str = Box::leak("y".repeat(7 << 20).into_boxed_str());
    let longer = Reply::Described([&b"E"[..], &(17u32 << 20).to_be_bytes()].concat());
    for (reply, id, code) in [
        (Reply::Unread("42601", words, words, 1), "SFR-E0133", 1),
        (longer, "SFR-E0137", 3),
    ] {
        let shop = server(move |_, _| reply.clone());
        let report = check(&shop, &source);
        assert_eq!(report.exit_code(), code, "{}", shown(&report));
        assert_eq!(report.diagnostics[0].id, id);
        assert!(shown(&report).len() < 5_000);
    }
}

#[test]
fn damaged_descriptions_never_panic_and_never_pass_as_whole() {
    let good = [
        message(b'1', b""),
        message(b't', &[0, 0]),
        columns_from(ITEMS, &[("id", INT4, 1), ("name", TEXT, 2)]),
    ]
    .concat();
    // Every byte changed, and every length cut.
    let mut damaged: Vec<Vec<u8>> = (0..good.len())
        .flat_map(|at| {
            [0x00, 0x01, 0x7f, 0xff].map(|with| {
                let mut bytes = good.clone();
                bytes[at] ^= with;
                bytes
            })
        })
        .collect();
    damaged.extend((0..good.len()).map(|at| good[..at].to_vec()));
    let source = one(
        "db_read",
        ITEM,
        "[Item]",
        "db_query(\"shop\", \"select 1\")",
    );
    let whole = check(
        &server({
            let good = good.clone();
            move |sql, _| catalogue(sql, &[], &[]).unwrap_or_else(|| Reply::Described(good.clone()))
        }),
        &source,
    );
    assert!(whole.ok, "{}", shown(&whole));
    let count = damaged.len();
    let next = AtomicUsize::new(0);
    let shop = server(move |sql, _| {
        catalogue(sql, &[], &[]).unwrap_or_else(|| {
            let at = next.fetch_add(1, Ordering::SeqCst);
            Reply::Described(damaged[at % damaged.len()].clone())
        })
    });
    let mut options = options(&shop);
    options.databases.seconds = Some(1);
    // Those that announce more than they send wait for their second.
    let reports = std::sync::Mutex::new(Vec::new());
    let left = std::sync::Mutex::new(0..count);
    std::thread::scope(|scope| {
        for _ in 0..32 {
            scope.spawn(|| {
                while left.lock().unwrap().next().is_some() {
                    let report = check_databases("t.sfr", &source, &options);
                    reports.lock().unwrap().push(report);
                }
            });
        }
    });
    for report in reports.into_inner().unwrap() {
        // What still reads as a description is taken for one; the rest is
        // a finding.
        if report.ok {
            assert_eq!(report.statements[0].status, Status::Fits);
            assert_eq!(report.statements[0].columns.as_ref().unwrap().len(), 2);
        } else {
            assert!(!report.diagnostics.is_empty());
            assert_ne!(report.statements[0].status, Status::Fits);
        }
    }
}
