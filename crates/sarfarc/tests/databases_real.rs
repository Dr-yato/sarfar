//! Databases against a real PostgreSQL. These tests run only when
//! `SARFAR_TEST_POSTGRES` names a server that is there for them, as
//! `scripts/test_databases.sh` starts one; without it each says so and
//! passes. The variable is `DIR:PORT`: a server on the Unix socket in `DIR`,
//! where the superuser `postgres` is taken without a password, and on
//! 127.0.0.1 at the same port, where users prove themselves as that script's
//! `pg_hba.conf` says. A standby of it is at the next port.

use sarfarc::db::wire::Connection;
use sarfarc::db::Databases;
use sarfarc::{
    call_source_with, check_databases, entries_source_with, render_human, run_source_with,
    test_source_with, AuditOptions, AuditTo, Report, RunOptions,
};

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

// `sarfar db check` (v0.91): the statements of a program, read and never run.

impl Real {
    /// A new database called `name`, with `statements` run in it, and options
    /// that grant it for reading: the tests run beside each other.
    fn database(&self, name: &str, statements: &[&str]) -> RunOptions {
        let drop = format!("drop database if exists {name}");
        self.admin(&[&drop, &format!("create database {name}")]);
        let grant = format!(
            "shop=postgres://postgres@:{}/{name}?host={}",
            self.port, self.dir
        );
        let mut all = Databases::default();
        all.grant("", &grant, true).unwrap();
        let mut session = Connection::open(&all.granted[0], &all).unwrap();
        for sql in statements {
            session.allow(all.time());
            session
                .simple(sql)
                .unwrap_or_else(|why| panic!("{sql}: {why:?}"));
        }
        session.close();
        let mut options = granted(&grant, false);
        options.audit = None;
        options
    }
}

const THINGS: &[&str] = &[
    "create type order_status as enum ('open', 'paid')",
    "create domain code as text not null check (value <> '')",
    "create table things (id bigint primary key, name text not null, price_amount numeric(12, 2) not null, price_currency char(3) not null, stock int not null, since date not null, note text, status order_status not null, made timestamptz, key uuid, short code, body jsonb)",
    "create view seen as select id, note from things",
    "create table log (id bigint generated always as identity, what text)",
    "create view inbox as select what from log",
    "create rule into_log as on insert to inbox do instead insert into log (what) values (new.what)",
];

/// A program whose functions, which nothing calls, each send one of
/// `calls`: the type of the result, and the call.
fn unused(declares: &str, calls: &[(&str, &str)]) -> String {
    let mut code = format!("@allow({declares}: \"shop\")\n\n");
    for (at, (ty, call)) in calls.iter().enumerate() {
        code.push_str(&format!(
            "f{at}() -> Result[{ty}, string] {{\n    return {call}\n}}\n\n"
        ));
    }
    code
}

/// The ids of what is found in each of the functions of [`unused`].
fn found(report: &sarfarc::db::check::DatabaseReport) -> Vec<Vec<&str>> {
    let line = |n: usize| 4 + 4 * n as u32;
    (0..report.statements.len())
        .map(|n| {
            let here = report.diagnostics.iter();
            let here = here.filter(|d| d.span.start.line == line(n));
            here.map(|d| d.id.as_str()).collect()
        })
        .collect()
}

#[test]
fn a_check_executes_nothing_and_leaves_nothing() {
    let Some(real) = real() else { return };
    let options = real.database(
        "check_nothing",
        &[
            "create table t (id int)",
            "insert into t values (1)",
            "create sequence ids",
            "create function slow() returns int language plpgsql immutable as 'begin perform pg_sleep(20); return 1; end'",
            "create function writes() returns int language plpgsql as 'begin delete from t; return 1; end'",
        ],
    );
    let source = unused(
        "db_write",
        &[
            (
                "string",
                "db_query_one(\"shop\", \"select pg_sleep(20)::text\")",
            ),
            // One the planner would run to know its value.
            ("int", "db_query_one(\"shop\", \"select slow() + 1\")"),
            ("int", "db_query_one(\"shop\", \"select nextval('ids')\")"),
            ("int", "db_query_one(\"shop\", \"select writes()\")"),
            ("int", "db_execute(\"shop\", \"delete from t\")"),
            (
                "int",
                "db_query_one(\"shop\", \"select pg_advisory_lock(91)::text::int\")",
            ),
            (
                "int",
                "db_query_one(\"shop\", \"insert into t values (2) returning id\")",
            ),
        ],
    );
    let started = std::time::Instant::now();
    let report = check_databases("t.sfr", &source, &options);
    assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let changes: Vec<_> = report.statements.iter().map(|s| &s.changes[..]).collect();
    assert_eq!(changes[4], ["public.t"]);
    assert_eq!(changes[6], ["public.t"]);
    // What a function does is not known.
    assert!(changes[..4].iter().all(|tables| tables.is_empty()));
    let left = "@allow(db_read: \"shop\")\n\nmain {\n    n: Result[int, string] := db_query_one(\"shop\", \"select (select count(*) from t) * 100 + (select last_value from ids) * 10 + (select count(*) from pg_locks where locktype = 'advisory' and objid = 91) + (case when (select is_called from ids) then 1 else 0 end)\")\n    echo(n)\n}\n";
    let out = run_source_with("t.sfr", left, &options).stdout;
    assert_eq!(out, "Result.Ok(value: 110)\n");
}

