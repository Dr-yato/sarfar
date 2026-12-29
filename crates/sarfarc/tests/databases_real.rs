//! Databases against a real PostgreSQL. These tests run only when
//! `SARFAR_TEST_POSTGRES` names a server that is there for them, as
//! `scripts/test_databases.sh` starts one; without it each says so and
//! passes. The variable is `DIR:PORT`: a server on the Unix socket in `DIR`,
//! where the superuser `postgres` is taken without a password, and on
//! 127.0.0.1 at the same port, where users prove themselves as that script's
//! `pg_hba.conf` says. A standby of it is at the next port.

use sarfarc::db::wire::Connection;
use sarfarc::db::Databases;
use sarfarc::{render_human, run_source_with, AuditOptions, AuditTo, Report, RunOptions};

struct Real {
    dir: String,
    port: u16,
}

fn real() -> Option<Real> {
    let Ok(named) = std::env::var("SARFAR_TEST_POSTGRES") else {
        eprintln!("not run: SARFAR_TEST_POSTGRES names no server");
        return None;
    };
    let (dir, port) = named.rsplit_once(':').expect("DIR:PORT");
    Some(Real {
        dir: dir.to_string(),
        port: port.parse().unwrap(),
    })
}

impl Real {
    fn socket(&self, user: &str, port: u16) -> String {
        format!("shop=postgres://{user}@:{port}/postgres?host={}", self.dir)
    }

    /// Run statements of a test's own as the superuser, outside any program.
    fn admin(&self, statements: &[&str]) {
        let mut all = Databases::default();
        all.grant("", &self.socket("postgres", self.port), true)
            .unwrap();
        let mut session = Connection::open(&all.granted[0], &all).unwrap();
        for sql in statements {
            session.allow(all.time());
            session
                .simple(sql)
                .unwrap_or_else(|why| panic!("{sql}: {why:?}"));
        }
        session.close();
    }

    /// Options with a grant to write as the superuser: whatever is refused
    /// under them is not refused for want of a right.
    fn options(&self, writes: bool) -> RunOptions {
        granted(&self.socket("postgres", self.port), writes)
    }

    fn run(&self, source: &str) -> Report {
        run_source_with("shop.sfr", source, &self.options(true))
    }

    fn printed(&self, source: &str) -> String {
        let report = self.run(source);
        assert!(report.ok, "{source}\n{}", render_human(&report.diagnostics));
        report.stdout
    }
}

fn granted(grant: &str, writes: bool) -> RunOptions {
    let mut options = RunOptions {
        audit: Some(AuditOptions {
            to: AuditTo::Report,
            max_records: 1000,
            max_bytes: 1 << 20,
        }),
        ..RunOptions::default()
    };
    options.databases.seconds = Some(20);
    options.databases.grant("", grant, writes).unwrap();
    options.databases.prepare().unwrap();
    options
}

fn writes(code: &str) -> String {
    format!("@allow(db_write: \"shop\")\n\n{code}")
}

/// `main` that prints the result of each call, of the type before it.
fn each(calls: &[(&str, &str)]) -> String {
    let mut code = String::from("main {\n");
    for (at, (ty, call)) in calls.iter().enumerate() {
        code.push_str(&format!(
            "    r{at}: Result[{ty}, string] := {call}\n    echo(r{at})\n"
        ));
    }
    code + "}\n"
}

