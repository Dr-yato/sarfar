//! The third adversarial review of the limits (findings H1 to H9, M1 to M9,
//! and the wrong messages of its LOW list): each test reproduces one way
//! the second round let a program or a source get past the counted model,
//! the checker's bounds, or an honest report. Bounds are generous, so a
//! loaded CI machine passes them.

use std::time::Instant;

use serde_json::Value;

use sarfarc::audit::summarize;
use sarfarc::{
    check_source, check_source_with, format_source, render_human, run_source_with,
    test_source_with, AuditOptions, AuditTo, Report, RunOptions, DEFAULT_AUDIT_BYTES,
};

fn ids(report: &Report) -> Vec<&str> {
    report.diagnostics.iter().map(|d| d.id.as_str()).collect()
}

fn main_of(body: &str) -> String {
    let body: String = body.lines().map(|l| format!("    {l}\n")).collect();
    format!("main {{\n{body}}}\n")
}

fn memory(bytes: u64) -> RunOptions {
    RunOptions {
        max_memory: Some(bytes),
        max_steps: Some(100_000_000),
        ..RunOptions::default()
    }
}

fn audited(options: RunOptions) -> RunOptions {
    RunOptions {
        audit: Some(AuditOptions {
            to: AuditTo::Report,
            max_records: 100_000,
            max_bytes: DEFAULT_AUDIT_BYTES,
        }),
        ..options
    }
}

/// The `end` record of a finished, audited run under a step limit.
fn end_of(src: &str, options: RunOptions) -> Value {
    let options = RunOptions {
        max_steps: options.max_steps.or(Some(1 << 60)),
        ..audited(options)
    };
    let report = run_source_with("t.sfr", src, &options);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    serde_json::to_value(report.audit.last().unwrap()).unwrap()
}

// ------------------------------------------------------------- H1, H3

const DEEP_LOAN: &str = "struct Node {\n    kids: [Node]\n}\n\nwalk(n: &mut Node, d: int) -> int {\n    if d == 0 {\n        return len(n.kids)\n    }\n    return walk(&mut n.kids[0], d - 1)\n}\n\nbuild(d: int) -> Node {\n    if d == 0 {\n        return Node(kids: [])\n    }\n    return Node(kids: [build(d - 1)])\n}\n\nmain {\n    mut t := build(DEPTH)\n    echo(walk(&mut t, DEPTH))\n}\n";

#[test]
fn a_loan_counts_the_path_it_holds() {
    // Each level of the recursion holds a loan whose path is as long as
    // the level is deep: 3,000 levels hold 4.5 million steps of path.
    let src = DEEP_LOAN.replace("DEPTH", "3000");
    let report = run_source_with("l.sfr", &src, &memory(8 << 20));
    assert_eq!(
        ids(&report),
        ["SFR-E0109"],
        "{}",
        render_human(&report.diagnostics)
    );
    // With room it runs.
    let report = run_source_with("l.sfr", &src, &memory(1 << 30));
    assert_eq!(
        report.stdout,
        "0\n",
        "{}",
        render_human(&report.diagnostics)
    );
}

#[test]
fn a_loan_under_a_long_key_pays_for_the_key() {
    let src = |key: usize| {
        main_of(&format!(
            "k := repeated(\"k\", {key})\nmut m: Map[string, int] := {{}}\nm.insert(k, 0)\nfor key, v in &mut m {{\n    repeat 100 {{\n        v = v + 1\n    }}\n}}\necho(m.len())"
        ))
    };
    let short = end_of(&src(1), RunOptions::default())["steps"]
        .as_u64()
        .unwrap();
    let long = end_of(&src(200_000), RunOptions::default())["steps"]
        .as_u64()
        .unwrap();
    // 100 uses of a loan under a key of 200,000 bytes: a step per 1,024
    // bytes of key at each use.
    assert!(long > short + 100 * 190, "{long} against {short}");
}

// ------------------------------------------------------------------ H2