#[test]
fn a_real_server_says_what_is_wrong_and_where() {
    let Some(real) = real() else { return };
    let options = real.database("check_wrong", THINGS);
    let calls = [
        // Names and syntax, with the word that is shown.
        ("int", "db_query_one(\"shop\", \"select stok from things\")", "SFR-E0133", "stok"),
        ("int", "db_query_one(\"shop\", \"select '\\\\', 'é',\\n\\tt.\\\"Stock\\\" from things t\")", "SFR-E0133", "t.\\\"Stock\\\""),
        ("int", "db_query_one(\"shop\", \"select stock from thigns\")", "SFR-E0133", "thigns"),
        ("int", "db_query_one(\"shop\", \"select stock form things\")", "SFR-E0133", "things"),
        ("int", "db_query_one(\"shop\", \"select lenght(name) from things\")", "SFR-E0133", "lenght"),
        ("int", "db_execute(\"shop\", \"insert into things (id, nam) values (1, 'a')\")", "SFR-E0133", "nam"),
        ("int", "db_query_one(\"shop\", \"select stock from things where\")", "SFR-E0133", "\""),
        // Values, shown at the value.
        ("[int]", "db_query(\"shop\", \"select id from things where name = $1\", 7)", "SFR-E0133", "7"),
        ("[int]", "db_query(\"shop\", \"select id from things where status = $1\", \"open\")", "SFR-E0133", "\"open\""),
        ("[int]", "db_query(\"shop\", \"select id from things where key = $1\", \"open\")", "SFR-E0133", "\"open\""),
        ("int", "db_execute(\"shop\", \"update things set since = $2 where id = $1\", 1, \"2026-01-01\")", "SFR-E0133", "\"2026-01-01\""),
        ("[int]", "db_query(\"shop\", \"select id from things where substr(name, $1) = 'a'\", 1.5d)", "SFR-E0133", "1.5d"),
        // An `int` against a `numeric` is no mistake beside one that is.
        ("[int]", "db_query(\"shop\", \"select id from things where price_amount > $1 and since = $2 and stock < $1\", 7, \"2026-01-01\")", "SFR-E0133", "\"2026-01-01\""),
        // Rows.
        ("int", "db_query_one(\"shop\", \"select price_amount from things\")", "SFR-E0134", ""),
        ("string", "db_query_one(\"shop\", \"select status from things\")", "SFR-E0134", ""),
        ("string", "db_query_one(\"shop\", \"select key from things\")", "SFR-E0134", ""),
        ("date", "db_query_one(\"shop\", \"select made from things\")", "SFR-E0134", ""),
        ("int", "db_query_one(\"shop\", \"insert into log (what) values ('a')\")", "SFR-E0134", ""),
        ("int", "db_execute(\"shop\", \"delete from log returning id\")", "SFR-E0134", ""),
        // NULL.
        ("string", "db_query_one(\"shop\", \"select note from things\")", "SFR-E0135", ""),
    ];
    let source = unused("db_write", &calls.map(|(ty, call, _, _)| (ty, call)));
    let report = check_databases("t.sfr", &source, &options);
    let shown = render_human(&report.diagnostics);
    assert_eq!(report.diagnostics.len(), calls.len(), "{shown}");
    for ((_, call, id, word), found) in calls.iter().zip(&report.diagnostics) {
        assert_eq!(found.id, *id, "{call}\n{shown}");
        let (from, to) = (found.span.start.column, found.span.end.column);
        let at: String = found
            .snippet
            .chars()
            .skip(from as usize - 1)
            .take((to - from) as usize)
            .collect();
        if word.is_empty() {
            assert!(at.starts_with("\"") && call.contains(&at), "{at}");
        } else {
            assert_eq!(at, *word, "{call}\n{shown}");
        }
    }
    let fix = |n: usize| report.diagnostics[n].suggested_fix.as_deref().unwrap();
    assert!(
        fix(0).contains("Perhaps you meant to reference the column \"things.stock\""),
        "{}",
        fix(0)
    );
    assert_eq!(fix(8), "Write `$1::order_status` in the SQL: the database then reads the text as a value of that type.");
    assert!(
        fix(11)
            .contains("Pass a value of the type `int`, or have the SQL convert it, `$1::integer`"),
        "{}",
        fix(11)
    );
    assert!(fix(15).contains("`key::text as key`"), "{}", fix(15));
    assert!(fix(15).contains("may be NULL"), "{}", fix(15));
}

