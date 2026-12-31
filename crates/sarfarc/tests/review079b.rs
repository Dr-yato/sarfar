//! v0.79, after the second adversarial review (findings N1 to N9): each
//! test reproduces one way the second v0.79 commit let a program get
//! around a limit, the audit log, or the review, and fails on that commit.
//! Time and memory bounds are generous, so a loaded CI machine passes them;
//! what they catch is a cost that grows without bound.

use std::time::Instant;

use serde_json::Value;

use sarfarc::{
    check_source, check_source_with, render_human, run_source, run_source_with, test_source,
    AuditOptions, AuditTo, Report, RunOptions, DEFAULT_AUDIT_BYTES, MAX_NAME_BYTES, MAX_TYPE_PARTS,
};

fn ids(report: &Report) -> Vec<&str> {
    report.diagnostics.iter().map(|d| d.id.as_str()).collect()
}

fn main_of(body: &str) -> String {
    let body: String = body.lines().map(|l| format!("    {l}\n")).collect();
    format!("main {{\n{body}}}\n")
}

// ------------------------------------------------------------------ N2

/// A program whose types double at every line: `t1 := (t0, t0)`.
fn doubling(lines: usize, first: &str, next: &dyn Fn(&str) -> String) -> String {
    let mut body = format!("t0 := {first}\n");
    for i in 1..lines {
        body.push_str(&format!("t{i} := {}\n", next(&format!("t{}", i - 1))));
    }
    body.push_str("echo(1)\n");
    body
}

fn refused_quickly(label: &str, source: &str) {
    let started = Instant::now();
    let report = check_source("bomb.sfr", source);
    let took = started.elapsed().as_secs_f64();
    assert!(
        ids(&report).contains(&"SFR-E0046"),
        "{label}: {}",
        render_human(&report.diagnostics)
    );
    assert!(took < 20.0, "{label}: check took {took:.1} s");
    // Nothing else is wrong with these programs.
    assert!(
        ids(&report).iter().all(|id| *id == "SFR-E0046"),
        "{label}: {}",
        render_human(&report.diagnostics)
    );
    // `run` and `test` check first, and run nothing.
    let ran = run_source("bomb.sfr", source);
    assert!(!ran.ok && ran.stdout.is_empty(), "{label}");
    assert!(ids(&ran).contains(&"SFR-E0046"), "{label}");
    let tested = test_source("bomb.sfr", source);
    assert!(
        tested.diagnostics.iter().any(|d| d.id == "SFR-E0046"),
        "{label}"
    );
}

#[test]
fn a_type_that_doubles_at_every_line_is_refused_before_it_is_built() {
    let wrap = |s: &str| -> String { format!("struct W[T] {{ v: T }}\n\n{s}") };
    let pair_fn = "pair[T](x: T) -> (T, T) {\n    return (x, x)\n}\n\n";
    let cases: Vec<(&str, String)> = vec![
        (
            "tuples",
            main_of(&doubling(40, "(0, 0)", &|p| format!("({p}, {p})"))),
        ),
        (
            "money[EUR]",
            main_of(&doubling(40, "money(1d, \"EUR\")", &|p| {
                format!("({p}, {p})")
            })),
        ),
        (
            "a generic struct",
            wrap(&main_of(&doubling(40, "W(v: 1)", &|p| {
                format!("W(v: (clone({p}), {p}))")
            }))),
        ),
        (
            "a generic function",
            format!(
                "{pair_fn}{}",
                main_of(&doubling(40, "pair(1)", &|p| format!("pair(({p}, {p}))")))
            ),
        ),
        (
            "nested Option",
            main_of(&doubling(40, "Option.Some(value: 1)", &|p| {
                format!("Option.Some(value: (clone({p}), {p}))")
            })),
        ),
        (
            "nested Result",
            format!(
                "ok[T](x: T) -> Result[T, string] {{\n    return Result.Ok(value: x)\n}}\n\n{}",
                main_of(&doubling(40, "ok(1)", &|p| format!(
                    "ok((clone({p}), {p}))"
                )))
            ),
        ),
        (
            "arrays of arrays",
            main_of(&doubling(40, "[1]", &|p| format!("[[clone({p})], [{p}]]"))),
        ),
        (
            "arrays of pairs",
            main_of(&doubling(40, "[1]", &|p| format!("[(clone({p}), {p})]"))),
        ),
        (
            "maps",
            main_of(&doubling(40, "{1: 1}", &|p| {
                format!("{{1: (clone({p}), {p})}}")
            })),
        ),
        (
            "closures",
            main_of(&doubling(40, "fn() { 1 }", &|p| {
                format!("fn() {{ ({p}, {p}) }}")
            })),
        ),
        (
            "function types",
            main_of(&doubling(40, "fn(x: int) { x }", &|p| {
                format!("fn(x: int) {{ ({p}, {p}) }}")
            })),
        ),
    ];
    for (label, source) in &cases {
        if *label == "arrays of arrays" {
            // `[[t], [t]]` does not double: the type of an array is one
            // element type. It stays small, and checks.
            let r = check_source("ok.sfr", source);
            assert!(r.ok, "{label}: {}", render_human(&r.diagnostics));
            continue;
        }
        refused_quickly(label, source);
    }
}