#[test]
fn a_small_or_emptied_map_counts_its_node() {
    let peak = |body: &str| {
        end_of(&main_of(body), RunOptions::default())["memory_peak"]
            .as_u64()
            .unwrap()
    };
    let maps = peak("mut a: [Map[int, int]] := []\nfor i in 0..1000 {\n    mut m: Map[int, int] := {}\n    m.insert(i, i)\n    push(&mut a, m)\n}\necho(len(a))");
    // A node of a map is about 1,000 bytes on the host.
    assert!(maps > 1000 * 1024, "{maps}");
    let sets = peak("mut a: [Set[int]] := []\nfor i in 0..1000 {\n    mut s: Set[int] := {}\n    s.insert(i)\n    push(&mut a, s)\n}\necho(len(a))");
    assert!(sets > 1000 * 300, "{sets}");
    // A map emptied by `remove` gives its node back.
    let emptied = peak("mut a: [Map[int, int]] := []\nfor i in 0..1000 {\n    mut m: Map[int, int] := {}\n    m.insert(i, i)\n    m.remove(i)\n    push(&mut a, m)\n}\necho(len(a))");
    assert!(emptied < 1000 * 300, "{emptied}");
}

// ------------------------------------------------------------------ M1

#[test]
fn running_loops_are_counted() {
    let src = |loops: &str| {
        format!(
            "deep(n: int) -> int {{\n    if n == 0 {{\n        return 0\n    }}\n    mut t := 0\n    {loops}\n    return t\n}}\n\nmain {{\n    echo(deep(300))\n}}\n"
        )
    };
    let flat = end_of(&src("t = deep(n - 1)"), RunOptions::default())["memory_peak"]
        .as_u64()
        .unwrap();
    let looped = end_of(
        &src("repeat 1 {\n        repeat 1 {\n            t = deep(n - 1)\n        }\n    }"),
        RunOptions::default(),
    )["memory_peak"]
        .as_u64()
        .unwrap();
    // Two loops live in each of 300 frames.
    assert!(looped > flat + 300 * 2 * 64, "{looped} against {flat}");
}

// ------------------------------------------------------------------ H4

#[test]
fn a_path_pays_for_its_parts_and_has_at_most_256() {
    let long = "x/".repeat(300);
    let report = run_source_with(
        "p.sfr",
        &main_of(&format!(
            "r := read_file(\"{long}y.txt\")\nmatch r {{\n    Ok(value) {{\n        echo(value)\n    }}\n    Err(error) {{\n        echo(error)\n    }}\n}}"
        )),
        &RunOptions::default(),
    );
    assert!(
        report.stdout.contains("more than the 256"),
        "{}",
        report.stdout
    );
    let steps = |parts: usize| {
        end_of(
            &main_of(&format!(
                "r := read_file(\"{}y.txt\")\necho(r.is_err())",
                "x/".repeat(parts)
            )),
            RunOptions::default(),
        )["steps"]
            .as_u64()
            .unwrap()
    };
    assert!(
        steps(200) >= steps(1) + 199 * 4,
        "{} {}",
        steps(200),
        steps(1)
    );
}

// ------------------------------------------------------------------ H5

#[test]
fn a_test_report_keeps_a_bounded_part_of_each_tests_output() {
    let tests: String = (0..3)
        .map(|i| {
            format!(
                "test \"t{i}\" {{\n    echo(repeated(\"x\", 200000))\n    assert(false)\n}}\n\n"
            )
        })
        .collect();
    let report = test_source_with("t.sfr", &tests, &RunOptions::default(), None);
    assert_eq!(report.tests.len(), 3);
    for test in &report.tests {
        assert!(test.stdout.len() <= 64 << 10, "{}", test.stdout.len());
        assert_eq!(test.stdout_cut, Some(200_001));
    }
    let json = serde_json::to_string(&report).unwrap();
    assert!(json.contains("\"stdout_cut\":200001"));
}

// ------------------------------------------------------------------ H6