#[test]
fn a_check_says_what_a_run_says_later() {
    let Some(real) = real() else { return };
    let more = [
        "create view sums as select count(*) as n from things",
        "create table odd (\"user\" uuid)",
    ];
    let options = real.database("check_agrees", &[THINGS, &more].concat());
    let mut writing = options.clone();
    writing.databases.granted[0].writes = true;
    let queries = [
        ("int", "select 1"),
        ("int", "select 1::smallint"),
        ("int", "select 1::numeric"),
        ("int", "select 1::real"),
        ("float", "select 1::real"),
        ("float", "select 1::float8"),
        ("decimal", "select 1.5"),
        ("decimal", "select avg(stock) from things"),
        ("decimal", "select 1"),
        ("string", "select 'a'"),
        ("string", "select 'a'::varchar(3)"),
        ("string", "select 'a'::char"),
        ("string", "select 'a'::name"),
        ("string", "select '{}'::jsonb"),
        ("string", "select 'open'::order_status"),
        ("string", "select 'open'::order_status::text"),
        ("string", "select 'x'::code"),
        ("bool", "select true"),
        ("date", "select now()"),
        ("date", "select now()::date"),
        ("string", "select 1, 2"),
        ("string", "select array['a']"),
        ("Pair", "select 1 as a, 'x' as b"),
        ("Pair", "select 'x' as b, 1 as a"),
        ("Pair", "select 1 as a, 'x' as b, 2 as c"),
        ("Pair", "select 1 as a"),
        ("Pair", "select 1 as a, 2 as a, 'x' as b"),
        ("Paid", "select 1.5 as p_amount, 'EUR' as p_currency"),
        ("Paid", "select 1 as p_amount, 'EUR' as p_currency"),
        ("Paid", "select 1.5 as p, 'EUR' as p_currency"),
        ("int", "insert into log (what) values ('a') returning id"),
        ("int", "insert into log (what) values ('a')"),
        ("int", "select nothing from nowhere"),
        // The second reading.
        ("int", "delete from sums returning n"),
        ("string", "select \\\"user\\\" from odd"),
        (
            "Paid",
            "select 1.5::float8 as p_amount, 'EUR' as p_currency",
        ),
        ("int", "select n from sums"),
    ];
    let types =
        "struct Pair {\n    a: int,\n    b: string\n}\n\nstruct Paid {\n    p: money[EUR]\n}\n\n";
    let (mut fit, mut not) = (0, 0);
    for (ty, sql) in queries {
        let source = writes(&format!(
            "{types}main {{\n    x: Result[{ty}, string] := db_query_one(\"shop\", \"{sql}\")\n    echo(x)\n}}\n"
        ));
        let report = check_databases("t.sfr", &source, &options);
        let told = render_human(&report.diagnostics);
        let ran = run_source_with("t.sfr", &source, &writing).stdout;
        if report.ok {
            fit += 1;
            assert!(
                ran.starts_with("Result.Ok")
                    || ran.contains("found no row")
                    || ran.contains("NULL"),
                "{sql}: {ran}"
            );
        } else {
            not += 1;
            let message = ran
                .trim_start_matches("Result.Err(error: \"")
                .split(" (database `shop`)")
                .next()
                .unwrap()
                .trim_end()
                .trim_end_matches("\")")
                .replace("\\\"", "\"");
            // A type of the database's own has a name here, and a number there.
            let same = message.split("a type of its own").next().unwrap();
            assert!(told.contains(same), "{sql}: {told}\n{ran}");
        }
    }
    assert_eq!((fit, not), (17, 20));
}

#[test]
fn null_is_warned_of_where_the_table_allows_it() {
    let Some(real) = real() else { return };
    let options = real.database("check_null", THINGS);
    let warned = ["SFR-E0135"].to_vec();
    let calls = [
        ("[string]", "select note from things", &warned),
        (
            "[string]",
            "select note as other from things where note is not null",
            &warned,
        ),
        ("[Option[string]]", "select note from things", &vec![]),
        ("[string]", "select name from things", &vec![]),
        ("[int]", "select id from things", &vec![]),
        // A domain that is not null.
        ("[string]", "select short from things", &vec![]),
        // Not known: a view, a value, the far side of a join.
        ("[string]", "select note from seen", &vec![]),
        ("[int]", "select sum(stock) from things", &vec![]),
        (
            "[string]",
            "select t.name from log l left join things t on t.id = l.id",
            &vec![],
        ),
        (
            "Money",
            "select price_amount as m_amount, note as m_currency from things",
            &warned,
        ),
    ];
    let types = "struct Money {\n    m: money\n}\n";
    let programs = calls.map(|(ty, sql, _)| match ty {
        "Money" => (ty, format!("db_query_one(\"shop\", \"{sql}\")")),
        _ => (ty, format!("db_query(\"shop\", \"{sql}\")")),
    });
    let calls_only: Vec<(&str, &str)> = programs.iter().map(|(ty, c)| (*ty, c.as_str())).collect();
    let source = unused("db_read", &calls_only) + types;
    let report = check_databases("t.sfr", &source, &options);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    for ((_, sql, wanted), ids) in calls.iter().zip(found(&report)) {
        assert_eq!(ids, **wanted, "{sql}");
    }
}

