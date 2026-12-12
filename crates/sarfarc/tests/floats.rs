//! v0.26: `float`, a 64-bit binary floating-point number that is always
//! finite, with literals, checked arithmetic, conversions, and math
//! built-ins.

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
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert_eq!(executed.stdout, "");
}

/// Runs, prints `before`, then stops with `id`.
fn assert_runtime(src: &str, before: &str, id: &str) -> String {
    let report = run_source("test.sfr", src);
    assert!(
        !report.ok,
        "expected a runtime error, got {}",
        report.stdout
    );
    assert_eq!(report.stdout, before);
    assert_eq!(
        report.diagnostics[0].id,
        id,
        "{}",
        render_human(&report.diagnostics)
    );
    report.diagnostics[0].message.clone()
}

fn main_of(body: &str) -> String {
    let mut src = String::from("main {\n");
    for line in body.lines() {
        src.push_str("    ");
        src.push_str(line);
        src.push('\n');
    }
    src.push_str("}\n");
    src
}

// ---------------------------------------------------------------- literals and arithmetic

#[test]
fn float_literals_and_arithmetic() {
    assert_run(
        &main_of(
            "\
echo(1.5 + 2.25)
echo(10.0 / 4.0)
echo(2.0 * 3.0)
echo(-0.5)
echo(7.5 % 2.0)
echo(-7.5 % 2.0)
echo(1e3)
echo(2.5e-3)
echo(1.0 - 3.5)",
        ),
        "3.75\n2.5\n6.0\n-0.5\n1.5\n-1.5\n1000.0\n0.0025\n-2.5\n",
    );
}

