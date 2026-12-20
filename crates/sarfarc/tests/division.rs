//! v0.71: division says how it rounds. `decimal / decimal` compiles only
//! when the checker can see that the quotient is exact: the divisor is a
//! decimal literal, or a constant whose value is one, that is not zero and
//! whose digits have no prime factor but 2 and 5. Every other decimal `/`
//! is `SFR-E0099`, whose fix names `prorate` and `div(a, b, places, r)`.
//! `div(a, b, places, r)` rounds the exact quotient of two decimals once,
//! `ratio(a, b, places, r)` the quotient of two amounts, `to_int(d, r)` a
//! decimal to a whole number, and `to_fixed(d, places, r)` a decimal as
//! text. A decimal result that would need more than 18 places stops the
//! program with `SFR-E0100` instead of rounding.

use sarfarc::{
    check_source, format_source, render_human, run_source, type_at, Category, Diagnostic,
};

fn assert_run(src: &str, expected: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        report.ok,
        "expected success, got\n{src}\n{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected, "{src}");
}

/// Every diagnostic of a program that must not check, all with `id`. It
/// must not run either.
fn static_errors(src: &str, id: &str) -> Vec<Diagnostic> {
    let diags = check_source("test.sfr", src).diagnostics;
    assert!(!diags.is_empty(), "expected {id}:\n{src}");
    for d in &diags {
        assert_eq!(d.id, id, "{src}\n{}", render_human(&diags));
    }
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert_eq!(executed.stdout, "");
    diags
}

fn only_static(src: &str, id: &str) -> Diagnostic {
    let diags = static_errors(src, id);
    assert_eq!(diags.len(), 1, "{src}\n{}", render_human(&diags));
    diags[0].clone()
}

fn assert_runtime(src: &str, id: &str) -> Diagnostic {
    let checked = check_source("test.sfr", src);
    assert!(
        checked.ok,
        "expected the program to check:\n{src}\n{}",
        render_human(&checked.diagnostics)
    );
    let report = run_source("test.sfr", src);
    assert!(
        !report.ok,
        "expected a runtime error, got {}",
        report.stdout
    );
    assert_eq!(
        report.diagnostics[0].id,
        id,
        "{src}\n{}",
        render_human(&report.diagnostics)
    );
    report.diagnostics[0].clone()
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

fn fix_of(d: &Diagnostic) -> &str {
    d.suggested_fix.as_deref().unwrap_or_default()
}

const ROUNDINGS: [&str; 7] = [
    "HalfUp", "HalfEven", "HalfDown", "Up", "Down", "Floor", "Ceiling",
];

// ------------------------------------------------------ the loan of t26

/// The program a model wrote in the benchmark's rerun: a monthly rate
/// worked out first, then multiplied into the balance. 24,301.50 at 4% a
/// year is exactly 81.005 for a month, which rounds to 81.01; the rate
/// rounded to 18 places gave 81.00, with no error.
const LOAN: &str = "interest(balance: money, rate: decimal) -> money {
    monthly := rate / 1200d
    return mul(balance, monthly, Rounding.HalfUp)
}