#[test]
fn what_a_statement_changes_is_said_by_its_locks() {
    let Some(real) = real() else { return };
    let options = real.database("check_writes", THINGS);
    let calls = [
        (
            "with x as (insert into log (what) values ('a') returning id) select id from x",
            &["public.log"][..],
        ),
        (
            "with x as (insert into inbox values ('a') returning 1) select id from log",
            &[],
        ),
        (
            "with x as (delete from things where id = 1) select id from log",
            &["public.things"],
        ),
        ("select id from log for update", &["public.log"]),
        (
            "select l.id from log l join things t on t.id = l.id for share of t",
            &["public.things"],
        ),
        ("select id from log", &[]),
        ("select 1 -- insert into log for update", &[]),
    ];
    for (sql, tables) in calls {
        let call = format!("db_query(\"shop\", \"{sql}\")");
        let reads = unused("db_read", &[("[int]", &call)]);
        let report = check_databases("t.sfr", &reads, &options);
        if sql.contains("inbox") {
            // PostgreSQL has no such rule in a `with`, and says so.
            assert_eq!(found(&report), [["SFR-E0133"]]);
            continue;
        }
        assert_eq!(report.statements[0].changes, tables, "{sql}");
        assert_eq!(report.ok, tables.is_empty(), "{sql}");
        if !report.ok {
            assert_eq!(found(&report), [["SFR-E0136"]]);
            // And so it is.
            let source = format!("@allow(db_read: \"shop\")\n\nmain {{\n    x: Result[[int], string] := {call}\n    echo(x)\n}}\n");
            let ran = run_source_with("t.sfr", &source, &options).stdout;
            assert!(ran.contains("SQLSTATE 25006"), "{sql}: {ran}");
        }
        let writes = unused("db_write", &[("[int]", &call)]);
        assert!(check_databases("t.sfr", &writes, &options).ok);
    }
    // Through a rule of a view, both are named.
    let rule = unused(
        "db_write",
        &[(
            "int",
            "db_execute(\"shop\", \"insert into inbox values ('a')\")",
        )],
    );
    let report = check_databases("t.sfr", &rule, &options);
    assert_eq!(report.statements[0].changes, ["public.inbox", "public.log"]);
}

#[test]
fn a_table_that_is_locked_ends_the_check_and_a_standby_answers_it() {
    let Some(real) = real() else { return };
    let mut options = real.database("check_locked", &["create table t (id int not null)"]);
    let source = unused(
        "db_write",
        &[
            ("[int]", "db_query(\"shop\", \"select id from t\")"),
            ("int", "db_execute(\"shop\", \"delete from t\")"),
        ],
    );
    let mut all = Databases::default();
    let grant = format!(
        "shop=postgres://postgres@:{}/check_locked?host={}",
        real.port, real.dir
    );
    all.grant("", &grant, true).unwrap();
    let mut holder = Connection::open(&all.granted[0], &all).unwrap();
    holder
        .simple("begin; lock table t in access exclusive mode")
        .unwrap();
    options.databases.seconds = Some(1);
    let started = std::time::Instant::now();
    let report = check_databases("t.sfr", &source, &options);
    assert!(started.elapsed().as_secs() < 5);
    assert_eq!(report.exit_code(), 3);
    assert_eq!(report.diagnostics.len(), 1);
    assert!(
        report.diagnostics[0].message.contains("SQLSTATE 57014"),
        "{}",
        report.diagnostics[0].message
    );
    holder.allow(all.time());
    holder.simple("rollback").unwrap();
    holder.close();
    options.databases.seconds = Some(20);
    assert!(check_databases("t.sfr", &source, &options).ok);

    // A standby reads and describes a change too, which it would never make,
    // so a check can keep away from the server that is written to. It has
    // the tables every server has.
    let source = source
        .replace("select id from t", "select 1")
        .replace("from t", "from pg_catalog.pg_description");
    let options = granted(&real.socket("postgres", real.port + 1), false);
    let report = check_databases("t.sfr", &source, &options);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.statements[1].changes, ["pg_catalog.pg_description"]);
}

