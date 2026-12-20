//! v0.6: functions may return `&T` / `&mut T` that point into a borrowed
//! parameter. The caller may read the result or pass it straight on, but not
//! store it. Rules are in docs/memory-safety.md.

use sarfarc::{check_source, render_human, run_source, Report};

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

const LIB: &str = "\
first(xs: &[string]) -> &string {
    return &xs[0]
}

first_mut(xs: &mut [int]) -> &mut int {
    return &mut xs[0]
}

inc(n: &mut int) -> int {
    n = n + 1
    return n
}

show(s: &string) -> string {
    return \"<{s}>\"
}
";

fn with_lib(main: &str) -> String {
    format!("{LIB}\n{main}")
}

// ---------------------------------------------------------------- allowed

#[test]
fn a_returned_borrow_can_be_read() {
    assert_run(
        &with_lib(
            "\
main {
    words := [\"ada\", \"bob\"]
    echo(first(&words))
    echo(\"first is {first(&words)}\")
    echo(first(&words) == \"ada\")
    echo(words)
}
",
        ),
        "ada\nfirst is ada\ntrue\n[\"ada\", \"bob\"]\n",
    );
}

#[test]
fn a_returned_borrow_can_be_passed_straight_on() {
    assert_run(
        &with_lib(
            "\
main {
    mut nums := [1, 2]
    inc(first_mut(&mut nums))
    inc(first_mut(&mut nums))
    echo(nums)
    words := [\"x\"]
    echo(show(first(&words)))
}
",
        ),
        "[3, 2]\n<x>\n",
    );
}

#[test]
fn a_returned_borrow_can_be_forwarded_by_another_function() {
    assert_run(
        &with_lib(
            "\
pick(xs: &[string]) -> &string {
    return first(&xs)
}

row(g: &mut [[int]], i: int) -> &mut [int] {
    return &mut g[i]
}

zero(xs: &mut [int]) -> int {
    xs[0] = 0
    return 0
}

main {
    words := [\"p\", \"q\"]
    echo(pick(&words))
    mut grid := [[1, 2], [3, 4]]
    zero(row(&mut grid, 1))
    echo(grid)
}
",
        ),
        "p\n[[1, 2], [0, 4]]\n",
    );
}

#[test]
fn a_function_can_return_either_of_two_borrowed_parameters() {
    assert_run(
        "\
later(a: &string, b: &string) -> &string {
    if a > b {
        return &a
    }
    return &b
}

main {
    x := \"apple\"
    y := \"pear\"
    echo(later(&x, &y))
    echo(later(&y, &x))
}
",
        "pear\npear\n",
    );
}

#[test]
fn a_copied_value_can_be_kept_from_a_returned_borrow() {
    assert_run(
        &with_lib(
            "\
main {
    mut nums := [5, 6]
    n: int := first_mut(&mut nums)
    echo(n + 1)
    echo(nums)
}
",
        ),
        "6\n[5, 6]\n",
    );
}

// ---------------------------------------------------------------- rejected

#[test]
fn a_function_cannot_return_a_borrow_of_its_own_local() {
    assert_static(
        "\
bad(a: &string) -> &string {
    s := \"local\"
    return &s
}

main {
    x := \"a\"
    echo(bad(&x))
}
",
        "SFR-E0036",
    );
    assert_static(
        &with_lib(
            "\
bad(a: &[string]) -> &string {
    mine := [\"local\"]
    return first(&mine)
}

main {
    echo(1)
}
",
        ),
        "SFR-E0036",
    );
}

#[test]
fn a_mutable_result_needs_a_mutable_parameter() {
    assert_static(
        "\
bad(xs: &[int]) -> &mut int {
    return &mut xs[0]
}

main {
    echo(1)
}
",
        "SFR-E0033",
    );
}

#[test]
fn a_returned_borrow_cannot_be_moved_or_stored() {
    assert_static(
        // `first` returns a `&string`, which is copied out since v0.68, so
        // the stored value here is a borrowed array.
        "row(xs: &[[string]]) -> &[string] {\n    return &xs[0]\n}\n\nmain {\n    words := [[\"a\"]]\n    copies := [row(&words)]\n    echo(copies)\n}\n",
        "SFR-E0034",
    );
}

#[test]
fn a_returned_mutable_borrow_is_exclusive_in_the_enclosing_call() {
    assert_static(
        &with_lib(
            "\
peek(a: &mut int, b: &[int]) -> int {
    return 0
}

main {
    mut xs := [1]
    peek(first_mut(&mut xs), &xs)
}
",
        ),
        "SFR-E0035",
    );
}

#[test]
fn returning_a_bare_borrowed_name_suggests_the_borrow() {
    let report = assert_static(
        "\
same(a: &string) -> &string {
    return a
}

main {
    echo(1)
}
",
        "SFR-E0008",
    );
    assert!(report.diagnostics[0]
        .suggested_fix
        .as_deref()
        .unwrap_or("")
        .contains("&a"));
}

#[test]
fn references_are_still_not_locals_or_array_elements() {
    assert_static("main {\n    x: [&int] := []\n    echo(1)\n}\n", "SFR-E0031");
    assert_static(
        "nums(a: &[int]) -> [&int] {\n    return []\n}\n\nmain {\n    echo(1)\n}\n",
        "SFR-E0031",
    );
}
