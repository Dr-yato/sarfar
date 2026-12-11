//! v0.28: ranges in `for` loops (`for i in 0..n`, `for i in 1..=n`) and
//! loops with an index (`for i, x in xs`).

use sarfarc::{check_source, format_source, render_human, run_source};

fn assert_run(src: &str, expected: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        report.ok,
        "expected success, got\n{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected);
}

fn assert_static(src: &str, id: &str) {
    let report = check_source("test.sfr", src);
    assert!(
        report.diagnostics.iter().any(|d| d.id == id),
        "expected {id} in {}",
        render_human(&report.diagnostics)
    );
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert_eq!(executed.stdout, "");
}

fn main_of(body: &str) -> String {
    let mut src = String::from("main {\n");
    for line in body.lines() {
        src.push_str("    ");
        src.push_str(line);
        src.push('\n');
    }
    src.push_str("}\n");
    src
}

// ---------------------------------------------------------------- ranges

#[test]
fn a_range_counts_up_to_its_end() {
    assert_run(
        &main_of(
            "\
for i in 0..3 {
    echo(i)
}
for i in 1..=3 {
    echo(i * 10)
}",
        ),
        "0\n1\n2\n10\n20\n30\n",
    );
}

#[test]
fn an_empty_or_backwards_range_runs_no_times() {
    assert_run(
        &main_of(
            "\
for i in 5..5 {
    echo(\"never\")
}
for i in 5..2 {
    echo(\"never\")
}
for i in 3..=2 {
    echo(\"never\")
}
for i in 4..=4 {
    echo(i)
}
echo(\"done\")",
        ),
        "4\ndone\n",
    );
}

#[test]
fn the_bounds_are_expressions_evaluated_once() {
    assert_run(
        "\
noisy(n: int) -> int {
    echo(\"bound {n}\")
    return n
}

main {
    xs := [7, 8, 9]
    for i in 0..len(xs) {
        echo(xs[i])
    }
    mut n := 2
    for i in noisy(0)..noisy(n) {
        n = n + 10
        echo(i)
    }
    for i in -2..0 {
        echo(i)
    }
}
",
        "7\n8\n9\nbound 0\nbound 2\n0\n1\n-2\n-1\n",
    );
}

#[test]
fn break_and_continue_work_in_a_range_loop() {
    assert_run(
        &main_of(
            "\
mut total := 0
for i in 0..100 {
    if i % 2 == 1 {
        continue
    }
    if i > 8 {
        break
    }
    total = total + i
}
echo(total)",
        ),
        "20\n",
    );
}

#[test]
fn ranges_reach_the_ends_of_int_without_overflowing() {
    assert_run(
        &main_of(
            "\
mut count := 0
for i in 9223372036854775805..=9223372036854775807 {
    count = count + 1
}
echo(count)
for i in -9223372036854775808..-9223372036854775806 {
    echo(i)
}",
        ),
        "3\n-9223372036854775808\n-9223372036854775807\n",
    );
}

#[test]
fn a_range_loop_variable_is_an_immutable_int() {
    assert_static(&main_of("for i in 0..3 {\n    i = 5\n}"), "SFR-E0012");
    assert_static(
        &main_of("for i in 0..3 {\n    s: string := i\n}"),
        "SFR-E0008",
    );
}

#[test]
fn range_bounds_are_ints() {
    assert_static(&main_of("for i in 0..\"3\" {\n    echo(i)\n}"), "SFR-E0008");
    assert_static(&main_of("for i in 0.0..3.0 {\n    echo(i)\n}"), "SFR-E0008");
}

#[test]
fn a_range_is_only_a_for_source() {
    assert_static(&main_of("r := 0..3\necho(r)"), "SFR-E0005");
    assert_static(&main_of("echo(0..3)"), "SFR-E0005");
    let report = check_source("test.sfr", &main_of("r := 0..=3\necho(r)"));
    assert_eq!(
        report.diagnostics.len(),
        1,
        "{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(
        report.diagnostics[0].message,
        "a range `a..b` can only be the source of a `for` loop or a `match` pattern"
    );
}

// ---------------------------------------------------------------- indexed loops

#[test]
fn a_second_name_gets_the_index() {
    assert_run(
        &main_of(
            "\
names := [\"ada\", \"linus\", \"grace\"]
for i, name in &names {
    echo(\"{i}: {name}\")
}
for i, n in [10, 20] {
    echo(i + n)
}
echo(names)",
        ),
        "0: ada\n1: linus\n2: grace\n10\n21\n[\"ada\", \"linus\", \"grace\"]\n",
    );
}

#[test]
fn an_indexed_mutable_loop_writes_in_place() {
    assert_run(
        &main_of(
            "\
mut xs := [1, 1, 1]
for i, x in &mut xs {
    x = x * i
}
echo(xs)",
        ),
        "[0, 1, 2]\n",
    );
}

#[test]
fn the_index_is_an_immutable_int() {
    assert_static(
        &main_of("xs := [1]\nfor i, x in &xs {\n    i = 2\n}"),
        "SFR-E0012",
    );
    assert_static(
        &main_of("xs := [1]\nfor i, i in &xs {\n    echo(i)\n}"),
        "SFR-E0007",
    );
}

#[test]
fn a_range_has_no_index() {
    assert_static(&main_of("for i, x in 0..3 {\n    echo(x)\n}"), "SFR-E0005");
}

#[test]
fn the_move_rules_are_unchanged_for_indexed_loops() {
    assert_static(
        &main_of(
            "\
words := [\"a\"]
for i, w in words {
    echo(w)
}
echo(words)",
        ),
        "SFR-E0028",
    );
    assert_static(
        &main_of(
            "\
mut words := [\"a\"]
for i, w in &words {
    push(&mut words, \"b\")
}",
        ),
        "SFR-E0035",
    );
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_prints_ranges_and_indexed_loops() {
    let src = "\
main {
    for i in 0 .. 3 {
        echo(i)
    }
    for i in 1..=len([1,2]) {
        echo(i)
    }
    for  i ,x in [5] {
        echo(x)
    }
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
main {
    for i in 0..3 {
        echo(i)
    }
    for i in 1..=len([1, 2]) {
        echo(i)
    }
    for i, x in [5] {
        echo(x)
    }
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert_run(&formatted, "0\n1\n2\n1\n2\n5\n");
}