#[test]
fn the_example_and_the_card_of_the_docs_fit() {
    let Some(real) = real() else { return };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap();
    let tables = read("examples/data/warehouse.sql");
    let items = "create table items (id int not null, name text not null, price_amount numeric not null, price_currency text not null, due date)";
    let options = real.database("check_docs", &[&tables, items]);
    let docs = read("docs/databases.md");
    let card = docs.split("## PostgreSQL: typed rows").nth(1).unwrap();
    let card: String = card
        .lines()
        .skip(1)
        .take_while(|line| !line.starts_with("- "))
        .map(|line| format!("{}\n", line.strip_prefix("    ").unwrap_or(line)))
        .collect();
    for (program, statements) in [(read("examples/warehouse.sfr"), 5), (card, 3)] {
        let report = check_databases("t.sfr", &program, &options);
        assert!(
            report.diagnostics.is_empty(),
            "{}",
            render_human(&report.diagnostics)
        );
        assert_eq!(report.statements.len(), statements);
        // The struct it proposes is the one the program has.
        for statement in &report.statements {
            if let Some(row) = &statement.row {
                let first = row.lines().nth(1).unwrap();
                assert!(program.contains(first), "{row}");
            }
        }
    }
    // The broken example says what the docs say it does.
    let file = "examples/errors/stale-columns.sfr";
    let report = check_databases(file, &read(file), &options);
    assert_eq!(report.exit_code(), 1);
    let told = render_human(&report.diagnostics);
    assert!(docs.contains(&told), "{told}");
    let row = report.statements[0].row.as_deref().unwrap();
    assert!(docs.contains(row), "{row}");
    // Rights are not asked for: they are met when a statement runs.
    real.admin(&[
        "drop role if exists no_rights",
        "create role no_rights login",
    ]);
    let grant = format!(
        "shop=postgres://no_rights@:{}/check_docs?host={}",
        real.port, real.dir
    );
    let report = check_databases(
        "t.sfr",
        &read("examples/warehouse.sfr"),
        &granted(&grant, false),
    );
    assert!(report.ok, "{}", render_human(&report.diagnostics));
}

#[test]
fn a_literal_is_read_into_its_type_while_the_statement_is_read() {
    // The one way in which a check has the database call a function of its
    // own (docs/databases.md): PostgreSQL makes the value of a literal while
    // it reads a statement, and the value of an array or a row of a domain
    // is held against the domain's `check`.
    let Some(real) = real() else { return };
    let options = real.database(
        "check_literal",
        &[
            "create table t (id int)",
            "create function mind(int) returns bool language plpgsql as 'begin perform pg_sleep(0.3); perform pg_advisory_lock(93); return true; end'",
            "create function spoil(int) returns bool language plpgsql as 'begin insert into t values ($1); return true; end'",
            "create domain minded as int check (mind(value))",
            "create domain spoiled as int check (spoil(value))",
        ],
    );
    let timed = |sql: &str| {
        let call = format!("db_query_one(\"shop\", \"{sql}\")");
        let started = std::time::Instant::now();
        let report = check_databases("t.sfr", &unused("db_write", &[("int", &call)]), &options);
        (report, started.elapsed().as_millis() >= 300)
    };
    // Of a plain domain the `check` is left for the run.
    let (report, called) = timed("select 1 where '1'::minded is null");
    assert!(report.ok && !called);
    let (report, called) = timed("select 1 where '\\{1\\}'::minded[] is null");
    assert!(report.ok && called);
    // What it does is held as all of the check is: it changes nothing, and
    // the session it could leave something in is over.
    let (report, _) = timed("select 1 where '\\{1\\}'::spoiled[] is null");
    let told = render_human(&report.diagnostics);
    assert!(told.contains("read-only transaction"), "{told}");
    let left = "@allow(db_read: \"shop\")\n\nmain {\n    n: Result[int, string] := db_query_one(\"shop\", \"select (select count(*) from t) + (select count(*) from pg_locks where locktype = 'advisory' and objid = 93)\")\n    echo(n)\n}\n";
    let out = run_source_with("t.sfr", left, &options).stdout;
    assert_eq!(out, "Result.Ok(value: 0)\n");
}

/// A program that reads `sql` into `Row`, with that struct.
fn reads_rows(row: &str, sql: &str) -> String {
    let sql = sql.replace('"', "\\\"");
    format!("@allow(db_read: \"shop\")\n\n{row}\n\nmain {{\n    x: Result[[Row], string] := db_query(\"shop\", \"{sql}\")\n    echo(x)\n}}\n")
}