#[test]
fn a_match_too_large_to_check_is_sfr_e0046_quickly() {
    // Each arm needs one column `true` and the last `true`, and the last
    // two arms cover the last column: exhaustive, but the split doubles at
    // each column before it can tell (the review's `exp30.sfr`).
    let n = 30;
    let tuple = vec!["false"; n].join(", ");
    let mut arms = String::new();
    for i in 0..n {
        let row: Vec<&str> = (0..n)
            .map(|j| if j == i || j == n - 1 { "true" } else { "_" })
            .collect();
        arms.push_str(&format!(
            "    ({}) {{
        echo(1)
    }}
",
            row.join(", ")
        ));
    }
    for last in ["true", "false"] {
        let mut row = vec!["_"; n];
        row[n - 1] = last;
        arms.push_str(&format!(
            "    ({}) {{
        echo(1)
    }}
",
            row.join(", ")
        ));
    }
    let src = main_of(&format!(
        "t := ({tuple})
match t {{
{arms}}}"
    ));
    let started = Instant::now();
    let report = check_source("m.sfr", &src);
    assert!(started.elapsed().as_secs_f64() < 20.0);
    assert!(
        ids(&report).contains(&"SFR-E0046"),
        "{}",
        render_human(&report.diagnostics)
    );
    let d = report
        .diagnostics
        .iter()
        .find(|d| d.id == "SFR-E0046")
        .unwrap();
    assert!(d.suggested_fix.as_deref().unwrap().contains("else"));
}

// ------------------------------------------------- M2, H7: linear checks

fn check_time(src: &str) -> f64 {
    let started = Instant::now();
    let report = check_source("c.sfr", src);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    started.elapsed().as_secs_f64()
}

#[test]
fn large_matches_enums_and_structs_check_in_linear_time() {
    let arms = |n: usize| {
        let arms: String = (0..n)
            .map(|i| format!("    {i} {{\n        echo({i})\n    }}\n"))
            .collect();
        main_of(&format!(
            "x := 7\nmatch x {{\n{arms}    else {{\n    }}\n}}"
        ))
    };
    let (a, b) = (check_time(&arms(2000)), check_time(&arms(8000)));
    assert!(b < a * 9.0 + 1.0, "{b} s against {a} s");
    let fields = |n: usize| {
        let decl: Vec<String> = (0..n).map(|i| format!("    q{i}: int")).collect();
        let lit: Vec<String> = (0..n).map(|i| format!("q{i}: 1")).collect();
        let reads: String = (0..n).map(|i| format!("    echo(s.q{i})\n")).collect();
        format!(
            "struct S {{\n{}\n}}\n\nmain {{\n    s := S({})\n{reads}}}\n",
            decl.join(",\n"),
            lit.join(", ")
        )
    };
    let (a, b) = (check_time(&fields(1000)), check_time(&fields(4000)));
    assert!(b < a * 9.0 + 1.0, "{b} s against {a} s");
}

#[test]
fn method_chains_and_nested_closures_check_without_copying_themselves() {
    let chain = |n: usize| main_of(&format!("s := \" a \"{}\necho(s)", ".trim()".repeat(n)));
    let (a, b) = (check_time(&chain(100)), check_time(&chain(400)));
    assert!(b < a * 9.0 + 1.0, "{b} s against {a} s");
    let nest = |n: usize| {
        let mut body = "1".to_string();
        for _ in 0..n {
            body = format!("fn() -> int {{ {body} }}()");
        }
        main_of(&format!("x := {body}\necho(x)"))
    };
    let (a, b) = (check_time(&nest(50)), check_time(&nest(200)));
    assert!(b < a * 9.0 + 1.0, "{b} s against {a} s");
}

// ------------------------------------------------------------------ H8

