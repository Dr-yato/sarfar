//! v0.5: borrowing an element (`&xs[i]`, `&mut xs[i]`) and `for x in &mut xs`.
//! Rules are in docs/memory-safety.md.

use sarfarc::{check_source, format_source, render_human, run_source, Report};

fn assert_run(src: &str, expected: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        report.ok,
        "expected success, got\n{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected);
}

fn assert_static(src: &str, id: &str) -> Report {
    let report = check_source("test.sfr", src);
    assert!(
        report.diagnostics.iter().any(|d| d.id == id),
        "expected {id} in {}",
        render_human(&report.diagnostics)
    );
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert_eq!(executed.stdout, "");
    report
}

const INC: &str = "\
inc(n: &mut int) -> int {
    n = n + 1
    return n
}
";

// ---------------------------------------------------------------- allowed

#[test]
fn mutable_element_borrow_writes_the_element() {
    assert_run(
        &format!(
            "{INC}
main {{
    mut xs := [1, 2]
    i := 1
    inc(&mut xs[i])
    inc(&mut xs[0])
    echo(xs)
}}
"
        ),
        "[2, 3]\n",
    );
}

#[test]
fn shared_element_borrow_reads_without_moving() {
    assert_run(
        "\
show(s: &string) -> string {
    return \"<{s}>\"
}

main {
    words := [\"a\", \"b\"]
    echo(show(&words[1]))
    echo(words)
}
",
        "<b>\n[\"a\", \"b\"]\n",
    );
}

#[test]
fn nested_element_borrow_reaches_inner_arrays() {
    assert_run(
        &format!(
            "{INC}
set_row(row: &mut [int]) -> int {{
    row = [7, 7]
    return 0
}}

main {{
    mut grid := [[1, 2], [3, 4]]
    inc(&mut grid[1][0])
    set_row(&mut grid[0])
    echo(grid)
}}
"
        ),
        "[[7, 7], [4, 4]]\n",
    );
}

#[test]
fn element_of_a_mutable_parameter_can_be_borrowed() {
    assert_run(
        &format!(
            "{INC}
bump_first(xs: &mut [int]) -> int {{
    return inc(&mut xs[0])
}}

main {{
    mut xs := [5]
    echo(bump_first(&mut xs))
    echo(xs)
}}
"
        ),
        "6\n[6]\n",
    );
}

#[test]
fn for_over_a_mutable_borrow_writes_each_element() {
    assert_run(
        "\
main {
    mut xs := [1, 2, 3]
    for x in &mut xs {
        x = x * 2
    }
    echo(xs)
    mut words := [\"a\", \"b\"]
    for w in &mut words {
        w = \"{w}!\"
    }
    echo(words)
}
",
        "[2, 4, 6]\n[\"a!\", \"b!\"]\n",
    );
}

#[test]
fn nested_mutable_loops_write_a_grid() {
    assert_run(
        "\
main {
    mut grid := [[1, 2], [3]]
    for row in &mut grid {
        for c in &mut row {
            c = c + 10
        }
    }
    echo(grid)
}
",
        "[[11, 12], [13]]\n",
    );
}

#[test]
fn mutable_loop_over_a_parameter_and_passing_the_element_on() {
    assert_run(
        &format!(
            "{INC}
bump_all(xs: &mut [int]) -> int {{
    for x in &mut xs {{
        inc(&mut x)
    }}
    return 0
}}

main {{
    mut xs := [1, 2]
    bump_all(&mut xs)
    echo(xs)
}}
"
        ),
        "[2, 3]\n",
    );
}

#[test]
fn formatter_keeps_element_borrows() {
    let src = "\
inc(n: &mut int) -> int {
    n = n + 1
    return n
}

main {
    mut xs := [1]
    inc(&mut xs[0])
    for x in &mut xs {
        x = 0
    }
}
";
    assert_eq!(format_source("test.sfr", src).expect("formats"), src);
}

// ---------------------------------------------------------------- rejected

#[test]
fn mutable_element_borrow_needs_a_mutable_array() {
    for src in [
        format!("{INC}\nmain {{\n    xs := [1]\n    inc(&mut xs[0])\n}}\n"),
        format!("{INC}\npeek(xs: &[int]) -> int {{\n    return inc(&mut xs[0])\n}}\n\nmain {{\n    echo(1)\n}}\n"),
        "main {\n    xs := [1]\n    for x in &mut xs {\n        x = 0\n    }\n}\n".to_string(),
    ] {
        assert_static(&src, "SFR-E0033");
    }
}

#[test]
fn element_borrows_conflict_with_other_uses_of_the_array() {
    let pair = "\
pair(a: &mut int, b: &int) -> int {
    return 0
}

two(a: &mut int, b: &mut int) -> int {
    return 0
}
";
    assert_static(
        &format!("{pair}\nmain {{\n    mut xs := [1, 2]\n    pair(&mut xs[0], &xs[1])\n}}\n"),
        "SFR-E0035",
    );
    // Two elements are still one array. (A plain read of `xs[1]` next to
    // `&mut xs[0]` as the first argument is fine since v0.72: it is copied
    // before the callee runs; see `friction.rs`.)
    assert_static(
        &format!("{pair}\nmain {{\n    mut xs := [1, 2]\n    two(&mut xs[0], &mut xs[1])\n}}\n"),
        "SFR-E0035",
    );
}

#[test]
fn a_mutable_loop_borrow_hides_the_array() {
    assert_static(
        "\
main {
    mut xs := [1, 2]
    for x in &mut xs {
        echo(xs)
    }
}
",
        "SFR-E0035",
    );
}

#[test]
fn a_mutable_loop_variable_cannot_be_moved() {
    assert_static(
        "\
take(s: [string]) -> [string] {
    return s
}

main {
    mut words := [[\"a\"]]
    for w in &mut words {
        echo(take(w))
    }
}
",
        "SFR-E0034",
    );
}

#[test]
fn element_borrow_is_still_only_an_argument() {
    assert_static(
        "main {\n    xs := [1]\n    y := [&xs[0]]\n    echo(1)\n}\n",
        "SFR-E0032",
    );
    assert_static(
        "show(n: &int) -> int {\n    return n\n}\n\nmain {\n    echo(show(&[1, 2][0]))\n}\n",
        "SFR-E0032",
    );
}

#[test]
fn an_out_of_bounds_element_borrow_is_a_runtime_error() {
    let src = format!(
        "{INC}\nmain {{\n    mut xs := [1]\n    echo(\"before\")\n    inc(&mut xs[5])\n}}\n"
    );
    assert!(check_source("test.sfr", &src).ok);
    let report = run_source("test.sfr", &src);
    assert!(!report.ok);
    assert_eq!(report.stdout, "before\n");
    assert_eq!(report.diagnostics[0].id, "SFR-E0021");
}