#[test]
fn a_generic_result_written_with_many_parameters_is_not_built_whole() {
    // The result type is written once, 64 `T`s wide, and `T` is a type of
    // a thousand parts: substituting would build 64,000 before any check.
    let ts = vec!["T"; 64].join(", ");
    let xs = vec!["x"; 64].join(", ");
    let big = format!("{}0{}", "(0, ".repeat(400), ")".repeat(400));
    let source = format!(
        "wide[T](x: T) -> ({ts}) {{\n    return ({xs})\n}}\n\n{}",
        main_of(&format!("b := {big}\nw := wide(b)\necho(1)"))
    );
    refused_quickly("substitution", &source);
}

#[test]
fn types_as_large_as_the_nesting_limit_allows_still_check() {
    // A literal nested as deep as the nesting limit allows has a type of
    // about twice that many parts: it is under the cap.
    const { assert!(MAX_TYPE_PARTS > 2 * sarfarc::MAX_NESTING as usize + 1) };
    let n = sarfarc::MAX_NESTING as usize - 10;
    let value = format!("{}7{}", "(0, ".repeat(n), ")".repeat(n));
    let report = check_source("ok.sfr", &main_of(&format!("v := {value}\necho(1)")));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
}

#[test]
fn the_type_cap_message_names_the_struct_to_declare() {
    let report = check_source(
        "bomb.sfr",
        &main_of(&doubling(30, "(0, 0)", &|p| format!("({p}, {p})"))),
    );
    let d = report
        .diagnostics
        .iter()
        .find(|d| d.id == "SFR-E0046")
        .expect("SFR-E0046");
    assert!(
        d.message.contains(&MAX_TYPE_PARTS.to_string()),
        "{}",
        d.message
    );
    let fix = d.suggested_fix.as_deref().unwrap_or("");
    assert!(fix.contains("struct"), "{fix}");
    // Reported once, not once per line after the cap.
    let count = ids(&report).iter().filter(|id| **id == "SFR-E0046").count();
    assert!(count <= 2, "{count}");
}

// ------------------------------------------------------------------ N3

fn audited() -> RunOptions {
    RunOptions {
        audit: Some(AuditOptions {
            to: AuditTo::Report,
            max_records: 1_000_000,
            max_bytes: DEFAULT_AUDIT_BYTES,
        }),
        ..RunOptions::default()
    }
}

/// The steps a finished run took, from its audit log's `end` record.
fn steps_taken(src: &str) -> u64 {
    let options = RunOptions {
        max_steps: Some(1 << 60),
        ..audited()
    };
    let report = run_source_with("s.sfr", src, &options);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let end = serde_json::to_value(report.audit.last().unwrap()).unwrap();
    end["steps"].as_u64().unwrap()
}

/// Nanoseconds per step of an endless program from `from` steps on, the
/// least of three tries, so a busy machine slows it less. `to` steps are run,
/// or as many more as it takes for them to last a while: 8,000,000 steps in
/// registers (v0.89) take 40 ms, and one pause of a busy machine in the run
/// of `from` steps made them 0.
fn ns_per_step(src: &str, extra: &RunOptions, from: u64, to: u64) -> f64 {
    let run = |n: u64| {
        let options = RunOptions {
            max_steps: Some(n),
            ..extra.clone()
        };
        let started = Instant::now();
        let report = run_source_with("t.sfr", src, &options);
        let took = started.elapsed().as_secs_f64();
        assert_eq!(
            ids(&report),
            ["SFR-E0064"],
            "{}",
            render_human(&report.diagnostics)
        );
        took
    };
    let best = |n: u64| (0..3).map(|_| run(n)).fold(f64::MAX, f64::min);
    let least = best(from);
    let mut to = to;
    loop {
        let took = best(to) - least;
        if took >= 0.25 {
            return took * 1e9 / (to - from) as f64;
        }
        assert!(to < 1 << 32, "{to} steps took {took} s");
        to *= 4;
    }
}

