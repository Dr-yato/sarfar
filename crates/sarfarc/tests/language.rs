//! Behavior tests for every SARFAR v0.1 language feature.
//! These go through the public library API, not the CLI.

use sarfarc::{check_source, format_source, render_human, run_source, Report};

const HELLO: &str = "\
main {
    name := \"SARFAR\"
    number := 100

    echo(\"Hello from {name}\")
    echo(number + 50)
}
";

fn run(src: &str) -> Report {
    run_source("test.sfr", src)
}

fn check(src: &str) -> Report {
    check_source("test.sfr", src)
}

fn assert_run(src: &str, expected: &str) {
    let report = run(src);
    assert!(
        report.ok,
        "expected success, got\n{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected);
}

fn assert_static(src: &str, id: &str) -> Report {
    let report = check(src);
    assert!(!report.ok, "expected {id}");
    assert!(
        report.diagnostics.iter().any(|d| d.id == id),
        "expected {id} in {}",
        render_human(&report.diagnostics)
    );
    let executed = run(src);
    assert!(!executed.ok);
    assert_eq!(
        executed.stdout, "",
        "static errors must not start the program"
    );
    report
}

fn assert_runtime(src: &str, id: &str) -> Report {
    let checked = check(src);
    assert!(
        checked.ok,
        "runtime case should typecheck, got\n{}",
        render_human(&checked.diagnostics)
    );
    let report = run(src);
    assert!(!report.ok);
    assert!(
        report.diagnostics.iter().any(|d| d.id == id),
        "expected {id} in {}",
        render_human(&report.diagnostics)
    );
    report
}

#[test]
fn hello_program_prints_the_spec_output() {
    assert_run(HELLO, "Hello from SARFAR\n150\n");
}

#[test]
fn example_files_match_their_outputs() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let hello = std::fs::read_to_string(root.join("examples/hello.sfr")).unwrap();
    assert_eq!(hello, HELLO);
    assert_run(&hello, "Hello from SARFAR\n150\n");

    let variables = std::fs::read_to_string(root.join("examples/variables.sfr")).unwrap();
    assert_run(&variables, "SARFAR v1\n4\n14\ntrue\n");

    let flow = std::fs::read_to_string(root.join("examples/flow.sfr")).unwrap();
    assert_run(&flow, "sum is 150\n3\n2\n4\n6\n");

    let moves = std::fs::read_to_string(root.join("examples/moves.sfr")).unwrap();
    assert_run(&moves, "SARFAR\nSARFAR\nSARFAR\n2\n4\n6\n[2, 4, 6]\n");
}

#[test]
fn comments_and_blank_lines_are_ignored() {
    assert_run(
        "\
// header
main {
    // leading
    echo(1) // trailing

    echo(2)
}
",
        "1\n2\n",
    );
}

#[test]
fn newline_inside_parentheses_continues_the_expression() {
    assert_run(
        "\
main {
    echo(
        1 + 2
    )
}
",
        "3\n",
    );
}

#[test]
fn newline_outside_groups_separates_statements() {
    assert_static(
        "\
main {
    x := 1 +
    2
}
",
        "SFR-E0005",
    );
}

#[test]
fn two_statements_on_one_line_are_rejected() {
    assert_static("main { echo(1) echo(2) }\n", "SFR-E0005");
}

#[test]
fn immutable_binding_and_mutation_syntax() {
    assert_run(
        "\
main {
    mut count := 1
    count = count + 41
    echo(count)
}
",
        "42\n",
    );
    assert_static(
        "\
main {
    count := 1
    count = 2
}
",
        "SFR-E0012",
    );
}

#[test]
fn type_annotation_and_empty_array() {
    assert_run(
        "\
main {
    xs: [int] := []
    echo(xs)
    flag: bool := true
    echo(flag)
}
",
        "[]\ntrue\n",
    );
    let report = assert_static(
        "\
main {
    xs := []
}
",
        "SFR-E0018",
    );
    assert_eq!(
        report.diagnostics[0].expected_type.as_deref(),
        Some("[element]")
    );
    assert!(report.diagnostics[0].actual_type.is_none());
}

#[test]
fn arithmetic_precedence_parentheses_and_division() {
    assert_run(
        "\
main {
    echo(2 + 3 * 4)
    echo((2 + 3) * 4)
    echo(10 - 3 - 2)
    echo(20 / 4 / 2)
    echo(20 / (4 / 2))
    echo(10 % 3)
    echo(-5 + 2)
    echo(-(5 + 2))
    echo(-5 / 2)
    echo(-5 % 2)
}
",
        "14\n20\n5\n2\n10\n1\n-3\n-7\n-2\n-1\n",
    );
}

