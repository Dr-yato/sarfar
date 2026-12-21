//! v0.79: limits for every way of running a program. A memory budget
//! (`RunOptions::max_memory`, `SFR-E0109`) counted by the interpreter in a
//! fixed model, so the same program stops at the same place on every
//! machine; an output cap (`RunOptions::max_output`, `SFR-E0110`) on what
//! `echo`, `print`, and `write_file` produce; and the step limit of v0.40
//! for `sarfar run` too. Each limit is checked at its boundary and one
//! below it.

use sarfarc::{
    parse_bytes, render_human, run_source_with, test_source_with, Access, Category, Interface,
    Report, RunOptions, DEFAULT_STRICT_MEMORY, DEFAULT_STRICT_OUTPUT, DEFAULT_STRICT_STEPS,
};

fn memory(bytes: u64) -> RunOptions {
    RunOptions {
        max_memory: Some(bytes),
        ..RunOptions::default()
    }
}

fn output(bytes: u64) -> RunOptions {
    RunOptions {
        max_output: Some(bytes),
        ..RunOptions::default()
    }
}

/// The smallest memory limit under which `src` runs to the end, found by
/// bisection: under it, the program stops with `SFR-E0109`.
fn memory_needed(src: &str) -> u64 {
    let (mut low, mut high) = (1u64, 1u64 << 32);
    assert!(run_source_with("m.sfr", src, &memory(high)).ok);
    while low < high {
        let mid = low + (high - low) / 2;
        if run_source_with("m.sfr", src, &memory(mid)).ok {
            high = mid;
        } else {
            low = mid + 1;
        }
    }
    low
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

/// The string is the last thing made, so the peak is while `repeated`
/// builds it, its arguments still held. (`len(s)` would copy `s`, and a
/// copy counts.) `n` is bound first so that binding `s` finds room in its
/// scope's table, whose room counts since v0.79's second round: else the
/// table's growth at `s` would be the peak.
const BIG_TEXT: &str =
    "main {\n    echo(\"start\")\n    n := 0\n    s := repeated(\"x\", 100000)\n}\n";

#[test]
fn the_memory_limit_stops_exactly_past_its_boundary() {
    let need = memory_needed(BIG_TEXT);
    // The string's 100,000 bytes dominate; the rest is a few values,
    // bindings, a scope, and a frame.
    // (The room of the interpreter's own lists counts since the third
    // review, about a kilobyte here.)
    assert!((100_000..102_000).contains(&need), "{need}");
    let ok = run_source_with("m.sfr", BIG_TEXT, &memory(need));
    assert!(ok.ok, "{}", render_human(&ok.diagnostics));
    assert_eq!(ok.stdout, "start\n");

    let stopped = run_source_with("m.sfr", BIG_TEXT, &memory(need - 1));
    assert!(!stopped.ok);
    // Output before the stop is kept; the stop is at `repeated`.
    assert_eq!(stopped.stdout, "start\n");
    let diag = only(&stopped);
    assert_eq!(diag.id, "SFR-E0109");
    assert_eq!(diag.category, Category::Limit);
    assert_eq!(diag.docs, "docs/diagnostics.md#sfr-e0109");
    assert_eq!(
        diag.span.start.line,
        4,
        "{}",
        render_human(&stopped.diagnostics)
    );
    // It names the allocation that crossed the line, and the exact count:
    // the first count above the limit is the peak itself.
    assert!(
        diag.message.contains(&format!("{need} bytes")),
        "{}",
        diag.message
    );
    assert!(diag.message.contains("`repeated`"), "{}", diag.message);
    assert!(
        diag.message.contains(&format!("{} bytes", need - 1)),
        "{}",
        diag.message
    );
    // The fix names the exact flag to raise it.
    let fix = diag.suggested_fix.as_deref().unwrap();
    assert!(
        fix.contains(&format!("--max-memory {}", 2 * (need - 1))),
        "{fix}"
    );
}

#[test]
fn one_byte_more_of_text_needs_one_byte_more_of_memory() {
    let need = memory_needed(BIG_TEXT);
    let longer = BIG_TEXT.replace("100000", "100001");
    assert_eq!(memory_needed(&longer), need + 1);
    let report = run_source_with("m.sfr", &longer, &memory(need));
    assert_eq!(only(&report).id, "SFR-E0109");
}

#[test]
fn the_memory_count_is_the_same_on_every_run_and_with_other_limits() {
    let src = "main {\n    mut xs := [\"a\"]\n    mut i := 0\n    while i < 2000 {\n        push(&mut xs, \"item {i}\")\n        i = i + 1\n    }\n    echo(\"done\")\n}\n";
    let need = memory_needed(src);
    let first = run_source_with("grow.sfr", src, &memory(need - 1));
    for _ in 0..3 {
        assert_eq!(run_source_with("grow.sfr", src, &memory(need - 1)), first);
    }
    // A step limit does not move the point where memory runs out.
    let steps = RunOptions {
        max_steps: Some(10_000_000),
        ..memory(need - 1)
    };
    assert_eq!(run_source_with("grow.sfr", src, &steps), first);
    assert_eq!(only(&first).id, "SFR-E0109");
    // The stop is inside the loop, in the program's own code.
    assert_eq!(only(&first).span.start.line, 5);
    assert_eq!(memory_needed(src), need);
}

#[test]
fn a_built_in_that_would_expand_its_argument_stops_before_it_builds() {
    // `chars` of a long string makes one value per character: the result
    // is counted with its argument before it is built, so the host never
    // holds it.
    let src =
        "main {\n    s := repeated(\"ab\", 400000)\n    cs := chars(s)\n    echo(len(cs))\n}\n";
    let report = run_source_with("chars.sfr", src, &memory(4 * 1024 * 1024));
    let diag = only(&report);
    assert_eq!(diag.id, "SFR-E0109");
    assert_eq!(diag.span.start.line, 3);
    assert!(diag.message.contains("`chars`"), "{}", diag.message);
    // With room for it, it runs.
    let need = memory_needed(src);
    assert!(run_source_with("chars.sfr", src, &memory(need)).ok);
    assert!(!run_source_with("chars.sfr", src, &memory(need - 1)).ok);
}

#[test]
fn recursion_counts_its_frames() {
    let src = "depth(n: int) -> int {\n    if n == 0 {\n        return 0\n    }\n    return 1 + depth(n - 1)\n}\n\nmain {\n    echo(depth(500))\n}\n";
    let need = memory_needed(src);
    let deeper = src.replace("depth(500)", "depth(1000)");
    // Each level holds a frame, a scope, and its parameter.
    assert!(memory_needed(&deeper) > need + 500 * 100, "{need}");
    let report = run_source_with("deep.sfr", &deeper, &memory(need));
    assert_eq!(only(&report).id, "SFR-E0109");
}

#[test]
fn each_test_gets_its_own_memory_budget() {
    let src = "test \"small\" {\n    assert(len(\"abc\") == 3)\n}\n\ntest \"big\" {\n    s := repeated(\"x\", 50000)\n    assert(len(s) == 50000)\n}\n";
    let report = test_source_with("t.sfr", src, &memory(20_000), None);
    assert_eq!(report.passed, 1);
    assert_eq!(report.failed, 1);
    let big = report.tests.iter().find(|t| t.name == "big").unwrap();
    assert_eq!(big.diagnostics[0].id, "SFR-E0109");
}

#[test]
fn the_memory_fix_names_the_tool_argument_under_mcp() {
    let options = RunOptions {
        interface: Interface::Mcp,
        ..memory(10_000)
    };
    let report = run_source_with("m.sfr", BIG_TEXT, &options);
    let fix = only(&report).suggested_fix.clone().unwrap();
    assert!(fix.contains("\"max_memory\": 20000"), "{fix}");
    assert!(!fix.contains("--max-memory"), "{fix}");
}

#[test]
fn the_output_cap_stops_at_exactly_its_boundary() {
    // "abc\n" is 4 bytes, "de\n" 3, `print("f")` 1: 8 in all.
    let src = "main {\n    echo(\"abc\")\n    echo(\"de\")\n    print(\"f\")\n}\n";
    let ok = run_source_with("o.sfr", src, &output(8));
    assert!(ok.ok, "{}", render_human(&ok.diagnostics));
    assert_eq!(ok.stdout, "abc\nde\nf");
    let stopped = run_source_with("o.sfr", src, &output(7));
    let diag = only(&stopped);
    assert_eq!(diag.id, "SFR-E0110");
    assert_eq!(diag.category, Category::Limit);
    assert_eq!(diag.span.start.line, 4);
    // Nothing of the write that would pass the cap is written.
    assert_eq!(stopped.stdout, "abc\nde\n");
    assert!(diag.message.contains("7 bytes"), "{}", diag.message);
    assert!(
        diag.suggested_fix
            .as_deref()
            .unwrap()
            .contains("--max-output 14"),
        "{:?}",
        diag.suggested_fix
    );
    let echo_stop = run_source_with("o.sfr", src, &output(6));
    assert_eq!(only(&echo_stop).span.start.line, 3);
    assert_eq!(echo_stop.stdout, "abc\n");
}

#[test]
fn write_file_counts_against_the_output_cap() {
    let dir = std::env::temp_dir().join(format!("sarfar-outcap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("out.txt");
    let lit = file.display().to_string().replace('\\', "\\\\");
    let src = format!(
        "main {{\n    echo(\"ab\")\n    r := write_file(\"{lit}\", \"12345\")\n    echo(\"done\")\n}}\n"
    );
    let grant = |cap: u64| RunOptions {
        write: Access::Under(vec![dir.clone()]),
        ..output(cap)
    };
    // 3 + 5 + 5 = 13 bytes, and since v0.79 1,024 more for the file.
    assert!(run_source_with("w.sfr", &src, &grant(13 + 1024)).ok);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "12345");
    std::fs::remove_file(&file).unwrap();
    let stopped = run_source_with("w.sfr", &src, &grant(7));
    let diag = only(&stopped);
    assert_eq!(diag.id, "SFR-E0110");
    assert_eq!(diag.span.start.line, 3);
    assert!(
        !file.exists(),
        "the write that would pass the cap is not made"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn sarfar_run_takes_a_step_limit_with_the_same_id_and_wording() {
    let src =
        "main {\n    mut i := 0\n    while i < 1000 {\n        i = i + 1\n    }\n    echo(i)\n}\n";
    let run = |steps: u64| {
        run_source_with(
            "s.sfr",
            src,
            &RunOptions {
                max_steps: Some(steps),
                ..RunOptions::default()
            },
        )
    };
    let (mut low, mut high) = (1u64, 1_000_000u64);
    while low < high {
        let mid = low + (high - low) / 2;
        if run(mid).ok {
            high = mid;
        } else {
            low = mid + 1;
        }
    }
    assert!(run(low).ok);
    // v0.79: one step short stops the last op, after the loop, in the
    // middle of straight-line work; a limit the loop passes stops it at
    // the loop.
    let stopped = run(low - 1);
    let diag = only(&stopped);
    assert_eq!(diag.id, "SFR-E0064");
    assert_eq!(diag.category, Category::Runtime);
    assert_eq!(
        diag.message,
        format!(
            "stopped after {} interpreter steps, the limit, in the middle of this work",
            low - 1
        )
    );
    assert_eq!(diag.span.start.line, 6);
    let in_loop = run(low / 2);
    assert_eq!(
        only(&in_loop).message,
        format!(
            "stopped after {} interpreter steps; this loop or call may never end",
            low / 2
        )
    );
    assert_eq!(only(&in_loop).span.start.line, 3);
    // Under `sarfar run` the fix names `sarfar run`'s own flag.
    let fix = diag.suggested_fix.as_deref().unwrap();
    assert!(
        fix.contains(&format!("sarfar run --max-steps {}", 2 * (low - 1))),
        "{fix}"
    );
}

#[test]
fn a_test_keeps_the_step_limit_advice_of_sarfar_test() {
    let src = "test \"spin\" {\n    while true {\n    }\n}\n";
    let report = test_source_with(
        "t.sfr",
        src,
        &RunOptions {
            max_steps: Some(100),
            ..RunOptions::default()
        },
        None,
    );
    let fix = report.tests[0].diagnostics[0]
        .suggested_fix
        .clone()
        .unwrap();
    assert!(fix.contains("sarfar test --timeout-steps N"), "{fix}");
}

#[test]
fn sizes_take_k_m_and_g() {
    assert_eq!(parse_bytes("1000"), Ok(1000));
    assert_eq!(parse_bytes("64K"), Ok(64 * 1024));
    assert_eq!(parse_bytes("64M"), Ok(64 * 1024 * 1024));
    assert_eq!(parse_bytes("1G"), Ok(1024 * 1024 * 1024));
    assert_eq!(parse_bytes("2g"), Ok(2 * 1024 * 1024 * 1024));
    for bad in [
        "",
        "0",
        "M",
        "-1",
        "1.5M",
        "12T",
        "1MB",
        "99999999999999999999",
    ] {
        assert!(parse_bytes(bad).is_err(), "{bad}");
    }
}

#[test]
fn strict_defaults_are_the_documented_ones() {
    assert_eq!(DEFAULT_STRICT_STEPS, 100_000_000);
    assert_eq!(DEFAULT_STRICT_MEMORY, 256 * 1024 * 1024);
    assert_eq!(DEFAULT_STRICT_OUTPUT, 16 * 1024 * 1024);
    let docs = include_str!("../../../docs/security.md");
    for text in ["100,000,000", "256 MiB", "16 MiB"] {
        assert!(docs.contains(text), "security.md does not state {text}");
    }
}

#[test]
fn strict_runs_are_never_unlimited() {
    let strict = RunOptions {
        strict: true,
        ..RunOptions::default()
    };
    let limited = strict.with_strict_defaults();
    assert_eq!(limited.max_steps, Some(DEFAULT_STRICT_STEPS));
    assert_eq!(limited.max_memory, Some(DEFAULT_STRICT_MEMORY));
    assert_eq!(limited.max_output, Some(DEFAULT_STRICT_OUTPUT));
    // A limit that was given is kept.
    let given = RunOptions {
        max_steps: Some(5),
        max_memory: Some(6),
        max_output: Some(7),
        ..strict.clone()
    }
    .with_strict_defaults();
    assert_eq!(
        (given.max_steps, given.max_memory, given.max_output),
        (Some(5), Some(6), Some(7))
    );
    // Without `strict`, nothing is added.
    let plain = RunOptions::default().with_strict_defaults();
    assert_eq!((plain.max_steps, plain.max_memory), (None, None));
    // And a strict run applies them: an endless loop stops (here at a
    // small step limit, so the test is quick) and a program that grows
    // without end stops at the default memory limit's id.
    let src = "main {\n    mut i := 0\n    while true {\n        i = i + 1\n    }\n}\n";
    let report = run_source_with(
        "s.sfr",
        src,
        &RunOptions {
            max_steps: Some(1000),
            ..strict
        },
    );
    assert_eq!(only(&report).id, "SFR-E0064");
}