/// Asserts that the costly form of a program runs within `factor` of
/// the time per step of its cheap form. A busy machine may slow one of them
/// down in one try; a cost that grows is there in each.
fn same_cost(label: &str, factor: f64, cheap: impl Fn() -> f64, costly: impl Fn() -> f64) {
    let mut tries = Vec::new();
    for _ in 0..3 {
        let (cheap, costly) = (cheap(), costly());
        if costly < cheap * factor + 50.0 {
            return;
        }
        tries.push(format!("{costly:.0} against {cheap:.0}"));
    }
    panic!("{label}, ns per step: {}", tries.join(", "));
}

#[test]
fn a_name_is_at_most_255_bytes() {
    let ok = "v".repeat(MAX_NAME_BYTES);
    let long = "v".repeat(MAX_NAME_BYTES + 1);
    let src = |name: &str| main_of(&format!("{name} := 1\necho({name})"));
    assert!(run_source("n.sfr", &src(&ok)).ok);
    let report = check_source("n.sfr", &src(&long));
    assert_eq!(ids(&report)[0], "SFR-E0005");
    let d = &report.diagnostics[0];
    assert!(d.message.contains("256 bytes long"), "{}", d.message);
    // The message does not quote the whole name.
    assert!(d.message.len() < 200, "{}", d.message);
    // Fields, functions, and types too.
    for src in [
        format!("struct S {{\n    {long}: int\n}}\n\nmain {{\n    echo(1)\n}}\n"),
        format!("{long}() -> int {{\n    return 1\n}}\n\nmain {{\n    echo(1)\n}}\n"),
        format!("struct {long} {{\n    a: int\n}}\n\nmain {{\n    echo(1)\n}}\n"),
    ] {
        assert!(ids(&check_source("n.sfr", &src)).contains(&"SFR-E0005"));
    }
}

#[test]
fn reading_a_constant_costs_the_same_at_any_depth_of_recursion() {
    let program = |depth: u32| {
        format!(
            "const K := 1\n\nspin() -> int {{\n    mut n := 0\n    while true {{\n        n = n + K\n    }}\n    return n\n}}\n\ndeep(d: int) -> int {{\n    if d == 0 {{\n        return spin()\n    }}\n    return deep(d - 1)\n}}\n\nmain {{\n    echo(deep({depth}))\n}}\n"
        )
    };
    same_cost(
        "depth 20,000",
        8.0,
        || ns_per_step(&program(10), &RunOptions::default(), 400_000, 1_400_000),
        || ns_per_step(&program(20_000), &RunOptions::default(), 400_000, 1_400_000),
    );
}

#[test]
fn reading_a_variable_costs_the_same_inside_many_blocks() {
    let program = |blocks: usize| {
        let mut body = String::from("mut n := 0\n");
        for i in 0..blocks {
            body.push_str(&format!(
                "{}if true {{\n{}b{i} := {i}\n",
                "    ".repeat(i),
                "    ".repeat(i + 1)
            ));
        }
        body.push_str(&format!(
            "{}while true {{\n{}n = n + 1\n{}}}\n",
            "    ".repeat(blocks),
            "    ".repeat(blocks + 1),
            "    ".repeat(blocks)
        ));
        for i in (0..blocks).rev() {
            body.push_str(&format!("{}}}\n", "    ".repeat(i)));
        }
        main_of(&body)
    };
    // Enough steps that one pause of a busy machine is little for each
    // (v0.84: a step takes about 15 ns).
    same_cost(
        "400 blocks",
        8.0,
        || ns_per_step(&program(0), &RunOptions::default(), 200_000, 8_200_000),
        || ns_per_step(&program(400), &RunOptions::default(), 200_000, 8_200_000),
    );
}

