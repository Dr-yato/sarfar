//! v0.17: the prelude's `Option` and `Result`, the `?` operator,
//! `parse_int`, and `find`.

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
fn option_and_result_are_always_there() {
    assert_run(
        "\
main {
    a := Option.Some(value: 3)
    b: Option[int] := Option.None
    echo(a.is_some())
    echo(b.is_none())
    echo(b.unwrap_or(9))
    ok: Result[int, string] := Result.Ok(value: 1)
    bad: Result[int, string] := Result.Err(error: \"nope\")
    echo(ok.is_ok())
    echo(bad.is_err())
    echo(bad)
    echo(bad.unwrap_or(0))
    echo(ok.ok())
}
",
        "true\ntrue\n9\ntrue\ntrue\nResult.Err(error: \"nope\")\n0\nOption.Some(value: 1)\n",
    );
}

#[test]
fn parse_int_and_find() {
    assert_run(
        "\
main {
    echo(parse_int(\"42\"))
    echo(parse_int(\"-7\").unwrap_or(0))
    echo(parse_int(\" 5 \"))
    echo(parse_int(\"4x\"))
    echo(parse_int(\"99999999999999999999\").is_err())
    echo(find(\"sarfar\", \"far\"))
    echo(find(\"héllo\", \"llo\"))
    echo(find(\"sarfar\", \"zzz\"))
}
",
        "Result.Ok(value: 42)\n-7\nResult.Err(error: \"` 5 ` is not an integer\")\nResult.Err(error: \"`4x` is not an integer\")\ntrue\nOption.Some(value: 3)\nOption.Some(value: 2)\nOption.None\n",
    );
}

#[test]
fn question_mark_propagates_none_and_err() {
    assert_run(
        "\
sum_pair(a: string, b: string) -> Result[int, string] {
    x := parse_int(a)?
    y := parse_int(b)?
    return Result.Ok(value: x + y)
}

first_digit(s: string) -> Option[int] {
    i := find(s, \"7\")?
    return Option.Some(value: i)
}

main {
    echo(sum_pair(\"2\", \"3\"))
    echo(sum_pair(\"2\", \"x\"))
    echo(first_digit(\"a7\"))
    echo(first_digit(\"ab\"))
}
",
        "Result.Ok(value: 5)\nResult.Err(error: \"`x` is not an integer\")\nOption.Some(value: 1)\nOption.None\n",
    );
}

#[test]
fn question_mark_in_the_middle_of_an_expression() {
    // The early return leaves partial values on the operand stack; the
    // caller must not see them.
    assert_run(
        "\
add3(a: int, b: int, c: int) -> int {
    return a + b + c
}

total(xs: [string]) -> Result[int, string] {
    mut sum := 0
    for x in xs {
        sum = add3(sum, parse_int(x)?, 1)
    }
    return Result.Ok(value: sum)
}

main {
    echo(total([\"1\", \"2\"]))
    echo([10, add3(1, 2, 3), total([\"1\", \"bad\", \"3\"]).unwrap_or(-1)])
}
",
        "Result.Ok(value: 5)\n[10, 6, -1]\n",
    );
}

#[test]
fn question_mark_in_main_stops_with_the_error() {
    let src = "main {\n    echo(\"start\")\n    n := parse_int(\"x1\")?\n    echo(n)\n}\n";
    assert!(check_source("test.sfr", src).ok);
    let report = run_source("test.sfr", src);
    assert_eq!(report.stdout, "start\n");
    let diag = report
        .diagnostics
        .iter()
        .find(|d| d.id == "SFR-E0050")
        .unwrap_or_else(|| panic!("{}", render_human(&report.diagnostics)));
    assert!(
        diag.message.contains("`x1` is not an integer"),
        "{}",
        diag.message
    );
}

#[test]
fn question_mark_needs_a_matching_return_type() {
    assert_static(
        "f(s: string) -> int {\n    n := parse_int(s)?\n    return n\n}\nmain {\n}\n",
        "SFR-E0049",
    );
    assert_static(
        "f(s: string) -> Option[int] {\n    n := parse_int(s)?\n    return Option.Some(value: n)\n}\nmain {\n}\n",
        "SFR-E0049",
    );
    assert_static(
        "f(s: string) -> Result[int, int] {\n    n := parse_int(s)?\n    return Result.Ok(value: n)\n}\nmain {\n}\n",
        "SFR-E0049",
    );
    assert_static("main {\n    n := 3?\n}\n", "SFR-E0049");
}

#[test]
fn the_prelude_names_are_taken() {
    assert_static(
        "enum Option[T] {\n    Some(value: T),\n    None\n}\nmain {\n}\n",
        "SFR-E0007",
    );
    assert_static("struct Result {\n    x: int\n}\nmain {\n}\n", "SFR-E0007");
}

#[test]
fn formatter_keeps_question_marks_and_leaves_out_the_prelude() {
    let src = "f(s: string) -> Result[int, string] {\n    return Result.Ok(value: parse_int(s)? + 1)\n}\n\nmain {\n    echo(f(\"1\"))\n}\n";
    assert_eq!(format_source("test.sfr", src).unwrap(), src);
}

#[test]
fn reading_methods_accept_temporaries() {
    // `&self` methods may run on a temporary: it lives until the call ends.
    assert_run(
        "main {\n    echo(parse_int(\"1\").is_ok())\n    echo(find(\"ab\", \"z\").is_none())\n}\n",
        "true\ntrue\n",
    );
    // A method returning a borrow of `self` still needs a named receiver:
    // the borrow would outlive the temporary.
    assert_static(
        "struct B {\n    xs: [int]\n}\nimpl B {\n    first(self: &B) -> &int {\n        return &self.xs[0]\n    }\n}\nmain {\n    echo(B(xs: [1]).first())\n}\n",
        "SFR-E0032",
    );
    // So does a mutating method.
    assert_static(
        "struct B {\n    n: int\n}\nimpl B {\n    bump(self: &mut B) -> int {\n        self.n = self.n + 1\n        return self.n\n    }\n}\nmain {\n    echo(B(n: 1).bump())\n}\n",
        "SFR-E0032",
    );
}

#[test]
fn redeclaring_a_prelude_type_is_one_clear_error() {
    // Found in review: the duplicate replaced the prelude's `Option`, and the
    // prelude's own code then reported bogus errors.
    let src = "enum Option {\n    A\n}\nmain {\n    x := Option.Some(value: 1)\n}\n";
    let report = check_source("test.sfr", src);
    let ids: Vec<&str> = report.diagnostics.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["SFR-E0007"], "{}", render_human(&report.diagnostics));
    assert!(report.diagnostics[0].message.contains("prelude"));
}

#[test]
fn parse_int_accepts_what_an_int_literal_spells() {
    // Found in review: Rust's parser took a leading `+`, which SARFAR
    // literals do not have.
    assert_run(
        "main {\n    echo(parse_int(\"+5\").is_err())\n    echo(parse_int(\"-5\"))\n    echo(parse_int(\"\").is_err())\n}\n",
        "true\nResult.Ok(value: -5)\ntrue\n",
    );
}
