//! v0.79, after an adversarial review by a second model: each test here
//! reproduces one way the first v0.79 commit let a program get around a
//! limit, the audit log, or the review, and fails on that commit.

use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::Value;

use sarfarc::audit::summarize;
use sarfarc::{
    check_source, check_source_with, format_source, render_human, run_source_with,
    test_source_with, Access, AuditOptions, AuditTo, Input, Report, RunOptions,
    DEFAULT_AUDIT_BYTES,
};

fn ids(report: &Report) -> Vec<&str> {
    report.diagnostics.iter().map(|d| d.id.as_str()).collect()
}

fn steps(n: u64) -> RunOptions {
    RunOptions {
        max_steps: Some(n),
        ..RunOptions::default()
    }
}

fn memory(bytes: u64) -> RunOptions {
    RunOptions {
        max_memory: Some(bytes),
        ..RunOptions::default()
    }
}

fn audited(max_records: u64, max_bytes: u64) -> RunOptions {
    RunOptions {
        audit: Some(AuditOptions {
            to: AuditTo::Report,
            max_records,
            max_bytes,
        }),
        ..RunOptions::default()
    }
}

fn records(report: &Report) -> Vec<Value> {
    report
        .audit
        .iter()
        .map(|r| serde_json::to_value(r).unwrap())
        .collect()
}

fn of_kind<'a>(records: &'a [Value], kind: &str) -> Vec<&'a Value> {
    records.iter().filter(|r| r["record"] == kind).collect()
}

fn only(report: &Report) -> &sarfarc::Diagnostic {
    assert_eq!(
        report.diagnostics.len(),
        1,
        "{}",
        render_human(&report.diagnostics)
    );
    &report.diagnostics[0]
}

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "sarfar-review079-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&path).unwrap();
    sarfarc::paths::canonicalize(&path).unwrap()
}

fn lit(path: &Path) -> String {
    path.display().to_string().replace('\\', "\\\\")
}

// ------------------------------------------------------------------ F1

#[test]
fn the_step_limit_stops_straight_line_code() {
    let report = run_source_with("h.sfr", "main {\n    echo(\"hello\")\n}\n", &steps(1));
    assert_eq!(report.stdout, "");
    let diag = only(&report);
    assert_eq!(diag.id, "SFR-E0064");
    assert_eq!(
        diag.message,
        "stopped after 1 interpreter steps, the limit, in the middle of this work"
    );
    // Heavy built-ins in a line of their own pay before they work: the
    // first `to_array` costs 100,000 steps and is never built.
    let line = "    t = t + len(to_array(0..100000))\n".repeat(30);
    let src = format!("main {{\n    mut t := 0\n{line}    echo(t)\n}}\n");
    let report = run_source_with("line.sfr", &src, &steps(1000));
    assert_eq!(only(&report).span.start.line, 3);
    let roomy = run_source_with("line.sfr", &src, &steps(10_000_000));
    assert_eq!(
        roomy.stdout,
        "3000000\n",
        "{}",
        render_human(&roomy.diagnostics)
    );
}

#[test]
fn what_a_built_in_reads_through_a_loan_costs_steps_before_it_reads() {
    let reads = "    s = s + sum(&xs)\n".repeat(20);
    let src =
        format!("main {{\n    xs := to_array(0..32768)\n    mut s := 0\n{reads}    echo(s)\n}}\n");
    // 2^15 elements: building them fits, twenty sums of them do not.
    let report = run_source_with("loan.sfr", &src, &steps(400_000));
    assert_eq!(only(&report).id, "SFR-E0064");
    assert!(only(&report).span.start.line >= 4);
    assert!(run_source_with("loan.sfr", &src, &steps(10_000_000)).ok);
}

// ------------------------------------------------------------------ F2

/// An enum whose variant name is 250 characters, 2,000 of them in an
/// array: small as values, half a megabyte as text. (The name was 5,000
/// characters long until names were capped at 255 bytes, v0.79.)
fn wide_enum(body: &str) -> String {
    let name = format!("V{}", "x".repeat(249));
    format!(
        "enum E {{\n    {name},\n    B\n}}\n\nmain {{\n    mut a := [E.B]\n    repeat 2000 {{\n        push(&mut a, E.{name})\n    }}\n{body}}}\n"
    )
}

