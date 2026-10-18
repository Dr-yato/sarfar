//! Regressions found by adversarial review. Each program here once passed
//! `check` and then failed at run time, or was rejected although legal.

use sarfarc::{check_source, render_human, run_source};

fn assert_static(src: &str, id: &str) {
    let report = check_source("test.sfr", src);
    assert!(
        report.diagnostics.iter().any(|d| d.id == id),
        "expected {id} in {}",
        render_human(&report.diagnostics)
    );
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert!(
        executed.diagnostics.iter().all(|d| d.id != "SFR-E0025"),
        "internal error: {}",
        render_human(&executed.diagnostics)
    );
}

fn assert_run(src: &str, expected: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        report.ok,
        "expected success, got\n{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected);
}

const DROP: &str = "\
drop(a: [int]) -> int {
    return 0
}

drop_grid(g: [[int]]) -> int {
    return 0
}

show(n: &int) -> int {
    echo(n)
    return 0
}
";

// The checker used to look at the root before the index and value, while the
// interpreter evaluates the index and value first. A move of the root inside
// its own index or value then reached a moved slot at run time.

#[test]
fn moving_the_array_in_its_own_index_assignment_is_use_after_move() {
    for main in [
        "main {\n    mut xs := [1, 2]\n    xs[0] = drop(xs)\n}\n",
        "main {\n    mut xs := [1, 2]\n    xs[drop(xs)] = 5\n}\n",
        "main {\n    mut g := [[1]]\n    g[0] = [drop_grid(g)]\n}\n",
    ] {
        assert_static(&format!("{DROP}\n{main}"), "SFR-E0028");
    }
}

#[test]
fn moving_the_array_in_its_own_element_borrow_is_use_after_move() {
    for main in [
        "main {\n    xs := [1, 2]\n    show(&xs[drop(xs)])\n}\n",
        "main {\n    mut g := [[1, 2]]\n    for v in &mut g[drop_grid(g)] {\n        v = 3\n    }\n}\n",
    ] {
        assert_static(&format!("{DROP}\n{main}"), "SFR-E0028");
    }
}

#[test]
fn an_element_of_a_returned_borrow_can_be_read() {
    assert_run(
        "\
row(g: &[[int]], i: int) -> &[int] {
    return &g[i]
}

main {
    grid := [[1, 2], [3]]
    echo(row(&grid, 0)[1])
    echo(clone(row(&grid, 0)[1]))
    echo(grid)
}
",
        "2\n2\n[[1, 2], [3]]\n",
    );
}

#[test]
fn a_returned_borrow_can_be_discarded_by_a_call_statement() {
    assert_run(
        "\
first(xs: &[string]) -> &string {
    return &xs[0]
}

main {
    names := [\"a\"]
    first(&names)
    echo(names)
}
",
        "[\"a\"]\n",
    );
}