#[test]
fn reading_the_last_of_many_fields_costs_what_the_first_does() {
    let program = |count: usize| {
        let names: Vec<String> = (0..count)
            .map(|i| format!("f{}{i}", "q".repeat(200)))
            .collect();
        let fields: Vec<String> = names.iter().map(|n| format!("    {n}: int")).collect();
        let fields = format!("{}\n", fields.join(",\n"));
        let values: Vec<String> = names.iter().map(|n| format!("{n}: 1")).collect();
        format!(
            "struct S {{\n{fields}}}\n\nmain {{\n    s := S({})\n    mut n := 0\n    while true {{\n        n = n + s.{}\n    }}\n}}\n",
            values.join(", "),
            names.last().unwrap()
        )
    };
    // Reading the 5,000 long names takes about 900 ms before the first step,
    // and the 1,000,000 steps that were timed until v0.89 take 16 ms now, so
    // what was measured was how evenly a busy machine reads.
    same_cost(
        "5,000 fields",
        8.0,
        || ns_per_step(&program(4), &RunOptions::default(), 200_000, 20_200_000),
        || ns_per_step(&program(5000), &RunOptions::default(), 200_000, 20_200_000),
    );
}

#[test]
fn counting_a_clause_that_held_costs_the_same_however_many_there_are() {
    let program = |count: usize| {
        let clauses: String = (0..count)
            .map(|i| format!("    requires x >= {}\n", -(i as i64)))
            .collect();
        format!(
            "f(x: int) -> int\n{clauses}{{\n    return x\n}}\n\nmain {{\n    mut n := 0\n    while true {{\n        n = n + f(1)\n    }}\n}}\n"
        )
    };
    same_cost(
        "3,000 clauses",
        8.0,
        || ns_per_step(&program(30), &audited(), 200_000, 1_200_000),
        || ns_per_step(&program(3000), &audited(), 200_000, 1_200_000),
    );
}

#[test]
fn a_long_string_literal_costs_steps_for_its_bytes() {
    let program = |len: usize| {
        main_of(&format!(
            "mut n := 0\nwhile true {{\n    x := \"{}\"\n    n = n + 1\n}}",
            "a".repeat(len)
        ))
    };
    // A step of the short one is a turn in registers since v0.89, and one of
    // the long one the copy of 1 KiB into memory that the system hands out
    // anew each time, which took 510 ns on a slow Windows machine beside 52.
    // Without the charge a step of it would take a hundred times as long.
    same_cost(
        "a 1 MiB literal",
        30.0,
        || ns_per_step(&program(1), &RunOptions::default(), 200_000, 1_200_000),
        || {
            ns_per_step(
                &program(1 << 20),
                &RunOptions::default(),
                200_000,
                1_200_000,
            )
        },
    );
    // Deterministically: each run of the literal costs a step per 1,024
    // bytes.
    let once = |len: usize| {
        steps_taken(&main_of(&format!(
            "x := \"{}\"\necho(len(x))",
            "a".repeat(len)
        )))
    };
    assert!(
        once(1 << 20) >= once(1) + 1000,
        "{} {}",
        once(1 << 20),
        once(1)
    );
}

#[test]
fn len_of_a_lent_text_and_sorting_texts_pay_for_the_bytes_they_read() {
    // `len(&s)` counts characters: a step per 1,024 bytes.
    let len = |bytes: usize| {
        steps_taken(&main_of(&format!(
            "s := repeated(\"a\", {bytes})\nmut n := 0\nrepeat 10 {{\n    n = n + len(&s)\n}}\necho(n > 0)"
        )))
    };
    assert!(
        len(1_000_000) >= len(1) + 10 * 900,
        "{} {}",
        len(1_000_000),
        len(1)
    );
    // Sorting texts that share a long prefix reads it in every comparison.
    let sort = |prefix: usize| {
        steps_taken(&main_of(&format!(
            "p := repeated(\"a\", {prefix})\nmut xs := [\"\"]\nfor i in 0..512 {{\n    push(&mut xs, p + \"{{(i * 7919) % 512}}\")\n}}\nsort(&mut xs)\necho(len(xs))"
        )))
    };
    let short = sort(1);
    let long = sort(8192);
    // 512 texts of 8 KiB: about 4,600 comparisons of 8 KiB each, 36,000
    // steps of reading, besides building them.
    assert!(long >= short + 30_000, "{long} against {short}");
}

// ------------------------------------------------------------------ N6

