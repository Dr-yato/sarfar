//! v0.7: borrows stored in locals for the rest of their block.
//! Design: docs/design/v0.7-local-borrows.md. Rules: docs/memory-safety.md.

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

// ---------------------------------------------------------------- allowed

#[test]
fn a_mutable_borrow_local_writes_its_element_several_times() {
    assert_run(
        "\
main {
    mut grid := [[1, 2], [3, 4]]
    {
        cell := &mut grid[1][0]
        cell = cell * 10
        cell = cell + 1
        echo(cell)
    }
    echo(grid)
}
",
        "31\n[[1, 2], [31, 4]]\n",
    );
}

#[test]
fn a_shared_borrow_local_sits_next_to_reads_of_the_owner() {
    assert_run(
        "\
main {
    words := [\"a\", \"b\"]
    w := &words[1]
    echo(w)
    echo(words[0])
    echo(\"{w}{w}\")
    echo(words)
}
",
        "b\na\nbb\n[\"a\", \"b\"]\n",
    );
}

#[test]
fn a_borrow_local_can_be_iterated_and_lent_on() {
    assert_run(
        "\
show(s: &string) -> string {
    return \"<{s}>\"
}

main {
    mut nums := [1, 2, 3]
    view := &mut nums
    for x in &mut view {
        x = x + 1
    }
    for x in &view {
        echo(x)
    }
    names := [\"n\"]
    first := &names[0]
    echo(show(&first))
}
",
        "2\n3\n4\n<n>\n",
    );
}

#[test]
fn a_borrow_local_in_a_loop_body_ends_each_iteration() {
    assert_run(
        "\
main {
    mut xs := [1, 2]
    repeat 2 {
        slot := &mut xs[0]
        slot = slot + 10
    }
    xs[1] = 0
    echo(xs)
}
",
        "[21, 0]\n",
    );
}

#[test]
fn a_borrow_local_can_hold_a_returned_borrow() {
    assert_run(
        "\
first(xs: &[string]) -> &string {
    return &xs[0]
}

slot(xs: &mut [int], i: int) -> &mut int {
    return &mut xs[i]
}

main {
    words := [\"hi\"]
    f := first(&words)
    echo(\"{f}!\")
    mut nums := [0, 0]
    {
        s := slot(&mut nums, 1)
        s = 7
    }
    echo(nums)
}
",
        "hi!\n[0, 7]\n",
    );
}

#[test]
fn the_owner_is_free_again_after_the_block() {
    assert_run(
        "\
main {
    mut xs := [1]
    {
        r := &mut xs[0]
        r = 5
    }
    xs[0] = xs[0] + 1
    echo(xs)
}
",
        "[6]\n",
    );
}

// ---------------------------------------------------------------- rejected

#[test]
fn a_shared_borrow_local_freezes_the_owner() {
    assert_static(
        "main {\n    mut xs := [1]\n    r := &xs\n    xs[0] = 2\n    echo(r)\n}\n",
        "SFR-E0035",
    );
    assert_static(
        "main {\n    mut xs := [1]\n    r := &xs\n    xs = [3]\n    echo(r)\n}\n",
        "SFR-E0035",
    );
}

#[test]
fn a_mutable_borrow_local_hides_the_owner() {
    assert_static(
        "main {\n    mut xs := [1]\n    r := &mut xs[0]\n    echo(xs)\n    r = 2\n}\n",
        "SFR-E0035",
    );
}

#[test]
fn the_owner_cannot_be_moved_while_lent_to_a_local() {
    assert_static(
        "\
take(s: [string]) -> [string] {
    return s
}

main {
    s := [\"x\"]
    r := &s
    echo(take(s))
    echo(r)
}
",
        "SFR-E0035",
    );
}

#[test]
fn a_borrow_local_cannot_escape() {
    assert_static(
        "\
bad(xs: &[int]) -> &int {
    r := &xs[0]
    return r
}

main {
    echo(1)
}
",
        "SFR-E0008",
    );
    assert_static(
        "main {\n    s := [\"x\"]\n    r := &s\n    keep := [r]\n    echo(keep)\n}\n",
        "SFR-E0034",
    );
    assert_static(
        "main {\n    s := [\"x\"]\n    r := &s\n    t := r\n    echo(t)\n}\n",
        "SFR-E0034",
    );
}

#[test]
fn a_borrow_local_cannot_be_repointed() {
    assert_static(
        "main {\n    a := \"a\"\n    mut r := &a\n    echo(r)\n}\n",
        "SFR-E0031",
    );
}

#[test]
fn a_borrow_local_may_shadow_its_owner() {
    assert_run(
        "\
first(p: &mut [int]) -> int {
    {
        p := &mut p[0]
        p = 9
    }
    return p[0]
}

main {
    mut xs := [1, 2]
    {
        xs := &mut xs
        xs = [5]
    }
    echo(xs)
    mut ys := [1]
    echo(first(&mut ys))
}
",
        "[5]\n9\n",
    );
}