#[test]
fn floats_print_so_they_read_back_as_the_same_float() {
    assert_run(
        &main_of(
            "\
echo(0.1 + 0.2)
echo(1.0)
echo(100.0)
echo(1e20)
echo(1.5e-7)
echo(123456.789)
x := 2.5
echo(\"x is {x}\")
echo(to_string(x) + \"!\")
echo([1.0, 2.5])",
        ),
        "0.30000000000000004\n1.0\n100.0\n1e20\n1.5e-7\n123456.789\nx is 2.5\n2.5!\n[1.0, 2.5]\n",
    );
}

#[test]
fn floats_compare_and_are_copied() {
    assert_run(
        &main_of(
            "\
a := 1.5
b := a
echo(a < 2.0)
echo(a >= 1.5)
echo(a == b)
echo(0.1 + 0.2 == 0.3)
echo(-0.0 == 0.0)
echo(a != 2.0)
echo(a)",
        ),
        "true\ntrue\ntrue\nfalse\ntrue\ntrue\n1.5\n",
    );
}

#[test]
fn floats_live_in_arrays_structs_maps_and_generics() {
    assert_run(
        "\
struct Point {
    x: float,
    y: float
}

first[T](xs: &[T]) -> T {
    return clone(xs[0])
}

dist2(p: &Point) -> float {
    return p.x * p.x + p.y * p.y
}

main {
    p := Point(x: 3.0, y: 4.0)
    echo(dist2(&p))
    echo(p)
    prices: Map[string, float] := {\"tea\": 2.5, \"cake\": 4.25}
    echo(prices.get(\"cake\").unwrap_or(0.0))
    xs := [0.5, 1.5]
    echo(first(&xs))
    mut ys := [3.5, -1.0, 2.0, 0.25]
    sort(&mut ys)
    echo(ys)
    assert_eq(dist2(&p), 25.0)
}
",
        "25.0\nPoint(x: 3.0, y: 4.0)\n4.25\n0.5\n[-1.0, 0.25, 2.0, 3.5]\n",
    );
}

#[test]
fn closures_and_the_prelude_work_with_floats() {
    assert_run(
        &main_of(
            "\
xs := [1.0, 2.0, 4.5]
total := fold(&xs, 0.0, fn(sum: float, x: float) -> float { sum + x })
echo(total / to_float(len(xs)))
echo(map(&xs, fn(x: float) -> float { x * 2.0 }))",
        ),
        "2.5\n[2.0, 4.0, 9.0]\n",
    );
}

// ---------------------------------------------------------------- conversions and math

#[test]
fn converting_between_int_and_float_is_explicit() {
    assert_run(
        &main_of(
            "\
echo(to_float(3))
echo(to_float(-2) / 4.0)
echo(to_int(3.9))
echo(to_int(-3.9))
echo(to_int(1e15))",
        ),
        "3.0\n-0.5\n3\n-3\n1000000000000000\n",
    );
}

#[test]
fn rounding_and_math_built_ins() {
    assert_run(
        &main_of(
            "\
echo(floor(2.7))
echo(floor(-2.2))
echo(ceil(2.1))
echo(round(2.5))
echo(round(-2.5))
echo(round(2.4))
echo(sqrt(16.0))
echo(sqrt(2.0))
echo(abs(-2.5))
echo(abs(-3))
echo(min(1.5, 0.5))
echo(max(1.5, 0.5))
echo(min(3, 2))
echo(pow(2.0, 0.5))
echo(pow(2, 10))",
        ),
        "2.0\n-3.0\n3.0\n3.0\n-3.0\n2.0\n4.0\n1.4142135623730951\n2.5\n3\n0.5\n1.5\n2\n1.4142135623730951\n1024\n",
    );
}

#[test]
fn to_fixed_rounds_to_a_number_of_decimals() {
    assert_run(
        &main_of(
            "\
echo(to_fixed(3.14159, 2))
echo(to_fixed(2.5, 0))
echo(to_fixed(-2.5, 0))
echo(to_fixed(1.0, 3))
echo(to_fixed(0.125, 1))",
        ),
        "3.14\n3\n-3\n1.000\n0.1\n",
    );
}

#[test]
fn parse_float_reads_decimal_text() {
    assert_run(
        &main_of(
            "\
echo(parse_float(\"3.25\"))
echo(parse_float(\"-2\"))
echo(parse_float(\"1e3\"))
echo(parse_float(\" 1.5\").is_err())
echo(parse_float(\"abc\").is_err())
echo(parse_float(\"nan\").is_err())
echo(parse_float(\"inf\").is_err())
echo(parse_float(\"1e400\").is_err())
n := parse_float(\"0.5\")?
echo(n * 2.0)",
        ),
        "Result.Ok(value: 3.25)\nResult.Ok(value: -2.0)\nResult.Ok(value: 1000.0)\ntrue\ntrue\ntrue\ntrue\ntrue\n1.0\n",
    );
}

// ---------------------------------------------------------------- floats stay finite

#[test]
fn dividing_a_float_by_zero_is_sfr_e0019() {
    assert_runtime(
        &main_of("echo(1)\nzero := 0.0\necho(1.0 / zero)"),
        "1\n",
        "SFR-E0019",
    );
    assert_runtime(&main_of("echo(1.0 % 0.0)"), "", "SFR-E0019");
}

#[test]
fn a_result_too_large_for_a_float_is_sfr_e0020() {
    let message = assert_runtime(&main_of("big := 1e308\necho(big * 10.0)"), "", "SFR-E0020");
    assert!(message.contains("float"), "{message}");
    assert_runtime(&main_of("echo(pow(10.0, 400.0))"), "", "SFR-E0020");
    assert_runtime(&main_of("echo(to_int(1e19))"), "", "SFR-E0020");
}

#[test]
fn invalid_arguments_to_float_built_ins_are_sfr_e0047() {
    assert_runtime(&main_of("echo(sqrt(-1.0))"), "", "SFR-E0047");
    // Since v0.61 a literal number of places is SFR-E0087 before the run.
    assert_runtime(&main_of("n := -1\necho(to_fixed(1.0, n))"), "", "SFR-E0047");
    assert_runtime(&main_of("n := 40\necho(to_fixed(1.0, n))"), "", "SFR-E0047");
    assert_static(&main_of("echo(to_fixed(1.0, -1))"), "SFR-E0087");
    assert_static(&main_of("echo(to_fixed(1.0, 40))"), "SFR-E0087");
    assert_runtime(&main_of("echo(pow(-8.0, 0.5))"), "", "SFR-E0047");
}

// ---------------------------------------------------------------- static rules

#[test]
fn int_and_float_do_not_mix() {
    assert_static(&main_of("echo(1 + 1.0)"), "SFR-E0008");
    assert_static(&main_of("echo(1.0 + 1)"), "SFR-E0008");
    assert_static(&main_of("echo(2.0 * 3)"), "SFR-E0008");
    assert_static(&main_of("x: float := 1\necho(x)"), "SFR-E0008");
    assert_static(&main_of("echo(1 < 1.5)"), "SFR-E0008");
    assert_static(&main_of("echo(1 == 1.0)"), "SFR-E0008");
    assert_static(&main_of("echo(min(1, 2.0))"), "SFR-E0008");
}

#[test]
fn floats_are_not_indexes_counts_or_map_keys() {
    assert_static(&main_of("xs := [1]\necho(xs[0.0])"), "SFR-E0008");
    assert_static(&main_of("repeat 2.0 {\n    echo(1)\n}"), "SFR-E0027");
    assert_static(&main_of("m: Map[float, int] := {}\necho(m)"), "SFR-E0008");
    assert_static(&main_of("echo(to_int(3))"), "SFR-E0008");
    assert_static(&main_of("echo(sqrt(4))"), "SFR-E0008");
}

#[test]
fn a_float_literal_must_be_finite() {
    assert_static(&main_of("echo(1e400)"), "SFR-E0004");
}

#[test]
fn float_is_a_reserved_word() {
    assert_static(&main_of("float := 1\necho(float)"), "SFR-E0005");
}

#[test]
fn a_dot_needs_digits_on_both_sides() {
    // `1.` is not a float; the dot then needs a field name.
    assert_static(&main_of("echo(1.)"), "SFR-E0005");
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_writes_floats_canonically() {
    let src = "\
main {
    a := 1.50
    b := 1e3
    c := 2.5e-3
    d: float := -0.0
    e := 1E20
    echo(a + b + c + d + e)
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
main {
    a := 1.5
    b := 1000.0
    c := 0.0025
    d: float := -0.0
    e := 1e20
    echo(a + b + c + d + e)
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    let original = run_source("test.sfr", src);
    let canonical = run_source("test.sfr", &formatted);
    assert!(original.ok && canonical.ok);
    assert_eq!(original.stdout, canonical.stdout);
}

#[test]
fn a_mix_of_int_and_float_suggests_the_conversion() {
    let report = check_source("test.sfr", &main_of("x: float := 2\necho(x)"));
    let fix = report.diagnostics[0].suggested_fix.as_deref().unwrap_or("");
    assert!(fix.contains("to_float"), "{fix}");
    let report = check_source("test.sfr", &main_of("n: int := 2.5\necho(n)"));
    let fix = report.diagnostics[0].suggested_fix.as_deref().unwrap_or("");
    assert!(fix.contains("to_int"), "{fix}");
}

#[test]
fn mixed_arithmetic_suggests_converting_the_int_side() {
    let report = check_source(
        "test.sfr",
        &main_of(
            "total := 10
echo(total / 4.0)",
        ),
    );
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0008");
    assert_eq!(
        d.message,
        "`/` takes two `int`s, two `float`s, or two `decimal`s, found `int` and `float`"
    );
    assert_eq!(
        d.suggested_fix.as_deref(),
        Some("Convert the `int` side: `to_float(total) / 4.0`.")
    );
    let report = check_source(
        "test.sfr",
        &main_of(
            "n := 3
echo(1.5 * n)",
        ),
    );
    assert_eq!(
        report.diagnostics[0].suggested_fix.as_deref(),
        Some("Convert the `int` side: `1.5 * to_float(n)`.")
    );
}