main {
    echo(interest(money(24301.50d, \"USD\"), 4d))
}
";

#[test]
fn the_loan_that_lost_half_a_cent_no_longer_compiles() {
    let d = only_static(LOAN, "SFR-E0099");
    assert_eq!(d.category, Category::Type);
    assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0099");
    // The diagnostic points at the division.
    assert_eq!((d.span.start.line, d.span.start.column), (2, 16));
    assert_eq!((d.span.end.line, d.span.end.column), (2, 28));
    // The local is only the quotient and goes into `mul`, so the fix is
    // the `prorate` call that replaces both lines.
    let fix = fix_of(&d);
    assert!(
        fix.contains("`prorate(balance, rate, 1200d, Rounding.HalfUp)`"),
        "{fix}"
    );
    assert!(fix.contains("`monthly`"), "{fix}");
    // The rounded quotient is named too, after the `prorate`.
    let div = fix.find("`div(rate, 1200d, 18, Rounding.HalfUp)`");
    let prorate = fix.find("`prorate(");
    assert!(div.is_some() && prorate < div, "{fix}");
    // The fix as written runs, and gives the half cent back.
    let fixed = "interest(balance: money, rate: decimal) -> money {
    return prorate(balance, rate, 1200d, Rounding.HalfUp)
}

main {
    echo(interest(money(24301.50d, \"USD\"), 4d))
}
";
    assert_run(fixed, "USD 81.01\n");
}

#[test]
fn a_quotient_written_inside_mul_gets_the_prorate_call_as_its_fix() {
    let src = main_of(
        "balance := money(24301.50d, \"USD\")\nrate := 4d\necho(mul(balance, rate / 1200d, Rounding.HalfEven))",
    );
    let d = only_static(&src, "SFR-E0099");
    let fix = fix_of(&d);
    // The call's own rounding is kept.
    assert!(
        fix.contains("`prorate(balance, rate, 1200d, Rounding.HalfEven)`"),
        "{fix}"
    );
    assert!(fix.starts_with("Write `prorate("), "{fix}");
    // A local used in `mul` with its rounding: that rounding.
    let src = main_of(
        "b := money(10.00d, \"EUR\")\nshare := 1d / 3d\necho(mul(b, share, Rounding.Down))",
    );
    let d = only_static(&src, "SFR-E0099");
    assert!(
        fix_of(&d).contains("`prorate(b, 1d, 3d, Rounding.Down)`"),
        "{}",
        fix_of(&d)
    );
    assert_run(
        &main_of("b := money(10.00d, \"EUR\")\necho(prorate(b, 1d, 3d, Rounding.Down))"),
        "EUR 3.33\n",
    );
}

#[test]
fn a_quotient_that_is_not_only_a_rate_for_mul_gets_the_generic_fix() {
    // `a / b` on its own: both replacements, `prorate` first, with the
    // operands as written.
    let src = main_of("a := 10d\nb := 3d\necho(a / b)");
    let d = only_static(&src, "SFR-E0099");
    assert_eq!(
        d.message,
        "decimal division must say how it rounds: `a / b` is exact only for a divisor such as `100d` or `4d`"
    );
    let fix = fix_of(&d);
    // v0.71 review: the amount is a placeholder no name can be, so the
    // fix cannot compile against a real `m` and compute something else.
    assert!(
        fix.contains("`prorate(<amount of money>, a, b, Rounding.HalfUp)`"),
        "{fix}"
    );
    assert!(fix.contains("`div(a, b, 18, Rounding.HalfUp)`"), "{fix}");
    assert!(fix.find("prorate(").unwrap() < fix.find("div(a").unwrap());
    assert_eq!(
        d.expected_type.as_deref(),
        Some("div(decimal, decimal, int, Rounding)")
    );
    assert_eq!(d.actual_type.as_deref(), Some("decimal / decimal"));
    // A local that is the quotient but is used elsewhere too keeps the
    // generic fix: rewriting it into `prorate` would not be the same
    // program.
    let src = main_of(
        "price := money(10.00d, \"EUR\")\nf := 2d / 3d\necho(f)\necho(mul(price, f, Rounding.HalfUp))",
    );
    let d = only_static(&src, "SFR-E0099");
    assert!(fix_of(&d).contains("`div(2d, 3d, 18, Rounding.HalfUp)`"));
    assert!(!fix_of(&d).contains("prorate(price"), "{}", fix_of(&d));
    // A compound operand is written as it reads.
    let src = main_of("a := 10d\nb := 3d\necho((a + 1d) / (b - 1d))");
    let d = only_static(&src, "SFR-E0099");
    assert!(
        fix_of(&d).contains("`div(a + 1d, b - 1d, 18, Rounding.HalfUp)`"),
        "{}",
        fix_of(&d)
    );
    // The v0.71 review: the message keeps the parentheses.
    assert!(d.message.contains("`(a + 1d) / (b - 1d)`"), "{}", d.message);
}

#[test]
fn the_fix_of_e0099_compiles_and_gives_the_rounded_quotient() {
    let src = main_of("a := 10d\nb := 3d\necho(div(a, b, 18, Rounding.HalfUp))\necho(div(a, b, 2, Rounding.HalfUp))");
    assert_run(&src, "3.333333333333333333\n3.33\n");
}

// -------------------------------------------------- the literal divisor

#[test]
fn a_literal_divisor_of_twos_and_fives_is_exact_and_accepted() {
    for (expr, printed) in [
        ("10d / 100d", "0.1"),
        ("1234.5d / 1000d", "1.2345"),
        ("1d / 4d", "0.25"),
        ("3d / 0.5d", "6"),
        ("10d / 2.5d", "4"),
        ("1d / 0.25d", "4"),
        ("1d / 8d", "0.125"),
        ("7.5d / 1.00d", "7.5"),
        ("19.99d / 1d", "19.99"),
        ("-1d / 4d", "-0.25"),
        ("1d / -4d", "-0.25"),
        ("-3d / -0.5d", "6"),
        ("1d / 1024d", "0.0009765625"),
        ("1d / 0.0625d", "16"),
        ("0d / 5d", "0"),
        ("4d / 1.6d", "2.5"),
    ] {
        assert_run(&main_of(&format!("echo({expr})")), &format!("{printed}\n"));
    }
    // With a variable dividend, the rule looks at the divisor only.
    assert_run(
        &main_of("pct := 19d\nrate := pct / 100d\necho(rate)\nmut x := 1d\nx = x / 2d\necho(x)"),
        "0.19\n0.5\n",
    );
}

#[test]
fn a_constant_whose_value_is_such_a_literal_is_accepted() {
    let src = "const HUNDRED := 100d
const PERCENT := HUNDRED
const HALF := -0.5d

rate(pct: decimal) -> decimal {
    return pct / PERCENT
}

main {
    echo(rate(7.5d))
    echo(3d / HALF)
    echo(1d / HUNDRED)
}
";
    assert_run(src, "0.075\n-6\n0.01\n");
}

#[test]
fn any_other_divisor_is_refused() {
    for (divisor, expected_fix) in [
        ("3d", "div(1d, 3d, 18, Rounding.HalfUp)"),
        ("1200d", "div(1d, 1200d, 18, Rounding.HalfUp)"),
        ("0.3d", "div(1d, 0.3d, 18, Rounding.HalfUp)"),
        ("7d", "div(1d, 7d, 18, Rounding.HalfUp)"),
        ("36500d", "div(1d, 36500d, 18, Rounding.HalfUp)"),
        ("365d", "div(1d, 365d, 18, Rounding.HalfUp)"),
        ("1.1d", "div(1d, 1.1d, 18, Rounding.HalfUp)"),
        ("-6d", "div(1d, -6d, 18, Rounding.HalfUp)"),
    ] {
        let src = main_of(&format!("echo(1d / {divisor})"));
        let d = only_static(&src, "SFR-E0099");
        assert!(
            fix_of(&d).contains(expected_fix),
            "{divisor}: {}",
            fix_of(&d)
        );
    }
    // Not a literal: a variable, a call, a sum, a constant that is not a
    // literal, a constant whose literal has a factor 3.
    let src = "const THIRD := 3d
const SUM := 2d + 2d

four() -> decimal {
    return 4d
}

main {
    b := 4d
    echo(1d / b)
    echo(1d / four())
    echo(1d / (2d + 2d))
    echo(1d / SUM)
    echo(1d / THIRD)
}
";
    let diags = static_errors(src, "SFR-E0099");
    assert_eq!(diags.len(), 5, "{}", render_human(&diags));
    assert!(fix_of(&diags[0]).contains("`div(1d, b, 18, Rounding.HalfUp)`"));
    assert!(fix_of(&diags[1]).contains("`div(1d, four(), 18, Rounding.HalfUp)`"));
    assert!(fix_of(&diags[2]).contains("`div(1d, 2d + 2d, 18, Rounding.HalfUp)`"));
    assert!(fix_of(&diags[3]).contains("`div(1d, SUM, 18, Rounding.HalfUp)`"));
    assert!(fix_of(&diags[4]).contains("`div(1d, THIRD, 18, Rounding.HalfUp)`"));
    // A local shadows a constant of the same name.
    let src = "const D := 4d

main {
    D := 3d
    echo(1d / D)
}
";
    // `D` the local is the one divided by. (A local may not share a
    // constant's name at all; either way it does not compile.)
    assert!(!check_source("test.sfr", src).ok);
}

#[test]
fn a_literal_zero_divisor_is_refused_before_the_run() {
    for zero in ["0d", "0.00d", "-0d"] {
        let src = main_of(&format!("x := 5d\necho(x / {zero})"));
        let d = only_static(&src, "SFR-E0099");
        assert!(d.message.contains("zero"), "{}", d.message);
        assert!(
            fix_of(&d).contains("`div(x, divisor, 18, Rounding.HalfUp)`"),
            "{}",
            fix_of(&d)
        );
    }
}

#[test]
fn constants_are_checked_by_the_same_rule() {
    let src = "const THIRD := 1d / 3d\n\nmain {\n    echo(THIRD)\n}\n";
    let d = only_static(src, "SFR-E0099");
    assert!(fix_of(&d).contains("`div(1d, 3d, 18, Rounding.HalfUp)`"));
    assert_run(
        "const QUARTER := 1d / 4d\n\nmain {\n    echo(QUARTER)\n}\n",
        "0.25\n",
    );
}

#[test]
fn an_exact_divisor_whose_quotient_needs_more_than_18_places_stops() {
    // `4d` is exact in general, but this quotient is 0.00...025 with 20
    // places, which a `decimal` cannot hold. It stops; it never rounds.
    let src = main_of("tiny := 0.000000000000000001d\necho(\"before\")\necho(tiny / 4d)");
    let d = assert_runtime(&src, "SFR-E0100");
    assert_eq!(d.category, Category::Runtime);
    assert_eq!(
        d.message,
        "the exact quotient of `/` needs more than 18 places after the point"
    );
    assert!(
        fix_of(&d).contains("`div(tiny, 4d, 18, Rounding.HalfUp)`"),
        "{}",
        fix_of(&d)
    );
    let report = run_source("test.sfr", &src);
    assert_eq!(report.stdout, "before\n");
    // 18 places exactly is fine.
    assert_run(
        &main_of("echo(0.00000000000000001d / 2d)"),
        "0.000000000000000005\n",
    );
    // A quotient that is too large overflows, `SFR-E0020`. (v0.71
    // review: 10^38 itself fits, and no longer stops on the way.)
    let src = main_of("big := 100000000000000000000d\necho(big / 0.000000000000000001d)");
    assert_run(&src, "100000000000000000000000000000000000000\n");
    let src = main_of("big := 1000000000000000000000d\necho(big / 0.000000000000000001d)");
    assert_runtime(&src, "SFR-E0020");
    // A zero met at run time through a constant cannot happen: the
    // divisor is a literal that is not zero.
}

#[test]
fn int_division_still_truncates_toward_zero() {
    assert_run(
        &main_of("echo(7 / 2)\necho(-7 / 2)\necho(7 / -2)\necho(1 / 3)"),
        "3\n-3\n-3\n0\n",
    );
}

// ------------------------------------------------- `div(a, b, places, r)`

#[test]
fn div_of_two_decimals_rounds_once_as_the_call_says() {
    // Ties, both signs, every rounding: 1/8 = 0.125 to two places.
    let table: [(&str, [&str; 7]); 4] = [
        (
            "div(1d, 8d, 2, Rounding.R)",
            ["0.13", "0.12", "0.12", "0.13", "0.12", "0.12", "0.13"],
        ),
        (
            "div(-1d, 8d, 2, Rounding.R)",
            [
                "-0.13", "-0.12", "-0.12", "-0.13", "-0.12", "-0.13", "-0.12",
            ],
        ),
        (
            "div(2d, 3d, 0, Rounding.R)",
            ["1", "1", "1", "1", "0", "0", "1"],
        ),
        (
            "div(-2d, 3d, 0, Rounding.R)",
            ["-1", "-1", "-1", "-1", "0", "-1", "0"],
        ),
    ];
    for (call, expected) in table {
        for (r, want) in ROUNDINGS.iter().zip(expected) {
            let expr = call.replace("Rounding.R", &format!("Rounding.{r}"));
            assert_run(&main_of(&format!("echo({expr})")), &format!("{want}\n"));
        }
    }
    // The result has exactly `places` places, padded like `round_to`.
    assert_run(
        &main_of("echo(div(1d, 4d, 4, Rounding.HalfUp))\necho(div(10d, 5d, 2, Rounding.Down))"),
        "0.2500\n2.00\n",
    );
    // 18 places: what `/` gave before v0.71, half away from zero.
    assert_run(
        &main_of("echo(div(2d, 3d, 18, Rounding.HalfUp))\necho(div(2d, 3d, 18, Rounding.Down))"),
        "0.666666666666666667\n0.666666666666666666\n",
    );
    // The quotient is exact before it rounds: no double rounding through
    // 18 places. 0.4999...95 (19 places) to 0 places, half up, is 0.
    assert_run(
        &main_of("echo(div(0.999999999999999999d, 2d, 0, Rounding.HalfUp))\necho(div(0.999999999999999999d, 2d, 17, Rounding.HalfUp))"),
        "0\n0.50000000000000000\n",
    );
}

#[test]
fn div_of_decimals_agrees_with_pythons_decimal() {
    let checked: usize = ["div(0", "div(-", "div(1", "div(2"]
        .into_iter()
        .map(check_vectors)
        .sum();
    // Every vector of `div` but the 2,093 of money's (`div(money(`).
    assert_eq!(checked, 3990);
}

#[test]
fn ratio_agrees_with_pythons_decimal() {
    assert_eq!(check_vectors("ratio("), 224);
}

#[test]
fn to_int_and_to_fixed_with_a_rounding_agree_with_pythons_decimal() {
    assert_eq!(check_vectors("to_int("), 105);
    assert_eq!(check_vectors("to_fixed("), 63);
}

#[test]
fn div_by_zero_and_bad_places_stop_the_program() {
    let src = main_of("z := 0d\necho(div(1d, z, 2, Rounding.HalfUp))");
    assert_runtime(&src, "SFR-E0019");
    for places in ["-1", "19"] {
        let src = main_of(&format!(
            "p := {places}\necho(div(1d, 3d, p, Rounding.HalfUp))"
        ));
        let d = assert_runtime(&src, "SFR-E0047");
        assert!(d.message.contains("0 to 18 places"), "{}", d.message);
    }
    // A quotient too large for 18 places overflows; with fewer it fits.
    let src =
        main_of("echo(div(100000000000000000000d, 0.000000000000000003d, 18, Rounding.HalfUp))");
    assert_runtime(&src, "SFR-E0020");
    assert_run(
        &main_of("echo(div(100000000000000000000d, 0.000000000000000003d, 0, Rounding.HalfUp))"),
        "33333333333333333333333333333333333333\n",
    );
}

#[test]
fn div_without_its_places_or_rounding_is_e0098_with_the_call_to_write() {
    for (call, fixed) in [
        ("div(a, b)", "div(a, b, 18, Rounding.HalfUp)"),
        ("div(a, b, 2)", "div(a, b, 2, Rounding.HalfUp)"),
        ("div(a, b, Rounding.Down)", "div(a, b, 18, Rounding.Down)"),
    ] {
        let src = main_of(&format!("a := 10d\nb := 3d\necho({call})"));
        let d = only_static(&src, "SFR-E0098");
        assert!(
            fix_of(&d).contains(&format!("`{fixed}`")),
            "{call}: {}",
            fix_of(&d)
        );
        let fixed_src = main_of(&format!("a := 10d\nb := 3d\necho({fixed})"));
        assert!(run_source("test.sfr", &fixed_src).ok, "{fixed}");
    }
    // Money's `div` keeps its three arguments, and the four of the decimal
    // form are an arity error for it.
    let src = main_of("m := money(10.00d, \"EUR\")\necho(div(m, 3, 2, Rounding.HalfUp))");
    let d = only_static(&src, "SFR-E0009");
    assert!(
        fix_of(&d).contains("`div(m, 3, Rounding.HalfUp)`"),
        "{}",
        fix_of(&d)
    );
    assert_run(
        &main_of("m := money(10.00d, \"EUR\")\necho(div(m, 3, Rounding.HalfUp))"),
        "EUR 3.33\n",
    );
    // An `int` where a decimal goes says how to write it.
    let src = main_of("echo(div(1d, 3, 2, Rounding.HalfUp))");
    let d = only_static(&src, "SFR-E0008");
    assert!(fix_of(&d).contains("3d"), "{}", fix_of(&d));
    // A `float` where the places go.
    let src = main_of("echo(div(1d, 3d, 2.5, Rounding.HalfUp))");
    only_static(&src, "SFR-E0008");
}

// ----------------------------------------------------------- `ratio`

#[test]
fn ratio_names_its_places_and_rounding() {
    let src = main_of(
        "a := money(1.00d, \"EUR\")\nb := money(3.00d, \"EUR\")\necho(ratio(a, b, 4, Rounding.HalfUp))\necho(ratio(a, b, 2, Rounding.Up))",
    );
    assert_run(&src, "0.3333\n0.34\n");
    for (call, fixed) in [
        ("ratio(a, b)", "ratio(a, b, 18, Rounding.HalfUp)"),
        ("ratio(a, b, 4)", "ratio(a, b, 4, Rounding.HalfUp)"),
    ] {
        let src = main_of(&format!(
            "a := money(1.00d, \"EUR\")\nb := money(3.00d, \"EUR\")\necho({call})"
        ));
        let d = only_static(&src, "SFR-E0098");
        assert_eq!(d.message, "`ratio` must say how it rounds");
        assert!(fix_of(&d).contains(&format!("`{fixed}`")), "{}", fix_of(&d));
    }
    // Two currencies and a zero amount stop it, as before.
    // v0.75: one side is plain `money`, so that this is still the run-time
    // check; two literal codes are `SFR-E0107` before the run.
    let src = main_of(
        "usd: money := money(1d, \"USD\")\necho(ratio(money(1d, \"EUR\"), usd, 2, Rounding.HalfUp))",
    );
    assert_runtime(&src, "SFR-E0070");
    let src = main_of("echo(ratio(money(1d, \"EUR\"), money(1d, \"USD\"), 2, Rounding.HalfUp))");
    assert_eq!(
        check_source("test.sfr", &src).diagnostics[0].id,
        "SFR-E0107"
    );
    let src = main_of("echo(ratio(money(1d, \"EUR\"), money(0d, \"EUR\"), 2, Rounding.HalfUp))");
    assert_runtime(&src, "SFR-E0019");
}

// ------------------------------------------------------- `to_int(d, r)`

#[test]
fn to_int_of_a_decimal_truncates_or_rounds_as_named() {
    // One argument truncates toward zero, as documented since v0.30.
    assert_run(
        &main_of("echo(to_int(2.9d))\necho(to_int(-2.9d))"),
        "2\n-2\n",
    );
    assert_run(
        &main_of("echo(to_int(2.5d, Rounding.HalfUp))\necho(to_int(2.5d, Rounding.HalfEven))\necho(to_int(-2.1d, Rounding.Floor))"),
        "3\n2\n-3\n",
    );
    // Only of a decimal.
    let src = main_of("echo(to_int(2.5, Rounding.HalfUp))");
    let d = only_static(&src, "SFR-E0008");
    assert!(
        fix_of(&d).contains("round(x)") || fix_of(&d).contains("decimal"),
        "{}",
        fix_of(&d)
    );
    // Out of an `int`'s range.
    let src = main_of("echo(to_int(99999999999999999999.5d, Rounding.Down))");
    assert_runtime(&src, "SFR-E0020");
}

#[test]
fn to_fixed_of_a_decimal_can_name_its_rounding() {
    assert_run(
        &main_of("echo(to_fixed(2.345d, 2, Rounding.HalfEven))\necho(to_fixed(2.345d, 2))\necho(to_fixed(-0.005d, 2, Rounding.Floor))"),
        "2.34\n2.35\n-0.01\n",
    );
    let src = main_of("echo(to_fixed(2.5, 0, Rounding.HalfUp))");
    only_static(&src, "SFR-E0008");
}

// ----------------------------------------------- `*` beyond 18 places

#[test]
fn a_product_of_decimals_that_needs_more_than_18_places_stops() {
    let src = main_of("a := 0.0000000001d\nb := 0.0000000003d\necho(a * b)");
    let d = assert_runtime(&src, "SFR-E0100");
    assert_eq!(
        d.message,
        "the exact product of `*` needs more than 18 places after the point"
    );
    let fix = fix_of(&d);
    assert!(fix.contains("`mul(a, b, 18, Rounding.HalfUp)`"), "{fix}");
    assert!(fix.contains("`mul(m, rate, Rounding.HalfUp)`"), "{fix}");
    // The fix runs: the exact product, rounded once.
    assert_run(
        &main_of("a := 0.0000000001d\nb := 0.0000000003d\necho(mul(a, b, 18, Rounding.HalfUp))\necho(mul(a, b, 18, Rounding.Up))"),
        "0.000000000000000000\n0.000000000000000001\n",
    );
    // When the places past 18 are zeros, the product is exact and kept.
    assert_run(
        &main_of("echo(0.5000000000d * 0.5000000000d)\necho(0.000000001d * 0.000000001d)"),
        "0.250000000000000000\n0.000000000000000001\n",
    );
    // A product within 18 places keeps them all, as before.
    assert_run(&main_of("echo(1.25d * 1.5d)"), "1.875\n");
}

#[test]
fn the_products_that_rounded_twice_in_the_v0_70_review_now_stop() {
    // A second-model review of v0.70 found these: `*` rounded a product of
    // more than 18 places half away from zero, so a recipe that rounds
    // "once at the end" rounded twice. `mul` of money was always right.
    let m = "m := money(0.01d, \"EUR\")\nrate := 0.999999999999999999d\n";
    assert_run(
        &main_of(&format!("{m}echo(mul(m, rate, Rounding.Floor))")),
        "EUR 0.00\n",
    );
    // Was EUR 0.01; the exact answer is EUR 0.00.
    let d = assert_runtime(
        &main_of(&format!(
            "{m}echo(money(amount(m) * rate, currency(m), Rounding.Floor))"
        )),
        "SFR-E0100",
    );
    assert!(
        fix_of(&d).contains("`mul(amount(m), rate, 18, Rounding.HalfUp)`"),
        "{}",
        fix_of(&d)
    );
    // Was EUR 125.01; the exact answer is EUR 125.00.
    assert_runtime(
        &main_of("echo(money(amount(money(1000d, \"EUR\")) * 0.125d + amount(money(0.01d, \"EUR\")) * 0.999999999999999999d, \"EUR\", Rounding.Down))"),
        "SFR-E0100",
    );
    // The way out that names its rounding gives the exact answers.
    assert_run(
        &main_of(&format!(
            "{m}echo(money(mul(amount(m), rate, 18, Rounding.Floor), currency(m), Rounding.Floor))\necho(money(amount(money(1000d, \"EUR\")) * 0.125d + mul(amount(money(0.01d, \"EUR\")), 0.999999999999999999d, 18, Rounding.Down), \"EUR\", Rounding.Down))"
        )),
        "EUR 0.00\nEUR 125.00\n",
    );
}

#[test]
fn mul_of_two_decimals_rounds_the_exact_product_once() {
    assert_run(
        &main_of("echo(mul(1.005d, 0.5d, 3, Rounding.HalfUp))\necho(mul(1.005d, 0.5d, 3, Rounding.HalfEven))\necho(mul(-0.125d, 1d, 2, Rounding.Floor))\necho(mul(2d, 3d, 2, Rounding.Down))"),
        "0.503\n0.502\n-0.13\n6.00\n",
    );
    assert_eq!(
        check_vectors("mul(0")
            + check_vectors("mul(-")
            + check_vectors("mul(1")
            + check_vectors("mul(2"),
        3388
    );
    // Without its places or rounding: `SFR-E0098`, with the call to write.
    let d = only_static(&main_of("echo(mul(1d, 2d, Rounding.HalfUp))"), "SFR-E0098");
    assert!(
        fix_of(&d).contains("`mul(1d, 2d, 18, Rounding.HalfUp)`"),
        "{}",
        fix_of(&d)
    );
    let d = only_static(&main_of("echo(mul(1d, 2d))"), "SFR-E0098");
    assert!(
        fix_of(&d).contains("`mul(1d, 2d, 18, Rounding.HalfUp)`"),
        "{}",
        fix_of(&d)
    );
    // Money's `mul` takes no places.
    let d = only_static(
        &main_of("m := money(1d, \"EUR\")\necho(mul(m, 0.5d, 2, Rounding.HalfUp))"),
        "SFR-E0009",
    );
    assert!(
        fix_of(&d).contains("`mul(m, 0.5d, Rounding.HalfUp)`"),
        "{}",
        fix_of(&d)
    );
    let d = only_static(
        &main_of("echo(mul(1d, 2, 2, Rounding.HalfUp))"),
        "SFR-E0008",
    );
    assert!(fix_of(&d).contains("`2d`"), "{}", fix_of(&d));
    // Places out of range at run time.
    assert_runtime(
        &main_of("p := 19\necho(mul(1d, 2d, p, Rounding.HalfUp))"),
        "SFR-E0047",
    );
}

// --------------------------------------------- formatter, hover, money

#[test]
fn the_new_calls_round_trip_through_the_formatter() {
    let src = "main {\n    a := 10d\n    echo(div(a, 3d, 2, Rounding.HalfUp))\n    echo(a / 4d)\n    echo(to_int(a, Rounding.Down))\n    echo(to_fixed(a, 2, Rounding.HalfEven))\n    echo(ratio(money(1d, \"EUR\"), money(3d, \"EUR\"), 4, Rounding.HalfUp))\n}\n";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(formatted, src);
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
}

#[test]
fn hover_shows_the_types_of_the_new_calls() {
    let src = "main {
    q := div(1d, 3d, 2, Rounding.HalfUp)
    r := ratio(money(1d, \"EUR\"), money(3d, \"EUR\"), 4, Rounding.HalfUp)
    n := to_int(2.5d, Rounding.HalfUp)
    s := to_fixed(2.5d, 0, Rounding.HalfUp)
    m := div(money(1d, \"EUR\"), 3, Rounding.HalfUp)
    echo(q)
    echo(r)
    echo(n)
    echo(s)
    echo(m)
}
";
    assert!(check_source("test.sfr", src).ok);
    for (line, ty) in [
        (7, "decimal"),
        (8, "decimal"),
        (9, "int"),
        (10, "string"),
        // v0.75: the quotient keeps the currency of the amount.
        (11, "money[EUR]"),
    ] {
        let (_, got) = type_at("test.sfr", src, line, 10).expect("a type");
        assert_eq!(got, ty, "line {line}");
    }
}

#[test]
fn decimals_divided_inside_a_loop_over_borrowed_records() {
    // Ownership: decimals are copied, so a field of a borrowed struct is
    // divided and rounded any number of times.
    let src = "struct Line {
    qty: decimal,
    total: decimal
}

impl Line {
    unit_price(self: &Line) -> decimal {
        return div(self.total, self.qty, 2, Rounding.HalfUp)
    }
}

main {
    lines := [Line(qty: 3d, total: 10d), Line(qty: 4d, total: 10d)]
    for line in &lines {
        echo(line.unit_price())
        echo(line.total / 100d)
        echo(div(line.total, line.qty, 0, Rounding.Ceiling))
    }
    echo(len(lines))
}
";
    assert_run(src, "3.33\n0.1\n4\n2.50\n0.1\n3\n2\n");
}

// ------------------------------------------------- against Python's decimal

/// `data/rounding-vectors.txt`, written by `scripts/rounding_vectors.py`
/// from Python's `decimal` module: an expression, a tab, and what `echo`
/// prints for it.
const VECTORS: &str = include_str!("data/rounding-vectors.txt");

/// Every vector whose expression starts with `prefix`, run 500 to a
/// program. Returns how many were checked.
fn check_vectors(prefix: &str) -> usize {
    let cases: Vec<(&str, &str)> = VECTORS
        .lines()
        .filter(|line| line.starts_with(prefix))
        .map(|line| {
            line.split_once('\t')
                .expect("an expression, a tab, a result")
        })
        .collect();
    for chunk in cases.chunks(500) {
        let mut src = String::from("main {\n");
        for (expr, _) in chunk {
            src.push_str(&format!("    echo({expr})\n"));
        }
        src.push_str("}\n");
        let report = run_source("vectors.sfr", &src);
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        let printed: Vec<&str> = report.stdout.lines().collect();
        assert_eq!(printed.len(), chunk.len());
        for ((expr, expected), got) in chunk.iter().zip(printed) {
            assert_eq!(got, *expected, "{expr}");
        }
    }
    cases.len()
}

#[test]
fn a_built_in_used_as_a_value_suggests_the_closure_of_the_form_wanted() {
    // A second-model review of v0.70 found that the longer forms got the
    // closure of the shorter one, which does not compile where it is
    // pasted. Each fix now matches the function type the place wants.
    for (ty, name, closure) in [
        (
            "fn(money, int, Rounding) -> money",
            "round_to",
            "fn(m: money, places: int, r: Rounding) -> money { round_to(m, places, r) }",
        ),
        (
            "fn(decimal, int, Rounding) -> decimal",
            "round_to",
            "fn(d: decimal, places: int, r: Rounding) -> decimal { round_to(d, places, r) }",
        ),
        (
            "fn(money, int, Leftover) -> [money]",
            "split",
            "fn(m: money, parts: int, leftover: Leftover) -> [money] { split(m, parts, leftover) }",
        ),
        (
            "fn(decimal, string, Rounding) -> money",
            "money",
            "fn(value: decimal, code: string, r: Rounding) -> money { money(value, code, r) }",
        ),
        (
            "fn(decimal, decimal, int, Rounding) -> decimal",
            "div",
            "fn(a: decimal, b: decimal, places: int, r: Rounding) -> decimal { div(a, b, places, r) }",
        ),
        (
            "fn(decimal, decimal, int, Rounding) -> decimal",
            "mul",
            "fn(a: decimal, b: decimal, places: int, r: Rounding) -> decimal { mul(a, b, places, r) }",
        ),
        (
            "fn(money, int, Rounding) -> money",
            "div",
            "fn(m: money, by: int, r: Rounding) -> money { div(m, by, r) }",
        ),
        (
            "fn(money, money, int, Rounding) -> decimal",
            "ratio",
            "fn(a: money, b: money, places: int, r: Rounding) -> decimal { ratio(a, b, places, r) }",
        ),
        (
            "fn(decimal, Rounding) -> int",
            "to_int",
            "fn(d: decimal, r: Rounding) -> int { to_int(d, r) }",
        ),
        (
            "fn(decimal, int, Rounding) -> string",
            "to_fixed",
            "fn(d: decimal, places: int, r: Rounding) -> string { to_fixed(d, places, r) }",
        ),
    ] {
        let src = main_of(&format!("f: {ty} := {name}\necho(1)"));
        let d = only_static(&src, "SFR-E0010");
        assert!(
            fix_of(&d).contains(&format!("`{closure}`")),
            "{ty} {name}: {}",
            fix_of(&d)
        );
        let pasted = main_of(&format!("f: {ty} := {closure}\necho(1)"));
        let checked = check_source("test.sfr", &pasted);
        assert!(checked.ok, "{closure}: {}", render_human(&checked.diagnostics));
    }
}

#[test]
fn a_chain_of_decimal_factors_on_money_is_one_diagnostic_whose_fix_compiles() {
    // The review of v0.70: `m * 0.5d * 2d` gave a second SFR-E0097 whose
    // fix, `mul(m * 0.5d, 2d, ...)`, was itself SFR-E0097.
    for (expr, fix) in [
        ("m * 0.5d * 2d", "mul(m, 0.5d * 2d, Rounding.HalfUp)"),
        ("0.5d * m * 2d", "mul(m, 0.5d * 2d, Rounding.HalfUp)"),
        (
            "m * 0.5d * 2d * 1.5d",
            "mul(m, 0.5d * 2d * 1.5d, Rounding.HalfUp)",
        ),
    ] {
        let src = main_of(&format!("m := money(10d, \"EUR\")\necho({expr})"));
        let d = only_static(&src, "SFR-E0097");
        assert!(
            fix_of(&d).contains(&format!("`{fix}`")),
            "{expr}: {}",
            fix_of(&d)
        );
        assert_eq!(d.span.start.column, 10, "{expr}");
        let fixed = main_of(&format!("m := money(10d, \"EUR\")\necho({fix})"));
        assert!(run_source("test.sfr", &fixed).ok, "{fix}");
    }
    assert_run(
        &main_of("m := money(10d, \"EUR\")\necho(mul(m, 0.5d * 2d * 1.5d, Rounding.HalfUp))"),
        "EUR 15.00\n",
    );
}

#[test]
fn a_number_divided_by_money_does_not_suggest_the_other_quotient() {
    // The review of v0.70: `2d / m` suggested `div(m, 2d, ...)`, which is
    // `m / 2`, not what was written.
    let src = main_of("m := money(10d, \"EUR\")\necho(2d / m)");
    let d = only_static(&src, "SFR-E0008");
    let fix = fix_of(&d);
    assert!(!fix.contains("div(m, 2d"), "{fix}");
    assert!(fix.contains("cannot be divided by money"), "{fix}");
    assert!(fix.contains("ratio(a, b, 18, Rounding.HalfUp)"), "{fix}");
}

#[test]
fn a_files_own_rounding_enum_is_named_as_what_hides_the_prelude_one() {
    // The review of v0.70: an aliased library may declare `enum Rounding`,
    // and then its `Rounding.HalfUp` is its own variant, which `mul`
    // refuses. The fix used to say "pass a `Rounding`", a dead end there.
    let dir = std::env::temp_dir().join(format!(
        "sarfar-own-rounding-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "pub enum Rounding {\n    HalfUp,\n    Down\n}\n\npub f(m: money) -> money {\n    return mul(m, 1.5d, Rounding.HalfUp)\n}\n",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    let source = "import \"lib.sfr\" as lib\n\nmain {\n    echo(lib.f(money(1.01d, \"EUR\")))\n}\n";
    std::fs::write(&main, source).unwrap();
    let report = check_source(main.to_str().unwrap(), source);
    assert_eq!(
        report.diagnostics.len(),
        1,
        "{}",
        render_human(&report.diagnostics)
    );
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0008");
    assert!(
        d.message.contains("hides the prelude's `Rounding`"),
        "{}",
        d.message
    );
    assert!(fix_of(d).contains("Rename"), "{}", fix_of(d));
    // Renamed as the fix says, it runs.
    std::fs::write(
        dir.join("lib.sfr"),
        "pub enum RoundingMode {\n    HalfUp,\n    Down\n}\n\npub f(m: money) -> money {\n    return mul(m, 1.5d, Rounding.HalfUp)\n}\n",
    )
    .unwrap();
    let report = run_source(main.to_str().unwrap(), source);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "EUR 1.52\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ratio_of_amounts_near_the_largest_does_not_overflow() {
    // The review of v0.70: `ratio` with a `b` above about 2^123 minor
    // units stopped with SFR-E0020 from the long division itself.
    let src = main_of("max := money(1701411834604692317316873037158841057.27d, \"USD\")\nless := max - money(0.01d, \"USD\")\necho(ratio(less, max, 2, Rounding.HalfUp))\necho(ratio(less, max, 18, Rounding.Down))\necho(div(amount(less), amount(max), 4, Rounding.Floor))");
    assert_run(&src, "1.00\n0.999999999999999999\n0.9999\n");
}

// ------------------------------------- the review of v0.71: fixes pasted

/// The first call in backticks in `fix` that starts with `start`.
fn call_in(fix: &str, start: &str) -> String {
    let at = fix
        .find(&format!("`{start}"))
        .unwrap_or_else(|| panic!("no `{start}...` in {fix}"));
    let rest = &fix[at + 1..];
    rest[..rest.find('`').unwrap()].to_string()
}

#[test]
fn f1_a_local_quotient_becomes_prorate_only_where_it_means_the_same() {
    let balance = "balance := money(24301.50d, \"USD\")\n";
    // Each program reads `monthly` once, in a `mul`, but `prorate(balance,
    // rate, 1200d, ...)` there would not compute what it computes: the
    // fix is the generic one, which names no rewrite of the `mul`.
    for body in [
        // `rate` changes after the quotient is taken.
        "mut rate := 4d\nmonthly := rate / 1200d\nrate = 8d\necho(mul(balance, monthly, Rounding.HalfUp))",
        // An inner block's `rate` is another binding.
        "rate := 4d\nmonthly := rate / 1200d\nif true {\n    rate := 8d\n    echo(rate)\n    echo(mul(balance, monthly, Rounding.HalfUp))\n}",
        // In a loop, the operands would be read on every pass.
        "rate := 4d\nmonthly := rate / 1200d\nfor i in 0..2 {\n    echo(mul(balance, monthly, Rounding.HalfUp))\n}",
        // In a closure.
        "rate := 4d\nmonthly := rate / 1200d\nf := fn() -> money { mul(balance, monthly, Rounding.HalfUp) }\necho(f())",
    ] {
        let src = main_of(&format!("{balance}{body}"));
        let d = only_static(&src, "SFR-E0099");
        assert!(!fix_of(&d).contains("prorate(balance"), "{body}\n{}", fix_of(&d));
        assert!(fix_of(&d).contains("<amount of money>"), "{}", fix_of(&d));
        // The quotient's own fix, pasted, computes what `/` did before.
        let pasted = src.replace("rate / 1200d", &call_in(fix_of(&d), "div("));
        assert!(run_source("test.sfr", &pasted).ok, "{pasted}");
    }
    // A function with a side effect as an operand: calling it again later
    // is not the same program.
    let src = format!(
        "next(c: &mut int) -> decimal {{\n    c = c + 1\n    return to_decimal(c)\n}}\n\n{}",
        main_of(&format!(
            "{balance}mut ctr := 0\nq := next(&mut ctr) / 3d\necho(next(&mut ctr))\necho(mul(balance, q, Rounding.HalfUp))"
        ))
    );
    let d = only_static(&src, "SFR-E0099");
    assert!(!fix_of(&d).contains("prorate(balance"), "{}", fix_of(&d));
    // Names that still mean the same: the rewrite, which pasted prints
    // the exact interest.
    let src = main_of(&format!(
        "{balance}rate := 4d\nmonthly := rate / 1200d\necho(mul(balance, monthly, Rounding.HalfUp))"
    ));
    let d = only_static(&src, "SFR-E0099");
    let call = call_in(fix_of(&d), "prorate(");
    assert_eq!(call, "prorate(balance, rate, 1200d, Rounding.HalfUp)");
    let pasted = src
        .replace("    monthly := rate / 1200d\n", "")
        .replace("mul(balance, monthly, Rounding.HalfUp)", &call);
    assert_run(&pasted, "USD 81.01\n");
}

#[test]
fn f2_a_chain_of_divisions_is_one_diagnostic_that_rounds_once() {
    let vars = "m := money(3.00d, \"USD\")\na := 2d\nb := 3d\nc := 2d\n";
    for (expr, call, value) in [
        // In a `mul`: one `prorate` over the whole chain.
        (
            "mul(m, a / b / c, Rounding.Up)",
            "prorate(m, a, b * c, Rounding.Up)",
            "USD 1.00",
        ),
        (
            "mul(m, a / b * c, Rounding.Up)",
            "prorate(m, a * c, b, Rounding.Up)",
            "USD 4.00",
        ),
        (
            "mul(m, c * a / b, Rounding.Up)",
            "prorate(m, c * a, b, Rounding.Up)",
            "USD 4.00",
        ),
        (
            "mul(m, a / b / 100d, Rounding.Up)",
            "prorate(m, a, b * 100d, Rounding.Up)",
            "USD 0.02",
        ),
        // On its own: one `div` over the whole chain.
        (
            "2d / 3d / 2d",
            "div(2d, 3d * 2d, 18, Rounding.HalfUp)",
            "0.333333333333333333",
        ),
        (
            "a / b * c",
            "div(a * c, b, 18, Rounding.HalfUp)",
            "1.333333333333333333",
        ),
        (
            "a / b / 100d",
            "div(a, b * 100d, 18, Rounding.HalfUp)",
            "0.006666666666666667",
        ),
        (
            "(a + 1d) / b / c",
            "div(a + 1d, b * c, 18, Rounding.HalfUp)",
            "0.500000000000000000",
        ),
    ] {
        let src = main_of(&format!("{vars}echo({expr})"));
        let d = only_static(&src, "SFR-E0099");
        let start = call.split('(').next().unwrap();
        assert_eq!(call_in(fix_of(&d), &format!("{start}(")), call, "{expr}");
        assert_run(
            &main_of(&format!("{vars}echo({call})")),
            &format!("{value}\n"),
        );
    }
    // Two refused quotients multiplied: one diagnostic.
    let src = main_of(&format!("{vars}echo(a / b * (c / b))"));
    let d = only_static(&src, "SFR-E0099");
    assert_eq!(
        call_in(fix_of(&d), "div("),
        "div(a * c, b * b, 18, Rounding.HalfUp)"
    );
}

#[test]
fn f3_a_quotient_in_money_gets_the_call_that_replaces_it_and_no_name_m() {
    let vars = "m := money(100.00d, \"USD\")\na := 2d\nb := 3d\n";
    for (expr, call, value) in [
        (
            "money(amount(m) * a / b, \"USD\", Rounding.Up)",
            "money(div(amount(m) * a, b, 2, Rounding.Up), \"USD\")",
            "USD 66.67",
        ),
        (
            "money(amount(m) * a / b, currency(m), Rounding.Up)",
            "prorate(m, a, b, Rounding.Up)",
            "USD 66.67",
        ),
        (
            "money(amount(m) / b, currency(m), Rounding.Down)",
            "div(m, b, Rounding.Down)",
            "USD 33.33",
        ),
        (
            "money(amount(m) * a / b, \"JPY\", Rounding.HalfUp)",
            "money(div(amount(m) * a, b, 0, Rounding.HalfUp), \"JPY\")",
            "JPY 67",
        ),
    ] {
        let src = main_of(&format!("{vars}echo({expr})"));
        let d = only_static(&src, "SFR-E0099");
        let start = call.split('(').next().unwrap();
        assert_eq!(call_in(fix_of(&d), &format!("{start}(")), call, "{expr}");
        assert_run(
            &main_of(&format!("{vars}echo({call})")),
            &format!("{value}\n"),
        );
    }
    // Elsewhere the amount is a placeholder, which does not compile when
    // pasted as it is.
    let src = main_of(&format!("{vars}x := amount(m) * a / b\necho(x)"));
    let d = only_static(&src, "SFR-E0099");
    let call = call_in(fix_of(&d), "prorate(");
    assert_eq!(
        call,
        "prorate(<amount of money>, amount(m) * a, b, Rounding.HalfUp)"
    );
    assert!(!check_source("test.sfr", &main_of(&format!("{vars}echo({call})"))).ok);
}

#[test]
fn f4_the_message_quotes_the_division_as_written_in_its_own_file() {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-division-module-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "const D := 3d\n\npub third(x: decimal) -> decimal {\n    return x / D\n}\n",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    for source in [
        "import \"lib.sfr\" (third)\n\nconst D := 4d\n\nmain {\n    echo(third(10d))\n    echo(10d / D)\n}\n",
        "import \"lib.sfr\" as l3\n\nmain {\n    echo(l3.third(10d))\n}\n",
    ] {
        std::fs::write(&main, source).unwrap();
        let report = check_source(main.to_str().unwrap(), source);
        assert_eq!(report.diagnostics.len(), 1, "{}", render_human(&report.diagnostics));
        let d = &report.diagnostics[0];
        assert!(d.message.contains("`x / D`"), "{}", d.message);
        assert!(fix_of(d).contains("`div(x, D, 18, Rounding.HalfUp)`"), "{}", fix_of(d));
    }
    let _ = std::fs::remove_dir_all(&dir);
    // Parentheses as written.
    let src = main_of("a := 1d\nb := 2d\nc := 7d\nd := 4d\necho((a + b) / (c - d))");
    let d = only_static(&src, "SFR-E0099");
    assert!(d.message.contains("`(a + b) / (c - d)`"), "{}", d.message);
    let pasted = src.replace("(a + b) / (c - d)", &call_in(fix_of(&d), "div("));
    assert_run(&pasted, "1.000000000000000000\n");
}

#[test]
fn f5_arguments_mixed_up_get_a_call_that_compiles() {
    let vars = "m := money(10.00d, \"EUR\")\nd := 0.19d\n";
    let src = main_of(&format!("{vars}echo(mul(d, m, Rounding.HalfUp))"));
    let e = only_static(&src, "SFR-E0008");
    let call = call_in(fix_of(&e), "mul(");
    assert_eq!(call, "mul(m, d, Rounding.HalfUp)");
    assert_run(&main_of(&format!("{vars}echo({call})")), "EUR 1.90\n");
    for (expr, call, value) in [
        (
            "div(3, d, 2, Rounding.HalfUp)",
            "div(3d, d, 2, Rounding.HalfUp)",
            "15.79",
        ),
        (
            "div(1.5, 2.5, 2, Rounding.HalfUp)",
            "div(1.5d, 2.5d, 2, Rounding.HalfUp)",
            "0.60",
        ),
        (
            "mul(3, d, 1, Rounding.Up)",
            "mul(3d, d, 1, Rounding.Up)",
            "0.6",
        ),
    ] {
        let src = main_of(&format!("{vars}echo({expr})"));
        let e = only_static(&src, "SFR-E0008");
        let start = call.split('(').next().unwrap();
        assert_eq!(call_in(fix_of(&e), &format!("{start}(")), call, "{expr}");
        assert_run(
            &main_of(&format!("{vars}echo({call})")),
            &format!("{value}\n"),
        );
    }
}

#[test]
fn f6_a_generic_four_parameter_type_gets_the_decimal_closure() {
    let src = "gen[T, U](f: fn(T, T, int, Rounding) -> U, a: T, b: T) -> U {\n    return f(a, b, 4, Rounding.HalfUp)\n}\n\nmain {\n    echo(gen(div, 1d, 8d))\n}\n";
    let d = check_source("test.sfr", src).diagnostics;
    assert_eq!(d.len(), 1, "{}", render_human(&d));
    let closure = call_in(fix_of(&d[0]), "fn(");
    assert_eq!(
        closure,
        "fn(a: decimal, b: decimal, places: int, r: Rounding) -> decimal { div(a, b, places, r) }"
    );
    let pasted = src.replace("gen(div,", &format!("gen({closure},"));
    assert_run(&pasted, "0.1250\n");
}

#[test]
fn f7_a_literal_number_of_places_out_of_range_is_reported_before_the_run() {
    let vars = "m := money(1.00d, \"EUR\")\nd := 2d\n";
    for expr in [
        "div(d, d, 19, Rounding.HalfUp)",
        "mul(d, d, 19, Rounding.HalfUp)",
        "ratio(m, m, 19, Rounding.HalfUp)",
        "round_to(d, 19)",
        "div(d, d, -1, Rounding.HalfUp)",
    ] {
        let src = main_of(&format!("{vars}echo({expr})"));
        let e = only_static(&src, "SFR-E0087");
        assert!(e.message.contains("places from 0 to 18"), "{}", e.message);
        // As the fix says, 18 places is the most.
        let pasted = src.replace("19", "18").replace("-1", "18");
        assert!(run_source("test.sfr", &pasted).ok, "{pasted}");
    }
}

#[test]
fn constants_negated_and_worked_out_before_the_run() {
    // A divisor named by a negated constant is that constant's value.
    assert_run(
        "const B := 4d\nconst C := -B\n\nmain {\n    x := 10d\n    echo(x / C)\n    echo(x / -B)\n}\n",
        "-2.5\n-2.5\n",
    );
    // A constant's product that needs more than 18 places is reported by
    // `check`, with a literal that fits.
    let src = "const X := 0.0000000001d * 0.0000000003d\n\nmain {\n    echo(X)\n}\n";
    let d = only_static(src, "SFR-E0100");
    assert!(
        fix_of(&d).contains("`0.000000000000000000d`"),
        "{}",
        fix_of(&d)
    );
    let pasted = src.replace("0.0000000001d * 0.0000000003d", "0.000000000000000000d");
    assert_run(&pasted, "0.000000000000000000\n");
    let src = "const T := 0.000000000000000001d\nconst Q := T / 4d\n\nmain {\n    echo(Q)\n}\n";
    only_static(src, "SFR-E0100");
    // Exact constant arithmetic is fine, and so is a constant built on one.
    assert_run(
        "const A := 0.5d * 0.25d\nconst B := A / 2d + 1d\n\nmain {\n    echo(B)\n}\n",
        "1.0625\n",
    );
}

#[test]
fn negating_the_smallest_decimal_says_decimal() {
    let src = main_of("x := -170141183460469231731687303715884105.727d - 0.001d\necho(-x)");
    let d = assert_runtime(&src, "SFR-E0020");
    assert!(d.message.contains("decimal overflow"), "{}", d.message);
}

const LIMIT_VECTORS: &str = include_str!("data/limit-vectors.txt");

#[test]
fn results_near_the_limits_agree_with_pythons_decimal() {
    // The v0.71 review: results that fit stopped with SFR-E0020 when an
    // intermediate did not fit in 128 bits (two 18-place coefficients
    // multiplied, a quotient of 10^20 carried to 18 places, an amount of
    // 10^30 times a rate). They are formed in 256 bits now. The expected
    // values come from Python's `decimal` (`scripts/rounding_vectors.py
    // --limits`).
    let cases: Vec<(&str, &str)> = LIMIT_VECTORS
        .lines()
        .map(|line| line.split_once('\t').unwrap())
        .collect();
    assert_eq!(cases.len(), 3156);
    for chunk in cases.chunks(500) {
        let mut src = String::from("main {\n");
        for (expr, _) in chunk {
            src.push_str(&format!("    echo({expr})\n"));
        }
        src.push_str("}\n");
        let report = run_source("limits.sfr", &src);
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        for ((expr, expected), got) in chunk.iter().zip(report.stdout.lines()) {
            assert_eq!(got, *expected, "{expr}");
        }
    }
    // The smallest coefficient divided by one, and multiplied by one.
    assert_run(
        &main_of("x := -170141183460469231731687303715884105.727d - 0.001d\necho(div(x, 1d, 3, Rounding.HalfUp))\necho(mul(x, 1d, 3, Rounding.HalfUp))\necho(x * 1d)\necho(x / 1d)"),
        "-170141183460469231731687303715884105.728\n-170141183460469231731687303715884105.728\n-170141183460469231731687303715884105.728\n-170141183460469231731687303715884105.728\n",
    );
}

#[test]
fn sums_remainders_and_allocations_near_the_limits_do_not_stop() {
    // From the review fuzzer: each result fits, though an operand written
    // at the other's scale does not fit in 128 bits.
    assert_run(
        &main_of("a := 335767239178262953491108989978758d\nb := 170141183460469231731687303715884.105727d\necho(a - b)\necho(b - a)\necho(-b + a)"),
        "165626055717793721759421686262873.894273\n-165626055717793721759421686262873.894273\n165626055717793721759421686262873.894273\n",
    );
    assert_run(
        &main_of("a := 714489050000000000000000d\nb := 0.00000000000000609d\necho(a % b)\nc := 0.000000000000000958d\nd := 17014118346046923173168730371588410572.5d\necho(c % d)"),
        "0.00000000000000515\n0.000000000000000958\n",
    );
    assert_run(
        &main_of("m := money(-1701411834604692317316873037158841057.21d, \"EUR\")\necho(allocate(m, [70, 1]))"),
        "[EUR -1677448287638429045241987501424209493.02, EUR -23963546966263272074885535734631564.19]\n",
    );
}