#[test]
fn comparisons_logical_ops_and_short_circuit() {
    assert_run(
        "\
main {
    echo(1 < 2 && 3 < 4)
    echo(1 > 2 || 3 < 4)
    echo(1 == 1)
    echo(1 != 2)
    echo(!false)
    echo(!(1 == 2))
    echo(\"a\" < \"b\")
    echo(\"a\" == \"a\")
    echo(true == false)
    echo([1, 2] == [1, 2])
    echo([1] != [2])
    echo(false && (1 / 0 == 0))
    echo(true || (1 / 0 == 0))
}
",
        "true\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\nfalse\ntrue\ntrue\nfalse\ntrue\n",
    );
    assert_runtime(
        "\
main {
    echo(true && (1 / 0 == 0))
}
",
        "SFR-E0019",
    );
    let mismatch = assert_static(
        "\
main {
    echo(1 == \"a\")
}
",
        "SFR-E0008",
    );
    assert_eq!(
        mismatch.diagnostics[0].expected_type.as_deref(),
        Some("int")
    );
    assert_eq!(
        mismatch.diagnostics[0].actual_type.as_deref(),
        Some("string")
    );
    assert_static(
        "\
main {
    echo(true < false)
}
",
        "SFR-E0008",
    );
    assert_static(
        "\
main {
    echo(!1)
}
",
        "SFR-E0008",
    );
}

#[test]
fn string_interpolation_escapes_and_unicode() {
    assert_run(
        "\
main {
    name := \"SARFAR\"
    echo(\"Hello {name}\")
    echo(\"value {1 + 2}\")
    echo(\"a\\nb\")
    echo(\"a\\{b}\")
    echo(\"say \\\"hi\\\"\")
    echo(\"héllo\")
}
",
        "Hello SARFAR\nvalue 3\na\nb\na{b}\nsay \"hi\"\nhéllo\n",
    );
}

#[test]
fn unicode_column_counts_scalars_not_bytes() {
    let report = assert_static(
        "\
main {
    x: int := \"é\"
}
",
        "SFR-E0008",
    );
    let diag = &report.diagnostics[0];
    let width = diag.span.end.column - diag.span.start.column;
    assert_eq!(width, 3, "span of \"é\" should be 3 columns, got {diag:?}");
}

#[test]
fn functions_forward_reference_recursion_and_discarded_calls() {
    assert_run(
        "\
main {
    echo(add(2, 3))
}

add(a: int, b: int) -> int {
    return a + b
}
",
        "5\n",
    );
    assert_run(
        "\
fact(n: int) -> int {
    if n <= 1 {
        return 1
    } else {
        return n * fact(n - 1)
    }
}

main {
    echo(fact(5))
}
",
        "120\n",
    );
    assert_run(
        "\
side(a: int) -> int {
    echo(a)
    return a + 1
}

main {
    side(1)
}
",
        "1\n",
    );
    assert_static(
        "\
add(a: int) -> int {
    a = 2
    return a
}

main {
    echo(add(1))
}
",
        "SFR-E0012",
    );
    assert_static(
        "\
add(a: int, b: int) -> int {
    return a + b
}

main {
    echo(add(1))
}
",
        "SFR-E0009",
    );
    // A function is a value since v0.25; a generic one is not.
    assert_run(
        "\
add(a: int, b: int) -> int {
    return a + b
}

main {
    echo(add)
}
",
        "<fn add>\n",
    );
    assert_static(
        "\
same[T](a: T) -> T {
    return a
}

main {
    echo(same)
}
",
        "SFR-E0010",
    );
    let called = assert_static(
        "\
main {
    x := 1
    echo(x(1))
}
",
        "SFR-E0010",
    );
    assert_eq!(called.diagnostics[0].actual_type.as_deref(), Some("int"));
}