#[test]
fn every_type_goes_there_and_comes_back() {
    let Some(real) = real() else { return };
    real.admin(&[
        "drop table if exists every_type",
        "create table every_type (n int8, small int2, middle int4, d numeric, day date, t text, v varchar(20), c char(3), f float8, b bool, cash_amount numeric(12,2), cash_currency char(3))",
    ]);
    let out = real.printed(&writes(
        r#"struct Every {
    n: Option[int],
    small: int,
    middle: int,
    d: Option[decimal],
    day: Option[date],
    t: Option[string],
    v: string,
    c: string,
    f: Option[float],
    b: Option[bool],
    cash: Option[money[EUR]]
}

put(n: Option[int], d: Option[decimal], day: Option[date], t: Option[string], f: Option[float], b: Option[bool], cash: Option[decimal]) -> Result[Every, string] {
    return db_query_one("shop", "insert into every_type values ($1, 7, 70000, $2, $3, $4, 'v', 'abc', $5, $6, $7, case when $7 is null then null else 'EUR' end) returning *", n, d, day, t, f, b, cash)
}

main {
    echo(put(Option.Some(value: 9223372036854775807), Option.Some(value: 0.100000000000000001d), Option.Some(value: date(9999, 12, 31)), Option.Some(value: "'; drop table every_type; -- \"ü\" \\ $1\n\t€"), Option.Some(value: 0.1), Option.Some(value: true), Option.Some(value: 19.99d)))
    echo(put(Option.Some(value: -9223372036854775807), Option.Some(value: -79228162514264337593543950335d), Option.Some(value: date(1, 1, 1)), Option.Some(value: ""), Option.Some(value: -1.5e300), Option.Some(value: false), Option.Some(value: 0d)))
    echo(put(Option.None, Option.None, Option.None, Option.None, Option.None, Option.None, Option.None))
    n: int := db_query_one("shop", "select count(*) from every_type")?
    sum: decimal := db_query_one("shop", "select sum(cash_amount) from every_type")?
    echo((n, sum))
}
"#,
    ));
    assert_eq!(
        out,
        "Result.Ok(value: Every(n: Option.Some(value: 9223372036854775807), small: 7, middle: 70000, d: Option.Some(value: 0.100000000000000001), day: Option.Some(value: 9999-12-31), t: Option.Some(value: \"'; drop table every_type; -- \\\"ü\\\" \\\\ $1\\n\\t€\"), v: \"v\", c: \"abc\", f: Option.Some(value: 0.1), b: Option.Some(value: true), cash: Option.Some(value: EUR 19.99)))\n\
         Result.Ok(value: Every(n: Option.Some(value: -9223372036854775807), small: 7, middle: 70000, d: Option.Some(value: -79228162514264337593543950335), day: Option.Some(value: 0001-01-01), t: Option.Some(value: \"\"), v: \"v\", c: \"abc\", f: Option.Some(value: -1.5e300), b: Option.Some(value: false), cash: Option.Some(value: EUR 0.00)))\n\
         Result.Ok(value: Every(n: Option.None, small: 7, middle: 70000, d: Option.None, day: Option.None, t: Option.None, v: \"v\", c: \"abc\", f: Option.None, b: Option.None, cash: Option.None))\n\
         (3, 19.99)\n"
    );
}

#[test]
fn what_the_language_cannot_hold_is_an_err() {
    let Some(real) = real() else { return };
    let calls = [
        ("decimal", "select 'NaN'::numeric", "`NaN`"),
        ("decimal", "select 1e40::numeric", "too large for a decimal"),
        (
            "decimal",
            "select 0.12345678901234567890123456789012345::numeric",
            "more than 18 places",
        ),
        ("date", "select 'infinity'::date", "is not"),
        ("date", "select '0044-03-15 BC'::date", "is not"),
        ("date", "select '12026-01-01'::date", "is not"),
        ("int", "select null::int8", "NULL"),
        ("int", "select 1.5::numeric", "of the type numeric"),
        ("int", "select 1::real", "of the type real"),
        ("string", "select '1'::jsonb", "::text"),
        ("string", "select now()", "timestamp with time zone"),
        ("date", "select now()", "::date"),
        ("float", "select 'Infinity'::float8", "is not"),
        ("string", "select pg_sleep(0)", "type of its own"),
    ];
    let mut other = Vec::new();
    for (ty, sql, says) in calls {
        let out = real.printed(&writes(&each(&[(
            ty,
            &format!("db_query_one(\"shop\", \"{sql}\")"),
        )])));
        if !(out.starts_with("Result.Err(") && out.contains(says)) {
            other.push(format!("{sql}: {out}"));
        }
    }
    assert!(other.is_empty(), "{}", other.concat());
    // And the cast that the message proposes.
    let out = real.printed(&writes(&each(&[
        (
            "string",
            "db_query_one(\"shop\", \"select '[1]'::jsonb::text\")",
        ),
        (
            "string",
            "db_query_one(\"shop\", \"select '6f1e0c9a-0000-4000-8000-000000000000'::uuid::text\")",
        ),
        (
            "date",
            "db_query_one(\"shop\", \"select '2026-02-03 23:59+00'::timestamptz::date\")",
        ),
    ])));
    assert!(!out.contains("Err"), "{out}");
}