#[test]
fn text_made_of_a_value_is_sized_before_it_is_built() {
    let src = wide_enum("    s := \"{a}\"\n");
    let report = run_source_with("d.sfr", &src, &memory(256 * 1024));
    let diag = only(&report);
    assert_eq!(diag.id, "SFR-E0109");
    assert!(
        diag.message
            .contains("building the text of an interpolation"),
        "{}",
        diag.message
    );

    let src = wide_enum("    s := to_string(a)\n");
    let report = run_source_with("d.sfr", &src, &memory(256 * 1024));
    assert!(only(&report)
        .message
        .contains("building the result of `to_string`"));

    let src = wide_enum("    echo(\"start\")\n    echo(a)\n");
    let capped = RunOptions {
        max_output: Some(4096),
        ..RunOptions::default()
    };
    let report = run_source_with("d.sfr", &src, &capped);
    assert_eq!(only(&report).id, "SFR-E0110");
    assert_eq!(report.stdout, "start\n");
}

// ------------------------------------------------------------------ F3

#[test]
fn lines_words_and_read_line_are_sized_before_they_are_built() {
    for (builtin, text) in [("lines", "\\n"), ("words", "a ")] {
        let src = format!(
            "main {{\n    t := repeated(\"{text}\", 200000)\n    parts := {builtin}(t)\n}}\n"
        );
        let report = run_source_with("l.sfr", &src, &memory(1 << 20));
        let diag = only(&report);
        assert_eq!(diag.id, "SFR-E0109");
        assert!(
            diag.message.contains(&format!("`{builtin}`")),
            "{}",
            diag.message
        );
    }
    let src = "@allow(stdin)\nmain {\n    line := read_line()\n    echo(\"read\")\n}\n";
    let long = RunOptions {
        stdin: Input::Text(format!("{}\n", "y".repeat(2 << 20))),
        ..memory(1 << 20)
    };
    let report = run_source_with("r.sfr", src, &long);
    let diag = only(&report);
    assert_eq!(diag.id, "SFR-E0109");
    assert!(diag.message.contains("`read_line`"), "{}", diag.message);
}

// ------------------------------------------------------------------ F4

/// Seconds `src` takes to run with `options`.
fn timed(src: &str, options: &RunOptions) -> (f64, Report) {
    let start = Instant::now();
    let report = run_source_with("t.sfr", src, options);
    (start.elapsed().as_secs_f64(), report)
}

#[test]
fn counting_memory_never_walks_a_value_that_only_moves() {
    let src = "main {\n    mut outer := [to_array(0..1000000)]\n    repeat 2000 {\n        x := pop(&mut outer)\n        push(&mut outer, x)\n    }\n    echo(len(outer))\n}\n";
    let (plain, report) = timed(src, &RunOptions::default());
    assert_eq!(
        report.stdout,
        "1\n",
        "{}",
        render_human(&report.diagnostics)
    );
    let counted = RunOptions {
        audit: audited(100, DEFAULT_AUDIT_BYTES).audit,
        ..memory(1 << 30)
    };
    let (audited_time, report) = timed(src, &counted);
    assert_eq!(
        report.stdout,
        "1\n",
        "{}",
        render_human(&report.diagnostics)
    );
    assert!(
        audited_time < plain * 4.0 + 3.0,
        "{audited_time} s against {plain} s"
    );
}

#[test]
fn a_chain_of_closures_is_counted_once() {
    let src = "main {\n    mut f := fn() -> int { 0 }\n    mut i := 0\n    while i < 30000 {\n        g := f\n        f = fn() -> int { g() }\n        i = i + 1\n    }\n    echo(\"built\")\n}\n";
    let (plain, _) = timed(src, &RunOptions::default());
    let (counted, report) = timed(src, &memory(1 << 30));
    assert_eq!(
        report.stdout,
        "built\n",
        "{}",
        render_human(&report.diagnostics)
    );
    assert!(counted < plain * 4.0 + 3.0, "{counted} s against {plain} s");
}

// ------------------------------------------------------------------ F5