#[test]
fn if_else_repeat_and_for() {
    assert_run(
        "\
main {
    if 1 > 2 {
        echo(\"no\")
    } else if 2 > 1 {
        echo(\"yes\")
    } else {
        echo(\"nope\")
    }
    mut n := 0
    repeat 0 {
        n = 1
    }
    repeat 3 {
        n = n + 1
    }
    echo(n)
    nums := [10, 20]
    for x in nums {
        echo(x)
    }
}
",
        "yes\n3\n10\n20\n",
    );
    let report = assert_runtime(
        "\
main {
    repeat -1 {
        echo(\"nope\")
    }
}
",
        "SFR-E0022",
    );
    assert_eq!(report.stdout, "");
}

#[test]
fn arrays_move_on_for_and_indexes_are_checked() {
    assert_run(
        "\
main {
    mut xs := [1, 2]
    xs[0] = 9
    echo(xs[0])
    echo(xs)
    echo([[1, 2]][0][1])
    echo([\"a\", \"b\"])
    mut ys := [1, 2, 3]
    view := clone(ys)
    for x in view {
        ys[0] = 9
        echo(x)
    }
}
",
        "9\n[9, 2]\n2\n[\"a\", \"b\"]\n1\n2\n3\n",
    );
    assert_runtime(
        "\
main {
    xs := [1, 2]
    echo(xs[2])
}
",
        "SFR-E0021",
    );
    assert_runtime(
        "\
main {
    xs := [1, 2]
    echo(xs[-1])
}
",
        "SFR-E0021",
    );
    assert_static(
        "\
main {
    xs := [1]
    xs[0] = 2
}
",
        "SFR-E0012",
    );
    assert_static(
        "\
main {
    echo(1[0])
}
",
        "SFR-E0011",
    );
    assert_static(
        "\
main {
    for x in 1 {
        echo(x)
    }
}
",
        "SFR-E0011",
    );
    assert_static(
        "\
main {
    xs := [1, 2]
    echo(xs[\"a\"])
}
",
        "SFR-E0008",
    );
    assert_static(
        "\
main {
    [[1]][0][0] = 2
}
",
        "SFR-E0005",
    );
}

#[test]
fn scopes_shadow_and_update_outer_mut_bindings() {
    assert_run(
        "\
main {
    x := 1
    if true {
        x := 2
        echo(x)
    }
    echo(x)
    mut y := 1
    if true {
        y = 2
    }
    echo(y)
}
",
        "2\n1\n2\n",
    );
    assert_static(
        "\
main {
    x := 1
    x := 2
}
",
        "SFR-E0007",
    );
}

#[test]
fn checked_arithmetic_does_not_wrap_or_panic() {
    assert_run(
        "main {\n    echo(-9223372036854775808)\n}\n",
        "-9223372036854775808\n",
    );
    assert_runtime(
        "main {\n    echo(9223372036854775807 + 1)\n}\n",
        "SFR-E0020",
    );
    assert_runtime(
        "main {\n    echo(-9223372036854775808 - 1)\n}\n",
        "SFR-E0020",
    );
    assert_runtime(
        "main {\n    echo(9223372036854775807 * 2)\n}\n",
        "SFR-E0020",
    );
    assert_runtime(
        "main {\n    n := -9223372036854775808\n    echo(n / -1)\n}\n",
        "SFR-E0020",
    );
    assert_runtime(
        "main {\n    n := -9223372036854775808\n    echo(n % -1)\n}\n",
        "SFR-E0020",
    );
    assert_runtime(
        "main {\n    n := -9223372036854775808\n    echo(-n)\n}\n",
        "SFR-E0020",
    );
    assert_runtime("main {\n    echo(1 / 0)\n}\n", "SFR-E0019");
    assert_runtime("main {\n    echo(1 % 0)\n}\n", "SFR-E0019");
    let partial = assert_runtime(
        "\
main {
    echo(\"before\")
    echo(1 / 0)
}
",
        "SFR-E0019",
    );
    assert_eq!(partial.stdout, "before\n");
}

#[test]
fn recursion_limit_is_a_diagnostic() {
    assert_runtime(
        "\
loop(n: int) -> int {
    return loop(n)
}

main {
    echo(loop(1))
}
",
        "SFR-E0023",
    );
}

#[test]
fn structure_diagnostics() {
    assert_static("add(a: int) -> int {\n    return a\n}\n", "SFR-E0013");
    assert_static(
        "\
main { echo(1) }
main { echo(2) }
",
        "SFR-E0014",
    );
    assert_static(
        "\
add() -> int {
    echo(1)
}

main { echo(0) }
",
        "SFR-E0015",
    );
    assert_static(
        "\
main {
    return 1
}
",
        "SFR-E0016",
    );
    assert_static(
        "\
add() -> int {
    return 1
    echo(2)
}

main { echo(add()) }
",
        "SFR-E0017",
    );
    assert_static(
        "\
main {
    echo(nope)
}
",
        "SFR-E0006",
    );
}

