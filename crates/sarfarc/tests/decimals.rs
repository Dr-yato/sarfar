//! v0.30: `decimal`, an exact base-10 number for money and other amounts
//! that must not drift: literals `19.99d`, exact `+ - * %`, `/` to 18
//! places, and conversions that are always written out.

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

fn assert_runtime(src: &str, id: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        !report.ok,
        "expected a runtime error, got {}",
        report.stdout
    );
    assert_eq!(
        report.diagnostics[0].id,
        id,
        "{}",
        render_human(&report.diagnostics)
    );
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

// ---------------------------------------------------------------- exactness

#[test]
fn decimal_arithmetic_is_exact() {
    assert_run(
        &main_of(
            "\
echo(0.1d + 0.2d)
echo(0.1d + 0.2d == 0.3d)
echo(19.99d * 3d)
echo(10.00d - 0.01d)
echo(1.5d * 1.5d)
echo(7.5d % 2d)
echo(-2.50d)
echo(100d)",
        ),
        "0.3\ntrue\n59.97\n9.99\n2.25\n1.5\n-2.50\n100\n",
    );
}

#[test]
fn a_decimal_keeps_the_places_it_was_written_with() {
    assert_run(
        &main_of(
            "\
price := 4.50d
echo(price)
echo(price + 1d)
echo(price * 2d)
echo(1.50d == 1.5d)
echo([1.10d, 2d])
echo(\"total: {price}\")
echo(to_string(0.000d))",
        ),
        "4.50\n5.50\n9.00\ntrue\n[1.10, 2]\ntotal: 4.50\n0.000\n",
    );
}

#[test]
fn division_rounds_to_eighteen_places_and_drops_trailing_zeros() {
    // v0.71: `/` is exact, and only for a divisor whose quotients end;
    // the rounded quotient names its places and its rounding, here the 18
    // places, half away from zero, that `/` kept before.
    assert_run(
        &main_of(
            "\
echo(1d / 4d)
echo(div(10d, 3d, 18, Rounding.HalfUp))
echo(div(2d, 3d, 18, Rounding.HalfUp))
echo(100.00d / 8d)
echo(div(-1d, 3d, 18, Rounding.HalfUp))",
        ),
        "0.25\n3.333333333333333333\n0.666666666666666667\n12.5\n-0.333333333333333333\n",
    );
}

#[test]
fn decimals_compare_by_value() {
    assert_run(
        &main_of(
            "\
echo(1.05d < 1.1d)
echo(2d >= 2.00d)
echo(-0.5d < 0d)
echo(123456789.123d > 123456789.12d)
mut xs := [3.5d, -1d, 2.25d, 2.2d]
sort(&mut xs)
echo(xs)
echo(min(1.5d, 1.25d))
echo(max(1.5d, 1.25d))
echo(abs(-3.75d))",
        ),
        "true\ntrue\ntrue\ntrue\n[-1, 2.2, 2.25, 3.5]\n1.25\n1.5\n3.75\n",
    );
}

#[test]
fn decimals_live_in_structs_maps_and_closures() {
    assert_run(
        "\
struct Line {
    item: string,
    price: decimal,
    qty: int
}

subtotal(l: &Line) -> decimal {
    return l.price * to_decimal(l.qty)
}

main {
    lines := [Line(item: \"tea\", price: 3.20d, qty: 2), Line(item: \"cake\", price: 4.75d, qty: 1)]
    totals := map(&lines, fn(l: Line) -> decimal { subtotal(&l) })
    echo(totals)
    sum := fold(&totals, 0d, fn(acc: decimal, t: decimal) -> decimal { acc + t })
    echo(sum)
    vat := round_to(sum * 0.2d, 2)
    echo(\"vat {vat}, due {sum + vat}\")
    prices: Map[string, decimal] := {\"tea\": 3.20d}
    echo(prices.get(\"tea\").unwrap_or(0d))
}
",
        "[6.40, 4.75]\n11.15\nvat 2.23, due 13.38\n3.20\n",
    );
}

// ---------------------------------------------------------------- conversions

#[test]
fn conversions_are_written_out() {
    assert_run(
        &main_of(
            "\
echo(to_decimal(42))
echo(to_decimal(-3) / 4d)
echo(to_int(9.99d))
echo(to_int(-9.99d))
echo(to_float(2.5d))
echo(to_float(div(1d, 3d, 18, Rounding.HalfUp)) > 0.33)",
        ),
        "42\n-0.75\n9\n-9\n2.5\ntrue\n",
    );
}

#[test]
fn round_to_rounds_half_away_from_zero_or_pads() {
    assert_run(
        &main_of(
            "\
echo(round_to(2.345d, 2))
echo(round_to(2.344d, 2))
echo(round_to(-2.345d, 2))
echo(round_to(2.5d, 0))
echo(round_to(1.2d, 3))
echo(round_to(0.125d, 2))",
        ),
        "2.35\n2.34\n-2.35\n3\n1.200\n0.13\n",
    );
}

#[test]
fn parse_decimal_reads_plain_decimal_text() {
    assert_run(
        &main_of(
            "\
echo(parse_decimal(\"19.99\"))
echo(parse_decimal(\"-0.50\"))
echo(parse_decimal(\"7\"))
echo(parse_decimal(\"1e3\").is_err())
echo(parse_decimal(\"1.\").is_err())
echo(parse_decimal(\"abc\").is_err())
echo(parse_decimal(\"0.1234567890123456789\").is_err())
x := parse_decimal(\"2.5\")?
echo(x * 2d)",
        ),
        "Result.Ok(value: 19.99)\nResult.Ok(value: -0.50)\nResult.Ok(value: 7)\ntrue\ntrue\ntrue\ntrue\n5.0\n",
    );
}

// ---------------------------------------------------------------- errors

#[test]
fn dividing_a_decimal_by_zero_is_sfr_e0019() {
    // v0.71: `/` by a decimal known only at run time does not compile;
    // `div` meets the zero when the program runs.
    assert_runtime(
        &main_of("zero := 0.00d\necho(div(1d, zero, 2, Rounding.HalfUp))"),
        "SFR-E0019",
    );
    assert_static(&main_of("zero := 0.00d\necho(1d / zero)"), "SFR-E0099");
    assert_runtime(&main_of("echo(1d % 0d)"), "SFR-E0019");
}

#[test]
fn a_decimal_too_large_is_sfr_e0020() {
    assert_runtime(
        &main_of("big := 100000000000000000000d\necho(big * big * big)"),
        "SFR-E0020",
    );
    assert_runtime(
        &main_of("echo(to_int(100000000000000000000d))"),
        "SFR-E0020",
    );
}

#[test]
fn round_to_needs_zero_to_eighteen_places() {
    // v0.71: a literal out of range is reported before the run, as for
    // `to_fixed`; a value known only at run time stops it.
    assert_static(&main_of("echo(round_to(1d, -1))"), "SFR-E0087");
    assert_static(&main_of("echo(round_to(1d, 19))"), "SFR-E0087");
    assert_runtime(&main_of("p := -1\necho(round_to(1d, p))"), "SFR-E0047");
    assert_runtime(&main_of("p := 19\necho(round_to(1d, p))"), "SFR-E0047");
}

#[test]
fn decimals_do_not_mix_with_ints_or_floats() {
    assert_static(&main_of("echo(1d + 1)"), "SFR-E0008");
    assert_static(&main_of("echo(1 + 1d)"), "SFR-E0008");
    assert_static(&main_of("echo(1.5 * 1d)"), "SFR-E0008");
    assert_static(&main_of("x: decimal := 1.5\necho(x)"), "SFR-E0008");
    assert_static(&main_of("echo(1d < 2)"), "SFR-E0008");
    let report = check_source("test.sfr", &main_of("n := 3\necho(2.50d * n)"));
    assert_eq!(
        report.diagnostics[0].suggested_fix.as_deref(),
        Some("Convert the `int` side: `2.50d * to_decimal(n)`.")
    );
}

#[test]
fn a_decimal_literal_has_at_most_eighteen_places() {
    assert_static(&main_of("echo(0.1234567890123456789d)"), "SFR-E0004");
    assert_static(&main_of("echo(1e3d)"), "SFR-E0005");
}

#[test]
fn decimal_is_a_reserved_word_and_not_a_map_key() {
    assert_static(&main_of("decimal := 1\necho(decimal)"), "SFR-E0005");
    assert_static(&main_of("m: Map[decimal, int] := {}\necho(m)"), "SFR-E0008");
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_keeps_decimal_literals_as_written() {
    let src = "\
main {
    a := 19.990d
    b: decimal := -0.5d
    echo(a+b*2d)
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
main {
    a := 19.990d
    b: decimal := -0.5d
    echo(a + b * 2d)
}
"
    );
    assert_run(&formatted, "18.990\n");
}