/// Every diagnostic a built-in gives about an argument of a megabyte is
/// a few kilobytes, as text and as JSON, whatever the built-in.
#[test]
fn no_diagnostic_quotes_a_whole_argument() {
    let calls = [
        "money(1d, s)",
        "convert(money(1d, \"EUR\"), s, 1d, Rounding.HalfUp)",
        "convert_div(money(1d, \"EUR\"), s, 1d, Rounding.HalfUp)",
        "pad_start(\"x\", 5, s)",
        "pad_end(\"x\", 5, s)",
        "pad_center(\"x\", 5, s)",
        "char_code(s)",
        "env(\"=\" + s)",
        "env(s)",
        "{\"a\": 1}[s]",
        "Option.None.expect(s)",
        "assert_eq(s, \"y\")",
        "panic(s)",
        "split(s, \"\")",
        "money(1d, \"EUR\") + money(1d, s)",
        "parse_money(s).expect(s)",
        "parse_decimal(s).expect(s)",
        "to_decimal(s)",
        "char_code(s + s)",
    ];
    let mut failed = 0;
    for call in calls {
        let src = main_of(&format!("s := repeated(\"x\", 1000000)\necho({call})"));
        for env in [sarfarc::EnvAccess::Denied, sarfarc::EnvAccess::All] {
            let options = RunOptions {
                env: env.clone(),
                ..RunOptions::default()
            };
            let report = run_source_with("big.sfr", &src, &options);
            if report.ok {
                continue;
            }
            failed += 1;
            let human = render_human(&report.diagnostics);
            let json = serde_json::to_string(&report).unwrap();
            assert!(human.len() < 20_000, "{call}: {} bytes", human.len());
            assert!(json.len() < 20_000, "{call}: {} bytes of JSON", json.len());
        }
    }
    assert!(failed >= 30, "only {failed} of the calls failed");
    // A diagnostic built anywhere is bounded, also one whose fields were
    // written after it was made.
    let mut d = sarfarc::Diagnostic::new(
        "f.sfr",
        &format!("main {{\n    x := \"{}\"\n}}\n", "y".repeat(100_000)),
        sarfarc::diagnostics::ErrorId::Parse,
        sarfarc::Span::point(2, 50_000),
        "z".repeat(1_000_000),
        Some("w".repeat(1_000_000)),
    );
    assert!(d.message.len() < 5_000 && d.snippet.len() < 1_000);
    d.actual_type = Some("v".repeat(1_000_000));
    let human = render_human(std::slice::from_ref(&d));
    let json = serde_json::to_string(&d).unwrap();
    assert!(human.len() < 20_000, "{}", human.len());
    assert!(json.len() < 20_000, "{}", json.len());
    // The place is still shown under the cut line.
    assert!(human.contains('^'));
}

// ------------------------------------------------------------------ N8

fn audit_records(report: &Report) -> Vec<Value> {
    report
        .audit
        .iter()
        .map(|r| serde_json::to_value(r).unwrap())
        .collect()
}

fn capped(max_records: u64, max_bytes: u64) -> RunOptions {
    RunOptions {
        audit: Some(AuditOptions {
            to: AuditTo::Report,
            max_records,
            max_bytes,
        }),
        ..RunOptions::default()
    }
}

#[test]
fn pass_counts_are_records_under_the_caps_and_are_cut() {
    let literal = "a".repeat(300_000);
    let src = format!(
        "f(x: int) -> int\n    requires len(\"{literal}\") > x\n{{\n    return x\n}}\n\nmain {{\n    echo(f(1))\n}}\n"
    );
    // Under a cap of 2 KiB the record fits, cut: it keeps 256 bytes of
    // the clause and says how long the whole was. (It held 300,000 bytes
    // and passed any cap before the second review.)
    let report = run_source_with("c.sfr", &src, &capped(1000, 2048));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let all = audit_records(&report);
    let size: usize = all
        .iter()
        .filter(|r| r["record"] != "header" && r["record"] != "end")
        .map(|r| serde_json::to_string(r).unwrap().len() + 1)
        .sum();
    assert!(size <= 2048, "{size} bytes of event records");
    let passed = all
        .iter()
        .find(|r| r["record"] == "contract_passed")
        .unwrap();
    assert_eq!(passed["clause"].as_str().unwrap().len(), 256);
    assert!(passed["clause_cut"]["bytes"].as_u64().unwrap() > 300_000);
    // A cap of 100 bytes cannot take it: it is dropped and counted, after
    // a `truncated` record.
    let report = run_source_with("c.sfr", &src, &capped(1000, 100));
    let all = audit_records(&report);
    assert_eq!(all.last().unwrap()["dropped"], 1, "{all:?}");
    assert!(all.iter().any(|r| r["record"] == "truncated"));
    // The pass counts count against the record cap too.
    let report = run_source_with("c.sfr", &src, &capped(0, 1 << 20));
    let all = audit_records(&report);
    assert_eq!(all.last().unwrap()["dropped"], 1);
    // Under strict mode a log that could not take them is not whole.
    let strict = RunOptions {
        strict: true,
        ..capped(1000, 100)
    };
    let report = run_source_with("c.sfr", &src, &strict);
    assert_eq!(ids(&report), ["SFR-E0111"]);
}

