//! v0.9: a borrow local's loan ends after the last statement of its block that
//! uses it (or anything borrowed from it), not at the end of the block.

use sarfarc::{check_source, render_human, run_source};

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
    assert!(!run_source("test.sfr", src).ok);
}

// ---------------------------------------------------------------- allowed

#[test]
fn the_owner_is_usable_after_the_last_use_of_a_mutable_loan() {
    assert_run(
        "\
main {
    mut xs := [1, 2]
    r := &mut xs[0]
    r = 5
    xs[1] = 7
    echo(xs)
}
",
        "[5, 7]\n",
    );
}

#[test]
fn the_owner_is_writable_after_the_last_use_of_a_shared_loan() {
    assert_run(
        "\
main {
    mut xs := [1]
    r := &xs
    echo(r)
    xs = [9]
    echo(xs)
}
",
        "[1]\n[9]\n",
    );
}

#[test]
fn a_loan_used_only_in_a_loop_ends_after_the_loop() {
    assert_run(
        "\
main {
    mut xs := [0, 0]
    r := &mut xs[0]
    repeat 3 {
        r = r + 1
    }
    xs[1] = 9
    echo(xs)
}
",
        "[3, 9]\n",
    );
}

#[test]
fn a_loan_used_in_one_branch_ends_after_the_if() {
    assert_run(
        "\
main {
    mut xs := [1]
    r := &mut xs[0]
    if true {
        r = 4
    }
    xs[0] = xs[0] * 10
    echo(xs)
}
",
        "[40]\n",
    );
}

#[test]
fn an_unused_loan_ends_at_once() {
    assert_run(
        "\
main {
    mut s := \"a\"
    r := &s
    s = \"b\"
    echo(s)
}
",
        "b\n",
    );
}

#[test]
fn a_returned_borrow_kept_in_a_local_ends_at_its_last_use() {
    assert_run(
        "\
first(xs: &[string]) -> &string {
    return &xs[0]
}

main {
    mut names := [\"ada\"]
    f := first(&names)
    echo(f)
    names = [\"bob\"]
    echo(names)
}
",
        "ada\n[\"bob\"]\n",
    );
}

// ---------------------------------------------------------------- rejected

#[test]
fn a_write_before_the_last_use_is_still_rejected() {
    assert_static(
        "main {\n    mut xs := [1]\n    r := &xs\n    xs = [9]\n    echo(r)\n}\n",
        "SFR-E0035",
    );
}

#[test]
fn a_mention_inside_the_loop_that_uses_the_loan_is_rejected() {
    assert_static(
        "\
main {
    mut xs := [0]
    r := &mut xs[0]
    repeat 2 {
        r = r + 1
        echo(xs)
    }
}
",
        "SFR-E0035",
    );
}

#[test]
fn a_loan_lives_while_something_borrowed_from_it_is_used() {
    assert_static(
        "\
main {
    mut xs := [1]
    r := &mut xs
    r2 := &mut r
    xs[0] = 2
    r2 = [3]
}
",
        "SFR-E0035",
    );
    assert_static(
        "\
main {
    mut xs := [1]
    r := &mut xs
    {
        inner := &mut r[0]
        xs = [5]
        inner = 2
    }
}
",
        "SFR-E0035",
    );
}

#[test]
fn a_loan_used_in_a_later_loop_iteration_covers_the_whole_loop() {
    assert_static(
        "\
main {
    mut xs := [0]
    repeat 2 {
        xs[0] = 1
    }
    r := &mut xs[0]
    repeat 2 {
        xs = [7]
        r = 2
    }
}
",
        "SFR-E0035",
    );
}