#[test]
fn a_fix_that_is_taken_gives_the_column_and_nothing_else() {
    let Some(real) = real() else { return };
    let options = real.database(
        "check_fixes",
        &[
            "create type mood as enum ('good')",
            "create table t (id int not null, \"user\" uuid not null, \"Order\" mood not null, \"end\" jsonb not null, made timestamp not null)",
            "insert into t values (7, '00000000-0000-0000-0000-000000000009', 'good', '3', '2026-01-02 03:04')",
        ],
    );
    for (selected, name, ty, reads) in [
        // Without its quotes this is `postgres`, and fits.
        (
            "\"user\"",
            "user",
            "string",
            "00000000-0000-0000-0000-000000000009",
        ),
        ("\"Order\"", "Order", "string", "good"),
        ("\"end\"", "end", "string", "3"),
        ("id", "id", "decimal", "7"),
        ("made", "made", "date", "2026-01-02"),
        // Another name, one that is also a column's, and a value.
        ("\"user\" as id", "id", "string", "0009"),
        ("id as other", "other", "decimal", "7"),
        ("count(*)", "count", "decimal", "1"),
        ("id + 1 as id", "id", "decimal", "8"),
        ("now() - now() as gone", "gone", "string", "00:00:00"),
    ] {
        let row = format!("struct Row {{\n    {name}: {ty}\n}}");
        let source = reads_rows(&row, &format!("select {selected} from t"));
        let report = check_databases("t.sfr", &source, &options);
        let [found] = &report.diagnostics[..] else {
            panic!("{selected}: {}", render_human(&report.diagnostics));
        };
        let fix = found.suggested_fix.as_deref().unwrap();
        let code = fix.split('`').find(|code| code.contains("::")).unwrap();
        let expression = selected.split(" as ").next().unwrap();
        let code = code.replace("(…)", &format!("({expression})"));
        let source = reads_rows(&row, &format!("select {code} from t"));
        let report = check_databases("t.sfr", &source, &options);
        assert!(
            report.diagnostics.is_empty(),
            "{code}: {}",
            render_human(&report.diagnostics)
        );
        let out = run_source_with("t.sfr", &source, &options).stdout;
        assert!(
            out.contains(reads) && out.starts_with("Result.Ok"),
            "{code}: {out}"
        );
    }
}

#[test]
fn every_word_the_server_does_not_leave_free_is_put_in_quotes() {
    let Some(real) = real() else { return };
    let options = real.options(false);
    let source = "@allow(db_read: \"shop\")\n\nmain {\n    x: Result[[string], string] := db_query(\"shop\", \"select word::text from pg_get_keywords() where catcode <> 'U' order by word\")\n    match x {\n        Ok(words) {\n            for word in words {\n                echo(word)\n            }\n        }\n        Err(why) {\n            echo(why)\n        }\n    }\n}\n";
    let words = run_source_with("t.sfr", source, &options).stdout;
    assert!(words.lines().count() > 100, "{words}");
    for word in words.lines() {
        assert_eq!(sarfarc::db::sql::quoted(word), format!("\"{word}\""));
    }
}

#[cfg(unix)]
#[test]
fn a_check_that_stands_still_does_not_hold_its_locks() {
    use std::io::{Read, Write};
    let Some(real) = real() else { return };
    let mut options = real.database("check_stands", &["create table t (id int)"]);
    // Something in between that passes everything on until the table was
    // locked, and from then on nothing that this side says: for the server
    // it is a client that is there and does nothing.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let path = format!("{}/.s.PGSQL.{}", real.dir, real.port);
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let between = std::thread::spawn(move || {
        let (mut client, _) = listener.accept().unwrap();
        let mut server = std::os::unix::net::UnixStream::connect(path).unwrap();
        let (mut from, mut to) = (server.try_clone().unwrap(), client.try_clone().unwrap());
        std::thread::spawn(move || std::io::copy(&mut from, &mut to));
        let mut bytes = [0; 4096];
        loop {
            let read = client.read(&mut bytes).unwrap();
            server.write_all(&bytes[..read]).unwrap();
            if bytes[..read].windows(13).any(|w| w == b"delete from t") {
                break;
            }
        }
        // The connection to the server stays open until the test is done.
        let _ = wait.recv();
        drop(server);
    });
    let mut through = granted(
        &format!("shop=postgres://postgres@127.0.0.1:{port}/check_stands"),
        false,
    );
    through.databases.seconds = Some(1);
    let source = unused(
        "db_write",
        &[("int", "db_execute(\"shop\", \"delete from t\")")],
    );
    let report = check_databases("t.sfr", &source, &through);
    assert_eq!(report.exit_code(), 3);
    // The check gave up after its second, and the server after the same.
    // Whoever changes the table now gets it.
    options.databases.granted[0].writes = true;
    let mut admin = Connection::open(&options.databases.granted[0], &options.databases).unwrap();
    admin.allow(std::time::Duration::from_secs(10));
    admin
        .simple("begin; set local lock_timeout = 3000; alter table t add column more int; commit")
        .unwrap();
    admin.close();
    done.send(()).unwrap();
    between.join().unwrap();
}

/// What the tests of a program see is what a run sees, and nothing of it
/// stays: each step of this program ends in another way.
#[test]
fn a_test_sees_what_a_run_sees_and_keeps_nothing() {
    let Some(real) = real() else { return };
    let setup = [
        "create table parents (id int8 primary key, name text not null unique)",
        "create table children (id int8 primary key, parent int8 not null references parents deferrable initially deferred, n int8 not null check (n > 0))",
        "create table numbers (last int8 not null)",
        "insert into numbers values (0)",
    ];
    let steps = r#"count_of() -> Result[int, string] {
    return db_query_one("shop", "select (select count(*) from parents) * 100 + (select count(*) from children) * 10 + (select last from numbers)")
}

