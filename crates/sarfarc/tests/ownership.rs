//! Move and clone rules from docs/memory-safety.md. Positive and negative.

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

#[test]
fn scalars_are_copied_when_passed_and_assigned() {
    assert_run(
        "\
take(n: int, flag: bool) -> int {
    return n
}

main {
    n := 3
    flag := true
    echo(take(n, flag))
    echo(n)
    echo(flag)
    m := n
    echo(n)
    echo(m)
}
",
        "3\n3\ntrue\n3\n3\n",
    );
}

#[test]
fn assignment_and_calls_move_arrays_and_copy_strings() {
    assert_run(
        "\
take(s: string) -> int {
    return 1
}

main {
    a := \"hi\"
    b := a
    echo(b)
    xs := [1, 2]
    ys := clone(xs)
    echo(take(\"ok\"))
    echo(ys)
}
",
        "hi\n1\n[1, 2]\n",
    );
    let moved = assert_static(
        "\
main {
    a := [\"hi\"]
    b := a
    echo(a)
}
",
        "SFR-E0028",
    );
    assert_eq!(
        moved.diagnostics[0].expected_type.as_deref(),
        Some("[string]")
    );
    assert_eq!(moved.diagnostics[0].actual_type.as_deref(), Some("moved"));
    assert!(moved.diagnostics[0]
        .suggested_fix
        .as_deref()
        .unwrap()
        .contains("clone"));
    // v0.68: a string is copied, so the same program with a string runs.
    assert_run(
        "\
main {
    a := \"hi\"
    b := a
    echo(a)
}
",
        "hi\n",
    );
    assert_static(
        "\
take(xs: [int]) -> int {
    return len([xs])
}

main {
    xs := [1, 2]
    echo(take(xs))
    echo(xs)
}
",
        "SFR-E0028",
    );
}

#[test]
fn return_and_array_elements_and_expression_statements_move() {
    assert_run(
        "\
give(s: string) -> string {
    return s
}

main {
    echo(give(\"ok\"))
}
",
        "ok\n",
    );
    assert_static(
        "\
give(s: [string]) -> [string] {
    t := s
    return s
}

main {
    echo(give([\"ok\"]))
}
",
        "SFR-E0028",
    );
    assert_static(
        "\
main {
    s := [1]
    xs := [s]
    echo(s)
}
",
        "SFR-E0028",
    );
    assert_static(
        "\
take(s: [int]) -> int {
    return len([s])
}

main {
    s := [1]
    take(s)
    echo(s)
}
",
        "SFR-E0028",
    );
}

#[test]
fn reads_do_not_move_strings_or_arrays() {
    assert_run(
        "\
main {
    s := \"SARFAR\"
    echo(s)
    echo(\"Hello {s}\")
    echo(s == \"SARFAR\")
    xs := [1, 2]
    echo(xs)
    echo(xs[0])
    echo(xs)
}
",
        "SARFAR\nHello SARFAR\ntrue\n[1, 2]\n1\n[1, 2]\n",
    );
}

#[test]
fn clone_deep_copies_and_later_mutation_does_not_alias() {
    assert_run(
        "\
main {
    mut a := [1]
    b := clone(a)
    a[0] = 9
    echo(b[0])
    echo(a[0])
    mut word := \"one\"
    other := clone(word)
    word = \"two\"
    echo(other)
    echo(word)
}
",
        "1\n9\none\ntwo\n",
    );
}

#[test]
fn mut_assignment_reinitializes_a_moved_binding() {
    assert_run(
        "\
take(s: string) -> string {
    return s
}

main {
    mut s := \"a\"
    s = s
    echo(s)
    s = take(s)
    echo(s)
    s = \"fresh\"
    echo(s)
}
",
        "a\na\nfresh\n",
    );
}

#[test]
fn if_merges_moved_and_live_as_moved() {
    assert_run(
        "\
main {
    s := \"keep\"
    if false {
        echo(s)
    } else {
        echo(s)
    }
    echo(s)
}
",
        "keep\nkeep\n",
    );
    assert_static(
        "\
take(s: [int]) -> int {
    return len([s])
}

main {
    s := [1]
    if true {
        take(s)
    }
    echo(s)
}
",
        "SFR-E0028",
    );
    assert_static(
        "\
take(s: [int]) -> int {
    return len([s])
}

main {
    s := [1]
    if true {
        take(s)
    } else {
        echo(s)
    }
    echo(s)
}
",
        "SFR-E0028",
    );
}

