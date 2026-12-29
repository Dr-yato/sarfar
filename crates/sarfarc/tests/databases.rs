//! Databases (`docs/databases.md`): what the checker refuses, what is sent
//! and what is made of the answers, how transactions end, and that no server,
//! however broken or hostile, does more than fail a call. Every server here
//! is the one of `support/pg.rs`; `databases_real.rs` has the same rules
//! against PostgreSQL.

use sarfarc::{
    check_source, check_source_with, render_human, run_source_with, test_source_with, AuditOptions,
    AuditTo, Report, RunOptions,
};

#[path = "support/pg.rs"]
mod pg;

use pg::{cells, server, Commit, Reply, Server, DATE, INT4, INT8, NUMERIC, TEXT};

fn options(server: &Server) -> RunOptions {
    let mut options = RunOptions {
        audit: Some(AuditOptions {
            to: AuditTo::Report,
            max_records: 1000,
            max_bytes: 1 << 20,
        }),
        ..RunOptions::default()
    };
    options.databases.seconds = Some(10);
    options
        .databases
        .grant("--allow-db-write", &server.grant(), true)
        .unwrap();
    options
}

fn run(server: &Server, source: &str) -> Report {
    run_source_with("shop.sfr", source, &options(server))
}

/// Run a program that has to end well, and give what it printed.
fn printed(server: &Server, source: &str) -> String {
    let report = run(server, source);
    assert!(report.ok, "{source}\n{}", render_human(&report.diagnostics));
    report.stdout
}

fn writes(code: &str) -> String {
    format!("@allow(db_write: \"shop\")\n\n{code}")
}

/// A program whose `main` prints the error of one call.
fn error_of(call: &str) -> String {
    writes(&format!(
        "struct Item {{\n    id: int,\n    name: string\n}}\n\nmain {{\n    r: Result[[Item], string] := {call}\n    match r {{\n        Ok(items) {{\n            echo(\"ok: {{items}}\")\n        }}\n        Err(error) {{\n            echo(error)\n        }}\n    }}\n}}\n"
    ))
}

const SELECT: &str = "db_query(\"shop\", \"select id, name from items\")";

/// The kinds and the main fields of the log's records about databases.
fn log_of(report: &Report) -> Vec<String> {
    report
        .audit
        .iter()
        .filter_map(|record| {
            let json = serde_json::to_value(record).unwrap();
            let text = |key: &str| json[key].as_str().unwrap_or("-").to_string();
            match json["record"].as_str().unwrap() {
                "database" => Some(format!(
                    "{} | {} | {} | {} | {}",
                    text("statement"),
                    json["parameters"],
                    json["rows"],
                    text("error"),
                    json["transaction"]
                )),
                "transaction" => Some(format!("{} {}", text("action"), text("error"))),
                _ => None,
            }
        })
        .collect()
}

// ------------------------------------------------------------- the checker

#[test]
fn what_the_checker_refuses() {
    let main = |code: &str| {
        writes(&format!(
            "struct A {{\n    id: int\n}}\n\nmain {{\n    n := 1\n    s := \"x\"\n    {code}\n}}\n"
        ))
    };
    for (code, id, says) in [
        // The SQL and the name are literals.
        ("db_execute(\"shop\", s)", "SFR-E0124", "written out"),
        (
            "db_execute(\"shop\", \"delete from t where a = {n}\")",
            "SFR-E0124",
            "written out",
        ),
        (
            "db_execute(\"shop\", \"delete from t\" + \" where a = 1\" + \"\")",
            "SFR-E0124",
            "several with `+`",
        ),
        (
            "db_execute(\"shop\", \"delete from t where a = \" + s)",
            "SFR-E0124",
            "written out",
        ),
        (
            "db_execute(s, \"delete from t\")",
            "SFR-E0124",
            "name written out",
        ),
        (
            "db_execute(\"sh{n}\", \"delete from t\")",
            "SFR-E0124",
            "name written out",
        ),
        (
            "db_execute(\"my shop\", \"delete from t\")",
            "SFR-E0124",
            "not the name",
        ),
        (
            "x := db_transaction(s, fn() -> Result[int, string] { Result.Ok(value: 1) })",
            "SFR-E0124",
            "name written out",
        ),
        // One statement, of a kind a program sends.
        ("db_execute(\"shop\", \"\")", "SFR-E0124", "empty"),
        (
            "db_execute(\"shop\", \"delete from t; delete from u\")",
            "SFR-E0124",
            "more than one",
        ),
        (
            "db_execute(\"shop\", \"drop table t\")",
            "SFR-E0124",
            "`drop`",
        ),
        ("db_execute(\"shop\", \"commit\")", "SFR-E0124", "`commit`"),
        (
            "db_execute(\"shop\", \"select 1\")",
            "SFR-E0124",
            "this one reads",
        ),
        // A parameter for each value.
        (
            "db_execute(\"shop\", \"delete from t where a = $1\")",
            "SFR-E0124",
            "1 parameter, and no value follows it",
        ),
        (
            "db_execute(\"shop\", \"delete from t\", n)",
            "SFR-E0124",
            "no parameter, and 1 value follows it",
        ),
        (
            "db_execute(\"shop\", \"delete from t where a = $2\", n, n)",
            "SFR-E0124",
            "`$2` and not `$1`",
        ),
        (
            "db_execute(\"shop\", \"delete from t where a = '$1'\", n)",
            "SFR-E0124",
            "no parameter",
        ),
        // Values a parameter carries.
        (
            "db_execute(\"shop\", \"delete from t where a = $1\", money(1d, \"EUR\"))",
            "SFR-E0125",
            "money",
        ),
        (
            "db_execute(\"shop\", \"delete from t where a = $1\", [n])",
            "SFR-E0125",
            "[int]",
        ),
        (
            "db_execute(\"shop\", \"delete from t where a = $1\", A(id: 1))",
            "SFR-E0125",
            "`A`",
        ),
        (
            "db_execute(\"shop\", \"delete from t where a = $1\", secret(n))",
            "SFR-E0117",
            "a secret",
        ),
        // The type comes from the place.
        (
            "x := db_query(\"shop\", \"select 1\")",
            "SFR-E0048",
            "does not say",
        ),
        (
            "x: [int] := db_query(\"shop\", \"select 1\")",
            "SFR-E0048",
            "returns a `Result`",
        ),
        (
            "x: int := db_query(\"shop\", \"select 1\")?",
            "SFR-E0048",
            "every row",
        ),
        (
            "x: [int] := db_query_one(\"shop\", \"select 1\")?",
            "SFR-E0125",
            "`[int]`",
        ),
        (
            "x: int := db_query_optional(\"shop\", \"select 1\")?",
            "SFR-E0048",
            "one row or none",
        ),
        (
            "x: Option[Option[int]] := db_query_optional(\"shop\", \"select 1\")?",
            "SFR-E0125",
            "Option[int]",
        ),
        (
            "x: money := db_query_one(\"shop\", \"select 1\")?",
            "SFR-E0125",
            "money",
        ),
        (
            "x: (int, int) := db_query_one(\"shop\", \"select 1\")?",
            "SFR-E0125",
            "(int, int)",
        ),
        (
            "x: Rounding := db_query_one(\"shop\", \"select 1\")?",
            "SFR-E0125",
            "Rounding",
        ),
        // Not a value, not a method.
        ("f := db_query", "SFR-E0010", "cannot be used as a value"),
        (
            "f: fn(string, fn() -> Result[int, string]) -> Result[int, string] := db_transaction",
            "SFR-E0010",
            "cannot be used as a value",
        ),
        ("db_execute(\"shop\")", "SFR-E0009", "db_execute"),
    ] {
        let report = check_source("t.sfr", &main(code));
        let first = report.diagnostics.first();
        let shown = render_human(&report.diagnostics);
        assert_eq!(first.map(|d| d.id.as_str()), Some(id), "{code}\n{shown}");
        assert!(first.unwrap().message.contains(says), "{code}\n{shown}");
        assert!(first.unwrap().suggested_fix.is_some(), "{code}");
    }
}

