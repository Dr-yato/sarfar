//! v0.44: an interpreter step limit, `RunOptions::max_steps` and
//! `SFR-E0064`, for `sarfar mcp`. It is the mechanism of v0.40 (same field,
//! same id, same counting). `sarfar run` and the library default have none.

use sarfarc::{render_human, run_source, run_source_with, test_source_with, Category, RunOptions};

fn limited(steps: u64) -> RunOptions {
    RunOptions {
        max_steps: Some(steps),
        ..RunOptions::default()
    }
}

#[test]
fn an_endless_loop_stops_at_the_limit_and_keeps_its_output() {
    let src = "main {\n    echo(\"start\")\n    mut i := 0\n    while true {\n        i = i + 1\n    }\n}\n";
    let report = run_source_with("loop.sfr", src, &limited(1000));
    assert!(!report.ok);
    assert_eq!(report.stdout, "start\n");
    assert_eq!(report.diagnostics.len(), 1, "{report:?}");
    let diag = &report.diagnostics[0];
    assert_eq!(diag.id, "SFR-E0064");
    assert_eq!(diag.category, Category::Runtime);
    assert_eq!(
        diag.message,
        "stopped after 1000 interpreter steps; this loop or call may never end"
    );
    assert_eq!(diag.file, "loop.sfr");
    // The loop's condition.
    assert_eq!(
        diag.span.start.line,
        4,
        "{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(diag.docs, "docs/diagnostics.md#sfr-e0064");
    assert!(diag.suggested_fix.is_some());
}

#[test]
fn endless_recursion_stops_at_the_call() {
    let src = "spin(n: int) -> int {\n    return spin(n + 1)\n}\n\nmain {\n    echo(spin(0))\n}\n";
    let report = run_source_with("spin.sfr", src, &limited(1000));
    let diag = &report.diagnostics[0];
    assert_eq!(
        diag.id,
        "SFR-E0064",
        "{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(diag.span.start.line, 2);
}

#[test]
fn a_stop_inside_the_prelude_points_at_the_program_s_call() {
    let items: Vec<String> = (0..200).map(|i| i.to_string()).collect();
    let src = format!(
        "main {{\n    xs := [{}]\n    ys := map(&xs, fn(x: int) -> int {{ x + 1 }})\n    echo(len(ys))\n}}\n",
        items.join(", ")
    );
    let report = run_source_with("prelude.sfr", &src, &limited(400));
    let diag = &report.diagnostics[0];
    assert_eq!(
        diag.id,
        "SFR-E0064",
        "{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(diag.file, "prelude.sfr");
    assert_eq!(
        diag.span.start.line,
        3,
        "{}",
        render_human(&report.diagnostics)
    );
    // The whole program fits in a larger limit, with the same output as no
    // limit at all.
    let unlimited = run_source("prelude.sfr", &src);
    let roomy = run_source_with("prelude.sfr", &src, &limited(1_000_000));
    assert!(roomy.ok, "{}", render_human(&roomy.diagnostics));
    assert_eq!(roomy.stdout, "200\n");
    assert_eq!(roomy, unlimited);
}

#[test]
fn straight_line_code_is_held_to_the_limit_too() {
    // Until v0.79 straight-line code was never cut off; a second-model
    // review showed that let a program do unbounded work under any limit.
    let src = "main {\n    a := 1\n    b := a + 2\n    echo(b * 10)\n}\n";
    let report = run_source_with("line.sfr", src, &limited(1));
    assert!(!report.ok);
    assert_eq!(report.stdout, "");
    assert_eq!(report.diagnostics[0].id, "SFR-E0064");
    // A limit as large as the program's steps lets it end.
    let roomy = run_source_with("line.sfr", src, &limited(100));
    assert!(roomy.ok, "{}", render_human(&roomy.diagnostics));
    assert_eq!(roomy.stdout, "30\n");
}

#[test]
fn there_is_no_limit_unless_one_is_set() {
    assert!(RunOptions::default().max_steps.is_none());
    // About two million steps, far past any limit the tests above set.
    let src = "main {\n    mut i := 0\n    while i < 200000 {\n        i = i + 1\n    }\n    echo(i)\n}\n";
    let report = run_source("long.sfr", src);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "200000\n");
}

#[test]
fn each_test_gets_the_whole_limit_and_only_the_endless_one_fails() {
    let src = "\
tally(n: int) -> int {
    mut i := 0
    while i < n {
        i = i + 1
    }
    return i
}

test \"first\" {
    assert_eq(tally(100), 100)
}

test \"endless\" {
    mut i := 0
    while true {
        i = i + 1
    }
}

test \"second\" {
    assert_eq(tally(100), 100)
}
";
    // Each counting test takes well over half of 2000 steps, so the second
    // passes only if the tally starts again for it.
    let report = test_source_with("t.sfr", src, &limited(2000), None);
    let verdicts: Vec<(&str, bool)> = report
        .tests
        .iter()
        .map(|t| (t.name.as_str(), t.ok))
        .collect();
    assert_eq!(
        verdicts,
        [("first", true), ("endless", false), ("second", true)],
        "{report:?}"
    );
    assert_eq!(report.tests[1].diagnostics[0].id, "SFR-E0064");
    assert_eq!(report.tests[1].diagnostics[0].span.start.line, 15);
}