#[test]
fn indexing_a_stored_non_copy_element_needs_clone() {
    // v0.4: a read (echo, interpolation, comparison) copies the element. Only a
    // move out of a stored array still needs `clone`.
    let moved = assert_static(
        "\
main {
    words := [[\"a\"], [\"b\"]]
    first := words[0]
    echo(first)
}
",
        "SFR-E0029",
    );
    assert_eq!(
        moved.diagnostics[0].expected_type.as_deref(),
        Some("a copied type")
    );
    assert_eq!(
        moved.diagnostics[0].actual_type.as_deref(),
        Some("[string]")
    );
    assert!(moved.diagnostics[0]
        .suggested_fix
        .as_deref()
        .unwrap()
        .contains("clone"));
    assert_static(
        "\
main {
    grid := [[1, 2], [3]]
    row := grid[1]
    echo(row)
}
",
        "SFR-E0029",
    );
    // v0.68: a `string` element is copied out, like an `int`.
    assert_run(
        "\
main {
    words := [\"a\", \"b\"]
    first := words[0]
    echo(first)
    echo(words)
}
",
        "a\n[\"a\", \"b\"]\n",
    );
    assert_run(
        "\
main {
    words := [\"a\", \"b\"]
    echo(words[0])
    grid := [[1, 2], [3]]
    echo(grid[1][0])
    echo(grid)
}
",
        "a\n3\n[[1, 2], [3]]\n",
    );
    assert_run(
        "\
main {
    words := [\"a\", \"b\"]
    echo(clone(words[0]))
    grid := [[1, 2], [3]]
    echo(clone(grid[1])[0])
    echo([\"a\"][0])
    echo([[1, 2]][0][1])
}
",
        "a\n3\na\n2\n",
    );
}

#[test]
fn for_consumes_the_array() {
    assert_run(
        "\
main {
    nums := [2, 4]
    view := clone(nums)
    for x in view {
        echo(x)
    }
    echo(nums)
}
",
        "2\n4\n[2, 4]\n",
    );
    assert_static(
        "\
main {
    nums := [2, 4]
    for x in nums {
        echo(x)
    }
    echo(nums)
}
",
        "SFR-E0028",
    );
}

#[test]
fn moving_an_outer_value_inside_a_loop_is_rejected() {
    let report = assert_static(
        "\
take(s: [string]) -> int {
    return len([s])
}

main {
    s := [\"a\"]
    repeat 1 {
        take(s)
    }
}
",
        "SFR-E0030",
    );
    assert_eq!(
        report.diagnostics[0].expected_type.as_deref(),
        Some("[string]")
    );
    assert_eq!(
        report.diagnostics[0].actual_type.as_deref(),
        Some("moved inside a loop")
    );
    assert_static(
        "\
take(xs: [int]) -> int {
    return len([xs])
}

main {
    xs := [1]
    for n in [1] {
        take(xs)
        echo(n)
    }
}
",
        "SFR-E0030",
    );
    assert_run(
        "\
take(s: [string]) -> int {
    return len([s])
}

main {
    mut n := 0
    repeat 2 {
        s := [\"a\"]
        take(s)
        n = n + 1
    }
    echo(n)
    mut word := \"z\"
    repeat 2 {
        echo(word)
        word = \"y\"
    }
    echo(word)
}
",
        "2\nz\ny\ny\n",
    );
}

#[test]
fn loop_variable_can_be_moved_each_iteration() {
    assert_run(
        "\
take(s: string) -> int {
    return 1
}

main {
    for s in [\"a\", \"b\"] {
        echo(take(s))
    }
}
",
        "1\n1\n",
    );
}

#[test]
fn arguments_move_left_to_right() {
    assert_static(
        "\
pair(a: [string], b: [string]) -> int {
    return len([a]) + len([b]) - 1
}

main {
    s := [\"a\"]
    echo(pair(s, s))
}
",
        "SFR-E0028",
    );
    assert_run(
        "\
pair(a: [string], b: [string]) -> int {
    return len([a]) + len([b]) - 1
}

main {
    s := [\"a\"]
    echo(pair(clone(s), s))
}
",
        "1\n",
    );
}

#[test]
fn short_circuit_still_counts_as_a_move() {
    assert_static(
        "\
moved(s: [string]) -> bool {
    return len([s]) == 1
}

main {
    s := [\"a\"]
    echo(false && moved(s))
    echo(s)
}
",
        "SFR-E0028",
    );
}

#[test]
fn index_assignment_does_not_move_the_array() {
    assert_run(
        "\
main {
    mut xs := [1, 2]
    xs[1] = xs[0]
    echo(xs)
}
",
        "[1, 1]\n",
    );
}

#[test]
fn clone_formats_as_a_call() {
    let src = "main {\n    s := \"a\"\n    echo(clone(s))\n}\n";
    let formatted = sarfarc::format_source("test.sfr", src).unwrap();
    assert_eq!(formatted, src);
    assert_eq!(
        sarfarc::format_source("test.sfr", &formatted).unwrap(),
        formatted
    );
}
