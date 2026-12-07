//! One test per type rule in docs/types.md. Positive and negative.

use sarfarc::{analyze_source, check_source, render_human, run_source, Report};

fn check(src: &str) -> Report {
    check_source("test.sfr", src)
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

fn assert_static(src: &str, id: &str) -> Report {
    let report = check(src);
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
fn every_expression_is_recorded_in_postorder() {
    let typed = analyze_source(
        "test.sfr",
        "\
main {
    n: int := 1
    echo(n + 2)
}
",
    )
    .unwrap();
    assert!(typed.diagnostics.is_empty(), "{:?}", typed.diagnostics);
    let names: Vec<String> = typed.expr_types.iter().map(|ty| ty.to_string()).collect();
    assert_eq!(names, vec!["int", "int", "int", "int"]);
}

#[test]
fn literals_have_int_bool_and_string_types() {
    assert_run(
        "\
main {
    echo(1)
    echo(true)
    echo(false)
    echo(\"hi\")
}
",
        "1\ntrue\nfalse\nhi\n",
    );
}

#[test]
fn local_without_annotation_takes_the_initializer_type() {
    assert_run(
        "\
main {
    name := \"SARFAR\"
    mut n := 1
    echo(name)
    echo(n + 1)
}
",
        "SARFAR\n2\n",
    );
}

#[test]
fn explicit_annotation_must_match_the_initializer() {
    assert_run(
        "\
main {
    flag: bool := true
    xs: [int] := []
    echo(flag)
    echo(xs)
}
",
        "true\n[]\n",
    );
    let wrong = assert_static(
        "\
main {
    s: string := 1
}
",
        "SFR-E0008",
    );
    assert_eq!(
        wrong.diagnostics[0].expected_type.as_deref(),
        Some("string")
    );
    assert_eq!(wrong.diagnostics[0].actual_type.as_deref(), Some("int"));
}

#[test]
fn function_signature_is_the_annotation_boundary() {
    assert_run(
        "\
identity(n: int) -> int {
    return n
}

main {
    echo(identity(3))
}
",
        "3\n",
    );
    let wrong = assert_static(
        "\
id(n: int) -> string {
    return n
}

main {
    echo(id(1))
}
",
        "SFR-E0008",
    );
    assert_eq!(
        wrong.diagnostics[0].expected_type.as_deref(),
        Some("string")
    );
    assert_eq!(wrong.diagnostics[0].actual_type.as_deref(), Some("int"));
}

#[test]
fn every_path_of_a_function_must_return() {
    assert_run(
        "\
f(n: int) -> int {
    if n > 0 {
        return n
    } else {
        return 0
    }
}

main {
    echo(f(2))
}
",
        "2\n",
    );
    assert_static(
        "\
f(n: int) -> int {
    if n > 0 {
        return n
    }
}

main {
    echo(f(1))
}
",
        "SFR-E0015",
    );
}

#[test]
fn name_has_the_binding_type_and_a_generic_function_is_not_a_value() {
    assert_run(
        "\
main {
    n := 4
    echo(n)
}
",
        "4\n",
    );
    // A function is a value of a `fn` type since v0.25; a generic one is not.
    assert_static(
        "\
first[T](a: T, b: T) -> T {
    return a
}

main {
    echo(first)
}
",
        "SFR-E0010",
    );
}

#[test]
fn unary_neg_requires_int() {
    assert_run("main {\n    echo(-3)\n}\n", "-3\n");
    assert_static("main {\n    echo(-true)\n}\n", "SFR-E0008");
}

#[test]
fn unary_not_requires_bool() {
    assert_run("main {\n    echo(!false)\n}\n", "true\n");
    assert_static("main {\n    echo(!1)\n}\n", "SFR-E0008");
}

#[test]
fn arithmetic_requires_int_operands() {
    assert_run("main {\n    echo(1 + 2 * 3)\n}\n", "7\n");
    let mismatch = assert_static(
        "\
main {
    echo(1 + \"a\")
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
    assert_eq!(mismatch.stdout, "");
}

#[test]
fn logical_and_or_require_bool_and_typecheck_both_sides() {
    assert_run(
        "\
main {
    echo(true && false)
    echo(false || true)
}
",
        "false\ntrue\n",
    );
    assert_static(
        "\
main {
    echo(true && 1)
}
",
        "SFR-E0008",
    );
    assert_static(
        "\
main {
    echo(1 || true)
}
",
        "SFR-E0008",
    );
}

#[test]
fn equality_requires_the_same_type() {
    assert_run(
        "\
main {
    echo(1 == 1)
    echo(\"a\" != \"b\")
    echo([1, 2] == [1, 2])
}
",
        "true\ntrue\ntrue\n",
    );
    let mismatch = assert_static("main {\n    echo(1 == \"a\")\n}\n", "SFR-E0008");
    assert_eq!(
        mismatch.diagnostics[0].expected_type.as_deref(),
        Some("int")
    );
    assert_eq!(
        mismatch.diagnostics[0].actual_type.as_deref(),
        Some("string")
    );
}

#[test]
fn ordered_comparison_is_int_or_string() {
    assert_run(
        "\
main {
    echo(1 < 2)
    echo(\"a\" < \"b\")
}
",
        "true\ntrue\n",
    );
    assert_static("main {\n    echo(true < false)\n}\n", "SFR-E0008");
    assert_static("main {\n    echo([1] < [2])\n}\n", "SFR-E0008");
}