#[test]
fn the_fields_of_a_row_are_plain_and_take_columns_of_their_own() {
    for (fields, says) in [
        ("a: [int]", "field `a` is a `[int]`"),
        ("a: B", "field `a` is a `B`"),
        ("a: Rounding", "field `a` is a `Rounding`"),
        ("a: Option[Option[int]]", "Option[Option[int]]"),
        ("a: Map[string, int]", "Map[string, int]"),
        ("a: money,\n    a_amount: decimal", "the column `a_amount`"),
        (
            "a_currency: string,\n    a: money[EUR]",
            "the column `a_currency`",
        ),
    ] {
        let source = writes(&format!("struct B {{\n    x: int\n}}\n\nstruct A {{\n    {fields}\n}}\n\nmain {{\n    x: [A] := db_query(\"shop\", \"select 1\")?\n    echo(x)\n}}\n"));
        let report = check_source("t.sfr", &source);
        let shown = render_human(&report.diagnostics);
        assert_eq!(report.diagnostics[0].id, "SFR-E0125", "{shown}");
        assert!(report.diagnostics[0].message.contains(says), "{shown}");
    }
    let source = writes("struct A[T] {\n    a: Option[T],\n    b: secret[string],\n    c: Option[secret[int]],\n    d: Option[money],\n    e: float := 1.0\n}\n\nmain {\n    x: [A[date]] := db_query(\"shop\", \"select 1\")?\n    echo(redact(x))\n}\n");
    let report = check_source("t.sfr", &source);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
}

#[test]
fn a_file_declares_every_database_it_uses_by_name() {
    let read = "x: [int] := db_query(\"shop\", \"select 1\")?";
    let write = "x := db_execute(\"shop\", \"delete from t\")?";
    let changes = "x: [int] := db_query(\"shop\", \"delete from t returning a\")?";
    let tx = "x := db_transaction(\"shop\", fn() -> Result[int, string] { Result.Ok(value: 1) })?";
    for (declares, code, says) in [
        (
            "",
            read,
            Some("without declaring `@allow(db_read: \"shop\")`"),
        ),
        (
            "",
            write,
            Some("without declaring `@allow(db_write: \"shop\")`"),
        ),
        (
            "",
            tx,
            Some("`db_transaction` on the database `shop` without declaring"),
        ),
        ("@allow(db_read: \"shop\")", read, None),
        ("@allow(db_read: \"shop\")", tx, None),
        ("@allow(db_write: \"shop\")", read, None),
        ("@allow(db_write: \"shop\")", write, None),
        (
            "@allow(db_read: \"shop\")",
            write,
            Some("which this file only reads"),
        ),
        (
            "@allow(db_read: \"shop\")",
            changes,
            Some("which this file only reads"),
        ),
        ("@allow(db_read: \"Shop\")", read, Some("not used")),
        ("@allow(db_read)", read, Some("does not name a database")),
        (
            "@allow(db_read: \"\")",
            read,
            Some("does not name a database"),
        ),
        (
            "@allow(db_read: \"a b\")",
            read,
            Some("does not name a database"),
        ),
        (
            "@allow(db_read: \"shop\")\n@allow(db_write: \"shop\")",
            read,
            Some("declared twice"),
        ),
        (
            "@allow(db_read: \"shop\")\n@allow(db_read: \"other\")",
            read,
            Some("`@allow(db_read: \"other\")` is not used"),
        ),
    ] {
        let source = format!("{declares}\n\nmain {{\n    {code}\n    echo(x)\n}}\n");
        let report = check_source("t.sfr", &source);
        let shown = render_human(&report.diagnostics);
        match says {
            None => assert!(report.ok, "{source}\n{shown}"),
            Some(says) => {
                assert!(
                    report.diagnostics.iter().all(|d| d.id == "SFR-E0075"),
                    "{shown}"
                );
                assert!(shown.contains(says), "{source}\n{shown}");
            }
        }
    }
    // A program that declares a database declares its files too.
    let report = check_source("t.sfr", &format!("@allow(db_read: \"shop\")\n\nmain {{\n    {read}\n    echo(x)\n    echo(read_file(\"a\").is_ok())\n}}\n"));
    assert!(render_human(&report.diagnostics).contains("`read_file` without declaring"));
}

