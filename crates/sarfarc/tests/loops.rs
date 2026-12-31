//! v0.11: `while`, `break`, and `continue`.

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
    assert!(!run_source("test.sfr", src).ok);
}

#[test]
fn while_runs_until_its_condition_is_false() {
    assert_run(
        "\
main {
    mut n := 0
    while n < 3 {
        echo(n)
        n = n + 1
    }
    while false {
        echo(\"never\")
    }
    echo(\"done\")
}
",
        "0\n1\n2\ndone\n",
    );
}

#[test]
fn break_and_continue_in_every_kind_of_loop() {
    assert_run(
        "\
main {
    mut i := 0
    while true {
        i = i + 1
        if i == 2 {
            continue
        }
        if i > 4 {
            break
        }
        echo(i)
    }
    for x in [10, 20, 30, 40] {
        if x == 20 {
            continue
        }
        if x == 40 {
            break
        }
        echo(x)
    }
    mut n := 0
    repeat 10 {
        n = n + 1
        if n == 3 {
            break
        }
    }
    echo(n)
}
",
        "1\n3\n4\n10\n30\n3\n",
    );
}

#[test]
fn break_leaves_only_the_innermost_loop() {
    assert_run(
        "\
main {
    for a in [1, 2] {
        for b in [1, 2, 3] {
            if b == 2 {
                break
            }
            echo(\"{a}{b}\")
        }
    }
}
",
        "11\n21\n",
    );
}

#[test]
fn break_out_of_nested_blocks_and_mutable_loops_cleans_up() {
    assert_run(
        "\
first_negative(xs: &[int]) -> int {
    mut found := 0
    for x in &xs {
        {
            if x < 0 {
                found = x
                break
            }
        }
    }
    return found
}

main {
    mut xs := [1, -2, 3, -4]
    echo(first_negative(&xs))
    for x in &mut xs {
        if x < 0 {
            x = 0
            continue
        }
        x = x * 10
    }
    echo(xs)
    mut stack := [1, 2, 3]
    while len(stack) > 0 {
        top := pop(&mut stack)
        if top == 2 {
            break
        }
        echo(top)
    }
    echo(stack)
}
",
        "-2\n[10, 0, 30, 0]\n3\n[1]\n",
    );
}

#[test]
fn a_function_can_return_from_inside_a_while_loop() {
    assert_run(
        "\
seek(xs: &[int], target: int) -> int {
    mut i := 0
    while i < len(xs) {
        if xs[i] == target {
            return i
        }
        i = i + 1
    }
    return -1
}

main {
    nums := [5, 6, 7]
    echo(seek(&nums, 6))
    echo(seek(&nums, 9))
}
",
        "1\n-1\n",
    );
}

#[test]
fn break_and_continue_outside_a_loop_are_rejected() {
    assert_static("main {\n    break\n}\n", "SFR-E0038");
    assert_static(
        "main {\n    if true {\n        continue\n    }\n}\n",
        "SFR-E0038",
    );
    assert_static(
        "helper() -> int {\n    break\n    return 0\n}\n\nmain {\n    echo(1)\n}\n",
        "SFR-E0038",
    );
}

#[test]
fn while_checks_its_condition_and_loop_rules() {
    assert_static(
        "main {\n    while 1 {\n        echo(1)\n    }\n}\n",
        "SFR-E0026",
    );
    assert_static(
        "main {\n    while true {\n        break\n        echo(1)\n    }\n}\n",
        "SFR-E0017",
    );
    assert_static(
        "\
take(s: [string]) -> bool {
    return len([s]) == 1
}

main {
    s := [\"x\"]
    while take(s) {
        break
    }
}
",
        "SFR-E0030",
    );
    assert_static(
        "main {\n    mut xs := [1]\n    for x in &xs {\n        while true {\n            xs[0] = 2\n            break\n        }\n    }\n}\n",
        "SFR-E0035",
    );
}

#[test]
fn formatter_keeps_while_break_and_continue() {
    let src = "\
main {
    mut n := 0
    while n < 3 {
        n = n + 1
        if n == 1 {
            continue
        }
        break
    }
}
";
    assert_eq!(format_source("test.sfr", src).expect("formats"), src);
}