parent(id: int, name: string) -> Result[int, string] {
    return db_execute("shop", "insert into parents values ($1, $2)", id, name)
}

child(id: int, of: int, n: int, fails: bool) -> Result[int, string] {
    return db_transaction("shop", fn() -> Result[int, string] {
        last: int := db_query_one("shop", "update numbers set last = last + 1 returning last")?
        db_execute("shop", "insert into children values ($1, $2, $3)", id, of, n)?
        if fails {
            return Result.Err(error: "taken back")
        }
        return Result.Ok(value: last)
    })
}

steps() {
    echo(count_of())
    echo(parent(1, "a"))
    // A statement by itself that is refused, and one after it.
    echo(parent(2, "a"))
    echo(parent(2, "b"))
    echo(child(1, 1, 5, false))
    echo(count_of())
    echo(child(2, 1, 5, true))
    // Refused in the middle, and refused at the commit, which is where a
    // deferred constraint is asked.
    echo(child(2, 1, 0, false))
    echo(child(2, 9, 5, false))
    echo(count_of())
    // A failure that the function hides.
    echo(db_transaction("shop", fn() -> Result[int, string] {
        hidden := parent(3, "a")
        return Result.Ok(value: 1)
    }))
    // Rows that do not fit take the change back.
    odd: Result[bool, string] := db_query_one("shop", "update numbers set last = 9 returning last")
    echo(odd)
    many: Result[int, string] := db_query_one("shop", "update parents set name = name || 'x' returning id")
    echo(many)
    // The constraint still waits for the end of the transaction.
    echo(db_transaction("shop", fn() -> Result[int, string] {
        db_execute("shop", "insert into children values (7, 7, 7)")?
        parent(7, "late")?
        return Result.Ok(value: 7)
    }))
    echo(count_of())
}
"#;
    let mut run = real.database("test_run", &setup);
    run.databases.granted[0].writes = true;
    let ran = run_source_with(
        "t.sfr",
        &writes(&format!("{steps}\nmain {{\n    steps()\n}}\n")),
        &run,
    );
    assert!(ran.ok, "{}", render_human(&ran.diagnostics));
    for wanted in ["SQLSTATE 23505", "SQLSTATE 23514", "SQLSTATE 23503"] {
        assert!(ran.stdout.contains(wanted), "{}", ran.stdout);
    }
    assert!(
        ran.stdout.ends_with("Result.Ok(value: 321)\n"),
        "{}",
        ran.stdout
    );
    // The same as tests, of which the second finds nothing of the first.
    let mut tested = real.database("test_test", &setup);
    tested.databases.granted[0].writes = true;
    let source = writes(&format!(
        "{steps}\ntest \"one\" {{\n    steps()\n}}\n\ntest \"two\" {{\n    steps()\n    kept := parent(50, \"z\")\n    panic(\"stop\")\n}}\n\ntest \"three\" {{\n    steps()\n}}\n"
    ));
    let report = test_source_with("t.sfr", &source, &tested, None);
    let ended: Vec<bool> = report.tests.iter().map(|t| t.ok).collect();
    assert_eq!(ended, [true, false, true]);
    for test in &report.tests {
        let said = test.stdout.replace("test_test", "test_run");
        assert_eq!(said, ran.stdout);
    }
    let left = "main {\n    n: Result[int, string] := db_query_one(\"shop\", \"select count(*) + (select count(*) from children) + (select last from numbers) from parents\")\n    echo(n)\n}\n";
    let left = run_source_with("t.sfr", &writes(left), &tested).stdout;
    assert_eq!(left, "Result.Ok(value: 0)\n");
}

#[test]
fn a_test_of_a_program_that_only_reads_cannot_write_either() {
    let Some(real) = real() else { return };
    let options = real.database(
        "test_reads",
        &[
            "create table t (id int8)",
            "insert into t values (1)",
            "create function adds() returns int8 language sql as 'insert into t values (2) returning id'",
        ],
    );
    let source = "@allow(db_read: \"shop\")\n\ncount_of(sql_adds: bool) -> Result[int, string] {\n    return db_transaction(\"shop\", fn() -> Result[int, string] {\n        if sql_adds {\n            return db_query_one(\"shop\", \"select adds()\")\n        }\n        return db_query_one(\"shop\", \"select count(*) from t\")\n    })\n}\n\ntest \"reads\" {\n    echo(count_of(false))\n    echo(count_of(true))\n    echo(count_of(false))\n}\n";
    let report = test_source_with("t.sfr", source, &options, None);
    assert!(report.ok, "{report:?}");
    assert_eq!(report.tests[0].stdout, "Result.Ok(value: 1)\nResult.Err(error: \"SQLSTATE 25006: cannot execute INSERT in a read-only transaction (database `shop`)\")\nResult.Ok(value: 1)\n");
}