#[test]
fn lex_errors_stop_before_execution() {
    assert_static("main { $ }\n", "SFR-E0001");
    assert_static("main { echo(\"hi) }\n", "SFR-E0002");
    assert_static("main { echo(\"\\q\") }\n", "SFR-E0003");
    assert_static(
        &format!("main {{ echo({}) }}\n", "9".repeat(50)),
        "SFR-E0004",
    );
    assert_static("main { echo(9223372036854775808) }\n", "SFR-E0004");
}

#[test]
fn json_diagnostic_shape_and_round_trip() {
    let src = "main {\n    echo(nope)\n}\n";
    let report = check(src);
    let value = serde_json::to_value(&report).unwrap();
    assert_eq!(value["ok"], false);
    assert_eq!(value["stdout"], "");
    let diag = &value["diagnostics"][0];
    assert_eq!(diag["id"], "SFR-E0006");
    assert_eq!(diag["severity"], "error");
    assert_eq!(diag["category"], "name");
    assert_eq!(diag["file"], "test.sfr");
    assert_eq!(diag["span"]["start"]["line"], 2);
    assert_eq!(diag["span"]["start"]["column"], 10);
    assert_eq!(diag["span"]["end"]["column"], 14);
    assert_eq!(diag["snippet"], "    echo(nope)");
    assert!(diag["expected_type"].is_null());
    assert!(diag["actual_type"].is_null());
    assert!(diag["suggested_fix"].as_str().unwrap().contains("nope"));
    assert_eq!(diag["docs"], "docs/diagnostics.md#sfr-e0006");
    let back: Report = serde_json::from_value(value).unwrap();
    assert_eq!(back, report);

    let typed = check("main {\n    echo(1 + \"a\")\n}\n");
    let typed_json = serde_json::to_value(&typed).unwrap();
    let typed_diag = &typed_json["diagnostics"][0];
    assert_eq!(typed_diag["id"], "SFR-E0008");
    assert_eq!(typed_diag["expected_type"], "int");
    assert_eq!(typed_diag["actual_type"], "string");
    let rendered = render_human(&report.diagnostics);
    assert!(rendered.contains("error[SFR-E0006]"));
    assert!(rendered.contains("^^^^"));
}

#[test]
fn formatter_is_canonical_and_idempotent() {
    let canonical = "\
main {
    name := \"SARFAR\"
    echo(\"Hello {name}\")
}
";
    let formatted = format_source("t.sfr", canonical).unwrap();
    assert_eq!(formatted, canonical);
    assert_eq!(format_source("t.sfr", &formatted).unwrap(), formatted);

    let messy = "\
// comment

main {

    name := \"SARFAR\"

    echo( \"Hello { name }\" )
}
";
    let once = format_source("t.sfr", messy).unwrap();
    let twice = format_source("t.sfr", &once).unwrap();
    assert_eq!(once, twice);
    assert!(once.contains("// comment"), "{once}");
    assert!(once.contains("\n\nmain {"), "{once}");
    assert!(!once.contains("\n\n\n"), "{once}");
    assert_run(&once, "Hello SARFAR\n");
    assert_run(messy, "Hello SARFAR\n");

    let spaced = "\
main {
    echo(1)


    echo(2) // keep
}
";
    let spaced_once = format_source("t.sfr", spaced).unwrap();
    assert_eq!(format_source("t.sfr", &spaced_once).unwrap(), spaced_once);
    assert!(spaced_once.contains("echo(2) // keep"), "{spaced_once}");
    assert!(
        spaced_once.contains("echo(1)\n\n    echo(2)"),
        "{spaced_once}"
    );
    assert!(!spaced_once.contains("\n\n\n"), "{spaced_once}");

    let err = format_source("t.sfr", "main { echo(1) echo(2) }\n");
    assert!(err.is_err());
}

#[test]
fn deep_recursion_uses_the_heap_not_the_host_stack() {
    assert_run(
        "\
down(n: int) -> int {
    if n == 0 {
        return 0
    } else {
        return down(n - 1)
    }
}

main {
    echo(down(10000))
}
",
        "0\n",
    );
    assert_run(
        "\
steps(n: int) -> int {
    if n == 0 {
        return 0
    } else {
        got := steps(n - 1)
        return got + 1
    }
}

walk(n: int) -> int {
    if n == 0 {
        return 0
    } else {
        left := walk(n - 1)
        right := walk(0)
        return left + right
    }
}

main {
    echo(steps(10000))
    echo(walk(10000))
}
",
        "10000\n0\n",
    );
}
