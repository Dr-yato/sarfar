//! v0.8: `len(x)` and nested index assignment `name[i][j] = value`.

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

// ---------------------------------------------------------------- len

#[test]
fn len_counts_array_elements_and_string_scalars() {
    assert_run(
        "\
main {
    echo(len([1, 2, 3]))
    echo(len(\"héllo\"))
    empty: [int] := []
    echo(len(empty))
    echo(len([[1], [2, 3]]))
}
",
        "3\n5\n0\n2\n",
    );
}

#[test]
fn len_reads_and_does_not_move() {
    assert_run(
        "\
tally(xs: &[string]) -> int {
    return len(xs)
}

main {
    words := [\"a\", \"b\"]
    echo(len(words))
    repeat len(words) {
        echo(len(words[0]))
    }
    echo(tally(&words))
    echo(words)
}
",
        "2\n1\n1\n2\n[\"a\", \"b\"]\n",
    );
}

#[test]
fn a_function_named_len_is_refused() {
    // Until v0.73 a function of the program took a built-in's name. Since
    // v0.74 those names are reserved for the built-ins (SFR-E0007), so that a
    // contract clause that calls one means the built-in whatever the program
    // declares; the fix names the built-in and a free name.
    for (source, names) in [(
        "len(n: int) -> int {\n    return 42\n}\n\nmain {\n    echo(len(1))\n}\n",
        &[("len", "a built-in function")][..],
    )] {
        let diags = sarfarc::check_source("test.sfr", source).diagnostics;
        let found: Vec<(&str, String)> = diags
            .iter()
            .map(|d| (d.id.as_str(), d.message.clone()))
            .collect();
        let wanted: Vec<(&str, String)> = names
            .iter()
            .map(|(name, what)| {
                (
                    "SFR-E0007",
                    format!(
                        "`{name}` is {what}, and a program cannot declare a function of that name"
                    ),
                )
            })
            .collect();
        assert_eq!(found, wanted, "{source}");
        for (d, (name, _)) in diags.iter().zip(names) {
            let fix = d.suggested_fix.as_deref().unwrap_or_default();
            assert!(fix.contains(&format!("`{name}_of`")), "{fix}");
        }
        let ran = sarfarc::run_source("test.sfr", source);
        assert!(!ran.ok);
        assert_eq!(ran.stdout, "");
    }
}

#[test]
fn len_needs_one_array_or_string() {
    let report = assert_static("main {\n    echo(len(5))\n}\n", "SFR-E0008");
    // A range has a length too since v0.58.
    assert_eq!(
        report.diagnostics[0].expected_type.as_deref(),
        Some("array, string, or range")
    );
    assert_static("main {\n    echo(len([1], [2]))\n}\n", "SFR-E0009");
}

// ---------------------------------------------------------------- nested assignment

#[test]
fn nested_index_assignment_writes_inner_elements() {
    assert_run(
        "\
main {
    mut grid := [[1, 2], [3, 4]]
    grid[1][0] = 9
    i := 0
    grid[i][len(grid[0]) - 1] = 7
    mut cube := [[[0, 0]], [[0, 0]]]
    cube[1][0][1] = 5
    echo(grid)
    echo(cube)
}
",
        "[[1, 7], [9, 4]]\n[[[0, 0]], [[0, 5]]]\n",
    );
}

#[test]
fn nested_index_assignment_through_borrows() {
    assert_run(
        "\
set(g: &mut [[int]]) -> int {
    g[0][1] = 5
    return 0
}

main {
    mut grid := [[1, 2], [3, 4]]
    set(&mut grid)
    for row in &mut grid {
        row[0] = 0
    }
    {
        view := &mut grid
        view[1][1] = 8
    }
    echo(grid)
}
",
        "[[0, 5], [0, 8]]\n",
    );
}

#[test]
fn nested_index_assignment_checks_bounds_at_run_time() {
    let src = "main {\n    mut grid := [[1]]\n    echo(\"ok\")\n    grid[0][3] = 2\n}\n";
    assert!(check_source("test.sfr", src).ok);
    let report = run_source("test.sfr", src);
    assert_eq!(report.stdout, "ok\n");
    assert_eq!(report.diagnostics[0].id, "SFR-E0021");
}

#[test]
fn nested_index_assignment_keeps_the_existing_rules() {
    assert_static(
        "main {\n    grid := [[1]]\n    grid[0][0] = 2\n}\n",
        "SFR-E0012",
    );
    assert_static(
        "main {\n    mut grid := [[1]]\n    grid[0][0] = \"x\"\n}\n",
        "SFR-E0008",
    );
    assert_static(
        "main {\n    mut xs := [1]\n    xs[0][0] = 2\n}\n",
        "SFR-E0011",
    );
    assert_static(
        "main {\n    mut grid := [[1]]\n    for r in &grid {\n        grid[0][0] = 2\n    }\n}\n",
        "SFR-E0035",
    );
    assert_static(
        "drop(g: [[int]]) -> int {\n    return len([g]) - 1\n}\n\nmain {\n    mut grid := [[1]]\n    grid[drop(grid)][0] = 2\n}\n",
        "SFR-E0028",
    );
}

#[test]
fn formatter_keeps_nested_assignment_and_len() {
    let src = "main {\n    mut grid := [[1, 2]]\n    grid[0][len(grid) - 1] = 9\n}\n";
    assert_eq!(format_source("test.sfr", src).expect("formats"), src);
}