#[test]
fn no_text_of_the_program_looks_like_a_cut() {
    let fake = format!("x... [8388608 bytes, sha256 {}]", "0".repeat(64));
    let src = format!("main {{\n    r := read_file(\"{fake}\")\n}}\n");
    let report = run_source_with("f.sfr", &src, &capped(100, 1 << 20));
    let all = audit_records(&report);
    let record = all.iter().find(|r| r["record"] == "capability").unwrap();
    // Recorded as written, and nothing says it was cut.
    assert_eq!(record["target"], fake.as_str());
    assert!(record.get("target_cut").is_none(), "{record}");
}

#[test]
fn the_steps_a_log_reports_are_never_above_the_limit() {
    for (src, limit, over) in [
        // A heavy built-in refused before it runs.
        (
            main_of("xs := to_array(0..100000)\necho(len(xs))"),
            1000,
            true,
        ),
        // A loop: it stops at the limit exactly.
        (
            main_of("mut n := 0\nwhile true {\n    n = n + 1\n}"),
            1000,
            false,
        ),
        // A literal that costs more than the steps left.
        (
            main_of(&format!("x := \"{}\"\necho(1)", "a".repeat(1 << 20))),
            100,
            true,
        ),
    ] {
        let options = RunOptions {
            max_steps: Some(limit),
            ..capped(100, 1 << 20)
        };
        let report = run_source_with("s.sfr", &src, &options);
        assert_eq!(ids(&report), ["SFR-E0064"]);
        let end = audit_records(&report).last().unwrap().clone();
        assert!(end["steps"].as_u64().unwrap() <= limit, "{end}");
        assert_eq!(end["steps_over"].as_u64().unwrap() > 0, over, "{end}");
    }
}

// ------------------------------------------------------------------ N4, N5

fn review_of(src: &str) -> Value {
    let options = RunOptions {
        strict: true,
        ..RunOptions::default()
    };
    let report = check_source_with("r.sfr", src, &options);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    serde_json::to_value(report.review.as_ref().unwrap()).unwrap()
}