#[test]
fn every_kind_of_statement_a_program_sends() {
    let Some(real) = real() else { return };
    real.admin(&[
        "drop table if exists kinds",
        "create table kinds (id int primary key, name text)",
    ]);
    let out = real.printed(&writes(&each(&[
        ("int", "db_execute(\"shop\", \"insert into kinds values (1, 'a'), (2, 'b'), (3, 'c')\")"),
        ("int", "db_execute(\"shop\", \"update kinds set name = name || $1 where id > $2\", \"x\", 1)"),
        ("int", "db_execute(\"shop\", \"delete from kinds where id = $1\", 1)"),
        ("int", "db_execute(\"shop\", \"merge into kinds k using (values (2, 'm'), (4, 'n')) v(id, name) on k.id = v.id when matched then update set name = v.name when not matched then insert values (v.id, v.name)\")"),
        ("int", "db_execute(\"shop\", \"with old as (delete from kinds where id = 4 returning id) insert into kinds select id + 1, 'e' from old\")"),
        ("[int]", "db_query(\"shop\", \"with k as (select id from kinds) select id from k order by id\")"),
        ("[string]", "db_query(\"shop\", \"select name from kinds where name like $1 order by 1\", \"%x\")"),
        ("[int]", "db_query(\"shop\", \"values (1), (2)\")"),
        ("Option[string]", "db_query_optional(\"shop\", \"delete from kinds where id = 5 returning name\")"),
        ("[string]", "db_query(\"shop\", \"select ' ; ' || $1 || $$;$1$$ || U&'\\\\0061' /* $2; /* ; */ */ -- $3 ;\", \"v\")"),
        ("int", "db_execute(\"shop\", \"insert into kinds values (2, 'again')\")"),
        ("int", "db_execute(\"shop\", \"insert into nowhere values (2, 'again')\")"),
        ("int", "db_execute(\"shop\", \"insert into kinds values (9, $1)\", \"a\0b\")"),
    ])));
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines[..10],
        [
            "Result.Ok(value: 3)",
            "Result.Ok(value: 2)",
            "Result.Ok(value: 1)",
            "Result.Ok(value: 2)",
            "Result.Ok(value: 1)",
            "Result.Ok(value: [2, 3, 5])",
            "Result.Ok(value: [\"cx\"])",
            "Result.Ok(value: [1, 2])",
            "Result.Ok(value: Option.Some(value: \"e\"))",
            "Result.Ok(value: [\" ; v;$1a\"])",
        ]
    );
    for (line, code) in lines[10..].iter().zip(["23505", "42P01", "22021"]) {
        assert!(
            line.starts_with(&format!("Result.Err(error: \"SQLSTATE {code}: ")),
            "{line}"
        );
    }
    assert!(!lines[10].contains("already exists"), "{}", lines[10]);
}

#[test]
fn the_database_itself_refuses_a_write_where_only_reading_was_granted() {
    let Some(real) = real() else { return };
    real.admin(&[
        "drop table if exists guarded",
        "create table guarded (n int)",
        "insert into guarded values (1)",
        "create or replace function guarded_change() returns int8 language plpgsql volatile as 'begin update guarded set n = 2; return 2; end'",
        // In plain sight of a function that tries to become a writer first.
        "create or replace function guarded_trick() returns int8 language plpgsql volatile as 'begin perform set_config(''transaction_read_only'', ''off'', false); update guarded set n = 3; return 3; end'",
        "drop sequence if exists guarded_ids",
        "create sequence guarded_ids",
    ]);
    let declares = |code: &str| format!("@allow(db_read: \"shop\")\n\n{code}");
    // As the superuser: nothing but the transaction is in the way.
    for writes in [true, false] {
        for sql in [
            "select guarded_change()",
            "select guarded_trick()",
            "select nextval('guarded_ids')",
            "select length(set_config('transaction_read_only', 'off', true))::int8",
            "select length(set_config('transaction_read_only', 'off', false))::int8",
        ] {
            let source = declares(&each(&[(
                "int",
                &format!("db_query_one(\"shop\", \"{sql}\")"),
            )]));
            let report = run_source_with("t.sfr", &source, &real.options(writes));
            assert!(
                report.stdout.starts_with("Result.Err(error: \"SQLSTATE 25"),
                "{sql}: {}{}",
                report.stdout,
                render_human(&report.diagnostics)
            );
        }
        // What the session holds for later transactions is asked again at
        // each of them.
        let source = declares(&each(&[
            ("int", "db_query_one(\"shop\", \"select length(set_config('default_transaction_read_only', 'off', false))::int8\")"),
            ("int", "db_query_one(\"shop\", \"select guarded_change()\")"),
            ("int", "db_transaction(\"shop\", fn() -> Result[int, string] { db_query_one(\"shop\", \"select guarded_change()\") })"),
        ]));
        let out = run_source_with("t.sfr", &source, &real.options(writes)).stdout;
        assert_eq!(out.matches("SQLSTATE 25006").count(), 2, "{out}");
    }
    let n = real.printed(&writes(&each(&[(
        "int",
        "db_query_one(\"shop\", \"select n from guarded\")",
    )])));
    assert_eq!(n, "Result.Ok(value: 1)\n");
}