#[test]
fn call_checks_arity_and_parameter_types() {
    assert_run(
        "\
add(a: int, b: int) -> int {
    return a + b
}

main {
    echo(add(2, 3))
}
",
        "5\n",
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
    assert_static(
        "\
add(a: int, b: int) -> int {
    return a + b
}

main {
    echo(add(1, \"a\"))
}
",
        "SFR-E0008",
    );
}

#[test]
fn index_requires_an_array_and_an_int_index() {
    assert_run(
        "\
main {
    echo([10, 20][1])
    echo([[1, 2], [3]][1][0])
}
",
        "20\n3\n",
    );
    assert_static("main {\n    echo(1[0])\n}\n", "SFR-E0011");
    let index = assert_static(
        "\
main {
    xs := [1]
    echo(xs[true])
}
",
        "SFR-E0008",
    );
    assert_eq!(index.diagnostics[0].expected_type.as_deref(), Some("int"));
    assert_eq!(index.diagnostics[0].actual_type.as_deref(), Some("bool"));
}

#[test]
fn array_elements_must_share_one_type() {
    assert_run("main {\n    echo([1, 2, 3])\n}\n", "[1, 2, 3]\n");
    let hetero = assert_static("main {\n    echo([1, \"a\"])\n}\n", "SFR-E0008");
    assert_eq!(hetero.diagnostics[0].expected_type.as_deref(), Some("int"));
    assert_eq!(hetero.diagnostics[0].actual_type.as_deref(), Some("string"));
}

#[test]
fn empty_array_needs_an_expected_element_type() {
    assert_run(
        "\
take(xs: [int]) -> int {
    return 1
}

main {
    xs: [int] := []
    echo(xs)
    echo(take([]))
}
",
        "[]\n1\n",
    );
    assert_static("main {\n    echo([])\n}\n", "SFR-E0018");
}

#[test]
fn if_condition_must_be_bool() {
    assert_run(
        "\
main {
    if true {
        echo(1)
    }
}
",
        "1\n",
    );
    let cond = assert_static(
        "\
main {
    if \"no\" {
        echo(1)
    }
}
",
        "SFR-E0026",
    );
    assert_eq!(cond.diagnostics[0].expected_type.as_deref(), Some("bool"));
    assert_eq!(cond.diagnostics[0].actual_type.as_deref(), Some("string"));
}

#[test]
fn repeat_count_must_be_int() {
    assert_run(
        "\
main {
    mut n := 0
    repeat 2 {
        n = n + 1
    }
    echo(n)
}
",
        "2\n",
    );
    let repeat = assert_static(
        "\
main {
    repeat \"n\" {
        echo(1)
    }
}
",
        "SFR-E0027",
    );
    assert_eq!(repeat.diagnostics[0].expected_type.as_deref(), Some("int"));
    assert_eq!(repeat.diagnostics[0].actual_type.as_deref(), Some("string"));
}

#[test]
fn for_requires_an_array() {
    assert_run(
        "\
main {
    for x in [2, 4] {
        echo(x)
    }
}
",
        "2\n4\n",
    );
    assert_static(
        "\
main {
    for x in \"abc\" {
        echo(x)
    }
}
",
        "SFR-E0011",
    );
}

#[test]
fn assignment_requires_mut_and_the_same_type() {
    assert_run(
        "\
main {
    mut n := 1
    n = 2
    echo(n)
}
",
        "2\n",
    );
    assert_static(
        "\
main {
    n := 1
    n = 2
}
",
        "SFR-E0012",
    );
    assert_static(
        "\
main {
    mut n := 1
    n = \"a\"
}
",
        "SFR-E0008",
    );
}

#[test]
fn index_assignment_requires_a_mut_array() {
    assert_run(
        "\
main {
    mut xs := [1, 2]
    xs[0] = 9
    echo(xs[0])
}
",
        "9\n",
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
    mut xs := [1]
    xs[0] = \"a\"
}
",
        "SFR-E0008",
    );
}

#[test]
fn echo_accepts_every_type() {
    assert_run(
        "\
main {
    echo(1)
    echo(true)
    echo(\"s\")
    echo([1])
}
",
        "1\ntrue\ns\n[1]\n",
    );
}

#[test]
fn interpolation_does_not_coerce_the_inner_expression() {
    assert_run("main {\n    echo(\"n {1}\")\n}\n", "n 1\n");
    assert_static(
        "\
main {
    echo(\"n {1 + \"a\"}\")
}
",
        "SFR-E0008",
    );
}

#[test]
fn clone_has_the_type_of_its_operand() {
    let typed = analyze_source("test.sfr", "main {\n    echo(clone(1))\n}\n").unwrap();
    assert!(typed.diagnostics.is_empty(), "{:?}", typed.diagnostics);
    let names: Vec<String> = typed.expr_types.iter().map(|ty| ty.to_string()).collect();
    assert_eq!(names, vec!["int", "int"]);
    assert_run("main {\n    echo(clone(1))\n}\n", "1\n");
}

#[test]
fn expression_statement_is_typechecked() {
    assert_run(
        "\
f() -> int {
    return 1
}

main {
    f()
    echo(2)
}
",
        "2\n",
    );
    assert_static(
        "\
f(n: int) -> int {
    return n
}

main {
    f()
}
",
        "SFR-E0009",
    );
}
