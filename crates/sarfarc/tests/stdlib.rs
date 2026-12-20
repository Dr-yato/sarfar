//! v0.10: push, pop, contains, slice. Mutating built-ins take `&mut`, so the
//! borrow rules apply to them like to any other call.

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
fn push_appends_and_returns_the_new_length() {
    assert_run(
        "\
main {
    mut xs: [int] := []
    echo(push(&mut xs, 3))
    push(&mut xs, 4)
    echo(xs)
    mut words := [\"a\"]
    w := \"b\"
    push(&mut words, w)
    echo(words)
}
",
        "1\n[3, 4]\n[\"a\", \"b\"]\n",
    );
}

#[test]
fn pop_removes_and_returns_the_last_element() {
    assert_run(
        "\
main {
    mut xs := [1, 2, 3]
    echo(pop(&mut xs))
    last := pop(&mut xs)
    echo(last)
    echo(xs)
    mut words := [\"x\", \"y\"]
    w := pop(&mut words)
    echo(w)
}
",
        "3\n2\n[1]\ny\n",
    );
}

#[test]
fn push_and_pop_work_through_borrows() {
    assert_run(
        "\
fill(xs: &mut [int], n: int) -> int {
    mut i := 0
    repeat n {
        push(&mut xs, i)
        i = i + 1
    }
    return len(xs)
}

main {
    mut xs: [int] := []
    echo(fill(&mut xs, 3))
    mut grid := [[1], [2]]
    push(&mut grid[1], 9)
    echo(grid)
    echo(xs)
}
",
        "3\n[[1], [2, 9]]\n[0, 1, 2]\n",
    );
}

#[test]
fn contains_and_slice_read_without_moving() {
    assert_run(
        "\
main {
    words := [\"red\", \"green\", \"blue\"]
    echo(contains(words, \"green\"))
    echo(contains(words, \"pink\"))
    echo(slice(words, 1, 3))
    echo(slice(\"héllo\", 1, 4))
    echo(slice([1, 2], 2, 2))
    repeat 2 {
        echo(contains(words, \"red\"))
    }
    echo(words)
}
",
        "true\nfalse\n[\"green\", \"blue\"]\néll\n[]\ntrue\ntrue\n[\"red\", \"green\", \"blue\"]\n",
    );
}

#[test]
fn a_function_with_a_builtin_name_is_refused() {
    // Until v0.73 a function of the program took a built-in's name. Since
    // v0.74 those names are reserved for the built-ins (SFR-E0007), so that a
    // contract clause that calls one means the built-in whatever the program
    // declares; the fix names the built-in and a free name.
    for (source, names) in [(
        "push(a: int, b: int) -> int {\n    return a + b\n}\n\nmain {\n    echo(push(1, 2))\n}\n",
        &[("push", "a built-in function")][..],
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

// ---------------------------------------------------------------- rejected

#[test]
fn mutating_builtins_need_a_mutable_borrow() {
    let report = assert_static(
        "main {\n    mut xs := [1]\n    push(xs, 2)\n}\n",
        "SFR-E0008",
    );
    assert!(report.diagnostics[0]
        .suggested_fix
        .as_deref()
        .unwrap_or("")
        .contains("&mut xs"));
    assert_static(
        "main {\n    xs := [1]\n    push(&mut xs, 2)\n}\n",
        "SFR-E0033",
    );
    assert_static(
        "main {\n    mut xs := [1]\n    echo(pop(&xs))\n}\n",
        "SFR-E0008",
    );
}

#[test]
fn builtin_arguments_are_type_checked() {
    assert_static(
        "main {\n    mut xs := [1]\n    push(&mut xs, \"a\")\n}\n",
        "SFR-E0008",
    );
    assert_static("main {\n    echo(contains([1], \"a\"))\n}\n", "SFR-E0008");
    assert_static("main {\n    echo(slice(5, 0, 1))\n}\n", "SFR-E0008");
    assert_static("main {\n    echo(slice([1], \"0\", 1))\n}\n", "SFR-E0008");
    assert_static(
        "main {\n    mut xs := [1]\n    pop(&mut xs, 1)\n}\n",
        "SFR-E0009",
    );
}

#[test]
fn push_follows_the_borrow_rules() {
    // A second `&mut` loan in the pushed value. (Reading `xs[0]` there is
    // fine since v0.72: it is copied before `push` runs.)
    assert_static(
        "main {\n    mut xs := [1]\n    push(&mut xs, pop(&mut xs))\n}\n",
        "SFR-E0035",
    );
    assert_run(
        "main {\n    mut xs := [1]\n    push(&mut xs, xs[0])\n    echo(xs)\n}\n",
        "[1, 1]\n",
    );
    assert_static(
        "main {\n    mut xs := [1]\n    for x in &xs {\n        push(&mut xs, x)\n    }\n}\n",
        "SFR-E0035",
    );
    assert_static(
        "main {\n    mut xs := [1]\n    r := &xs\n    push(&mut xs, 2)\n    echo(r)\n}\n",
        "SFR-E0035",
    );
    assert_static(
        "main {\n    mut rows := [[\"a\"]]\n    w := [\"b\"]\n    push(&mut rows, w)\n    echo(w)\n}\n",
        "SFR-E0028",
    );
}

#[test]
fn pop_of_an_empty_array_and_bad_slices_are_runtime_errors() {
    for (src, id) in [
        (
            "main {\n    mut xs: [int] := []\n    echo(\"go\")\n    pop(&mut xs)\n}\n",
            "SFR-E0037",
        ),
        (
            "main {\n    echo(\"go\")\n    echo(slice([1, 2], 1, 5))\n}\n",
            "SFR-E0021",
        ),
        (
            "main {\n    echo(\"go\")\n    echo(slice(\"ab\", 2, 1))\n}\n",
            "SFR-E0021",
        ),
    ] {
        assert!(check_source("test.sfr", src).ok, "{src}");
        let report = run_source("test.sfr", src);
        assert_eq!(report.stdout, "go\n");
        assert_eq!(report.diagnostics[0].id, id, "{src}");
    }
}