#[test]
fn a_transaction_is_kept_whole_or_not_at_all() {
    let Some(real) = real() else { return };
    real.admin(&[
        "drop table if exists accounts_part, accounts",
        "create table accounts (id int primary key, cents int8 not null check (cents >= 0))",
        "create table accounts_part (id int references accounts deferrable initially deferred)",
        "insert into accounts values (1, 100), (2, 0)",
    ]);
    let program = |end: &str| {
        writes(&format!(
            "move(cents: int) -> Result[int, string] {{\n    return db_transaction(\"shop\", fn() -> Result[int, string] {{\n        n := db_execute(\"shop\", \"update accounts set cents = cents + $1 where id = 2\", cents)?\n        m := db_execute(\"shop\", \"update accounts set cents = cents - $1 where id = 1\", cents)?\n        {end}\n    }})\n}}\n\nmain {{\n    echo(move(60))\n}}\n"
        ))
    };
    let held = || {
        real.printed(&writes(&each(&[(
            "[int]",
            "db_query(\"shop\", \"select cents from accounts order by id\")",
        )])))
    };
    for end in [
        "return Result.Err(error: \"no\")",
        "panic(\"stop\")",
        "return Result.Ok(value: 1 / (n - m))",
        "while true {\n            echo(\"\")\n        }\n        return Result.Ok(value: 1)",
        "k := db_execute(\"shop\", \"insert into accounts values (1, 1)\").unwrap_or(0)\n        return Result.Ok(value: k)",
        "k := db_execute(\"shop\", \"insert into accounts_part values (7)\")?\n        return Result.Ok(value: k)",
    ] {
        let options = RunOptions {
            max_steps: Some(100_000),
            ..real.options(true)
        };
        let report = run_source_with("t.sfr", &program(end), &options);
        assert!(!report.stdout.contains("Result.Ok"), "{end}: {}", report.stdout);
        if end.contains("accounts_part") {
            // The commit found it.
            assert!(report.stdout.contains("SQLSTATE 23503"), "{}", report.stdout);
            assert!(serde_json::to_string(&report.audit).unwrap().contains("commit_failed"));
        }
        assert_eq!(held(), "Result.Ok(value: [100, 0])\n", "{end}");
    }
    assert_eq!(
        real.printed(&program("return Result.Ok(value: n + m)")),
        "Result.Ok(value: 2)\n"
    );
    assert_eq!(held(), "Result.Ok(value: [40, 60])\n");
    // The check of the second statement takes the first one back.
    let out = real.printed(&program("return Result.Ok(value: n + m)"));
    assert!(out.contains("SQLSTATE 23514"), "{out}");
    assert_eq!(held(), "Result.Ok(value: [40, 60])\n");
}