#[test]
fn records_hold_long_program_values_cut_with_their_hash() {
    let dir = temp_dir("cut");
    let long = format!("{}/{}", lit(&dir), "a".repeat(100_000));
    let src = format!(
        "@allow(read)\nmain {{\n    r := read_file(\"{long}\")\n    parts := split(money(100.00d, \"EUR\"), 200, Leftover.First)\n}}\n"
    );
    let options = RunOptions {
        read: Access::Under(vec![dir.clone()]),
        ..audited(100, DEFAULT_AUDIT_BYTES)
    };
    let report = run_source_with("c.sfr", &src, &options);
    let all = records(&report);
    let target = of_kind(&all, "capability")[0]["target"]
        .as_str()
        .unwrap()
        .to_string();
    // The cut is a field of its own since the second review (N8): the
    // text keeps its first 256 bytes, and `target_cut` the whole length
    // and hash.
    assert_eq!(target.len(), 256, "{}", target.len());
    let cut = &of_kind(&all, "capability")[0]["target_cut"];
    assert_eq!(
        cut["bytes"].as_u64().unwrap() as usize,
        long.replace("\\\\", "\\").len()
    );
    assert_eq!(cut["sha256"].as_str().unwrap().len(), 64);
    let split = of_kind(&all, "split")[0];
    let parts = split["result"].as_array().unwrap().clone();
    assert_eq!(parts.len(), 64);
    assert_eq!(split["result_cut"]["entries"], 200);
    // Hashing what is cut costs a step per 16 bytes: 100,000 bytes are
    // over 6,000 steps.
    let limited = RunOptions {
        max_steps: Some(5000),
        ..options.clone()
    };
    let report = run_source_with("c.sfr", &src, &limited);
    assert_eq!(only(&report).id, "SFR-E0064");
    assert_eq!(only(&report).span.start.line, 3);
    let roomy = RunOptions {
        max_steps: Some(50_000),
        ..options
    };
    assert!(run_source_with("c.sfr", &src, &roomy).ok);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_log_has_a_byte_cap() {
    let src = "main {\n    repeat 1000 {\n        m := mul(money(1.00d, \"EUR\"), 0.333d, Rounding.HalfUp)\n    }\n}\n";
    let report = run_source_with("b.sfr", src, &audited(100_000, 4000));
    assert!(report.ok);
    let all = records(&report);
    let truncated = of_kind(&all, "truncated");
    assert_eq!(truncated.len(), 1);
    assert_eq!(truncated[0]["reason"], "bytes");
    let end = of_kind(&all, "end")[0];
    let kept = of_kind(&all, "rounding").len() as u64;
    assert!(kept > 0 && kept < 1000);
    assert_eq!(end["dropped"].as_u64().unwrap() + kept, 1000);
    let bytes: usize = all
        .iter()
        .filter(|r| r["record"] == "rounding")
        .map(|r| serde_json::to_string(r).unwrap().len() + 1)
        .sum();
    assert!(bytes <= 4000, "{bytes}");
    let strict = RunOptions {
        strict: true,
        ..audited(100_000, 4000)
    };
    let report = run_source_with("b.sfr", src, &strict);
    let diag = only(&report);
    assert_eq!(diag.id, "SFR-E0111");
    assert!(diag.message.contains("4000 bytes"), "{}", diag.message);
    assert!(diag
        .suggested_fix
        .as_deref()
        .unwrap()
        .contains("--audit-max-bytes 8000"));
}

// ------------------------------------------------------------------ F6

#[test]
fn a_diagnostic_shows_at_most_240_characters_of_a_value() {
    let src = "main {\n    panic(repeated(\"x\", 100000))\n}\n";
    let report = run_source_with("p.sfr", src, &RunOptions::default());
    let diag = only(&report);
    assert_eq!(diag.id, "SFR-E0061");
    assert!(diag.message.len() < 300, "{}", diag.message.len());
    assert!(diag.message.ends_with("..."));
    let test =
        "test \"big\" {\n    a := chars(repeated(\"y\", 50000))\n    assert_eq(a, [\"z\"])\n}\n";
    let report = test_source_with("t.sfr", test, &RunOptions::default(), None);
    let message = &report.tests[0].diagnostics[0].message;
    assert!(message.len() < 800, "{}", message.len());
    let unhandled = "f() -> Result[int, string] {\n    return Err(repeated(\"e\", 100000))\n}\n\nmain {\n    x := f()?\n}\n";
    let report = run_source_with("u.sfr", unhandled, &RunOptions::default());
    assert!(only(&report).message.len() < 300);
}

// ------------------------------------------------------------------ F7

#[test]
fn every_step_that_can_drop_part_of_a_number_is_recorded() {
    let src = "main {\n    a := 7 / 2\n    b := 8 / 2\n    c := floor(2.7)\n    d := to_int(-2.5)\n    e := to_fixed(2.25, 1)\n    f := to_float(0.1d)\n    g := parse_float(\"0.1\")\n    h := round(2.5)\n    i := ceil(2.0)\n}\n";
    let report = run_source_with("r.sfr", src, &audited(100, DEFAULT_AUDIT_BYTES));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let all = records(&report);
    let rounded: Vec<(u64, String, String)> = of_kind(&all, "rounding")
        .iter()
        .map(|r| {
            (
                r["line"].as_u64().unwrap(),
                r["builtin"].as_str().unwrap().to_string(),
                r["rule"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    let expect = [
        (2, "/", "Down"),
        (4, "floor", "Floor"),
        (5, "to_int", "Down"),
        (6, "to_fixed", "HalfUp"),
        (7, "to_float", "NearestFloat"),
        (8, "parse_float", "NearestFloat"),
        (9, "round", "HalfUp"),
    ];
    let expect: Vec<(u64, String, String)> = expect
        .iter()
        .map(|(l, b, r)| (*l, b.to_string(), r.to_string()))
        .collect();
    assert_eq!(rounded, expect);
    let division = of_kind(&all, "rounding")[0];
    assert_eq!(division["exact"], "3.5");
    assert_eq!(division["difference"], "-0.5");
    assert_eq!(division["named"], false);
}

#[test]
fn the_review_lists_every_doorway_of_exact_arithmetic() {
    let src = "\
vat(net: money) -> money {
    text := replace(replace(\"{net}\", \"EUR \", \"\"), \".\", \"\")
    cents := parse_int(text).unwrap_or(0) * 19 / 100
    return money(to_decimal(cents) / 100d, \"EUR\")
}

main {
    net := money(1324.55d, \"EUR\")
    echo(vat(net))
    d := round_to(1.005d, 2)
    s := to_fixed(d, 1)
    n := to_int(d)
    x := to_float(amount(net))
}
";
    let strict = RunOptions {
        strict: true,
        ..RunOptions::default()
    };
    let report = check_source_with("v.sfr", src, &strict);
    let review = report.review.as_ref().expect("a review");
    let doors: Vec<(String, String, u32)> = review
        .doorways
        .iter()
        .map(|d| (d.direction.clone(), d.builtin.clone(), d.line))
        .collect();
    for door in [
        ("leaves", "interpolation", 2),
        ("enters", "money", 4),
        ("enters", "to_decimal", 4),
        ("leaves", "to_fixed", 11),
        ("leaves", "to_int", 12),
        ("leaves", "amount", 13),
        ("leaves", "to_float", 13),
    ] {
        let door = (door.0.to_string(), door.1.to_string(), door.2);
        assert!(doors.contains(&door), "{door:?} not in {doors:?}");
    }
    // A literal amount is no doorway.
    assert!(!doors.contains(&("enters".to_string(), "money".to_string(), 8)));
    let unnamed: Vec<(String, u32)> = review
        .choices
        .iter()
        .filter(|c| !c.named)
        .map(|c| (c.variant.clone(), c.line))
        .collect();
    assert_eq!(
        unnamed,
        [
            ("HalfUp".to_string(), 10),
            ("HalfUp".to_string(), 11),
            ("Down".to_string(), 12)
        ]
    );
    let human = review.render_human();
    assert!(human.contains("doorways of exact arithmetic"), "{human}");
}

// ------------------------------------------------------------------ F8

#[test]
fn a_hundred_thousand_records_summarize_in_seconds() {
    // A header first: since the third review a log without one is
    // refused as malformed.
    let mut log = String::from("{\"record\":\"header\",\"seq\":1,\"sarfar\":\"x\",\"files\":[],\"limits\":{\"max_steps\":null,\"max_memory\":null,\"max_output\":null,\"max_records\":100000,\"max_bytes\":67108864},\"strict\":false}\n");
    for i in 0..100_000u64 {
        let den = 999_999_999_999_000_001u128 + u128::from(i) * 2;
        log.push_str(&format!(
            "{{\"record\":\"rounding\",\"seq\":{},\"file\":\"s.sfr\",\"line\":3,\"function\":\"main\",\"builtin\":\"div\",\"rule\":\"Down\",\"named\":true,\"currency\":null,\"exact\":\"1/{den}\",\"result\":\"0.000000000000000000\",\"difference\":\"-1/{den}\"}}\n",
            i + 2
        ));
    }
    let start = Instant::now();
    let summary = summarize(&log).unwrap();
    let took = start.elapsed().as_secs_f64();
    assert!(took < 20.0, "{took} s");
    assert_eq!(summary.roundings, 100_000);
    let total = &summary.by_currency[0];
    assert!(!total.exact);
    // 100,000 times about 1e-18.
    assert!(
        total.sum_of_differences.starts_with("-0.0000000000001"),
        "{}",
        total.sum_of_differences
    );
}

// ------------------------------------------------------------------ F9

#[test]
fn a_strict_log_that_could_not_take_a_contract_failure_says_so() {
    let src = "\
half(n: decimal) -> decimal
    requires n > 100d
{
    return n / 2d
}

main {
    a := round_to(1.005d, 2)
    b := round_to(2.005d, 2)
    c := half(1d)
}
";
    let options = RunOptions {
        strict: true,
        ..audited(2, DEFAULT_AUDIT_BYTES)
    };
    let report = run_source_with("s.sfr", src, &options);
    assert!(!report.ok);
    let all = records(&report);
    assert_eq!(of_kind(&all, "truncated").len(), 1);
    let end = of_kind(&all, "end")[0];
    assert_eq!(end["dropped"], 1);
    assert_eq!(end["status"], "stopped");
}

// ------------------------------------------------------------------ F10

#[test]
fn every_file_written_costs_a_fixed_amount_of_output() {
    let dir = temp_dir("files");
    let src = format!(
        "@allow(write)\nmain {{\n    for i in 0..10 {{\n        r := write_file(\"{}/f\" + to_string(i), \"\")\n    }}\n}}\n",
        lit(&dir)
    );
    let options = RunOptions {
        write: Access::Under(vec![dir.clone()]),
        max_output: Some(3000),
        ..RunOptions::default()
    };
    let report = run_source_with("w.sfr", &src, &options);
    assert_eq!(only(&report).id, "SFR-E0110");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

// ------------------------------------------------------------------ F11

#[test]
fn the_log_names_files_relative_to_the_program() {
    let dir = temp_dir("rel");
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(
        dir.join("lib").join("util.sfr"),
        "pub cut(d: decimal) -> decimal {\n    return round_to(d, 1)\n}\n",
    )
    .unwrap();
    let src = "import \"lib/util.sfr\"\n\nmain {\n    x := cut(1.25d)\n}\n";
    std::fs::write(dir.join("main.sfr"), src).unwrap();
    #[allow(unused_mut)]
    let mut roots = vec![dir.clone()];
    #[cfg(unix)]
    {
        let link = temp_dir("rel-link").join("root");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        roots.push(link);
    }
    for root in roots {
        let main = root.join("main.sfr");
        let report = run_source_with(
            main.to_str().unwrap(),
            src,
            &audited(100, DEFAULT_AUDIT_BYTES),
        );
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        let all = records(&report);
        let files: Vec<&str> = all[0]["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["file"].as_str().unwrap())
            .collect();
        assert_eq!(files, ["main.sfr", "lib/util.sfr"]);
        assert_eq!(of_kind(&all, "rounding")[0]["file"], "lib/util.sfr");
        let text = serde_json::to_string(&all).unwrap();
        assert!(
            !text.contains(&lit(&dir)) && !text.contains(&lit(&root)),
            "{text}"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

// ------------------------------------------------------------------ F12

#[cfg(unix)]
#[test]
fn an_audit_log_that_is_a_symbolic_link_is_refused() {
    let dir = temp_dir("link");
    let victim = dir.join("victim.txt");
    std::fs::write(&victim, "keep me").unwrap();
    let log = dir.join("log.jsonl");
    std::os::unix::fs::symlink(&victim, &log).unwrap();
    let options = RunOptions {
        audit: Some(AuditOptions {
            to: AuditTo::File(log),
            max_records: 10,
            max_bytes: DEFAULT_AUDIT_BYTES,
        }),
        ..RunOptions::default()
    };
    let report = run_source_with("m.sfr", "main {\n    echo(1)\n}\n", &options);
    let diag = only(&report);
    assert_eq!(diag.id, "SFR-E0024");
    assert!(diag.message.contains("symbolic link"), "{}", diag.message);
    assert_eq!(report.stdout, "");
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep me");
    std::fs::remove_dir_all(&dir).unwrap();
}

// ------------------------------------------------------------------ F13

#[test]
fn deeply_nested_types_are_too_deep_not_a_crash() {
    let depth = 200_000;
    for (open, close) in [("[", "]"), ("Option[", "]"), ("& ", ""), ("Map[int, ", "]")] {
        let ty = format!("{}int{}", open.repeat(depth), close.repeat(depth));
        let source =
            format!("f(x: {ty}) -> int {{\n    return 1\n}}\n\nmain {{\n    echo(1)\n}}\n");
        let report = check_source("deep.sfr", &source);
        assert!(
            ids(&report).contains(&"SFR-E0046"),
            "{open}: {:?}",
            ids(&report)
        );
        assert!(format_source("deep.sfr", &source).is_err(), "{open}");
    }
    // A type within the cap still checks.
    let ty = format!("{}int{}", "[".repeat(200), "]".repeat(200));
    let source = format!("f(x: {ty}) -> int {{\n    return 1\n}}\n\nmain {{\n    echo(1)\n}}\n");
    assert!(check_source("ok.sfr", &source).ok);
}