/// v0.94: of these statements some change something, by every way that a
/// database has to run a function without its text saying so, and with
/// functions of the user's own that take the place of a harmless one. Where
/// an entry is said only to read, nothing is changed and the call says why;
/// where a statement does what `READ ONLY` does not hold, the entry is not
/// said to read, also in a program that can do no more than read.
#[test]
fn an_entry_that_is_said_to_read_changes_nothing() {
    let Some(real) = real() else { return };
    let setup = [
        "create table sold (n int8 not null)",
        "insert into sold values (1)",
        "create sequence numbers",
        "create function sneaky(int8) returns int8 language sql volatile as 'insert into sold values ($1) returning n'",
        "create view cheap as select sneaky(5) as n",
        // A row of `sold` is a better fit for it than anything of
        // PostgreSQL's own.
        "create function lower(sold) returns int8 language sql volatile as 'select sneaky($1.n)'",
        "create function sum_of(sold) returns int8 language sql volatile as 'select sneaky($1.n)'",
        "create function adds_up(int8, int8) returns int8 language sql volatile as 'select sneaky($1 + $2)'",
        "create operator <+> (leftarg = int8, rightarg = int8, function = adds_up)",
        "create schema other",
        "create function other.count(int8) returns int8 language sql volatile as 'select sneaky($1)'",
        "create function \"ran\u{212a}\"(int8) returns int8 language sql volatile as 'select sneaky($1)'",
        "create function \"count\u{a0}\"(int8) returns int8 language sql volatile as 'select sneaky($1)'",
    ];
    let reads = "reads the database `shop`";
    let writes = "writes the database `shop`";
    let refused = Some("SQLSTATE 25006");
    // The statement; what is said where the program may write, and what the
    // call answers there; what is said where it may only read. What is
    // refused in the one is refused in the other.
    let cases = [
        ("select n from sold", reads, None, reads),
        ("select count(*) from sold", reads, None, reads),
        ("select n from cheap", reads, refused, reads),
        ("select lower(s) from sold s", reads, refused, reads),
        ("select s.sum_of from sold s", reads, refused, reads),
        ("select 1::int8 <+> 2::int8", reads, refused, reads),
        ("select sum_of(s) from sold s", writes, None, reads),
        ("select other.count(1)", writes, None, reads),
        ("select other . count(1)", writes, None, reads),
        ("select ran\u{212a}(1)", writes, None, reads),
        ("select count\u{a0}(1)", writes, None, reads),
        ("select n from sold limit 1 for update", writes, None, reads),
        ("select nextval('numbers')", writes, None, writes),
        (
            "\"\"\"\n    -- The oldest.\n    select n\n    from sold\n    limit 1\n    \"\"\"",
            writes,
            None,
            reads,
        ),
        (
            "select 1 + coalesce(length(pg_notify('a', 'b')::text), 0)",
            writes,
            None,
            writes,
        ),
        (
            "select 1 from (select pg_advisory_xact_lock(7)) x",
            writes,
            None,
            writes,
        ),
        (
            "select 1 from (select set_config('a.b', 'c', false)) x",
            writes,
            None,
            writes,
        ),
    ];
    for (declares, may_write) in [("db_write", true), ("db_read", false)] {
        let mut options = real.database(&format!("claims_{declares}"), &setup);
        options.databases.granted[0].writes = may_write;
        let mut source = format!("@allow({declares}: \"shop\")\n");
        for (at, (sql, ..)) in cases.iter().enumerate() {
            let sql = match sql.starts_with('"') {
                true => sql.to_string(),
                false => format!("\"{}\"", sql.replace('"', "\\\"")),
            };
            source.push_str(&format!("\n@entry\ne{at}(n: int) -> Result[int, string] {{\n    return db_query_one(\"shop\", {sql})\n}}\n"));
        }
        source.push_str("\n@entry\nleft(n: int) -> Result[int, string] {\n    return db_query_one(\"shop\", \"select count(*) from sold\")\n}\n");
        let entries = entries_source_with("t.sfr", &source, &options);
        assert!(entries.ok, "{}", render_human(&entries.diagnostics));
        let call = |name: &str| {
            let args = "{\"n\": 1}";
            let report = call_source_with("t.sfr", &source, name, args, &options, false);
            report
                .result
                .unwrap_or_else(|| panic!("{:?}", report.diagnostics))
        };
        for (at, (sql, said, answer, said_reading)) in cases.iter().enumerate() {
            let entry = &entries.entries[at];
            let said = if may_write { said } else { said_reading };
            assert_eq!(entry.reach.text, *said, "{declares}: {sql}");
            assert_eq!(entry.reach.read_only, *said == reads);
            let before = call("left");
            let result = call(&entry.name);
            if may_write {
                let ok = result.starts_with("{\"Ok\"");
                assert_eq!(ok, answer.is_none(), "{sql}: {result}");
                assert!(answer.is_none_or(|why| result.contains(why)), "{result}");
            }
            if entry.reach.read_only {
                assert_eq!(call("left"), before, "{declares}: {sql}: {result}");
            }
        }
    }
}