#[test]
fn two_transactions_that_would_deceive_each_other_do_not_both_commit() {
    let Some(real) = real() else { return };
    real.admin(&[
        "drop table if exists on_call",
        "create table on_call (name text, on_duty bool)",
        "insert into on_call values ('a', true), ('b', true)",
    ]);
    // Each leaves while it sees somebody else on duty: write skew, which
    // only the serializable level finds.
    let leave = |name: &str| {
        writes(&format!(
            "main {{\n    r := db_transaction(\"shop\", fn() -> Result[int, string] {{\n        n: int := db_query_one(\"shop\", \"select count(*) from on_call where on_duty\")?\n        if n < 2 {{\n            return Result.Err(error: \"nobody else\")\n        }}\n        s: string := db_query_one(\"shop\", \"select pg_sleep(1)::text\")?\n        return db_execute(\"shop\", \"update on_call set on_duty = false where name = $1\", \"{name}\" + s)\n    }})\n    match r {{\n        Ok(n) {{\n            echo(\"left\")\n        }}\n        Err(error) {{\n            echo(starts_with(error, \"SQLSTATE 40001: \"))\n        }}\n    }}\n}}\n"
        ))
    };
    let mut out = std::thread::scope(|scope| {
        let both = ["a", "b"].map(|name| {
            let (real, source) = (&real, leave(name));
            scope.spawn(move || real.printed(&source))
        });
        both.map(|one| one.join().unwrap())
    });
    out.sort();
    assert_eq!(out, ["left\n", "true\n"]);
}