fn doorways_at(review: &Value) -> Vec<(u64, String, String, String)> {
    review["doorways"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["line"].as_u64().unwrap(),
                d["direction"].as_str().unwrap().to_string(),
                d["builtin"].as_str().unwrap().to_string(),
                d["value"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

/// The seven displays of money the second review found missing, each a
/// conversion of a value whose type holds money or a decimal.
#[test]
fn every_display_of_a_value_that_holds_money_is_a_doorway() {
    let src = "struct Line {\n    net: money,\n    rate: decimal\n}\n\nshow[T](x: T) -> string {\n    return \"{x}\"\n}\n\nmain {\n    m := money(1324.55d, \"EUR\")\n    d := 251.6645d\n    a := group_digits(m, \"\")\n    b := group_digits(d, \"\")\n    c := \"{[m]}\"\n    e := to_string((d, 0))\n    f := \"{Line(net: m, rate: d)}\"\n    g := show(m)\n    h := \"{Option.Some(value: d)}\"\n    echo(a + b + c + e + f + g + h)\n}\n";
    let doors = doorways_at(&review_of(src));
    let leaves = |line: u64, builtin: &str, value: &str| {
        assert!(
            doors.contains(&(line, "leaves".into(), builtin.into(), value.into())),
            "line {line} `{builtin}`: {doors:?}"
        );
    };
    leaves(7, "interpolation", "any");
    leaves(13, "group_digits", "money or decimal");
    leaves(14, "group_digits", "money or decimal");
    leaves(15, "interpolation", "money or decimal");
    leaves(16, "to_string", "money or decimal");
    leaves(17, "interpolation", "money or decimal");
    leaves(19, "interpolation", "money or decimal");
    // Displays of values that hold no money are not doorways.
    let plain = doorways_at(&review_of(
        "main {\n    n := 7\n    s := \"{[n]} {(n, true)} {to_string(n)}\"\n    echo(s)\n}\n",
    ));
    assert!(plain.is_empty(), "{plain:?}");
}

#[test]
fn arithmetic_that_drops_part_of_a_number_is_listed() {
    let src = "vat(net: money) -> money {\n    unit := money(0.01d, \"EUR\")\n    cents := 1000\n    scaled := cents * 19\n    whole := (scaled - scaled % 100) / 100\n    return unit * whole\n}\n\ntally(n: int) -> int {\n    return n % 7 + n / 2\n}\n\nmain {\n    d := 251.6645d\n    t := d - d % 0.01d\n    echo(vat(money(1d, \"EUR\")))\n    echo(t)\n    echo(tally(9))\n}\n";
    let doors = doorways_at(&review_of(src));
    assert!(
        doors.contains(&(5, "drops".into(), "%".into(), "int".into())),
        "{doors:?}"
    );
    assert!(
        doors.contains(&(5, "drops".into(), "/".into(), "int".into())),
        "{doors:?}"
    );
    assert!(
        doors.contains(&(15, "drops".into(), "%".into(), "decimal".into())),
        "{doors:?}"
    );
    // `tally` computes with no money: its ints are its own business.
    assert!(!doors.iter().any(|d| d.0 == 10), "{doors:?}");
}

/// The review cannot show that a program's own arithmetic is right: the
/// truncating VAT of the second review computes with ints and comparisons
/// only. What stops it is a contract the reviewer writes.
#[test]
fn a_contract_written_by_the_reviewer_stops_arithmetic_the_review_cannot_judge() {
    let vat = "vat(net: money) -> money\nENSURES{\n    unit := money(0.01d, \"EUR\")\n    mut p := 1\n    while unit * (p * 2) <= net {\n        p = p * 2\n    }\n    mut cents := 0\n    while p > 0 {\n        if unit * (cents + p) <= net {\n            cents = cents + p\n        }\n        if p == 1 {\n            p = 0\n        } else {\n            p = p / 2\n        }\n    }\n    scaled := cents * 19\n    whole := (scaled - scaled % 100) / 100\n    return unit * whole\n}\n\nmain {\n    echo(vat(money(10.50d, \"EUR\")))\n}\n";
    // As written it truncates 1.995 to EUR 1.99, and runs.
    let plain = vat.replace("\nENSURES{", " {");
    let report = run_source("v.sfr", &plain);
    assert_eq!(
        report.stdout,
        "EUR 1.99\n",
        "{}",
        render_human(&report.diagnostics)
    );
    // One line of the reviewer's stops it before the amount is used.
    let checked = vat.replace(
        "ENSURES",
        "    ensures result == mul(net, 0.19d, Rounding.HalfUp)\n",
    );
    let report = run_source("v.sfr", &checked);
    assert_eq!(ids(&report), ["SFR-E0105"], "{}", report.stdout);
    assert_eq!(report.stdout, "");
}

#[test]
fn a_float_written_as_a_text_the_program_uses_is_recorded() {
    let src = main_of(
        "y := 0.615\nd := parse_decimal(\"{y}\").unwrap_or(0d)\nt := to_string(0.1)\nh := \"{0.5}\"\necho(\"{y}\")\necho(y)\nprint(\"{y}\")\necho(money(d, \"EUR\", Rounding.HalfUp))",
    );
    let report = run_source_with("f.sfr", &src, &audited());
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let all = audit_records(&report);
    let texts: Vec<&Value> = all.iter().filter(|r| r["rule"] == "ShortestText").collect();
    // `"{y}"` passed on and `to_string(0.1)`; not `"{0.5}"`, whose text is
    // exact, and not what `echo` and `print` write out.
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert_eq!(texts[0]["builtin"], "interpolation");
    assert_eq!(texts[0]["result"], "0.615");
    let exact = texts[0]["exact"].as_str().unwrap();
    assert!(
        exact.starts_with("0.61499999999999999111821580299874767661094665527343"),
        "{exact}"
    );
    assert!(texts[0]["difference"]
        .as_str()
        .unwrap()
        .starts_with("0.000000000000000008"));
    assert_eq!(texts[1]["builtin"], "to_string");
    // The review lists the texts that are passed on (it cannot know that
    // the text of `0.5` is exact), not the ones written out.
    let doors = doorways_at(&review_of(&src));
    let floats: Vec<u64> = doors
        .iter()
        .filter(|d| d.3 == "float")
        .map(|d| d.0)
        .collect();
    assert_eq!(floats, [3, 4, 5], "{doors:?}");
}

#[test]
fn a_strict_run_takes_at_most_one_mebibyte_of_source() {
    assert_eq!(sarfarc::DEFAULT_STRICT_SOURCE, 1 << 20);
    let big = |bytes: usize| {
        let comment = format!("// {}\n", "c".repeat(bytes));
        format!("{comment}main {{\n    echo(1)\n}}\n")
    };
    let strict = |max_source: Option<u64>| RunOptions {
        strict: true,
        max_source,
        ..RunOptions::default()
    };
    let over = big(1 << 20);
    let under = big((1 << 20) - 100);
    // Without strict mode, no limit.
    assert!(run_source("b.sfr", &over).ok);
    for (src, ok) in [(&over, false), (&under, true)] {
        let checked = check_source_with("b.sfr", src, &strict(None));
        let ran = run_source_with("b.sfr", src, &strict(None));
        let tested = sarfarc::test_source_with("b.sfr", src, &strict(None), None);
        assert_eq!(checked.ok, ok);
        assert_eq!(ran.ok, ok);
        if !ok {
            assert_eq!(ids(&checked), ["SFR-E0046"]);
            assert_eq!(ids(&ran), ["SFR-E0046"]);
            assert!(tested.diagnostics.iter().any(|d| d.id == "SFR-E0046"));
            let d = &ran.diagnostics[0];
            assert!(d.message.contains("1048576 bytes"), "{}", d.message);
            assert!(
                d.suggested_fix
                    .as_deref()
                    .unwrap()
                    .contains("--max-source 2097152"),
                "{:?}",
                d.suggested_fix
            );
        }
    }
    // The limit can be raised or lowered.
    assert!(run_source_with("b.sfr", &over, &strict(Some(2 << 20))).ok);
    let small = run_source_with("b.sfr", &big(100), &strict(Some(64)));
    assert_eq!(ids(&small), ["SFR-E0046"]);
    // The review states it.
    let review = review_of(&big(10));
    assert_eq!(review["limits"]["max_source"], 1 << 20);
}

/// A loan of a part of a part, lent on at each level of a recursion, has
/// a path as long as the recursion is deep: following it is charged, so
/// the steps of such a recursion grow with the square of its depth, as
/// its work does (before, a step at depth 44,000 cost 400 µs).
#[test]
fn following_a_long_loan_costs_steps() {
    let program = |depth: u32| {
        format!(
            "struct Node {{\n    kids: [Node]\n}}\n\nwalk(n: &mut Node, d: int) -> int {{\n    if d == 0 {{\n        return len(n.kids)\n    }}\n    return walk(&mut n.kids[0], d - 1)\n}}\n\nbuild(d: int) -> Node {{\n    if d == 0 {{\n        return Node(kids: [])\n    }}\n    return Node(kids: [build(d - 1)])\n}}\n\nmain {{\n    mut t := build({depth})\n    echo(walk(&mut t, {}))\n}}\n",
            depth - 10
        )
    };
    let (a, b, c) = (
        steps_taken(&program(500)),
        steps_taken(&program(1000)),
        steps_taken(&program(2000)),
    );
    // Steps linear in the depth would double from one difference to the
    // next; the path makes them grow faster.
    assert!((c - b) * 10 > (b - a) * 30, "{a} {b} {c}");
}

/// Exact arithmetic on a float with a long exact value, for its audit
/// record, is charged by the size of the value (before, a record of the
/// smallest float cost 190 µs for one step).
#[test]
fn recording_a_float_pays_for_the_size_of_its_exact_value() {
    let src = |x: &str| {
        main_of(&format!(
            "t := {x}\nrepeat 10 {{\n    s := \"{{t}}\"\n}}\necho(1)"
        ))
    };
    let small = steps_taken(&src("0.1"));
    let tiny = steps_taken(&src("5e-324"));
    assert!(tiny > small + 10 * 5000, "{tiny} against {small}");
}

/// Checking a long block takes time in proportion to its length: only a
/// `let` that makes a loan looks ahead for its last use (before, every
/// `let` did, and 40,000 lines took 27 s).
#[test]
fn checking_a_long_block_is_linear() {
    let program = |lines: usize| {
        let body: String = (0..lines).map(|i| format!("u{i} := (t, t)\n")).collect();
        main_of(&format!("t := 1\n{body}echo(t)"))
    };
    let time = |lines: usize| {
        (0..2)
            .map(|_| {
                let src = program(lines);
                let started = Instant::now();
                assert!(check_source("long.sfr", &src).ok);
                started.elapsed().as_secs_f64()
            })
            .fold(f64::MAX, f64::min)
    };
    let short = time(4000);
    let long = time(16000);
    // Linear is 4 times; the square was 16.
    assert!(long < short * 9.0 + 0.5, "{long} s against {short} s");
}
