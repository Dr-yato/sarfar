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
    return len([a]) - 1
}

drop_grid(g: [[int]]) -> int {
    return len([g]) - 1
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

/// Deep nesting must give a diagnostic, never a crash. The limit is
/// `sarfarc::MAX_NESTING`; anything at or under it must still work.
mod nesting {
    use sarfarc::{check_source, render_human, run_source, MAX_NESTING};

    fn too_deep(src: &str) {
        let report = check_source("deep.sfr", src);
        assert!(
            report.diagnostics.iter().any(|d| d.id == "SFR-E0046"),
            "expected SFR-E0046, got {}",
            render_human(&report.diagnostics)
        );
        assert!(!run_source("deep.sfr", src).ok);
    }

    fn main_with(expr: &str) -> String {
        format!("main {{\n    echo({expr})\n}}\n")
    }

    #[test]
    fn nesting_up_to_the_limit_runs() {
        let n = MAX_NESTING as usize - 10;
        let parens = format!("{}1{}", "(".repeat(n), ")".repeat(n));
        let report = run_source("ok.sfr", &main_with(&parens));
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        assert_eq!(report.stdout, "1\n");
        let sum = vec!["1"; n].join(" + ");
        let report = run_source("ok.sfr", &main_with(&sum));
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        assert_eq!(report.stdout, format!("{n}\n"));
    }

    #[test]
    fn deep_expressions_are_rejected_not_crashed() {
        let n = 100_000;
        too_deep(&main_with(&format!("{}1{}", "(".repeat(n), ")".repeat(n))));
        too_deep(&main_with(&vec!["1"; n].join(" + ")));
        too_deep(&main_with(&format!("{}1", "-".repeat(n))));
        too_deep(&main_with(&format!(
            "[{}1{}]",
            "[".repeat(n),
            "]".repeat(n)
        )));
        too_deep(&format!(
            "main {{\n    xs := [1]\n    echo(xs{})\n}}\n",
            "[0]".repeat(n)
        ));
    }

    #[test]
    fn deep_blocks_are_rejected_not_crashed() {
        let n = 100_000;
        too_deep(&format!(
            "main {{\n{}echo(1)\n{}}}\n",
            "{\n".repeat(n),
            "}\n".repeat(n)
        ));
        let mut chain = String::from("main {\n    n := 1\n    if n == 0 {\n    }");
        for _ in 0..n {
            chain.push_str(" else if n == 0 {\n    }");
        }
        chain.push_str("\n}\n");
        too_deep(&chain);
    }

    #[test]
    fn deep_interpolation_is_rejected_not_crashed() {
        let n = 100_000;
        let src = main_with(&format!("{}1{}", "\"{".repeat(n), "}\"".repeat(n)));
        let report = check_source("deep.sfr", &src);
        assert!(!report.ok);
        assert!(
            report.diagnostics.iter().any(|d| d.id == "SFR-E0046"),
            "{}",
            render_human(&report.diagnostics)
        );
    }
}