#[test]
fn an_imported_file_declares_its_own_and_the_file_run_covers_it() {
    let dir = std::env::temp_dir().join(format!("sarfar-db-import-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "@allow(db_write: \"shop\")\n\npub clean() -> Result[int, string] {\n    return db_execute(\"shop\", \"delete from t\")\n}\n",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    let check = |declares: &str| {
        let source =
            format!("{declares}import \"lib.sfr\" as lib\n\nmain {{\n    echo(lib.clean())\n}}\n");
        render_human(&check_source(main.to_str().unwrap(), &source).diagnostics)
    };
    assert!(check("").contains("is not covered by the file you run"));
    assert!(check("@allow(db_read: \"shop\")\n").contains("in place of `@allow(db_read"));
    assert_eq!(check("@allow(db_write: \"shop\")\n"), "");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_contract_and_a_constant_reach_no_database() {
    let clause = writes("count_all() -> int {\n    n: Result[int, string] := db_query_one(\"shop\", \"select 1\")\n    return n.unwrap_or(0)\n}\n\nf(x: int) -> int\n    requires x < count_all()\n{\n    return x\n}\n\nmain {\n    echo(f(1))\n}\n");
    assert_eq!(
        check_source("t.sfr", &clause).diagnostics[0].id,
        "SFR-E0106"
    );
    let constant =
        writes("const N := db_execute(\"shop\", \"delete from t\")\n\nmain {\n    echo(1)\n}\n");
    assert_eq!(
        check_source("t.sfr", &constant).diagnostics[0].id,
        "SFR-E0062"
    );
}

#[test]
fn the_built_ins_of_the_prelude_are_nobody_elses() {
    for name in ["db_begin", "db_commit", "db_rollback"] {
        let source = writes(&format!("main {{\n    echo({name}(\"shop\"))\n}}\n"));
        assert_eq!(
            check_source("t.sfr", &source).diagnostics[0].id,
            "SFR-E0006",
            "{name}"
        );
    }
    for name in [
        "db_query",
        "db_query_one",
        "db_query_optional",
        "db_execute",
        "db_transaction",
    ] {
        let source = format!("{name}() -> int {{\n    return 1\n}}\n\nmain {{\n    echo(1)\n}}\n");
        assert_eq!(
            check_source("t.sfr", &source).diagnostics[0].id,
            "SFR-E0007",
            "{name}"
        );
    }
}

#[test]
fn the_review_lists_every_statement() {
    let source = writes("main {\n    x: [decimal] := db_query(\"shop\", \"select price\\n  from items where id = $1\", 7)?\n    echo(x)\n    echo(db_execute(\"shop\", \"delete from items\"))\n}\n");
    let options = RunOptions {
        strict: true,
        ..RunOptions::default()
    };
    let report = check_source_with("t.sfr", &source, &options);
    let review = report.review.as_ref().unwrap();
    let statements: Vec<(&str, &str, u32)> = review
        .statements
        .iter()
        .map(|s| (s.builtin.as_str(), s.sql.as_str(), s.line))
        .collect();
    assert_eq!(
        statements,
        [
            ("db_query", "select price\n  from items where id = $1", 4),
            ("db_execute", "delete from items", 6)
        ]
    );
    let doors: Vec<String> = review
        .doorways
        .iter()
        .filter(|d| d.value == "database, exact")
        .map(|d| format!("{} {}", d.direction, d.builtin))
        .collect();
    assert_eq!(doors, ["leaves db_query", "enters db_query"]);
    let shown = review.render_human();
    assert!(
        shown.contains("with `db_query` in main: select price from items where id = $1\n"),
        "{shown}"
    );
    assert_eq!(report.capabilities[0].kind, "db_write");
    assert_eq!(report.capabilities[0].name.as_deref(), Some("shop"));
}

// ------------------------------------------------------- rows and values

#[test]
fn rows_become_typed_values_and_values_go_beside_the_sql() {
    let shop = server(|sql, _| {
        match sql {
        "select id, name, due, vat, price as price_amount, currency as price_currency from items where id > $1 and name <> $2 and vat = $3 and due < $4 and ok = $5 and x = $6 and note is not distinct from $7" => Reply::Rows(
            vec![("price_currency", TEXT), ("id", INT4), ("name", TEXT), ("due", DATE), ("vat", NUMERIC), ("price_amount", NUMERIC)],
            vec![
                cells(&["EUR", "7", "it's; drop table items --", "2026-02-28", "0.190", "19.99"]),
                cells(&["EUR", "8", "NULL2", "NULL", "0", "5"]),
            ],
        ),
        "update items set name = $1" => Reply::Done("UPDATE 12"),
        "select id from items where id = $1" => Reply::Rows(vec![("id", INT8)], vec![]),
        "select max(id) from items" => Reply::Rows(vec![("max", INT4)], vec![cells(&["NULL"])]),
        other => panic!("{other}"),
    }
    });
    let out = printed(
        &shop,
        &writes("struct Item {\n    id: int,\n    name: string,\n    due: Option[date],\n    vat: decimal,\n    price: money[EUR]\n}\n\nmain {\n    note: Option[string] := Option.None\n    name := \"'; drop table items; --\"\n    items: [Item] := db_query(\"shop\", \"select id, name, due, vat, price as price_amount, currency as price_currency from items where id > $1 and name <> $2 and vat = $3 and due < $4 and ok = $5 and x = $6 and note is not distinct from $7\", 6, &name, 0.190d, date(2026, 12, 31), true, 1.5, note)?\n    for item in items {\n        echo(item)\n    }\n    echo(db_execute(\"shop\", \"update items set name = $1\", name))\n    none: Result[Option[int], string] := db_query_optional(\"shop\", \"select id from items where id = $1\", 1)\n    echo(none)\n    largest: Option[int] := db_query_one(\"shop\", \"select max(id) from items\")?\n    echo(largest)\n    echo(name)\n}\n"),
    );
    assert_eq!(
        out,
        "Item(id: 7, name: \"it's; drop table items --\", due: Option.Some(value: 2026-02-28), vat: 0.190, price: EUR 19.99)\n\
         Item(id: 8, name: \"NULL2\", due: Option.None, vat: 0, price: EUR 5.00)\n\
         Result.Ok(value: 12)\nResult.Ok(value: Option.None)\nOption.None\n'; drop table items; --\n"
    );
    let log = shop.log_with("closed");
    assert_eq!(log.iter().filter(|l| *l == "connect").count(), 1, "{log:?}");
    assert_eq!(
        log[1],
        "begin isolation level serializable read write; set local statement_timeout = 10000; set local extra_float_digits = 3"
    );
    assert!(
        log[2].ends_with(" <- 6, '; drop table items; --, 0.190, 2026-12-31, true, 1.5, NULL"),
        "{}",
        log[2]
    );
    assert_eq!(log[3], "commit");
    assert_eq!(log[log.len() - 2..], ["terminate", "closed"]);
}

#[test]
fn a_result_that_does_not_fit_is_an_err_that_says_why() {
    let rows = |columns: &[(&'static str, u32)], list: &[&[&str]]| {
        let columns = columns.to_vec();
        let list: Vec<_> = list.iter().map(|row| cells(row)).collect();
        server(move |_, _| Reply::Rows(columns.clone(), list.clone()))
    };
    const GOOD: &[(&str, u32)] = &[("id", INT4), ("name", TEXT)];
    for (columns, list, says) in [
        (
            GOOD,
            &[&["1", "a"][..], &["2", "NULL"]][..],
            "$[1].name: NULL",
        ),
        (
            &[("id", TEXT), ("name", TEXT)],
            &[],
            "`id` is of the type text, and the field `id` of `Item` is `int`",
        ),
        (
            &[("id", INT4)],
            &[],
            "no column `name` for the field `name` of `Item`: it gives `id`",
        ),
        (
            &[("id", INT4), ("name", TEXT), ("more", TEXT)],
            &[],
            "a column `more`",
        ),
        (
            &[("id", INT4), ("name", TEXT), ("id", INT4)],
            &[],
            "two columns the name `id`",
        ),
        (GOOD, &[&["one", "a"]], "$[0].id: `one` is not"),
    ] {
        let shop = rows(columns, list);
        let report = run(&shop, &error_of(SELECT));
        assert!(report.stdout.contains(says), "{}", report.stdout);
        // What does not fit is not kept either, and the session goes on or
        // is closed.
        let log = shop.log_with("closed");
        assert!(!log.contains(&"commit".to_string()), "{log:?}");
    }
    // And each of the three queries takes its number of rows.
    let one = |kind: &str, ty: &str, n: usize| {
        let shop = server(move |_, _| Reply::Rows(vec![("n", INT8)], vec![cells(&["1"]); n]));
        printed(&shop, &writes(&format!("main {{\n    r: Result[{ty}, string] := {kind}(\"shop\", \"select n\")\n    echo(r)\n}}\n")))
    };
    assert_eq!(one("db_query", "[int]", 3), "Result.Ok(value: [1, 1, 1])\n");
    assert_eq!(one("db_query_one", "int", 1), "Result.Ok(value: 1)\n");
    assert!(one("db_query_one", "int", 0).contains("found no row"));
    assert!(one("db_query_one", "int", 2).contains("more than one row"));
    assert!(one("db_query_one", "int", 9).contains("more than one row"));
    assert_eq!(
        one("db_query_optional", "Option[int]", 1),
        "Result.Ok(value: Option.Some(value: 1))\n"
    );
    assert!(one("db_query_optional", "Option[int]", 9).contains("more than one row"));
}

#[test]
fn a_statement_that_does_not_fit_its_built_in_never_runs() {
    let shop = server(|sql, _| {
        if sql.contains("returning") {
            Reply::Rows(vec![("id", INT8)], vec![cells(&["1"])])
        } else {
            Reply::Done("DELETE 3")
        }
    });
    let out = printed(&shop, &writes("main {\n    echo(db_execute(\"shop\", \"delete from t returning id\"))\n    r: Result[[int], string] := db_query(\"shop\", \"delete from t\")\n    echo(r)\n    wrong: Result[[string], string] := db_query(\"shop\", \"delete from t returning id\")\n    echo(wrong)\n}\n"));
    assert!(out.contains("leave out `returning`"), "{out}");
    assert!(out.contains("add `returning`"), "{out}");
    assert!(out.contains("bigint"), "{out}");
    let log = shop.log_with("closed");
    assert!(!log.iter().any(|l| l.starts_with("delete")), "{log:?}");
    assert_eq!(
        log.iter().filter(|l| *l == "rollback").count(),
        3,
        "{log:?}"
    );
}

#[test]
fn an_invariant_holds_for_every_row_before_anything_is_kept() {
    let shop = server(|_, _| {
        Reply::Rows(
            vec![("id", INT8), ("stock", INT8)],
            vec![cells(&["1", "5"]), cells(&["2", "-1"])],
        )
    });
    let out = printed(&shop, &writes("struct Item {\n    id: int,\n    stock: int\n    invariant stock >= 0\n}\n\nmain {\n    r: Result[[Item], string] := db_query(\"shop\", \"update items set stock = stock - 1 returning id, stock\")\n    echo(r)\n}\n"));
    assert_eq!(
        out,
        "Result.Err(error: \"$[1]: this `Item` does not meet `invariant stock >= 0`\")\n"
    );
    let log = shop.log_with("closed");
    assert!(
        log.contains(&"rollback".to_string()) && !log.contains(&"commit".to_string()),
        "{log:?}"
    );
}

#[test]
fn a_refusal_gives_the_code_and_the_message_and_not_the_data() {
    let shop = server(|_, _| {
        Reply::Refuse(
            "23505",
            "duplicate key value violates unique constraint \"u\"",
            "Key (email)=(ann@example.com) already exists.",
        )
    });
    let source = writes("main {\n    match db_execute(\"shop\", \"insert into u values ($1)\", \"ann@example.com\") {\n        Ok(n) {\n            echo(n)\n        }\n        Err(error) {\n            echo(starts_with(error, \"SQLSTATE 23505:\"))\n            echo(error)\n        }\n    }\n}\n");
    let report = run(&shop, &source);
    assert_eq!(
        report.stdout,
        "true\nSQLSTATE 23505: duplicate key value violates unique constraint \"u\" (database `shop`)\n"
    );
    let log = serde_json::to_string(&report.audit).unwrap();
    assert!(!log.contains("ann@") && log.contains("\"23505\""), "{log}");
}

// ---------------------------------------------------------- transactions

fn transfer(body: &str) -> String {
    writes(&format!("struct Card {{\n    n: int\n    invariant n > 0\n}}\n\ntransfer() -> Result[int, string] {{\n    return db_transaction(\"shop\", fn() -> Result[int, string] {{\n        a := db_execute(\"shop\", \"update a set x = $1\", 1)?\n        {body}\n    }})\n}}\n\nmain {{\n    echo(transfer())\n    echo(\"after\")\n}}\n"))
}

fn updates() -> impl Fn(&str, &[Option<String>]) -> Reply + Send + Sync + 'static {
    |sql, _| match sql {
        "bad" => unreachable!(),
        _ if sql.starts_with("delete") => Reply::Refuse("23503", "still referenced", "Key 7"),
        _ if sql.starts_with("select") => Reply::Rows(vec![("n", TEXT)], vec![cells(&["x"])]),
        _ => Reply::Done("UPDATE 1"),
    }
}

#[test]
fn a_transaction_is_kept_on_ok_and_taken_back_on_every_other_end() {
    for (body, out, end, log) in [
        ("return Result.Ok(value: a)", "Result.Ok(value: 1)\nafter\n", "commit", vec!["begin -", "update a set x = $1 | 1 | 1 | - | true", "commit -"]),
        ("return Result.Err(error: \"no\")", "Result.Err(error: \"no\")\nafter\n", "rollback", vec!["begin -", "update a set x = $1 | 1 | 1 | - | true", "rollback -"]),
        ("b := db_execute(\"shop\", \"delete from b\")?\n        return Result.Ok(value: b)", "Result.Err(error: \"SQLSTATE 23503: still referenced (database `shop`)\")\nafter\n", "rollback", vec!["begin -", "update a set x = $1 | 1 | 1 | - | true", "delete from b | 0 | null | 23503 | true", "rollback -"]),
        // A failure nobody passed on keeps nothing either.
        ("b := db_execute(\"shop\", \"delete from b\").unwrap_or(0)\n        return Result.Ok(value: b)", "Result.Err(error: \"the transaction was rolled back, though its function returned `Ok`: a statement in it had failed, so nothing of it was kept\")\nafter\n", "rollback", vec!["begin -", "update a set x = $1 | 1 | 1 | - | true", "delete from b | 0 | null | 23503 | true", "rollback -"]),
        ("n: Result[int, string] := db_query_one(\"shop\", \"select n\")\n        c := db_execute(\"shop\", \"update c set x = 1\")\n        echo(c.is_ok())\n        return Result.Ok(value: 1)", "false\nResult.Err(error: \"the transaction was rolled back, though its function returned `Ok`: a statement in it had failed, so nothing of it was kept\")\nafter\n", "rollback", vec!["begin -", "update a set x = $1 | 1 | 1 | - | true", "select n | 0 | null | columns | true", "update c set x = 1 | 0 | null | 25P02 | true", "rollback -"]),
        // The program stops.
        ("panic(\"stop\")", "", "terminate", vec!["begin -", "update a set x = $1 | 1 | 1 | - | true", "rollback -"]),
        ("c := Card(n: a - 1)\n        return Result.Ok(value: c.n)", "", "terminate", vec!["begin -", "update a set x = $1 | 1 | 1 | - | true", "rollback -"]),
        ("return Result.Ok(value: 1 / (a - 1))", "", "terminate", vec!["begin -", "update a set x = $1 | 1 | 1 | - | true", "rollback -"]),
        ("return db_transaction(\"shop\", fn() -> Result[int, string] { Result.Ok(value: 1) })", "", "terminate", vec!["begin -", "update a set x = $1 | 1 | 1 | - | true", "rollback -"]),
    ] {
        let shop = server(updates());
        let report = run(&shop, &transfer(body));
        assert_eq!(report.stdout, out, "{body}\n{}", render_human(&report.diagnostics));
        assert_eq!(report.ok, !out.is_empty(), "{body}");
        assert_eq!(log_of(&report), log, "{body}");
        let sent = shop.log_with("closed");
        assert!(sent.iter().any(|l| l == end), "{body}: {sent:?}");
        assert_eq!(sent.iter().any(|l| l == "commit"), end == "commit", "{body}: {sent:?}");
    }
}

#[test]
fn a_transaction_inside_another_stops_the_program() {
    let shop = server(updates());
    let report = run(
        &shop,
        &transfer(
            "return db_transaction(\"shop\", fn() -> Result[int, string] { Result.Ok(value: 1) })",
        ),
    );
    let shown = render_human(&report.diagnostics);
    assert_eq!(report.diagnostics[0].id, "SFR-E0127", "{shown}");
    assert!(shown.contains("is open (line 9)"), "{shown}");
}

#[test]
fn a_limit_in_a_transaction_keeps_nothing() {
    let body = "mut xs := [1]\n        while true {\n            push(&mut xs, len(xs))\n        }\n        return Result.Ok(value: 1)";
    for (id, limit) in [
        ("SFR-E0064", (Some(20_000), None, false, 1000)),
        ("SFR-E0109", (None, Some(200_000), false, 1000)),
        // A full log under strict mode.
        ("SFR-E0111", (None, None, true, 1)),
    ] {
        let shop = server(updates());
        let (steps, memory, strict, records) = limit;
        let options = RunOptions {
            max_steps: steps,
            max_memory: memory,
            strict,
            audit: Some(AuditOptions {
                to: AuditTo::Report,
                max_records: records,
                max_bytes: 1 << 20,
            }),
            ..options(&shop)
        };
        let report = run_source_with("shop.sfr", &transfer(body), &options);
        assert_eq!(
            report.diagnostics[0].id,
            id,
            "{}",
            render_human(&report.diagnostics)
        );
        let sent = shop.log_with("closed");
        assert!(!sent.iter().any(|l| l == "commit"), "{id}: {sent:?}");
    }
}

#[test]
fn a_log_that_is_full_stops_the_program_before_a_commit() {
    // Two records are taken: `begin` and the statement. The commit is the
    // third, so it is not made; a statement alone is one, and is.
    let run_with = |source: &str, records: u64| {
        let shop = server(updates());
        let options = RunOptions {
            strict: true,
            audit: Some(AuditOptions {
                to: AuditTo::Report,
                max_records: records,
                max_bytes: 1 << 20,
            }),
            ..options(&shop)
        };
        let report = run_source_with("shop.sfr", source, &options);
        let committed = shop.log_with("closed").contains(&"commit".to_string());
        (report.diagnostics.first().map(|d| d.id.clone()), committed)
    };
    let whole = transfer("return Result.Ok(value: a)");
    assert_eq!(run_with(&whole, 2), (Some("SFR-E0111".into()), false));
    assert_eq!(run_with(&whole, 3), (None, true));
    let alone = writes("main {\n    echo(db_execute(\"shop\", \"update a set x = 1\"))\n}\n");
    assert_eq!(run_with(&alone, 0), (Some("SFR-E0111".into()), false));
    assert_eq!(run_with(&alone, 1), (None, true));
}

#[test]
fn a_commit_that_fails_is_an_err_and_in_the_log() {
    for (commit, says, action) in [
        (
            Commit::Refused,
            "SQLSTATE 40001: could not serialize access",
            "commit_failed 40001",
        ),
        (
            Commit::RolledBack,
            "rolled the transaction back in place of committing it",
            "commit_failed 25P02",
        ),
        (
            Commit::Gone,
            "whether it was made is not known",
            "commit_unknown connection",
        ),
    ] {
        let shop = pg::committing(commit, updates());
        let report = run(&shop, &transfer("return Result.Ok(value: a)"));
        assert!(
            report.stdout.contains(says) && report.stdout.ends_with("after\n"),
            "{}",
            report.stdout
        );
        assert_eq!(log_of(&report)[2..], ["commit -", action]);
        // The same for a statement alone, which gives no rows then.
        let shop = pg::committing(commit, updates());
        let report = run(
            &shop,
            &writes("main {\n    echo(db_execute(\"shop\", \"update a set x = 1\"))\n}\n"),
        );
        assert!(
            report.stdout.starts_with("Result.Err(") && report.stdout.contains(says),
            "{}",
            report.stdout
        );
        assert_eq!(
            log_of(&report),
            ["update a set x = 1 | 0 | 1 | - | false", action]
        );
    }
}

#[test]
fn one_value_sent_many_times_counts_each_time() {
    let shop = server(|_, _| Reply::Done("UPDATE 1"));
    let many = |n: usize, doubled: u32| {
        let marks: Vec<String> = (1..=n).map(|at| format!("${at}")).collect();
        writes(&format!(
            "main {{\n    mut s := \"0123456789abcdef\"\n    for i in 0..{doubled} {{\n        s = s + s\n    }}\n    echo(db_execute(\"shop\", \"update a set x = concat({})\"{}))\n}}\n",
            marks.join(", "),
            ", &s".repeat(n)
        ))
    };
    // 100 times 128 KiB with 4 MiB of memory, and 80 times 1 MiB with all
    // there is: more than one statement may send.
    let mut options = options(&shop);
    options.max_memory = Some(4 << 20);
    let report = run_source_with("shop.sfr", &many(100, 13), &options);
    assert_eq!(report.diagnostics[0].id, "SFR-E0109", "{}", report.stdout);
    let out = printed(&shop, &many(80, 16));
    assert!(
        out.contains("more than the 67108864 bytes one may send"),
        "{out}"
    );
    assert_eq!(shop.log(), [""; 0], "nothing was sent");
}

#[test]
fn a_transaction_that_does_not_begin_is_in_the_log() {
    let shop = pg::raw(pg::refusal("53300", "too many connections", ""));
    let report = run(&shop, &transfer("return Result.Ok(value: a)"));
    assert!(
        report.stdout.contains("SQLSTATE 53300: too many"),
        "{}",
        report.stdout
    );
    assert_eq!(log_of(&report), ["begin_failed connection"]);
}

#[test]
fn a_declaration_to_read_makes_every_transaction_read_only() {
    let shop = server(|_, _| Reply::Rows(vec![("n", INT8)], vec![cells(&["1"])]));
    // The grant would let it write; the declaration narrows it.
    let source = "@allow(db_read: \"shop\")\n\nmain {\n    n: int := db_query_one(\"shop\", \"select n\")?\n    m: Result[int, string] := db_transaction(\"shop\", fn() -> Result[int, string] {\n        return db_query_one(\"shop\", \"select n\")\n    })\n    echo((n, m))\n}\n";
    assert_eq!(printed(&shop, source), "(1, Result.Ok(value: 1))\n");
    let begins: Vec<String> = shop
        .log()
        .into_iter()
        .filter(|l| l.starts_with("begin"))
        .collect();
    assert_eq!(begins.len(), 2);
    assert!(
        begins
            .iter()
            .all(|b| b.starts_with("begin isolation level serializable read only;")),
        "{begins:?}"
    );
}

// ---------------------------------------------------- grants and secrets

#[test]
fn a_program_starts_with_every_database_it_declares_or_not_at_all() {
    let source = writes(
        "main {\n    echo(\"started\")\n    echo(db_execute(\"shop\", \"delete from t\"))\n}\n",
    );
    let report = run_source_with("t.sfr", &source, &RunOptions::default());
    assert_eq!(
        (report.stdout.as_str(), report.diagnostics[0].id.as_str()),
        ("", "SFR-E0076")
    );
    let fix = report.diagnostics[0].suggested_fix.clone().unwrap();
    assert!(fix.contains("--allow-db-write shop=postgres://"), "{fix}");
    // A grant to read is not one to write.
    let mut options = RunOptions::default();
    options
        .databases
        .grant("--allow-db-read", "shop=postgres://a@localhost/b", false)
        .unwrap();
    let report = run_source_with("t.sfr", &source, &options);
    assert!(
        report.diagnostics[0]
            .message
            .contains("not granted, only to read"),
        "{:?}",
        report.diagnostics
    );
    // Under `sarfar mcp` nothing grants one.
    options.interface = sarfarc::Interface::Mcp;
    let report = run_source_with("t.sfr", &source, &options);
    assert!(report.diagnostics[0]
        .suggested_fix
        .as_ref()
        .unwrap()
        .contains("No tool of `sarfar mcp`"));
}

#[test]
fn tests_that_reach_no_database_need_no_grant() {
    let source = writes("double(n: int) -> int {\n    return 2 * n\n}\n\ntest \"plain\" {\n    assert_eq(double(2), 4)\n}\n\ntest \"query\" {\n    assert(db_execute(\"shop\", \"delete from t\").is_ok())\n}\n\ntest \"transaction\" {\n    assert(db_transaction(\"shop\", fn() -> Result[int, string] { Result.Ok(value: 1) }).is_ok())\n}\n");
    let report = test_source_with("t.sfr", &source, &RunOptions::default(), None);
    let ids: Vec<(&str, Option<&str>)> = report
        .tests
        .iter()
        .map(|t| {
            (
                t.name.as_str(),
                t.diagnostics.first().map(|d| d.id.as_str()),
            )
        })
        .collect();
    assert_eq!(
        ids,
        [
            ("plain", None),
            ("query", Some("SFR-E0126")),
            ("transaction", Some("SFR-E0126"))
        ]
    );
    // The flag is the one the declaration needs, also for a transaction,
    // which by itself changes nothing.
    for test in &report.tests[1..] {
        let fix = test.diagnostics[0].suggested_fix.as_ref().unwrap();
        assert!(fix.contains("--allow-db-write shop="), "{fix}");
    }
    // With one, each test has a session of its own.
    let shop = server(updates());
    let report = test_source_with(
        "t.sfr",
        &source.replace("delete", "update"),
        &options(&shop),
        None,
    );
    assert!(report.ok, "{report:?}");
    shop.log_with("closed");
    assert_eq!(shop.log().iter().filter(|l| *l == "connect").count(), 2);
}

#[test]
fn a_test_never_commits() {
    let source = writes(
        r#"change(fails: bool) -> Result[int, string] {
    return db_transaction("shop", fn() -> Result[int, string] {
        n := db_execute("shop", "update items set a = 1")?
        if fails {
            return Result.Err(error: "no")
        }
        return Result.Ok(value: n)
    })
}

test "all" {
    assert(change(false).is_ok())
    assert(change(true).is_err())
    assert(db_execute("shop", "update items set a = 2").is_ok())
}
"#,
    );
    let shop = server(updates());
    let report = test_source_with("t.sfr", &source, &options(&shop), None);
    assert!(report.ok, "{report:?}");
    shop.log_with("closed");
    let settings = "set local statement_timeout = 10000; set local extra_float_digits = 3";
    // Where a run commits; in between, the constraints that wait for a
    // commit are put back to waiting.
    let log: Vec<String> = shop
        .log()
        .into_iter()
        .map(|line| match line.split_once("; do $$ ") {
            Some((start, rest)) => format!("{start}; {}", rest.split_once("end $$; ").unwrap().1),
            None => line,
        })
        .collect();
    let keep = "set constraints all immediate; release savepoint sarfar";
    let again = format!("savepoint sarfar; {settings}");
    let expected = [
        "connect",
        &format!("begin isolation level serializable read write; {settings}; savepoint sarfar"),
        "update items set a = 1",
        keep,
        &again,
        "update items set a = 1",
        "rollback to savepoint sarfar; release savepoint sarfar",
        &again,
        "update items set a = 2",
        keep,
        "rollback",
        "terminate",
        "closed",
    ];
    assert_eq!(log, expected);
    // A program that is run, and not tested, commits as it did.
    let shop = server(updates());
    let run = format!("{source}\nmain {{\n    echo(change(false))\n}}\n");
    assert_eq!(printed(&shop, &run), "Result.Ok(value: 1)\n");
    assert!(shop.log().iter().any(|line| line == "commit"));
}

#[test]
fn a_conflict_is_tried_again_as_often_as_was_said_and_nothing_else_is() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    // Each change is refused with the next of these, and then done.
    for (refusals, times, sent, says) in [
        (vec![], 5, 1, "Ok(value: 1)"),
        (vec!["40001", "40P01"], 5, 3, "Ok(value: 1)"),
        (vec!["40001", "40001"], 3, 3, "Ok(value: 1)"),
        (vec!["40001"; 9], 3, 3, "SQLSTATE 40001"),
        (vec!["40001"; 9], 0, 1, "SQLSTATE 40001"),
        (vec!["40001", "23505"], 5, 2, "SQLSTATE 23505"),
    ] {
        let at = AtomicUsize::new(0);
        let refused = refusals.clone();
        let shop = server(move |_, values| {
            // Asked once without its value, when it is read.
            if values[0].is_none() {
                return Reply::Done("UPDATE 1");
            }
            match refused.get(at.fetch_add(1, Ordering::SeqCst)) {
                Some(code) => Reply::Refuse(code, "in the way", "no"),
                None => Reply::Done("UPDATE 1"),
            }
        });
        let source = writes(&format!(
            "main {{\n    echo(db_retry({times}, fn() {{\n        db_transaction(\"shop\", fn() {{\n            db_execute(\"shop\", \"update t set a = $1\", 1)\n        }})\n    }}))\n}}\n"
        ));
        let out = printed(&shop, &source);
        assert!(out.contains(says), "{refusals:?}: {out}");
        let begun = |word: &str| shop.log().iter().filter(|l| l.starts_with(word)).count();
        assert_eq!(begun("update"), sent, "{refusals:?}");
        assert_eq!(begun("begin"), sent, "{refusals:?}");
    }
}

#[test]
fn a_program_cannot_read_the_password_of_a_database() {
    let dir = std::env::temp_dir().join(format!("sarfar-db-secret-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("pw");
    std::fs::write(&file, "0f3c9e55-password\n").unwrap();
    std::fs::write(dir.join("copy"), "x 0f3c9e55-password y").unwrap();
    std::env::set_var("SARFAR_DB_TEST_PW", "77aa10ce");
    let mut options = RunOptions {
        read: sarfarc::Access::Everywhere,
        env: sarfarc::EnvAccess::All,
        ..RunOptions::default()
    };
    let file_grant = format!(
        "a=postgres://a@localhost:1/b?password_file={}",
        file.display()
    );
    let file_grant = file_grant.replace('\\', "%5C").replace(' ', "%20");
    options
        .databases
        .grant("--allow-db-read", &file_grant, false)
        .unwrap();
    options
        .databases
        .grant(
            "--allow-db-read",
            "b=postgres://a@localhost:1/b?password_env=SARFAR_DB_TEST_PW",
            false,
        )
        .unwrap();
    options.databases.prepare().unwrap();
    let read = |path: &str| {
        let path = dir.join(path).display().to_string().replace('\\', "\\\\");
        let source = format!("@allow(read)\n\nmain {{\n    echo(read_file(\"{path}\"))\n}}\n");
        run_source_with("t.sfr", &source, &options)
    };
    for name in ["pw", "copy"] {
        let out = read(name).stdout;
        assert!(
            out.contains("password of a database") && !out.contains("0f3c9e55"),
            "{out}"
        );
    }
    let source = "@allow(env)\n@allow(db_read: \"b\")\n\nmain {\n    n: Result[int, string] := db_query_one(\"b\", \"select 1\")\n    echo(n.is_ok())\n    echo(env(\"SARFAR_DB_TEST_PW\"))\n}\n";
    // Also when it declares another database than that one, or none, and is
    // not given its grant.
    let others = [
        "@allow(env)\n\nmain {\n    echo(env(\"SARFAR_DB_TEST_PW\"))\n}\n",
        "@allow(env)\n@allow(reveal)\n\nmain {\n    match env_secret(\"SARFAR_DB_TEST_PW\") {\n        Some(s) {\n            echo(reveal(s))\n        }\n        None {}\n    }\n}\n",
        "main {\n    echo(env(\"SARFAR_DB_TEST_PW\"))\n}\n",
    ];
    for source in others.into_iter().chain([source]) {
        let report = run_source_with("t.sfr", source, &options);
        let shown = report.stdout + &render_human(&report.diagnostics);
        assert!(
            shown.contains("holds the password of the database `b`") && !shown.contains("77aa10ce"),
            "{shown}"
        );
    }
    if cfg!(target_os = "linux") {
        let source = "@allow(read)\n\nmain {\n    echo(read_file(\"/proc/thread-self/environ\").is_ok())\n    match read_file(\"/proc/self/environ\") {\n        Ok(text) {\n            echo(contains(text, \"77aa10ce\"))\n        }\n        Err(error) {\n            echo(error)\n        }\n    }\n}\n";
        let out = run_source_with("t.sfr", source, &options).stdout;
        assert!(out.starts_with("false\n") && !out.contains("true"), "{out}");
        assert!(out.contains("password of a database"), "{out}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

// ------------------------------------------- servers that do not behave

/// The `Err` a program gets from a server that sends `bytes`, in no more
/// than the time a client gives it.
fn against(shop: &Server) -> String {
    let started = std::time::Instant::now();
    let out = within(shop, 1);
    assert!(started.elapsed().as_secs() < 8, "{:?}", started.elapsed());
    out
}

fn within(shop: &Server, seconds: u64) -> String {
    let mut options = options(shop);
    options.databases.seconds = Some(seconds);
    options.max_memory = Some(64 << 20);
    options.max_steps = Some(10_000_000);
    let report = run_source_with("shop.sfr", &error_of(SELECT), &options);
    match report.diagnostics.first() {
        None => report.stdout,
        Some(d) => {
            assert!(
                ["SFR-E0109", "SFR-E0064"].contains(&d.id.as_str()),
                "{}",
                render_human(&report.diagnostics)
            );
            d.id.clone()
        }
    }
}

#[test]
fn a_server_that_does_not_speak_the_protocol_is_an_err() {
    let auth = |how: u32, rest: &[u8]| pg::message(b'R', &[&how.to_be_bytes()[..], rest].concat());
    let huge = |kind: u8, len: u32| [&[kind][..], &len.to_be_bytes()].concat();
    for (bytes, says) in [
        (
            b"HTTP/1.1 400 Bad Request\r\n\r\n".to_vec(),
            "cannot be used",
        ),
        (vec![], "took more than 1 second"),
        (vec![0; 100], "shorter than its own length"),
        (huge(b'R', 3), "shorter than its own length"),
        (huge(b'R', u32::MAX), "shorter than its own length"),
        (huge(b'R', i32::MAX as u32), "a message of 2147483643 bytes"),
        // A length that nothing follows waits, and takes no memory.
        (huge(b'R', 16 << 20), "took more than 1 second"),
        (auth(3, b""), "in plain text, which SARFAR does not send"),
        (auth(5, b"salt"), "MD5"),
        (auth(7, b""), "a proof of who is there"),
        (auth(10, b"SCRAM-SHA-256\0\0"), "the grant names none"),
        (auth(11, b"r=x"), "nobody asked"),
        (auth(12, b"v=x"), "did not show that it knows"),
        (pg::message(b'R', b""), "who is there"),
        (pg::message(b'E', b""), "SQLSTATE XX000"),
        (
            pg::message(b'E', b"C28000\0Mno\x1b[31m entry\0"),
            "SQLSTATE 28000: no?[31m entry",
        ),
        (
            [auth(0, b""), pg::message(b'T', b"")].concat(),
            "did not start the session",
        ),
        (
            [auth(0, b""), pg::ready(b'T')].concat(),
            "did not start the session",
        ),
        (
            [auth(0, b""), pg::message(b'N', b"").repeat(10_001)].concat(),
            "notices without an end",
        ),
    ] {
        let out = against(&pg::raw(bytes));
        assert!(out.contains(says), "{says}: {out}");
    }
}

#[test]
fn a_password_goes_only_to_a_server_that_proves_it_knows_it() {
    let auth = |how: u32, rest: &[u8]| pg::message(b'R', &[&how.to_be_bytes()[..], rest].concat());
    let dir = std::env::temp_dir().join(format!("sarfar-db-proof-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("pw");
    std::fs::write(&file, "a password of the tests").unwrap();
    for (bytes, says) in [
        // It takes anybody, though the grant has a password for it.
        (
            [auth(0, b""), pg::ready(b'I')].concat(),
            "did not ask for the password",
        ),
        (
            auth(10, b"SCRAM-SHA-256-PLUS\0\0"),
            "in no way SARFAR knows",
        ),
        (
            [auth(10, b"SCRAM-SHA-256\0\0"), auth(0, b"")].concat(),
            "did not ask for the password",
        ),
        (
            [auth(10, b"SCRAM-SHA-256\0\0"), auth(12, b"v=AAAA")].concat(),
            "did not show that it knows",
        ),
        (
            [
                auth(10, b"SCRAM-SHA-256\0\0"),
                auth(11, b"r=abc,s=AAAA,i=4096"),
            ]
            .concat(),
            "did not repeat the number",
        ),
        (
            [auth(10, b"SCRAM-SHA-256\0\0"), auth(11, b"\xff")].concat(),
            "nobody asked",
        ),
    ] {
        let shop = pg::raw(bytes);
        let mut options = options(&shop);
        options.databases.granted.clear();
        let grant = format!("{}?password_file={}", shop.grant(), file.display());
        options
            .databases
            .grant(
                "--allow-db-write",
                &grant.replace('\\', "%5C").replace(' ', "%20"),
                true,
            )
            .unwrap();
        options.databases.prepare().unwrap();
        let out = run_source_with("shop.sfr", &error_of(SELECT), &options).stdout;
        assert!(out.contains(says), "{says}: {out}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_statement_answered_wrong_is_an_err_and_keeps_nothing() {
    const TWO: &[(&str, u32)] = &[("id", INT4), ("name", TEXT)];
    let good = pg::row(&cells(&["1", "a"]));
    let end = |tag: &str| pg::message(b'C', format!("{tag}\0").as_bytes());
    let huge = |kind: u8, len: u32| [&[kind][..], &len.to_be_bytes()].concat();
    let then = |parts: &[&[u8]]| Reply::Then(TWO.to_vec(), parts.concat());
    for (reply, says) in [
        (Reply::Gone, "cannot be used: the"),
        (Reply::Silence, "took more than 1 second"),
        (
            Reply::Described(pg::message(b'T', b"\x00\x05")),
            "columns it does not describe",
        ),
        (
            Reply::Described(pg::message(b'T', &[0xff; 300])),
            "columns it does not describe",
        ),
        (
            Reply::Described(pg::message(b't', b"\x00\x05")),
            "another number of parameters",
        ),
        (Reply::Described(pg::message(b'D', b"")), "another question"),
        (Reply::Described(pg::ready(b'I')), "outside its transaction"),
        (
            then(&[&huge(b'C', i32::MAX as u32)]),
            "bytes that is no row",
        ),
        (then(&[&good]), "took more than 1 second"),
        (then(&[&good, &pg::ready(b'T')]), "ended its transaction"),
        // It says that the transaction is over: committed, for all we know.
        (
            then(&[&good, &end("SELECT 1"), &pg::ready(b'I')]),
            "ended its transaction",
        ),
        (
            then(&[&end("SELECT"), &pg::ready(b'T')]),
            "another statement",
        ),
        (
            then(&[&end("COMMIT"), &pg::ready(b'T')]),
            "another statement",
        ),
        (
            then(&[&pg::message(b'G', b"\0\0\0"), &pg::ready(b'T')]),
            "another question",
        ),
        // Some of the rows must not pass for all of them.
        (
            then(&[&good, &end("SELECT 2"), &pg::ready(b'T')]),
            "another number of rows than it says",
        ),
        (
            then(&[&good, &pg::message(b's', b""), &pg::ready(b'T')]),
            "another number of rows than it says",
        ),
        // What it said last, and not only that it is gone.
        (
            then(&[&pg::message(
                b'E',
                b"SFATAL\0VFATAL\0C57P01\0Mshutting down\0\0",
            )]),
            "cannot be used: SQLSTATE 57P01: shutting down",
        ),
        // Settings with which a text is stored or read wrong.
        (
            then(&[
                &pg::message(b'S', b"client_encoding\0LATIN1\0"),
                &good,
                &end("SELECT 1"),
                &pg::ready(b'T'),
            ]),
            "another `client_encoding`",
        ),
        (
            then(&[
                &pg::message(b'S', b"standard_conforming_strings\0off\0"),
                &good,
                &end("SELECT 1"),
                &pg::ready(b'T'),
            ]),
            "`standard_conforming_strings`",
        ),
        (
            then(&[&pg::message(b'D', b"\x00\x02\xff\xff\xff\xfe")]),
            "a row that is not one",
        ),
        (
            then(&[&pg::message(b'D', b"\x00\x03")]),
            "a row that is not one",
        ),
        (
            then(&[&pg::message(b'D', b"\x00\x02\x7f\xff\xff\xffabc")]),
            "a row that is not one",
        ),
        (
            then(&[&pg::message(
                b'D',
                b"\x00\x02\x00\x00\x00\x011\x00\x00\x00\x01\xff",
            )]),
            "not UTF-8",
        ),
        (
            then(&[&huge(b'D', (16 << 20) + 5)]),
            "more than the 16777216",
        ),
        (
            then(&[&huge(b'D', i32::MAX as u32)]),
            "more than the 16777216",
        ),
        (
            then(&[&pg::refusal("57P01", "going away", "x"), &pg::ready(b'E')]),
            "SQLSTATE 57P01",
        ),
    ] {
        let shop = server(move |_, _| reply.clone());
        let out = against(&shop);
        assert!(out.contains(says), "{says}: {out}");
        let log = shop.log_with("closed");
        assert!(!log.contains(&"commit".to_string()), "{says}: {log:?}");
    }
}

#[test]
fn a_flood_of_rows_meets_the_limits_of_the_run() {
    let flood = |text: usize, rows: usize| {
        let row = pg::row(&[Some("1".into()), Some("x".repeat(text))]);
        let bytes = row.repeat(rows);
        server(move |_, _| Reply::Then(vec![("id", INT4), ("name", TEXT)], bytes.clone()))
    };
    // 64 MiB of memory is allowed (`within`): many small rows, and few large
    // ones. A slow machine has the time to get there.
    assert_eq!(within(&flood(1, 1_000_000), 60), "SFR-E0109");
    assert_eq!(within(&flood(8 << 20, 12), 60), "SFR-E0109");
    let shop = flood(1, 200_000);
    let mut options = options(&shop);
    options.max_memory = Some(1 << 20);
    options.max_steps = Some(50_000);
    let report = run_source_with("shop.sfr", &error_of(SELECT), &options);
    assert!(["SFR-E0109", "SFR-E0064"].contains(&report.diagnostics[0].id.as_str()));
    options.max_memory = None;
    let report = run_source_with("shop.sfr", &error_of(SELECT), &options);
    assert_eq!(report.diagnostics[0].id, "SFR-E0064");
    // One row over the whole limit is not read into memory at all.
    options.max_memory = Some(1 << 20);
    options.max_steps = None;
    let shop = server(|_, _| {
        Reply::Then(
            vec![("id", INT4), ("name", TEXT)],
            [&b"D"[..], &(8u32 << 20).to_be_bytes()].concat(),
        )
    });
    options.databases.granted.clear();
    options
        .databases
        .grant("--allow-db-write", &shop.grant(), true)
        .unwrap();
    let report = run_source_with("shop.sfr", &error_of(SELECT), &options);
    assert_eq!(
        report.diagnostics[0].id,
        "SFR-E0109",
        "{}",
        render_human(&report.diagnostics)
    );
}

#[test]
fn random_answers_never_do_more_than_fail_the_call() {
    let mut seed = 0x5a5a_1234_u64;
    let mut next = move |n: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize % n
    };
    let pieces = [
        pg::greeting(),
        pg::message(b'1', b""),
        pg::message(b'2', b""),
        pg::message(b't', b"\0\0"),
        pg::columns(&[("id", INT4), ("name", TEXT)]),
        pg::row(&cells(&["1", "a"])),
        pg::message(b'C', b"SELECT 1\0"),
        pg::message(b'C', b"BEGIN\0"),
        pg::ready(b'T'),
        pg::ready(b'I'),
        pg::refusal("40001", "x", "y"),
        pg::message(b's', b""),
    ];
    // A whole good exchange, up to the commit.
    let good = [0, 7, 7, 8, 1, 3, 4, 8, 2, 5, 6, 8]
        .map(|i: usize| pieces[i].clone())
        .concat();
    let mut all = Vec::new();
    for round in 0..200 {
        let mut bytes = if round % 2 == 0 {
            good.clone()
        } else {
            let mut some = pg::greeting();
            for _ in 0..12 {
                some.extend(&pieces[next(pieces.len())]);
            }
            some
        };
        for _ in 0..next(4) {
            let at = next(bytes.len());
            match next(3) {
                0 => bytes[at] = next(256) as u8,
                1 => {
                    bytes.remove(at);
                }
                _ => bytes.insert(at, next(256) as u8),
            }
        }
        bytes.extend(pg::refusal("57P01", "over", "").repeat(3));
        bytes.extend([0; 16]);
        all.push(bytes);
    }
    // Some of them have the client wait for its second.
    std::thread::scope(|scope| {
        for some in all.chunks(10) {
            scope.spawn(move || {
                for bytes in some {
                    let shop = pg::raw(bytes.clone());
                    let out = against(&shop);
                    assert!(!out.is_empty(), "{bytes:?}");
                }
            });
        }
    });
}

#[test]
fn a_session_that_was_lost_is_begun_again_for_the_next_statement() {
    // Not for the one that was lost with it.
    let first = std::sync::atomic::AtomicBool::new(true);
    let shop = server(move |sql, values| {
        let runs = !values.is_empty() || sql == "update a set x = 1";
        if runs && first.swap(false, std::sync::atomic::Ordering::Relaxed) {
            Reply::Gone
        } else {
            Reply::Done("UPDATE 1")
        }
    });
    let out = printed(&shop, &writes("main {\n    echo(db_execute(\"shop\", \"update a set x = 1\").is_ok())\n    echo(db_execute(\"shop\", \"update a set x = 1\"))\n}\n"));
    assert_eq!(out, "false\nResult.Ok(value: 1)\n");
    assert_eq!(shop.log().iter().filter(|l| *l == "connect").count(), 2);
}

/// In a test the steps before are in the session too, so a second session
/// would show tables in which they never were.
#[test]
fn a_test_does_not_go_on_with_a_second_session() {
    let first = std::sync::atomic::AtomicBool::new(true);
    let shop = server(move |sql, values| {
        let runs = !values.is_empty() || sql == "update a set x = 2";
        if runs && first.swap(false, std::sync::atomic::Ordering::Relaxed) {
            Reply::Gone
        } else {
            Reply::Done("UPDATE 1")
        }
    });
    let source = writes("test \"one\" {\n    assert(db_execute(\"shop\", \"update a set x = 1\").is_ok())\n    assert(db_execute(\"shop\", \"update a set x = 2\").is_err())\n    echo(db_execute(\"shop\", \"update a set x = 3\"))\n    echo(db_transaction(\"shop\", fn() { db_execute(\"shop\", \"update a set x = 4\") }).is_ok())\n}\n\ntest \"two\" {\n    assert(db_execute(\"shop\", \"update a set x = 5\").is_ok())\n}\n");
    let report = test_source_with("t.sfr", &source, &options(&shop), None);
    assert!(report.ok, "{report:?}");
    let said = &report.tests[0].stdout;
    assert!(
        said.contains("its connection was lost in this test") && said.ends_with("\nfalse\n"),
        "{said}"
    );
    // The other test has one of its own.
    assert_eq!(shop.log().iter().filter(|l| *l == "connect").count(), 2);
}

/// Inside a transaction nothing can be done again but the whole of it. The
/// caller is told of the conflict, not of the try after it.
#[test]
fn a_conflict_inside_a_transaction_is_for_the_caller_of_it() {
    let at = std::sync::atomic::AtomicUsize::new(0);
    let shop = server(move |_, values| {
        if !values[0].is_none() && at.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            return Reply::Refuse("40001", "in the way", "no");
        }
        Reply::Done("UPDATE 1")
    });
    let step = "db_retry(5, fn() { db_execute(\"shop\", \"update t set a = $1\", 1) })";
    let source = writes(&format!(
        "main {{\n    echo(db_retry(5, fn() {{\n        db_transaction(\"shop\", fn() {{ {step} }})\n    }}))\n}}\n"
    ));
    assert_eq!(printed(&shop, &source), "Result.Ok(value: 1)\n");
    let begun = shop.log().iter().filter(|l| l.starts_with("begin")).count();
    assert_eq!(begun, 2);
}