#[test]
fn the_source_limit_comes_before_reading_the_source() {
    // A lexer error at the end of 17 MiB: the limit is reported, not the
    // error, because nothing was lexed.
    let src = format!(
        "// {}\nmain {{\n    echo(\"open\n}}\n",
        "c".repeat(17 << 20)
    );
    let report = check_source("big.sfr", &src);
    assert_eq!(ids(&report), ["SFR-E0046"]);
    assert!(
        report.diagnostics[0].message.contains("16777216"),
        "{}",
        report.diagnostics[0].message
    );
    // A smaller limit, without strict mode.
    let options = RunOptions {
        max_source: Some(64),
        ..RunOptions::default()
    };
    let report = check_source_with(
        "s.sfr",
        &main_of(&format!("// {}\necho(1)", "c".repeat(100))),
        &options,
    );
    assert_eq!(ids(&report), ["SFR-E0046"]);
    // An import is counted before it is read.
    let dir = std::env::temp_dir().join(format!("sarfar-076c-import-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("big.sfr"),
        format!(
            "// {}\npub f() -> int {{\n    return 1\n}}\n",
            "c".repeat(4096)
        ),
    )
    .unwrap();
    let main = dir.join("main.sfr");
    let main_src = "import \"big.sfr\"\n\nmain {\n    echo(big.f())\n}\n";
    let options = RunOptions {
        max_source: Some(2048),
        ..RunOptions::default()
    };
    let report = check_source_with(main.to_str().unwrap(), main_src, &options);
    assert_eq!(
        ids(&report),
        ["SFR-E0046"],
        "{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.diagnostics[0].span.start.line, 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

// ------------------------------------------------------------------ H9

#[test]
fn formatting_is_bounded_by_its_source() {
    let n = 450;
    let mut src = String::from("main {\n");
    for _ in 0..n {
        src.push_str("if true {\n");
    }
    src.push_str("echo(1)\n");
    for _ in 0..n {
        src.push_str("}\n");
    }
    src.push_str("}\n");
    // Formatted, each line takes up to 1,800 spaces: within four times the
    // source and 16 MiB.
    assert!(format_source("f.sfr", &src).is_ok());
    let big = format!("// {}\nmain {{\n}}\n", "c".repeat(17 << 20));
    let err = format_source("f.sfr", &big).unwrap_err();
    assert_eq!(ids(&err), ["SFR-E0046"]);
}

// ------------------------------------------------------------------ M3

#[test]
fn import_diagnostics_stop_at_the_cap() {
    let imports: String = (0..500)
        .map(|i| format!("import \"missing{i}.sfr\"\n"))
        .collect();
    let dir = std::env::temp_dir().join(format!("sarfar-076c-many-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.sfr");
    let report = check_source(
        main.to_str().unwrap(),
        &format!("{imports}\nmain {{\n    echo(1)\n}}\n"),
    );
    assert_eq!(
        report.diagnostics.len(),
        sarfarc::diagnostics::MAX_DIAGNOSTICS
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

// ------------------------------------------------------------------ M4

#[test]
fn the_review_sees_money_inside_declared_structs_and_ints_entering_money() {
    let src = "struct Inv {\n    net: money\n}\n\nstruct G[T] {\n    v: T\n}\n\nmain {\n    m := money(10.50d, \"EUR\")\n    a := to_string(Inv(net: m))\n    b := \"{G(v: 1.5d)}\"\n    c := to_fixed(0.615, 2)\n    d := m * len(a + b + c)\n    e := mul(m, 3, Rounding.HalfUp)\n    f := \"{H(g: G(v: 1.5d), n: 1)}\"\n    echo(\"{d + e}{f}\")\n}\n\nstruct H[T] {\n    g: G[T],\n    n: int\n}\n";
    let options = RunOptions {
        strict: true,
        ..RunOptions::default()
    };
    let report = check_source_with("r.sfr", src, &options);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let review = serde_json::to_value(report.review.as_ref().unwrap()).unwrap();
    let doors: Vec<(u64, String, String, String)> = review["doorways"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["line"].as_u64().unwrap(),
                d["direction"].as_str().unwrap().into(),
                d["builtin"].as_str().unwrap().into(),
                d["value"].as_str().unwrap().into(),
            )
        })
        .collect();
    for want in [
        (11, "leaves", "to_string", "money or decimal"),
        (12, "leaves", "interpolation", "money or decimal"),
        (13, "leaves", "to_fixed", "float"),
        (14, "enters", "*", "int"),
        (15, "enters", "mul", "int"),
        (16, "leaves", "interpolation", "money or decimal"),
    ] {
        let want = (want.0, want.1.into(), want.2.into(), want.3.into());
        assert!(doors.contains(&want), "{want:?} not in {doors:?}");
    }
}

// ------------------------------------------------------------------ M5

#[test]
fn a_strict_run_stopped_by_its_audit_cap_returns_the_records_written() {
    let src =
        main_of("repeat 50 {\n    m := mul(money(1.00d, \"EUR\"), 0.333d, Rounding.HalfUp)\n}");
    let options = RunOptions {
        strict: true,
        audit: Some(AuditOptions {
            to: AuditTo::Report,
            max_records: 10,
            max_bytes: DEFAULT_AUDIT_BYTES,
        }),
        ..RunOptions::default()
    };
    let report = run_source_with("a.sfr", &src, &options);
    assert_eq!(
        ids(&report),
        ["SFR-E0111"],
        "{}",
        render_human(&report.diagnostics)
    );
    let kinds: Vec<String> = report
        .audit
        .iter()
        .map(|r| {
            serde_json::to_value(r).unwrap()["record"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(kinds.first().map(String::as_str), Some("header"));
    assert_eq!(kinds.iter().filter(|k| *k == "rounding").count(), 10);
    assert!(kinds.contains(&"truncated".to_string()));
    assert_eq!(kinds.last().map(String::as_str), Some("end"));
}

#[test]
fn nothing_is_written_after_truncated_but_end() {
    let src = "f(x: int) -> int\n    requires x >= 0\n{\n    return x\n}\n\nmain {\n    repeat 5 {\n        m := mul(money(1.00d, \"EUR\"), 0.333d, Rounding.HalfUp)\n    }\n    echo(f(1))\n}\n";
    let options = RunOptions {
        audit: Some(AuditOptions {
            to: AuditTo::Report,
            max_records: 2,
            max_bytes: DEFAULT_AUDIT_BYTES,
        }),
        ..RunOptions::default()
    };
    let report = run_source_with("a.sfr", src, &options);
    let kinds: Vec<String> = report
        .audit
        .iter()
        .map(|r| {
            serde_json::to_value(r).unwrap()["record"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    let at = kinds.iter().position(|k| k == "truncated").unwrap();
    assert_eq!(&kinds[at + 1..], ["end"], "{kinds:?}");
}

// ------------------------------------------------------------------ M6

fn header() -> String {
    "{\"record\":\"header\",\"seq\":1,\"sarfar\":\"x\",\"files\":[],\"limits\":{\"max_steps\":null,\"max_memory\":null,\"max_output\":null,\"max_records\":100000,\"max_bytes\":67108864},\"strict\":false}\n".to_string()
}

fn rounding(seq: u64, difference: &str) -> String {
    format!("{{\"record\":\"rounding\",\"seq\":{seq},\"file\":\"s.sfr\",\"line\":3,\"function\":\"main\",\"builtin\":\"div\",\"rule\":\"Down\",\"named\":true,\"currency\":null,\"exact\":\"1\",\"result\":\"1\",\"difference\":\"{difference}\"}}\n")
}

#[test]
fn summarize_never_panics_and_refuses_a_malformed_log() {
    // 70,000 places: cut at 40, not a panic.
    let long = format!("0.{}1", "0".repeat(69_998));
    let text = format!("{}{}", header(), rounding(2, &long));
    match summarize(&text) {
        // Refused, and the message quotes only the start of the number.
        Err(why) => assert!(why.len() < 500, "{} bytes", why.len()),
        Ok(summary) => assert!(!summary.by_currency[0].exact),
    }
    // Places past 40 are cut and the sum says so.
    let text = format!(
        "{}{}",
        header(),
        rounding(2, &format!("0.{}1", "0".repeat(50)))
    );
    assert!(!summarize(&text).unwrap().by_currency[0].exact);
    // Malformed: no header, two headers, a gap in `seq`.
    assert!(summarize(&rounding(1, "0.1")).is_err());
    assert!(summarize(&format!(
        "{}{}",
        header(),
        header().replace("\"seq\":1", "\"seq\":2")
    ))
    .is_err());
    assert!(summarize(&format!("{}{}", header(), rounding(3, "0.1"))).is_err());
}

// ------------------------------------------------------------------ LOW

#[test]
fn a_memory_stop_inside_a_closure_points_at_the_program() {
    let src = "make(n: int, tag: string) -> fn(int) -> int {\n    return fn(x: int) -> int { x + n + len(tag) }\n}\n\nmain {\n    mut fs: [fn(int) -> int] := []\n    mut i := 0\n    mut t := 0\n    while true {\n        push(&mut fs, make(i, \"tag{i}\"))\n        t = t + fs[i](1)\n        i = i + 1\n    }\n}\n";
    let report = run_source_with("c.sfr", src, &memory(1 << 20));
    assert_eq!(ids(&report), ["SFR-E0109"]);
    assert_ne!(report.diagnostics[0].span.start.line, 1);
}