#[test]
fn users_prove_themselves_with_scram_and_nothing_less() {
    let Some(real) = real() else { return };
    real.admin(&[
        "drop role if exists by_scram, by_md5, by_plain, by_trust",
        "create role by_scram login password 'a pass, with = and %'",
        "set password_encryption = 'md5'",
        "create role by_md5 login password 'an md5 password'",
        "reset password_encryption",
        "create role by_plain login password 'a plain password'",
        "create role by_trust login",
    ]);
    let dir = std::env::temp_dir().join(format!("sarfar-real-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let login = |user: &str, password: Option<&str>| {
        let mut grant = format!("shop=postgres://{user}@127.0.0.1:{}/postgres", real.port);
        if let Some(password) = password {
            let file = dir.join(user);
            std::fs::write(&file, format!("{password}\n")).unwrap();
            grant.push_str(&format!("?password_file={}", file.display()));
        }
        let source = writes(&each(&[(
            "string",
            "db_query_one(\"shop\", \"select current_user::text\")",
        )]));
        let report = run_source_with("t.sfr", &source, &granted(&grant, true));
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        let all = format!(
            "{}{}",
            report.stdout,
            serde_json::to_string(&report.audit).unwrap()
        );
        assert!(
            password.is_none_or(|password| !all.contains(password)),
            "{all}"
        );
        report.stdout
    };
    assert_eq!(
        login("by_scram", Some("a pass, with = and %")),
        "Result.Ok(value: \"by_scram\")\n"
    );
    let wrong = login("by_scram", Some("a pass, with = and !"));
    assert!(wrong.contains("SQLSTATE 28P01"), "{wrong}");
    assert!(login("by_scram", None).contains("the grant names none"));
    assert!(login("by_md5", Some("an md5 password")).contains("MD5"));
    assert!(login("by_plain", Some("a plain password")).contains("in plain text"));
    assert_eq!(login("by_trust", None), "Result.Ok(value: \"by_trust\")\n");
    // A server that takes anybody did not show that it knows the password.
    assert!(login("by_trust", Some("whatever it is")).contains("did not ask for the password"));
    assert!(login("nobody_at_all", Some("whatever it is")).contains("SQLSTATE 28"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_statement_ends_in_its_time() {
    let Some(real) = real() else { return };
    let mut options = real.options(true);
    options.databases.seconds = Some(1);
    let source = writes(&each(&[
        ("string", "db_query_one(\"shop\", \"select pg_sleep(30)::text\")"),
        // The session went on.
        ("int", "db_query_one(\"shop\", \"select 1\")"),
        // A program that takes the server's timeout away meets this side's.
        ("string", "db_query_one(\"shop\", \"select set_config('statement_timeout', '0', true) || pg_sleep(30)::text\")"),
        ("int", "db_query_one(\"shop\", \"select 1\")"),
    ]));
    let started = std::time::Instant::now();
    let out = run_source_with("t.sfr", &source, &options).stdout;
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[0].contains("SQLSTATE 57014"), "{out}");
    assert_eq!(lines[1], "Result.Ok(value: 1)");
    assert!(
        lines[2].contains("SQLSTATE 57014") || lines[2].contains("took more than 1 second"),
        "{out}"
    );
    assert_eq!(lines[3], "Result.Ok(value: 1)");
    assert!(started.elapsed().as_secs() < 15, "{:?}", started.elapsed());
}

#[test]
fn large_results_meet_the_limits_and_not_the_machine() {
    let Some(real) = real() else { return };
    let all = writes("main {\n    rows: [int] := db_query(\"shop\", \"select n::int8 from generate_series(1, 200000) n\")?\n    mut sum := 0\n    for n in rows {\n        sum = sum + n\n    }\n    echo(sum)\n}\n");
    assert_eq!(real.printed(&all), "20000100000\n");
    let options = RunOptions {
        max_memory: Some(1 << 20),
        ..real.options(true)
    };
    let report = run_source_with("t.sfr", &all, &options);
    assert_eq!(report.diagnostics[0].id, "SFR-E0109");
    let long = "long() -> string {\n    mut s := \"0123456789\"\n    while len(s) < 20000000 {\n        s = s + s\n    }\n    return s\n}\n\n";
    let out = real.printed(&writes(&(long.to_string() + &each(&[
        ("string", "db_query_one(\"shop\", \"select repeat('x', 20000000)\")"),
        ("int", "db_query_one(\"shop\", \"select length($1)\", long())"),
        ("[string]", "db_query(\"shop\", \"select repeat('x', 10000000) from generate_series(1, 40)\")"),
        ("int", "db_query_one(\"shop\", \"select 1\")"),
    ]))));
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[0].contains("a row of 20000"), "{out}");
    assert_eq!(lines[1], "Result.Ok(value: 20971520)");
    assert!(lines[2].contains("take more than 268435456 bytes"), "{out}");
    assert_eq!(lines[3], "Result.Ok(value: 1)");
}

#[test]
fn a_standby_is_read_and_never_written() {
    let Some(real) = real() else { return };
    let source = writes(&each(&[
        (
            "int",
            "db_query_one(\"shop\", \"select case when pg_is_in_recovery() then 1 else 0 end\")",
        ),
        ("int", "db_query_one(\"shop\", \"select 2\")"),
    ]));
    let grant = real.socket("postgres", real.port + 1);
    // No transaction that may write begins there, whatever is in it.
    let out = run_source_with("t.sfr", &source, &granted(&grant, true)).stdout;
    assert_eq!(
        out.matches("Result.Err(error: \"SQLSTATE 0A000: ").count(),
        2,
        "{out}"
    );
    let read = source.replace("db_write", "db_read");
    let out = run_source_with("t.sfr", &read, &granted(&grant, false)).stdout;
    assert_eq!(out, "Result.Ok(value: 1)\nResult.Ok(value: 2)\n");
}

#[test]
fn nothing_is_left_at_the_server_after_a_run() {
    let Some(real) = real() else { return };
    real.admin(&[
        "drop role if exists passing",
        "create role passing superuser login",
    ]);
    let options = granted(&real.socket("passing", real.port), true);
    let run = |code: &str| run_source_with("t.sfr", &writes(code), &options);
    run("main {\n    r := db_transaction(\"shop\", fn() -> Result[int, string] {\n        n: int := db_query_one(\"shop\", \"select pg_advisory_lock(7)::text::int8\")?\n        panic(\"{n}\")\n    })\n    echo(r)\n}\n");
    run("main {\n    x: Result[int, string] := db_query_one(\"shop\", \"select 1\")\n    panic(\"{x}\")\n}\n");
    std::thread::sleep(std::time::Duration::from_millis(500));
    let left = real.printed(&writes(&each(&[("int", "db_query_one(\"shop\", \"select count(*) from pg_stat_activity where usename = 'passing'\")")])));
    assert_eq!(left, "Result.Ok(value: 0)\n");
}

#[test]
fn the_example_and_the_card_of_the_docs_run() {
    let Some(real) = real() else { return };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap();
    let tables = read("examples/data/warehouse.sql");
    real.admin(&["drop table if exists orders, products", &tables]);
    let out = real.printed(&read("examples/warehouse.sfr"));
    assert_eq!(
        out,
        "Desk: EUR 249.00, 12 in stock\nLamp: EUR 39.95, 3 in stock\n\
         Result.Ok(value: Order(id: 1, product_id: 1, quantity: 10, total: EUR 2365.50))\n\
         Result.Err(error: \"only 3 of `Lamp` left\")\n\
         Result.Err(error: \"there is no product 7\")\n2 desks left\n"
    );
    assert!(read("docs/databases.md").contains(&out));

    let docs = read("docs/databases.md");
    // The indented part of the card.
    let card = docs.split("## PostgreSQL: typed rows").nth(1).unwrap();
    let program: String = card
        .lines()
        .skip(1)
        .take_while(|line| !line.starts_with("- "))
        .map(|line| format!("{}\n", line.strip_prefix("    ").unwrap_or(line)))
        .collect();
    real.admin(&[
        "drop table if exists items",
        "create table items (id int, name text, price_amount numeric, price_currency text, due date)",
        "insert into items values (1, 'Lamp', 5, 'EUR', null), (2, 'Desk', 50, 'EUR', '2026-01-31')",
    ]);
    let main = "\nmain {\n    echo(cheap(10d))\n    echo(rename(2, \"Lamp\"))\n    echo(rename(3, \"Lamp\"))\n    ids: Result[[int], string] := db_query(\"shop\", \"select id from items where id in (select value::bigint from json_array_elements_text($1::json))\", to_json([2, 5]))\n    echo(ids)\n}\n";
    assert_eq!(
        real.printed(&format!("{program}{main}")),
        "Result.Ok(value: [Item(id: 1, name: \"Lamp\", price: EUR 5.00, due: Option.None)])\n\
         Result.Ok(value: 2)\nResult.Err(error: \"no item 3\")\nResult.Ok(value: [2])\n"
    );
    // The two messages of rows that do not fit, as the docs quote them.
    for (stock, starts) in [
        ("stock::numeric as stock", "the column `stock`"),
        ("stock", "$[0].note"),
    ] {
        let source = read("examples/warehouse.sfr")
            .replace("note: Option[string]", "note: string")
            .replace(
                "stock, since, note from products order",
                &format!("{stock}, since, note from products order"),
            );
        let shown = render_human(&real.run(&source).diagnostics);
        let message = docs.lines().find(|line| line.starts_with(starts)).unwrap();
        assert!(shown.contains(message), "{shown}");
    }
}

#[test]
fn a_float_keeps_every_digit_whatever_the_user_was_given() {
    let Some(real) = real() else { return };
    real.admin(&[
        "drop table if exists floats",
        "drop role if exists rounds",
        "create role rounds login",
        "alter role rounds set extra_float_digits = 0",
        "create table floats (x float8)",
        "insert into floats values (0.1::float8 + 0.2::float8)",
        "grant select on floats to rounds",
    ]);
    let source = writes(&each(&[(
        "float",
        "db_query_one(\"shop\", \"select x from floats\")",
    )]));
    let options = granted(&real.socket("rounds", real.port), true);
    let report = run_source_with("shop.sfr", &source, &options);
    assert_eq!(report.stdout, "Result.Ok(value: 0.30000000000000004)\n");
}

#[test]
fn a_session_that_no_longer_speaks_utf_8_ends() {
    let Some(real) = real() else { return };
    let out = real.printed(&writes(&each(&[
        (
            "string",
            "db_query_one(\"shop\", \"select set_config('client_encoding', 'LATIN1', false)\")",
        ),
        (
            "int",
            "db_query_one(\"shop\", \"select length($1)\", \"é\")",
        ),
    ])));
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[0].contains("another `client_encoding`"), "{out}");
    // A session of its own, and one character.
    assert_eq!(lines[1], "Result.Ok(value: 1)");
}

#[test]
fn why_the_server_ended_the_session_is_told() {
    let Some(real) = real() else { return };
    let out = real.printed(&writes(&each(&[(
        "bool",
        "db_query_one(\"shop\", \"select pg_terminate_backend(pg_backend_pid())\")",
    )])));
    assert!(out.contains("SQLSTATE 57P01"), "{out}");
}
