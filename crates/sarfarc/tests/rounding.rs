//! v0.70: money arithmetic says how it rounds. `Rounding` and `Leftover` are
//! enums of the prelude; `mul`, `div`, `prorate`, `convert`, `convert_div`,
//! `money(d, code, r)`, and `round_to(x, places, r)` round once, the way the
//! call names; `split(m, n, leftover)` names where the left-over minor units
//! go; `ratio` and `sign` read money without unwrapping it; `allocate`
//! takes `[decimal]` and `[money]` weights. `money * decimal`, and `split`
//! and `convert` without their last argument, no longer compile.

use sarfarc::{
    check_source, format_source, render_human, run_source, run_source_with, test_source, type_at,
    Category, Diagnostic, RunOptions,
};

fn assert_run(src: &str, expected: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        report.ok,
        "expected success, got\n{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected);
}

/// The one diagnostic of a program that must not check, and that must not
/// run either.
fn only_static(src: &str, id: &str) -> Diagnostic {
    let diags = check_source("test.sfr", src).diagnostics;
    assert_eq!(diags.len(), 1, "{src}\n{}", render_human(&diags));
    assert_eq!(diags[0].id, id, "{src}\n{}", render_human(&diags));
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert_eq!(executed.stdout, "");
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
fn mul_agrees_with_pythons_decimal_for_every_rounding() {
    // v0.71: `mul` of two decimals has its own vectors (tests/division.rs).
    assert_eq!(check_vectors("mul(money("), 2093);
}

#[test]
fn div_agrees_with_pythons_decimal_for_every_rounding() {
    // v0.71: `div` of two decimals has its own vectors (tests/division.rs).
    assert_eq!(check_vectors("div(money("), 2093);
}

#[test]
fn prorate_agrees_with_pythons_decimal_for_every_rounding() {
    assert_eq!(check_vectors("prorate("), 2737);
}

#[test]
fn convert_agrees_with_pythons_decimal_for_every_rounding() {
    assert_eq!(check_vectors("convert("), 686);
}

#[test]
fn convert_div_agrees_with_pythons_decimal_for_every_rounding() {
    assert_eq!(check_vectors("convert_div("), 854);
}

#[test]
fn rounding_a_decimal_into_money_agrees_with_pythons_decimal() {
    assert_eq!(check_vectors("money("), 238);
}

#[test]
fn round_to_with_a_rounding_agrees_with_pythons_decimal() {
    assert_eq!(check_vectors("round_to("), 1008);
}

#[test]
fn the_vectors_cover_every_rounding_and_three_kinds_of_currency() {
    for rounding in ROUNDINGS {
        for code in ["JPY", "EUR", "KWD"] {
            for function in ["mul(", "div(", "prorate(", "money(", "round_to(money("] {
                let n = VECTORS
                    .lines()
                    .filter(|l| {
                        l.starts_with(function)
                            && l.contains(&format!("Rounding.{rounding})"))
                            && l.contains(&format!("\"{code}\""))
                    })
                    .count();
                assert!(n > 0, "{function} {rounding} {code}");
            }
        }
        let converted = VECTORS
            .lines()
            .filter(|l| l.starts_with("convert(") && l.contains(&format!("Rounding.{rounding})")))
            .count();
        assert_eq!(converted, 98, "{rounding}");
        // `convert_div` into and out of each kind of currency.
        for (from, to) in [
            ("USD", "EUR"),
            ("JPY", "EUR"),
            ("EUR", "JPY"),
            ("USD", "KWD"),
            ("KWD", "USD"),
        ] {
            let n = VECTORS
                .lines()
                .filter(|l| {
                    l.starts_with("convert_div(")
                        && l.contains(&format!("Rounding.{rounding})"))
                        && l.contains(&format!("\"{from}\"), \"{to}\""))
                })
                .count();
            assert!(n > 0, "convert_div {from} {to} {rounding}");
        }
    }
    // Ties and a negative amount among the divisions: 1 / 8 = 0.125,
    // 12.34 / 0.008 = 1542.5 yen, 12.34 / 8 = 1.5425 dinar.
    assert!(VECTORS
        .contains("convert_div(money(1d, \"USD\"), \"EUR\", 8d, Rounding.HalfEven)\tEUR 0.12\n"));
    assert!(VECTORS.contains(
        "convert_div(money(12.34d, \"EUR\"), \"JPY\", 0.008d, Rounding.HalfDown)\tJPY 1542\n"
    ));
    assert!(VECTORS.contains(
        "convert_div(money(12.34d, \"USD\"), \"KWD\", 8d, Rounding.HalfUp)\tKWD 1.543\n"
    ));
    assert!(VECTORS.contains(
        "convert_div(money(-100d, \"USD\"), \"EUR\", 1.0850d, Rounding.Floor)\tEUR -92.17\n"
    ));
    // Negative amounts and exact ties are among them.
    assert!(VECTORS.contains("mul(money(-0.05d, \"EUR\"), 0.5d, Rounding.HalfEven)\tEUR -0.02\n"));
    assert!(VECTORS.contains("mul(money(-0.05d, \"EUR\"), 0.5d, Rounding.HalfUp)\tEUR -0.03\n"));
    assert!(VECTORS.contains("mul(money(5d, \"JPY\"), 0.5d, Rounding.HalfDown)\tJPY 2\n"));
    assert!(VECTORS.contains("mul(money(0.005d, \"KWD\"), 0.5d, Rounding.Ceiling)\tKWD 0.003\n"));
}

// ------------------------------------------------------------ worked by hand

#[test]
fn the_seven_roundings_on_a_tie_worked_by_hand() {
    // EUR 0.05 * 0.5 is 0.025: exactly between EUR 0.02 and EUR 0.03.
    let mut body = String::new();
    for r in ROUNDINGS {
        body.push_str(&format!(
            "echo(mul(money(0.05d, \"EUR\"), 0.5d, Rounding.{r}))\n"
        ));
    }
    for r in ROUNDINGS {
        body.push_str(&format!(
            "echo(mul(money(-0.05d, \"EUR\"), 0.5d, Rounding.{r}))\n"
        ));
    }
    assert_run(
        &main_of(&body),
        // HalfUp, HalfEven, HalfDown, Up, Down, Floor, Ceiling.
        "EUR 0.03\nEUR 0.02\nEUR 0.02\nEUR 0.03\nEUR 0.02\nEUR 0.02\nEUR 0.03\n\
EUR -0.03\nEUR -0.02\nEUR -0.02\nEUR -0.03\nEUR -0.02\nEUR -0.03\nEUR -0.02\n",
    );
    // EUR 0.15 * 0.5 is 0.075: half to even goes up to the even 8.
    assert_run(
        &main_of("echo(mul(money(0.15d, \"EUR\"), 0.5d, Rounding.HalfEven))\necho(mul(money(0.15d, \"EUR\"), 0.5d, Rounding.HalfDown))"),
        "EUR 0.08\nEUR 0.07\n",
    );
}

#[test]
fn mul_is_the_commercial_vat_and_discount_of_a_ticket() {
    assert_run(
        &main_of(
            "\
net := money(100.00d, \"EUR\")
echo(mul(net, 0.19d, Rounding.HalfUp))
echo(mul(money(33.33d, \"EUR\"), 0.07d, Rounding.HalfUp))
echo(mul(money(2.50d, \"EUR\"), 0.19d, Rounding.HalfUp))
echo(mul(money(2.50d, \"EUR\"), 0.19d, Rounding.HalfEven))
echo(mul(net, 3, Rounding.HalfUp))
echo(mul(money(1999d, \"JPY\"), 0.1d, Rounding.Down))
echo(mul(money(1.005d, \"KWD\"), 0.5d, Rounding.HalfUp))
echo(net)",
        ),
        // 33.33 * 0.07 = 2.3331; 2.50 * 0.19 = 0.475, a tie; 199.9 yen;
        // 0.5025 dinar, a tie.
        "EUR 19.00\nEUR 2.33\nEUR 0.48\nEUR 0.48\nEUR 300.00\nJPY 199\nKWD 0.503\nEUR 100.00\n",
    );
}

#[test]
fn div_rounds_the_exact_quotient_once() {
    assert_run(
        &main_of(
            "\
ten := money(10.00d, \"EUR\")
echo(div(ten, 3, Rounding.HalfUp))
echo(div(ten, 3, Rounding.Up))
echo(div(ten, 3, Rounding.Ceiling))
echo(div(ten, 3, Rounding.Floor))
echo(div(-ten, 3, Rounding.Up))
echo(div(-ten, 3, Rounding.Floor))
echo(div(-ten, 3, Rounding.Ceiling))
echo(div(-ten, 3, Rounding.Down))
echo(div(ten, -3, Rounding.Floor))
echo(div(money(119.00d, \"EUR\"), 1.19d, Rounding.HalfUp))
echo(div(money(100.00d, \"EUR\"), 1.19d, Rounding.HalfUp))
echo(div(money(100d, \"JPY\"), 8, Rounding.HalfEven))
echo(div(money(1d, \"KWD\"), 3, Rounding.HalfUp))
echo(div(ten, 4, Rounding.HalfUp))",
        ),
        // 100 / 1.19 = 84.0336...; 100 / 8 = 12.5 yen, a tie.
        "EUR 3.33\nEUR 3.34\nEUR 3.34\nEUR 3.33\nEUR -3.34\nEUR -3.34\nEUR -3.33\nEUR -3.33\nEUR -3.34\nEUR 100.00\nEUR 84.03\nJPY 12\nKWD 0.333\nEUR 2.50\n",
    );
    // 1 / 8.000000000000000001 is just under 0.125, and
    // 1 / 7.999999999999999999 just over it. A `decimal` quotient rounded
    // to 18 places first (what `/` did before v0.71, now written as
    // `div(a, b, 18, r)`) lands on 0.125 both times, so rounding it again
    // goes the wrong way; `div` rounds the exact quotient once.
    assert_run(
        &main_of(
            "\
one := money(1d, \"EUR\")
echo(div(one, 8.000000000000000001d, Rounding.HalfUp))
echo(div(one, 7.999999999999999999d, Rounding.HalfDown))
echo(div(amount(one), 8.000000000000000001d, 18, Rounding.HalfUp))
echo(round_to(div(amount(one), 8.000000000000000001d, 18, Rounding.HalfUp), 2))
echo(div(amount(one), 8.000000000000000001d, 2, Rounding.HalfUp))
echo(prorate(one, 1d, 8.000000000000000001d, Rounding.HalfUp))
echo(prorate(one, 1d, 7.999999999999999999d, Rounding.HalfDown))",
        ),
        "EUR 0.12\nEUR 0.13\n0.125000000000000000\n0.13\n0.12\nEUR 0.12\nEUR 0.13\n",
    );
}

#[test]
fn prorate_is_a_share_of_an_amount_computed_exactly() {
    assert_run(
        &main_of(
            "\
rent := money(1000.00d, \"EUR\")
echo(prorate(rent, 15, 31, Rounding.HalfUp))
echo(prorate(rent, 1, 3, Rounding.HalfUp))
echo(prorate(rent, 2, 3, Rounding.HalfUp))
echo(prorate(money(0.10d, \"EUR\"), 1, 4, Rounding.HalfUp))
echo(prorate(money(0.10d, \"EUR\"), 1, 4, Rounding.HalfEven))
echo(prorate(rent, 12.5d, 100d, Rounding.HalfUp))
echo(prorate(money(119.00d, \"EUR\"), money(50d, \"USD\"), money(100d, \"USD\"), Rounding.HalfUp))
echo(prorate(money(90.00d, \"EUR\"), money(30.00d, \"EUR\"), money(90.00d, \"EUR\"), Rounding.HalfUp))
echo(prorate(money(1000d, \"JPY\"), 1, 3, Rounding.Ceiling))
echo(prorate(rent, 0, 31, Rounding.Up))
echo(prorate(rent, -15, 31, Rounding.HalfUp))
echo(prorate(rent, 31, 31, Rounding.Down))",
        ),
        // 1000 * 15 / 31 = 483.870967...; 0.10 / 4 = 0.025, a tie.
        "EUR 483.87\nEUR 333.33\nEUR 666.67\nEUR 0.03\nEUR 0.02\nEUR 125.00\nEUR 59.50\nEUR 30.00\nJPY 334\nEUR 0.00\nEUR -483.87\nEUR 1000.00\n",
    );
}

#[test]
fn ratio_is_the_quotient_of_two_amounts_as_a_decimal() {
    assert_run(
        &main_of(
            "\
echo(ratio(money(50.00d, \"EUR\"), money(200.00d, \"EUR\"), 2, Rounding.HalfUp))
echo(ratio(money(1d, \"EUR\"), money(3d, \"EUR\"), 18, Rounding.HalfUp))
echo(ratio(money(2d, \"EUR\"), money(3d, \"EUR\"), 18, Rounding.HalfUp))
echo(ratio(money(-1d, \"JPY\"), money(8d, \"JPY\"), 3, Rounding.HalfUp))
echo(ratio(money(0d, \"KWD\"), money(1.5d, \"KWD\"), 0, Rounding.HalfUp))
echo(ratio(money(3d, \"USD\"), money(3d, \"USD\"), 0, Rounding.HalfUp))
echo(ratio(money(1d, \"EUR\"), money(3d, \"EUR\"), 18, Rounding.HalfUp) == div(amount(money(1d, \"EUR\")), amount(money(3d, \"EUR\")), 18, Rounding.HalfUp))",
        ),
        // v0.71: rounded once, to the places and the way the call names;
        // 18 places, half away from zero, is what `ratio(a, b)` did.
        "0.25\n0.333333333333333333\n0.666666666666666667\n-0.125\n0\n1\ntrue\n",
    );
}

#[test]
fn sign_is_minus_one_zero_or_one() {
    assert_run(
        &main_of(
            "\
echo(sign(money(-0.01d, \"EUR\")))
echo(sign(money(0d, \"EUR\")))
echo(sign(money(5d, \"JPY\")))
echo(sign(money(-0.001d, \"KWD\")))
echo(sign(-2.5d))
echo(sign(0.00d))
echo(sign(0.001d))
echo(sign(-7))
echo(sign(0))
echo(sign(9223372036854775807))
echo(sign(money(3d, \"USD\") - money(5d, \"USD\")) < 0)
if sign(money(0d, \"USD\")) == 0 {
    echo(\"nothing due\")
}",
        ),
        "-1\n0\n1\n-1\n-1\n0\n1\n-1\n0\n1\ntrue\nnothing due\n",
    );
}

#[test]
fn money_with_a_rounding_rounds_a_decimal_into_a_currency() {
    assert_run(
        &main_of(
            "\
echo(money(2.345d, \"EUR\", Rounding.HalfUp))
echo(money(2.345d, \"EUR\", Rounding.HalfEven))
echo(money(-2.345d, \"EUR\", Rounding.HalfUp))
echo(money(-2.345d, \"EUR\", Rounding.Floor))
echo(money(0.5d, \"JPY\", Rounding.HalfUp))
echo(money(0.5d, \"JPY\", Rounding.HalfEven))
echo(money(1.0005d, \"KWD\", Rounding.HalfUp))
echo(money(5d, \"EUR\", Rounding.HalfUp))
echo(money(19.99d, \"EUR\", Rounding.Down))",
        ),
        "EUR 2.35\nEUR 2.34\nEUR -2.35\nEUR -2.35\nJPY 1\nJPY 0\nKWD 1.001\nEUR 5.00\nEUR 19.99\n",
    );
    // The two-argument form stays strict.
    assert_runtime(&main_of("echo(money(2.345d, \"EUR\"))"), "SFR-E0071");
    assert_runtime(
        &main_of("echo(money(2.345d, \"XYZ\", Rounding.HalfUp))"),
        "SFR-E0071",
    );
}

#[test]
fn round_to_takes_a_rounding_for_decimals_and_for_money() {
    assert_run(
        &main_of(
            "\
echo(round_to(2.5d, 0, Rounding.HalfEven))
echo(round_to(3.5d, 0, Rounding.HalfEven))
echo(round_to(-2.5d, 0, Rounding.HalfUp))
echo(round_to(-2.5d, 0, Rounding.Floor))
echo(round_to(-2.5d, 0, Rounding.Ceiling))
echo(round_to(2.345d, 2, Rounding.HalfDown))
echo(round_to(2.345d, 2))
echo(round_to(-2.345d, 2))
echo(round_to(1.5d, 3, Rounding.Up))
echo(round_to(money(12.50d, \"EUR\"), 0, Rounding.HalfUp))
echo(round_to(money(12.50d, \"EUR\"), 0, Rounding.HalfEven))
echo(round_to(money(12.34d, \"EUR\"), 1, Rounding.Down))
echo(round_to(money(-12.34d, \"EUR\"), 1, Rounding.Up))
echo(round_to(money(12.34d, \"EUR\"), 2, Rounding.Up))
echo(round_to(money(1.2345d * 1000d / 1000d, \"KWD\", Rounding.HalfUp), 1, Rounding.HalfUp))
echo(round_to(money(5d, \"JPY\"), 0, Rounding.Up))",
        ),
        // Two arguments keep half away from zero. Money keeps every place
        // of its currency: whole euros print as `EUR 13.00`.
        "2\n4\n-3\n-3\n-2\n2.34\n2.35\n-2.35\n1.500\nEUR 13.00\nEUR 12.00\nEUR 12.30\nEUR -12.40\nEUR 12.34\nKWD 1.200\nJPY 5\n",
    );
    // More places than the currency has, or fewer than none.
    for body in [
        "echo(round_to(money(1d, \"EUR\"), 3, Rounding.HalfUp))",
        "echo(round_to(money(1d, \"JPY\"), 1, Rounding.HalfUp))",
        "echo(round_to(money(1d, \"KWD\"), 4, Rounding.HalfUp))",
        "echo(round_to(money(1d, \"EUR\"), -1, Rounding.HalfUp))",
        // v0.71: a literal out of range is SFR-E0087 before the run, so
        // the places of a decimal come from a variable here.
        "p := 19\necho(round_to(1.5d, p, Rounding.HalfUp))",
        "p := -1\necho(round_to(1.5d, p, Rounding.HalfUp))",
    ] {
        let d = assert_runtime(&main_of(body), "SFR-E0047");
        assert!(d.message.contains("`round_to`"), "{}", d.message);
    }
    let d = assert_runtime(
        &main_of("echo(round_to(money(1d, \"EUR\"), 3, Rounding.HalfUp))"),
        "SFR-E0047",
    );
    assert!(
        d.message.contains("0 to 2") && d.message.contains("EUR"),
        "{}",
        d.message
    );
}

#[test]
fn convert_names_its_rounding() {
    assert_run(
        &main_of(
            "\
usd := money(100d, \"USD\")
echo(convert(usd, \"JPY\", 151.235d, Rounding.HalfUp))
echo(convert(usd, \"JPY\", 151.235d, Rounding.HalfEven))
echo(convert(usd, \"JPY\", 151.235d, Rounding.Down))
echo(convert(money(0.01d, \"USD\"), \"EUR\", 0.5d, Rounding.HalfUp))
echo(convert(money(0.01d, \"USD\"), \"EUR\", 0.5d, Rounding.HalfEven))
echo(convert(money(-0.01d, \"USD\"), \"EUR\", 0.5d, Rounding.Floor))
echo(convert(money(5d, \"JPY\"), \"KWD\", 2d, Rounding.Up))
echo(currency(convert(usd, \"GBP\", 0.79d, Rounding.HalfUp)))
echo(usd)",
        ),
        // 100 * 151.235 = 15123.5 yen, a tie.
        "JPY 15124\nJPY 15124\nJPY 15123\nEUR 0.01\nEUR 0.00\nEUR -0.01\nKWD 10.000\nGBP\nUSD 100.00\n",
    );
}

#[test]
fn convert_div_divides_by_a_rate_quoted_the_other_way_round() {
    // 1 EUR = 1.0850 USD, as the ECB quotes it: dollars become euros by
    // dividing. 100 / 1.085 = 92.1658...
    assert_run(
        &main_of(
            "\
usd := money(100d, \"USD\")
echo(convert_div(usd, \"EUR\", 1.0850d, Rounding.HalfUp))
echo(convert_div(-usd, \"EUR\", 1.0850d, Rounding.HalfUp))
echo(convert_div(usd, \"EUR\", 1.0850d, Rounding.Up))
echo(convert_div(money(1d, \"USD\"), \"EUR\", 8d, Rounding.HalfUp))
echo(convert_div(money(1d, \"USD\"), \"EUR\", 8d, Rounding.HalfEven))
echo(convert_div(money(-1d, \"USD\"), \"EUR\", 8d, Rounding.Floor))
echo(convert_div(money(15001d, \"JPY\"), \"EUR\", 163.25d, Rounding.HalfUp))
echo(convert_div(money(12.34d, \"EUR\"), \"JPY\", 0.008d, Rounding.HalfUp))
echo(convert_div(money(12.34d, \"EUR\"), \"JPY\", 0.008d, Rounding.HalfEven))
echo(convert_div(money(12.34d, \"USD\"), \"KWD\", 8d, Rounding.HalfUp))
echo(convert_div(money(1.000d, \"KWD\"), \"USD\", 0.4d, Rounding.HalfUp))
echo(convert_div(money(10d, \"EUR\"), \"EUR\", 3d, Rounding.HalfUp))
echo(currency(convert_div(usd, \"GBP\", 1.27d, Rounding.HalfUp)))
echo(usd)",
        ),
        // 1 / 8 = 0.125, a tie; 15001 / 163.25 = 91.889...; 12.34 / 0.008 =
        // 1542.5 yen, a tie; 12.34 / 8 = 1.5425 dinar, a tie; 1 / 0.4 = 2.5.
        "EUR 92.17\nEUR -92.17\nEUR 92.17\nEUR 0.13\nEUR 0.12\nEUR -0.13\nEUR 91.89\nJPY 1543\nJPY 1542\nKWD 1.543\nUSD 2.50\nEUR 3.33\nGBP\nUSD 100.00\n",
    );
    // The quotient is exact before its one rounding: 1 / 8.000000000000000001
    // is just under the tie, and 1 / 7.999999999999999999 just over it. A
    // `decimal` quotient of 18 places is 0.125 both times.
    assert_run(
        &main_of(
            "\
one := money(1d, \"USD\")
echo(convert_div(one, \"EUR\", 8.000000000000000001d, Rounding.HalfUp))
echo(convert_div(one, \"EUR\", 7.999999999999999999d, Rounding.HalfDown))
echo(money(div(amount(one), 8.000000000000000001d, 18, Rounding.HalfUp), \"EUR\", Rounding.HalfUp))
echo(convert(one, \"EUR\", div(1d, 8.000000000000000001d, 18, Rounding.HalfUp), Rounding.HalfUp))",
        ),
        "EUR 0.12\nEUR 0.13\nEUR 0.13\nEUR 0.13\n",
    );
    // The same rules as `convert`: a rate above zero, a currency of the
    // table, a result that fits.
    let m = "m := money(10d, \"USD\")\n";
    for body in [
        "echo(convert_div(m, \"EUR\", 0d, Rounding.HalfUp))",
        "echo(convert_div(m, \"EUR\", 0.00d, Rounding.HalfUp))",
        "echo(convert_div(m, \"EUR\", -1.085d, Rounding.HalfUp))",
    ] {
        let d = assert_runtime(&main_of(&format!("{m}{body}")), "SFR-E0047");
        assert!(
            d.message.contains("`convert_div` needs a rate above zero"),
            "{}",
            d.message
        );
        assert!(fix_of(&d).contains("above zero"), "{}", fix_of(&d));
    }
    assert_runtime(
        &main_of(&format!(
            "{m}echo(convert_div(m, \"XYZ\", 1d, Rounding.HalfUp))"
        )),
        "SFR-E0071",
    );
    let d = assert_runtime(
        &main_of(&format!(
            "{m}echo(convert_div(m, \"eur\", 1d, Rounding.HalfUp))"
        )),
        "SFR-E0071",
    );
    assert!(fix_of(&d).contains("`EUR`"), "{}", fix_of(&d));
    let max = "max := money(1701411834604692317316873037158841057.27d, \"USD\")\n";
    for body in [
        "echo(convert_div(max, \"EUR\", 0.5d, Rounding.HalfUp))",
        "echo(convert_div(max, \"KWD\", 1d, Rounding.HalfUp))",
        "echo(convert_div(max, \"EUR\", 0.000000000000000001d, Rounding.Down))",
        "echo(convert_div(max, \"JPY\", 0.000001d, Rounding.Down))",
    ] {
        assert_runtime(&main_of(&format!("{max}{body}")), "SFR-E0020");
    }
    assert_run(
        &main_of(&format!(
            "{max}echo(convert_div(max, \"EUR\", 1d, Rounding.HalfUp) == money(amount(max), \"EUR\"))\necho(convert_div(max, \"JPY\", 100d, Rounding.Down))"
        )),
        "true\nJPY 17014118346046923173168730371588410\n",
    );
}

// ------------------------------------------------------------------ splitting

#[test]
fn split_names_where_the_left_over_units_go() {
    assert_run(
        &main_of(
            "\
ten := money(10.00d, \"EUR\")
echo(split(ten, 6, Leftover.Spread))
echo(split(ten, 6, Leftover.First))
echo(split(ten, 6, Leftover.Last))
echo(split(-ten, 6, Leftover.Spread))
echo(split(-ten, 6, Leftover.First))
echo(split(-ten, 6, Leftover.Last))
echo(split(money(7d, \"JPY\"), 2, Leftover.Last))
echo(split(money(1d, \"KWD\"), 3, Leftover.First))
echo(split(money(0.02d, \"EUR\"), 3, Leftover.Last))
echo(split(money(0.02d, \"EUR\"), 3, Leftover.First))
echo(split(money(0.02d, \"EUR\"), 3, Leftover.Spread))
echo(split(ten, 4, Leftover.Last))
echo(split(ten, 1, Leftover.First))
echo(split(\"a,b\", \",\"))",
        ),
        // 10.00 / 6 is 1.66 six times, and 4 cents are left over.
        "[EUR 1.67, EUR 1.67, EUR 1.67, EUR 1.67, EUR 1.66, EUR 1.66]\n\
[EUR 1.70, EUR 1.66, EUR 1.66, EUR 1.66, EUR 1.66, EUR 1.66]\n\
[EUR 1.66, EUR 1.66, EUR 1.66, EUR 1.66, EUR 1.66, EUR 1.70]\n\
[EUR -1.67, EUR -1.67, EUR -1.67, EUR -1.67, EUR -1.66, EUR -1.66]\n\
[EUR -1.70, EUR -1.66, EUR -1.66, EUR -1.66, EUR -1.66, EUR -1.66]\n\
[EUR -1.66, EUR -1.66, EUR -1.66, EUR -1.66, EUR -1.66, EUR -1.70]\n\
[JPY 3, JPY 4]\n\
[KWD 0.334, KWD 0.333, KWD 0.333]\n\
[EUR 0.00, EUR 0.00, EUR 0.02]\n\
[EUR 0.02, EUR 0.00, EUR 0.00]\n\
[EUR 0.01, EUR 0.01, EUR 0.00]\n\
[EUR 2.50, EUR 2.50, EUR 2.50, EUR 2.50]\n\
[EUR 10.00]\n\
[\"a\", \"b\"]\n",
    );
}

#[test]
fn the_instalments_of_a_ticket_put_every_left_over_cent_on_the_first() {
    // Benchmark task t09: 1000.00 in 7 instalments, left-over cents on the
    // first. 7 * 142.85 = 999.95, so the first is 142.90.
    assert_run(
        &main_of(
            "\
parts := split(money(1000.00d, \"EUR\"), 7, Leftover.First)
echo(parts[0])
echo(parts[1])
echo(parts[6])
mut sum := money(0d, \"EUR\")
for p in parts {
    sum = sum + p
}
echo(sum)",
        ),
        "EUR 142.90\nEUR 142.85\nEUR 142.85\nEUR 1000.00\n",
    );
}

#[test]
fn the_parts_of_split_always_add_up_to_the_whole() {
    assert_run(
        "\
sum_of(parts: &[money], zero: money) -> money {
    mut total := zero
    for p in &parts {
        total = total + p
    }
    return total
}

main {
    mut checked := 0
    for code in [\"JPY\", \"EUR\", \"KWD\"] {
        zero := money(0d, code)
        unit := if code == \"JPY\" { 1d } else if code == \"EUR\" { 0.01d } else { 0.001d }
        for units in -120..121 {
            m := money(to_decimal(units) * unit, code)
            for n in 1..9 {
                base := div(m, n, Rounding.Down)
                spread := split(m, n, Leftover.Spread)
                first := split(m, n, Leftover.First)
                last := split(m, n, Leftover.Last)
                assert(len(spread) == n && len(first) == n && len(last) == n)
                assert(sum_of(&spread, zero) == m)
                assert(sum_of(&first, zero) == m)
                assert(sum_of(&last, zero) == m)
                // Every part starts as m / n rounded toward zero.
                assert(first[n - 1] == base || n == 1)
                assert(last[0] == base || n == 1)
                assert(abs(spread[0] - spread[n - 1]) <= money(unit, code))
                for i in 1..n {
                    assert(first[i] == base)
                    assert(last[i - 1] == base)
                    // No part has the other sign.
                    assert(sign(spread[i]) == 0 || sign(spread[i]) == sign(m))
                }
                checked = checked + 1
            }
        }
    }
    echo(checked)
}
",
        "5784\n",
    );
}

#[test]
fn allocate_takes_decimal_and_money_weights() {
    assert_run(
        &main_of(
            "\
echo(allocate(money(1d, \"USD\"), [0.5d, 1d]))
echo(allocate(money(0.05d, \"USD\"), [0.3d, 0.7d]))
echo(allocate(money(100.00d, \"EUR\"), [33.3d, 33.3d, 33.4d]))
echo(allocate(money(100.00d, \"EUR\"), [50d, 30d, 20d]))
echo(allocate(money(0.10d, \"USD\"), [1d, 0d, 1.0d]))
echo(allocate(money(-1d, \"USD\"), [0.25d, 0.5d]))
echo(allocate(money(100d, \"JPY\"), [0.000000000000000001d, 0.000000000000000002d]))
echo(allocate(money(10.00d, \"EUR\"), [money(70d, \"USD\"), money(20d, \"USD\"), money(10d, \"USD\")]))
echo(allocate(money(1d, \"EUR\"), [money(1d, \"EUR\"), money(2d, \"EUR\")]))
echo(allocate(money(100d, \"EUR\"), [money(1d, \"JPY\"), money(1d, \"JPY\"), money(1d, \"JPY\")]))
weights: [decimal] := [1.5d, 4.5d]
echo(allocate(money(1d, \"GBP\"), weights))
echo(weights)",
        ),
        // The same parts as the `[int]` weights in the same proportion:
        // [1, 2], [3, 7], [333, 333, 334], and so on.
        "[USD 0.33, USD 0.67]\n[USD 0.02, USD 0.03]\n[EUR 33.30, EUR 33.30, EUR 33.40]\n[EUR 50.00, EUR 30.00, EUR 20.00]\n[USD 0.05, USD 0.00, USD 0.05]\n[USD -0.33, USD -0.67]\n[JPY 33, JPY 67]\n[EUR 7.00, EUR 2.00, EUR 1.00]\n[EUR 0.33, EUR 0.67]\n[EUR 33.34, EUR 33.33, EUR 33.33]\n[GBP 0.25, GBP 0.75]\n[1.5, 4.5]\n",
    );
}

#[test]
fn the_parts_of_allocate_add_up_whatever_the_weights_are() {
    assert_run(
        "\
sum_of(parts: &[money], zero: money) -> money {
    mut total := zero
    for p in &parts {
        total = total + p
    }
    return total
}

main {
    mut checked := 0
    zero := money(0d, \"EUR\")
    decimals := [[0.3d, 0.7d], [1d, 1d, 1d], [0.07d, 0.19d, 0d], [2.5d], [0.001d, 99.999d], [1.1d, 2.2d, 3.3d, 4.4d, 5.5d]]
    ints := [[3, 7], [1, 1, 1], [7, 19, 0], [1], [1, 99999], [1, 2, 3, 4, 5]]
    for cents in -150..151 {
        m := money(to_decimal(cents) / 100d, \"EUR\")
        for i in 0..len(decimals) {
            weights := clone(decimals[i])
            parts := allocate(m, weights)
            assert(sum_of(&parts, zero) == m)
            // The same proportions as whole numbers give the same parts.
            assert(parts == allocate(m, ints[i]))
            as_money := map(&weights, fn(w: decimal) -> money { money(w, \"KWD\") })
            assert(parts == allocate(m, as_money))
            checked = checked + 1
        }
    }
    echo(checked)
}
",
        "1806\n",
    );
}

#[test]
fn bad_weights_part_counts_and_rates_are_sfr_e0047() {
    let m = "m := money(10d, \"USD\")\n";
    for body in [
        "echo(allocate(m, []))",
        "ws: [decimal] := []\necho(allocate(m, ws))",
        "ws: [money] := []\necho(allocate(m, ws))",
        "echo(allocate(m, [0d, 0.00d]))",
        "echo(allocate(m, [1d, -0.5d]))",
        "echo(allocate(m, [money(0d, \"EUR\")]))",
        "echo(allocate(m, [money(1d, \"EUR\"), money(-1d, \"EUR\")]))",
        "echo(split(m, 0, Leftover.Spread))",
        "echo(split(m, -2, Leftover.First))",
        "echo(split(m, 1000001, Leftover.Last))",
        "echo(convert(m, \"EUR\", 0d, Rounding.HalfUp))",
        "echo(convert(m, \"EUR\", -0.9d, Rounding.HalfUp))",
    ] {
        assert_runtime(&main_of(&format!("{m}{body}")), "SFR-E0047");
    }
    let d = assert_runtime(
        &main_of(&format!("{m}echo(allocate(m, [1d, -0.5d]))")),
        "SFR-E0047",
    );
    assert!(d.message.contains("-0.5"), "{}", d.message);
    let d = assert_runtime(
        &main_of(&format!(
            "{m}echo(allocate(m, [money(1d, \"EUR\"), money(-1d, \"EUR\")]))"
        )),
        "SFR-E0047",
    );
    assert!(d.message.contains("EUR -1.00"), "{}", d.message);
}

// ----------------------------------------------------------- stopping

#[test]
fn dividing_by_zero_stops_the_program_with_sfr_e0019() {
    let m = "m := money(10d, \"EUR\")\necho(m)\n";
    for body in [
        "echo(div(m, 0, Rounding.HalfUp))",
        "echo(div(m, 0d, Rounding.HalfUp))",
        "echo(div(m, 0.00d, Rounding.Down))",
        "echo(prorate(m, 1, 0, Rounding.HalfUp))",
        "echo(prorate(m, 0, 0, Rounding.HalfUp))",
        "echo(prorate(m, 1d, 0.0d, Rounding.HalfUp))",
        "echo(prorate(m, m, money(0d, \"EUR\"), Rounding.HalfUp))",
        "echo(ratio(m, money(0d, \"EUR\"), 2, Rounding.HalfUp))",
        "echo(ratio(money(0d, \"EUR\"), money(0d, \"EUR\"), 2, Rounding.HalfUp))",
    ] {
        let src = main_of(&format!("{m}{body}"));
        let d = assert_runtime(&src, "SFR-E0019");
        assert_eq!(d.span.start.line, 4, "{body}");
        // Output written before the stop is kept, and nothing after it.
        assert_eq!(run_source("test.sfr", &src).stdout, "EUR 10.00\n");
    }
}

#[test]
fn two_currencies_stop_the_program_with_sfr_e0070() {
    // v0.75: the two locals are declared plain `money`, whose currency is
    // known only while the program runs, so that this is still the
    // run-time check; with the currencies in the types these are
    // `SFR-E0107` before the run (tests/currency_types.rs).
    let m = "eur: money := money(10d, \"EUR\")\nusd: money := money(10d, \"USD\")\n";
    for body in [
        "echo(ratio(eur, usd, 2, Rounding.HalfUp))",
        "echo(prorate(eur, eur, usd, Rounding.HalfUp))",
        "echo(prorate(eur, usd, eur, Rounding.HalfUp))",
        "echo(allocate(eur, [eur, usd]))",
        "echo(allocate(usd, [usd, usd, eur]))",
        // The old unwrapping threw this check away; the new forms keep it.
        "echo(mul(eur, 0.19d, Rounding.HalfUp) + usd)",
        "echo(div(eur, 2, Rounding.HalfUp) < usd)",
        "echo(round_to(eur, 0, Rounding.HalfUp) == usd)",
        "echo(split(eur, 3, Leftover.First)[0] - usd)",
    ] {
        let d = assert_runtime(&main_of(&format!("{m}{body}")), "SFR-E0070");
        assert!(
            d.message.contains("`EUR`") && d.message.contains("`USD`"),
            "{}",
            d.message
        );
    }
    // Its fix names a call that compiles.
    let d = assert_runtime(&main_of(&format!("{m}echo(eur + usd)")), "SFR-E0070");
    assert!(
        fix_of(&d).contains("convert(m, \"EUR\", rate, Rounding.HalfUp)"),
        "{}",
        fix_of(&d)
    );
}

#[test]
fn a_result_that_does_not_fit_stops_the_program_and_never_wraps() {
    // `max` is the largest amount there is: 2^127 - 1 cents.
    let max = "max := money(1701411834604692317316873037158841057.27d, \"USD\")\n";
    let big = "big := money(100000000000000000000d, \"USD\")\n";
    for body in [
        "echo(mul(big, 100000000000000000000d, Rounding.HalfUp))",
        "echo(mul(big, 9223372036854775807, Rounding.HalfUp))",
        "echo(mul(max, 1.01d, Rounding.Down))",
        "echo(mul(max, 2, Rounding.Down))",
        "echo(div(big, 0.000000000000000001d, Rounding.HalfUp))",
        "echo(div(max, 0.5d, Rounding.HalfUp))",
        "echo(prorate(big, 9223372036854775807, 1, Rounding.HalfUp))",
        "echo(prorate(max, 3, 2, Rounding.HalfUp))",
        "echo(prorate(max, max, money(0.01d, \"USD\"), Rounding.HalfUp))",
        "echo(convert(big, \"KWD\", 100000000000000000d, Rounding.HalfUp))",
        "echo(convert(max, \"KWD\", 1d, Rounding.HalfUp))",
        "echo(money(100000000000000000000000000000000000000d, \"KWD\", Rounding.HalfUp))",
        "echo(round_to(max, 0, Rounding.Up))",
        "echo(round_to(max, 0, Rounding.Ceiling))",
        "echo(round_to(-max, 1, Rounding.Floor))",
        "echo(max + money(0.01d, \"USD\"))",
        "echo(ratio(max, money(0.01d, \"USD\"), 18, Rounding.HalfUp))",
    ] {
        let d = assert_runtime(&main_of(&format!("{max}{big}{body}")), "SFR-E0020");
        assert_eq!(d.category, Category::Runtime);
    }
    // Just inside the range, the same calls give exact results. (v0.71:
    // `allocate` with weights near the largest `int` forms its shares in
    // 256 bits and no longer stops.)
    assert_run(
        &main_of(&format!(
            "{max}{big}\
echo(mul(max, 1, Rounding.HalfUp) == max)
echo(div(max, 1, Rounding.HalfUp) == max)
echo(round_to(max, 0, Rounding.Down))
echo(round_to(max, 2, Rounding.Up) == max)
parts := split(max, 3, Leftover.Last)
echo(parts[0] + parts[1] + parts[2] == max)
shares := allocate(max, [1, 1])
echo(shares[0] + shares[1] == max)
huge := allocate(max, [9223372036854775807, 9223372036854775806])
echo(huge[0] + huge[1] == max)
echo(sign(max))
echo(sign(-max))
echo(ratio(max, max, 0, Rounding.HalfUp))
echo(mul(big, 1000000000000000d, Rounding.HalfUp))
echo(div(big, 0.0000000000000001d, Rounding.HalfUp))"
        )),
        "true\ntrue\nUSD 1701411834604692317316873037158841057.00\ntrue\ntrue\ntrue\ntrue\n1\n-1\n1\nUSD 100000000000000000000000000000000000.00\nUSD 1000000000000000000000000000000000000.00\n",
    );
}

// --------------------------------------------------------- compile errors

#[test]
fn money_times_a_decimal_is_sfr_e0097_with_the_call_to_write() {
    let d = only_static(
        &main_of("net := money(100d, \"EUR\")\necho(net * 0.19d)"),
        "SFR-E0097",
    );
    assert_eq!(d.category, Category::Type);
    assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0097");
    assert_eq!((d.span.start.line, d.span.start.column), (3, 10));
    assert!(
        d.message.contains("must say how it rounds"),
        "{}",
        d.message
    );
    assert!(
        fix_of(&d).contains("`mul(net, 0.19d, Rounding.HalfUp)`"),
        "{}",
        fix_of(&d)
    );
    assert!(fix_of(&d).contains("Rounding.HalfEven"), "{}", fix_of(&d));
    assert_eq!(d.actual_type.as_deref(), Some("money and decimal"));
    // The other way round, and with operands that are not names.
    let d = only_static(
        &main_of("rate := 0.19d\nnet := money(100d, \"EUR\")\necho(rate * net)"),
        "SFR-E0097",
    );
    assert!(
        fix_of(&d).contains("`mul(net, rate, Rounding.HalfUp)`"),
        "{}",
        fix_of(&d)
    );
    assert_eq!(d.actual_type.as_deref(), Some("decimal and money"));
    let d = only_static(
        &main_of("a := money(1d, \"EUR\")\nb := money(2d, \"EUR\")\necho((a + b) * (1d - 0.03d))"),
        "SFR-E0097",
    );
    assert!(
        fix_of(&d).contains("`mul(a + b, 1d - 0.03d, Rounding.HalfUp)`"),
        "{}",
        fix_of(&d)
    );
    // The fix compiles as written.
    assert_run(
        &main_of("net := money(100d, \"EUR\")\necho(mul(net, 0.19d, Rounding.HalfUp))"),
        "EUR 19.00\n",
    );
    // Money times an `int` is exact, and stays.
    assert_run(
        &main_of("net := money(19.99d, \"EUR\")\necho(net * 3)\necho(3 * net)\necho(-net * 2)"),
        "EUR 59.97\nEUR 59.97\nEUR -39.98\n",
    );
}

#[test]
fn a_call_without_its_rounding_or_leftover_is_sfr_e0098() {
    let m = "m := money(10d, \"EUR\")\nrate := 1.08d\n";
    for (body, fix) in [
        ("echo(split(m, 3))", "`split(m, 3, Leftover.Spread)`"),
        (
            "echo(convert(m, \"USD\", rate))",
            "`convert(m, \"USD\", rate, Rounding.HalfUp)`",
        ),
        (
            "echo(convert_div(m, \"USD\", rate))",
            "`convert_div(m, \"USD\", rate, Rounding.HalfUp)`",
        ),
        ("echo(mul(m, rate))", "`mul(m, rate, Rounding.HalfUp)`"),
        ("echo(div(m, rate))", "`div(m, rate, Rounding.HalfUp)`"),
        ("echo(div(m, 3))", "`div(m, 3, Rounding.HalfUp)`"),
        (
            "echo(prorate(m, 15, 31))",
            "`prorate(m, 15, 31, Rounding.HalfUp)`",
        ),
        ("echo(round_to(m, 0))", "`round_to(m, 0, Rounding.HalfUp)`"),
    ] {
        let d = only_static(&main_of(&format!("{m}{body}")), "SFR-E0098");
        assert_eq!(d.category, Category::Type);
        assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0098");
        assert_eq!((d.span.start.line, d.span.start.column), (4, 10), "{body}");
        assert!(fix_of(&d).contains(fix), "{body}: {}", fix_of(&d));
        // What the fix names checks.
        let call = fix.trim_matches('`');
        let checked = check_source("test.sfr", &main_of(&format!("{m}echo({call})")));
        assert!(checked.ok, "{call}: {}", render_human(&checked.diagnostics));
    }
    let d = only_static(&main_of(&format!("{m}echo(split(m, 3))")), "SFR-E0098");
    assert!(d.message.contains("left-over"), "{}", d.message);
    for word in ["Leftover.Spread", "Leftover.First", "Leftover.Last"] {
        assert!(fix_of(&d).contains(word), "{}", fix_of(&d));
    }
    let d = only_static(
        &main_of(&format!("{m}echo(convert(m, \"USD\", rate))")),
        "SFR-E0098",
    );
    assert!(d.message.contains("how it rounds"), "{}", d.message);
    for word in [
        "HalfUp", "HalfEven", "HalfDown", "Up", "Down", "Floor", "Ceiling",
    ] {
        assert!(fix_of(&d).contains(word), "{}", fix_of(&d));
    }
    // A string is split as before, and takes no third argument.
    assert_run(&main_of("echo(split(\"a b\", \" \"))"), "[\"a\", \"b\"]\n");
    only_static(
        &main_of("echo(split(\"a b\", \" \", Leftover.First))"),
        "SFR-E0009",
    );
}

#[test]
fn dividing_money_with_an_operator_names_the_function_to_call() {
    let m = "m := money(10d, \"EUR\")\nn := money(4d, \"EUR\")\n";
    let fix = |body: &str| {
        let d = only_static(&main_of(&format!("{m}{body}")), "SFR-E0008");
        fix_of(&d).to_string()
    };
    let f = fix("echo(m / 3)");
    assert!(f.contains("`div(m, 3, Rounding.HalfUp)`"), "{f}");
    assert!(f.contains("split") && f.contains("allocate"), "{f}");
    let f = fix("echo(m / 1.19d)");
    assert!(f.contains("`div(m, 1.19d, Rounding.HalfUp)`"), "{f}");
    let f = fix("echo(m / n)");
    assert!(f.contains("`ratio(m, n, 18, Rounding.HalfUp)`"), "{f}");
    let f = fix("echo(m % 3)");
    assert!(f.contains("split") && f.contains("div"), "{f}");
    let f = fix("echo(m * n)");
    assert!(f.contains("prorate") && f.contains("ratio"), "{f}");
    let f = fix("echo(m * 1.5)");
    assert!(
        f.contains("mul(m, ") && f.contains("Rounding.HalfUp"),
        "{f}"
    );
    let f = fix("echo(3 / m)");
    assert!(f.contains("div") && f.contains("ratio"), "{f}");
    // No fix mentions the silent rounding that is gone.
    for body in ["echo(m / 3)", "echo(m % 3)", "echo(m * n)", "echo(1d / m)"] {
        assert!(!fix(body).contains("half to even"), "{body}");
    }
}

#[test]
fn the_new_functions_check_their_argument_types() {
    let m = "m := money(10d, \"EUR\")\n";
    for body in [
        // v0.71: `mul(1d, 2d, ...)` is the decimal form, so a first
        // argument that is neither money nor a decimal.
        "echo(mul(\"1\", 2d, Rounding.HalfUp))",
        "echo(mul(m, 1.5, Rounding.HalfUp))",
        "echo(mul(m, m, Rounding.HalfUp))",
        "echo(mul(m, \"2\", Rounding.HalfUp))",
        "echo(mul(m, 2d, Leftover.First))",
        "echo(mul(m, 2d, \"HalfUp\"))",
        "echo(mul(m, 2d, 1))",
        "echo(div(m, m, Rounding.HalfUp))",
        "echo(div(3, 2, Rounding.HalfUp))",
        "echo(div(m, 1.5, Rounding.HalfUp))",
        "echo(prorate(m, 1, 2d, Rounding.HalfUp))",
        "echo(prorate(m, 1d, 2, Rounding.HalfUp))",
        "echo(prorate(m, m, 2, Rounding.HalfUp))",
        "echo(prorate(m, 1.5, 2.5, Rounding.HalfUp))",
        "echo(prorate(1d, 1, 2, Rounding.HalfUp))",
        "echo(prorate(m, 1, 2, Leftover.Last))",
        "echo(ratio(m, 2d, 2, Rounding.HalfUp))",
        "echo(ratio(2d, m, 2, Rounding.HalfUp))",
        "echo(ratio(m, 2, 2, Rounding.HalfUp))",
        "echo(ratio(m, m, 2d, Rounding.HalfUp))",
        "echo(ratio(m, m, 2, Leftover.First))",
        "echo(sign(\"x\"))",
        "echo(sign(1.5))",
        "echo(sign(true))",
        "echo(money(1d, \"EUR\", Leftover.First))",
        "echo(money(1d, \"EUR\", \"up\"))",
        "echo(money(1, \"EUR\", Rounding.Up))",
        "echo(round_to(m, 0, Leftover.First))",
        "echo(round_to(1d, 0, 2))",
        "echo(round_to(m, 0d, Rounding.Up))",
        "echo(round_to(1, 0, Rounding.Up))",
        "echo(split(m, 3, Rounding.Up))",
        "echo(split(m, 3d, Leftover.First))",
        "echo(convert(m, \"USD\", 1d, Leftover.First))",
        "echo(convert(m, \"USD\", 1, Rounding.Up))",
        "echo(convert_div(m, \"USD\", 1, Rounding.Up))",
        "echo(convert_div(m, \"USD\", 1.5, Rounding.Up))",
        "echo(convert_div(m, 1d, 1d, Rounding.Up))",
        "echo(convert_div(1d, \"USD\", 1d, Rounding.Up))",
        "echo(convert_div(m, \"USD\", 1d, Leftover.First))",
        "x: decimal := convert_div(m, \"USD\", 1d, Rounding.Up)\necho(x)",
        "echo(allocate(m, [1.5, 2.5]))",
        "echo(allocate(m, [\"a\"]))",
        "echo(allocate(m, [1, 2d]))",
        "echo(allocate(m, 3))",
        "x: decimal := mul(m, 2d, Rounding.Up)\necho(x)",
        "x: money := ratio(m, m, 2, Rounding.HalfUp)\necho(x)",
        "x: decimal := sign(m)\necho(x)",
        "x: Rounding := Leftover.First\necho(x)",
    ] {
        only_static(&main_of(&format!("{m}{body}")), "SFR-E0008");
    }
    for body in [
        "echo(mul(m))",
        "echo(mul(m, 2d, Rounding.Up, 1))",
        "echo(div(m))",
        "echo(prorate(m, 1))",
        "echo(prorate(m, 1, 2, Rounding.Up, 3))",
        "echo(ratio(m))",
        "echo(ratio(m, m, 2, Rounding.Up, 1))",
        "echo(sign())",
        "echo(sign(m, m))",
        "echo(money(1d))",
        "echo(money(1d, \"EUR\", Rounding.Up, 2))",
        "echo(round_to(1d))",
        "echo(round_to(1d, 2, Rounding.Up, 3))",
        "echo(split(m))",
        "echo(split(m, 3, Leftover.First, 4))",
        "echo(convert(m, \"USD\"))",
        "echo(convert(m, \"USD\", 1d, Rounding.Up, 1))",
        "echo(convert_div(m, \"USD\"))",
        "echo(convert_div(m, \"USD\", 1d, Rounding.Up, 1))",
    ] {
        only_static(&main_of(&format!("{m}{body}")), "SFR-E0009");
    }
    // An `int` beside a `decimal` in `prorate`: the fix writes the `int`
    // as a `decimal`.
    let fix = |body: &str| {
        let d = only_static(&main_of(&format!("{m}days := 15\n{body}")), "SFR-E0008");
        assert!(d.message.contains("in one type"), "{}", d.message);
        fix_of(&d).to_string()
    };
    assert!(fix("echo(prorate(m, 15, 31d, Rounding.HalfUp))").contains("`15d`"));
    assert!(fix("echo(prorate(m, days, 31d, Rounding.HalfUp))").contains("`to_decimal(days)`"));
    assert!(fix("echo(prorate(m, 0.5d, days, Rounding.HalfUp))").contains("`to_decimal(days)`"));
    assert!(fix("echo(prorate(m, m, 100d, Rounding.HalfUp))").contains("two `money` values"));
    assert_run(
        &main_of(&format!(
            "{m}days := 15\necho(prorate(m, to_decimal(days), 31d, Rounding.HalfUp))\necho(prorate(m, 15d, 31d, Rounding.HalfUp))"
        )),
        "EUR 4.84\nEUR 4.84\n",
    );
    // A float times money says to write a decimal and a rounding.
    let d = only_static(&main_of(&format!("{m}echo(1.5 * m)")), "SFR-E0008");
    assert!(
        fix_of(&d).contains("`mul(m, 1.5d, Rounding.HalfUp)`"),
        "{}",
        fix_of(&d)
    );
    // A variant that does not exist is named with the ones that do.
    let d = &check_source(
        "test.sfr",
        &main_of(&format!("{m}echo(mul(m, 2d, Rounding.HalfAway))")),
    )
    .diagnostics[0];
    assert!(
        d.message.contains("HalfAway") || fix_of(d).contains("HalfUp"),
        "{} / {}",
        d.message,
        fix_of(d)
    );
}

#[test]
fn hover_types_of_the_new_calls() {
    let src = "\
main {
    m := money(10d, \"EUR\")
    a := mul(m, 0.19d, Rounding.HalfUp)
    b := div(m, 3, Rounding.HalfUp)
    c := prorate(m, 1, 3, Rounding.HalfUp)
    d := ratio(m, m, 2, Rounding.HalfUp)
    e := sign(m)
    f := split(m, 3, Leftover.First)
    g := Rounding.HalfUp
    h := round_to(m, 0, g)
    i := allocate(m, [0.5d, 0.5d])
    echo(a)
    echo(b)
    echo(c)
    echo(d)
    echo(e)
    echo(f)
    echo(g)
    echo(h)
    echo(i)
}
";
    assert!(check_source("test.sfr", src).ok);
    // v0.75: each keeps the currency of the amount it was given.
    for (line, expected) in [
        (12, "money[EUR]"),
        (13, "money[EUR]"),
        (14, "money[EUR]"),
        (15, "decimal"),
        (16, "int"),
        (17, "[money[EUR]]"),
        (18, "Rounding"),
        (19, "money[EUR]"),
        (20, "[money[EUR]]"),
    ] {
        let (_, ty) = type_at("test.sfr", src, line, 10).expect("a type");
        assert_eq!(ty, expected, "line {line}");
    }
}

// ------------------------------------------------- the enums are values

#[test]
fn rounding_and_leftover_are_enums_of_the_prelude() {
    assert_run(
        "\
struct Policy {
    vat: decimal,
    rounding: Rounding,
    leftover: Leftover
}

vat_of(net: money, p: &Policy) -> money {
    return mul(net, p.vat, p.rounding)
}

name(r: Rounding) -> string {
    return match r {
        HalfUp { \"commercial\" }
        HalfEven { \"banker's\" }
        HalfDown | Up | Down | Floor | Ceiling { \"other\" }
    }
}

main {
    p := Policy(vat: 0.19d, rounding: Rounding.HalfUp, leftover: Leftover.First)
    echo(vat_of(money(2.50d, \"EUR\"), &p))
    echo(split(money(1d, \"EUR\"), 3, p.leftover))
    r := Rounding.HalfEven
    // A rounding is read, not moved, by the built-ins.
    echo(mul(money(2.50d, \"EUR\"), 0.19d, r))
    echo(div(money(2.50d, \"EUR\"), 4, r))
    echo(r)
    echo(r == Rounding.HalfEven)
    echo(r != Rounding.HalfUp)
    echo(name(r))
    echo(name(Rounding.Floor))
    echo(Leftover.Spread)
    all := [Rounding.HalfUp, Rounding.HalfEven, Rounding.HalfDown, Rounding.Up, Rounding.Down, Rounding.Floor, Rounding.Ceiling]
    for mode in &all {
        echo(\"{mode}: {money(-0.125d, \"EUR\", mode)}\")
    }
}
",
        "EUR 0.48\n[EUR 0.34, EUR 0.33, EUR 0.33]\nEUR 0.48\nEUR 0.62\nRounding.HalfEven\ntrue\ntrue\nbanker's\nother\nLeftover.Spread\n\
Rounding.HalfUp: EUR -0.13\nRounding.HalfEven: EUR -0.12\nRounding.HalfDown: EUR -0.12\nRounding.Up: EUR -0.13\nRounding.Down: EUR -0.12\nRounding.Floor: EUR -0.13\nRounding.Ceiling: EUR -0.12\n",
    );
}

#[test]
fn rounding_and_leftover_are_reserved_like_option() {
    for src in [
        "enum Rounding {\n    Nearest\n}\n\nmain {\n    echo(1)\n}\n",
        "struct Rounding {\n    places: int\n}\n\nmain {\n    echo(1)\n}\n",
        "enum Leftover {\n    Keep\n}\n\nmain {\n    echo(1)\n}\n",
    ] {
        let d = only_static(src, "SFR-E0007");
        assert!(d.message.contains("part of the prelude"), "{}", d.message);
    }
    // Nor a trait, a constant, or a function with either name.
    for src in [
        "trait Rounding {\n    go(self: &Self) -> int\n}\n\nmain {\n    echo(1)\n}\n",
        "const Leftover := 3\n\nmain {\n    echo(1)\n}\n",
    ] {
        only_static(src, "SFR-E0007");
    }
    // Another enum may use the same variant names.
    assert_run(
        "\
enum Move {
    Up,
    Down,
    First,
    Last
}

main {
    m := Move.Up
    match m {
        Up { echo(\"up\") }
        Down | First | Last { echo(\"other\") }
    }
    echo(mul(money(1.5d, \"JPY\", Rounding.Up), 1.5d, Rounding.Down))
}
",
        "up\nJPY 3\n",
    );
}

// ------------------------------------------------------------- shadowing

#[test]
fn a_program_cannot_declare_its_own_mul_div_ratio_sign_and_prorate() {
    // v0.70 let a program's function take the name of a money built-in. Since
    // v0.74 the names are reserved (SFR-E0007): `ensures sign(result) >= 0`
    // must mean the built-in `sign` whatever the body's author declares.
    for (source, names) in [
        (
            "mul(a: int, b: int) -> int {\n    return a * b\n}\n\ndiv(a: int, b: int) -> int {\n    return a / b\n}\n\nratio(a: int, b: int) -> int {\n    return a / b\n}\n\nsign(s: string) -> string {\n    return s\n}\n\nprorate(a: int) -> int {\n    return a\n}\n\nconvert_div(a: int) -> int {\n    return a\n}\n\nmain {\n    echo(mul(2, 3) + div(6, 3) + ratio(6, 3) + prorate(1) + convert_div(1))\n    echo(sign(\"x\"))\n}\n",
            &[("mul", "a built-in function"), ("div", "a built-in function"), ("ratio", "a built-in function"), ("sign", "a built-in function"), ("prorate", "a built-in function"), ("convert_div", "a built-in function")][..],
        ),
    ] {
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
                    format!("`{name}` is {what}, and a program cannot declare a function of that name"),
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
    // A local, a parameter, a field, or a method of those names is fine.
    assert_run(
        "struct Rate {\n    ratio: decimal\n}\n\nimpl Rate {\n    sign(self: &Rate) -> int {\n        return sign(self.ratio)\n    }\n}\n\nscale(mul: int, div: int) -> int {\n    return mul / div\n}\n\nmain {\n    prorate := Rate(ratio: -1.5d)\n    echo(prorate.sign())\n    echo(scale(6, 3))\n}\n",
        "-1\n2\n",
    );
}

// ------------------------------------------------- formatter, tests, limits

#[test]
fn the_formatter_keeps_the_new_calls() {
    let src = "\
main {
    m := money(19.99d,\"USD\")
    echo(mul(m,0.085d,Rounding.HalfUp))
    echo(div( m, 3 ,Rounding.HalfEven))
    echo(prorate(m,1,3,Rounding.Down))
    xs: [money] := split(m,2,Leftover.First)
    echo(ratio(xs[0],m,4,Rounding.HalfUp))
    echo(sign(m))
    echo(round_to(m,0,Rounding.Up))
    echo(convert(m,\"EUR\",0.92d,Rounding.HalfUp))
    echo(convert_div(m,\"EUR\" , 1.0850d,Rounding.HalfUp))
    echo(money(1.005d,\"USD\",Rounding.HalfUp))
    r: Rounding := Rounding.Floor
    echo(r)
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
main {
    m := money(19.99d, \"USD\")
    echo(mul(m, 0.085d, Rounding.HalfUp))
    echo(div(m, 3, Rounding.HalfEven))
    echo(prorate(m, 1, 3, Rounding.Down))
    xs: [money] := split(m, 2, Leftover.First)
    echo(ratio(xs[0], m, 4, Rounding.HalfUp))
    echo(sign(m))
    echo(round_to(m, 0, Rounding.Up))
    echo(convert(m, \"EUR\", 0.92d, Rounding.HalfUp))
    echo(convert_div(m, \"EUR\", 1.0850d, Rounding.HalfUp))
    echo(money(1.005d, \"USD\", Rounding.HalfUp))
    r: Rounding := Rounding.Floor
    echo(r)
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert_run(
        &formatted,
        "USD 1.70\nUSD 6.66\nUSD 6.66\n0.5003\n1\nUSD 20.00\nEUR 18.39\nEUR 18.42\nUSD 1.01\nRounding.Floor\n",
    );
}

#[test]
fn the_new_calls_work_in_test_blocks() {
    let report = test_source(
        "test.sfr",
        "\
test \"vat\" {
    assert_eq(mul(money(2.50d, \"EUR\"), 0.19d, Rounding.HalfUp), money(0.48d, \"EUR\"))
    assert_eq(split(money(1d, \"USD\"), 3, Leftover.Last), [money(0.33d, \"USD\"), money(0.33d, \"USD\"), money(0.34d, \"USD\")])
    assert(sign(money(-1d, \"EUR\")) == -1)
}

test \"wrong rounding\" {
    assert_eq(mul(money(2.50d, \"EUR\"), 0.19d, Rounding.Down), money(0.48d, \"EUR\"))
}

test \"stops\" {
    assert_eq(div(money(1d, \"EUR\"), 0, Rounding.HalfUp), money(0d, \"EUR\"))
}
",
    );
    assert_eq!(report.passed, 1);
    assert_eq!(report.failed, 2);
    let failed = &report.tests[1].diagnostics[0];
    assert_eq!(failed.id, "SFR-E0059");
    assert!(
        failed.message.contains("(left: EUR 0.47, right: EUR 0.48)"),
        "{}",
        failed.message
    );
    assert_eq!(report.tests[2].diagnostics[0].id, "SFR-E0019");
}

#[test]
fn split_with_a_leftover_counts_its_parts_under_a_step_limit() {
    let src = main_of(
        "\
m := money(10000.00d, \"USD\")
mut i := 0
while i < 3 {
    parts := split(m, 1000000, Leftover.Last)
    i = i + len(parts) / 1000000
}
echo(i)",
    );
    let limited = |steps: u64| RunOptions {
        max_steps: Some(steps),
        ..RunOptions::default()
    };
    let report = run_source_with("test.sfr", &src, &limited(2_000_000));
    assert!(!report.ok);
    assert_eq!(report.diagnostics[0].id, "SFR-E0064");
    let report = run_source_with("test.sfr", &src, &limited(10_000_000));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "3\n");
}

#[test]
fn the_new_diagnostics_are_json_views_of_the_same_struct() {
    let src = main_of("m := money(1d, \"USD\")\necho(m * 0.5d)\necho(split(m, 3))");
    let report = check_source("test.sfr", &src);
    assert!(!report.ok);
    let json = serde_json::to_value(&report).unwrap();
    let ids: Vec<&str> = json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["SFR-E0097", "SFR-E0098"]);
    for (i, d) in report.diagnostics.iter().enumerate() {
        let view = &json["diagnostics"][i];
        assert_eq!(view["category"], "type");
        assert_eq!(view["message"], d.message.as_str());
        assert_eq!(view["suggested_fix"], fix_of(d));
        assert_eq!(view["docs"], d.docs.as_str());
    }
    let human = render_human(&report.diagnostics);
    assert!(human.contains("error[SFR-E0097]") && human.contains("error[SFR-E0098]"));
    assert!(human.contains("suggested fix: "), "{human}");
}

#[test]
fn a_borrowed_money_value_is_read_by_the_new_calls() {
    assert_run(
        "\
vat(net: &money, rate: &decimal, r: &Rounding) -> money {
    return mul(net, rate, r)
}

thirds(m: &money, how: &Leftover) -> [money] {
    return split(m, 3, how)
}

share(m: &money, of: &money) -> decimal {
    echo(sign(m))
    echo(prorate(m, m, of, Rounding.Down))
    echo(round_to(m, 0, Rounding.Up))
    echo(div(m, 3, Rounding.Up))
    return ratio(m, of, 2, Rounding.HalfUp)
}

main {
    net := money(2.50d, \"EUR\")
    rate := 0.19d
    r := Rounding.HalfUp
    echo(vat(&net, &rate, &r))
    echo(vat(&net, &rate, &r))
    how := Leftover.Last
    echo(thirds(&net, &how))
    gross := money(10d, \"EUR\")
    echo(share(&net, &gross))
    echo(net)
}
",
        "EUR 0.48\nEUR 0.48\n[EUR 0.83, EUR 0.83, EUR 0.84]\n1\nEUR 0.62\nEUR 3.00\nEUR 0.84\n0.25\nEUR 2.50\n",
    );
}

// ------------------------------------------------------------ ownership

#[test]
fn a_rounding_is_copied_like_a_bool() {
    // The ownership checker lets a `Rounding` or a `Leftover` be passed,
    // bound, read out of a borrowed struct or an array, and captured any
    // number of times.
    assert_run(
        "\
struct Policy {
    name: string,
    rounding: Rounding,
    leftover: Leftover
}

vat(net: money, r: Rounding) -> money {
    return mul(net, 0.19d, r)
}

rule(p: &Policy) -> Rounding {
    return p.rounding
}

parts(m: money, how: Leftover) -> [money] {
    return split(m, 3, how)
}

main {
    net := money(2.50d, \"EUR\")
    r := Rounding.HalfUp
    echo(vat(net, r))
    echo(vat(net, r))
    other := r
    echo(other == r)
    p := Policy(name: \"de\", rounding: Rounding.Down, leftover: Leftover.Last)
    echo(vat(net, p.rounding))
    echo(vat(net, rule(&p)))
    echo(parts(net, p.leftover))
    echo(parts(net, p.leftover))
    echo(p.name)
    modes := [Rounding.Up, Rounding.Down]
    first := modes[0]
    echo(vat(net, first))
    echo(len(modes))
    for mode in modes {
        whole := fn(m: money) -> money { round_to(m, 0, mode) }
        echo(whole(net))
        echo(vat(net, mode))
    }
    mut current := Rounding.Floor
    while current != Rounding.Ceiling {
        echo(vat(-net, current))
        current = Rounding.Ceiling
    }
    echo(vat(-net, current))
}
",
        "EUR 0.48\nEUR 0.48\ntrue\nEUR 0.47\nEUR 0.47\n[EUR 0.83, EUR 0.83, EUR 0.84]\n[EUR 0.83, EUR 0.83, EUR 0.84]\nde\nEUR 0.48\n2\nEUR 3.00\nEUR 0.48\nEUR 2.00\nEUR 0.47\nEUR -0.48\nEUR -0.47\n",
    );
    // Any other enum is still moved, unit variants or not.
    let d = only_static(
        "\
enum Mode {
    Fast,
    Slow
}

show(m: Mode) -> int {
    return len([m])
}

main {
    m := Mode.Fast
    echo(show(m))
    echo(show(m))
}
",
        "SFR-E0028",
    );
    assert_eq!(d.span.start.line, 13);
}

#[test]
fn an_enum_named_rounding_in_an_aliased_file_is_still_moved() {
    // A file reached through an import alias may declare its own
    // `Rounding`, as it may its own `Option`. It is another type, named
    // `lib.Rounding`, and its values move like those of any enum.
    let dir = std::env::temp_dir().join(format!(
        "sarfar-rounding-alias-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "\
pub enum Rounding {
    Custom(steps: [int]),
    Plain
}

pub take(r: Rounding) -> int {
    return 1
}
",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    let run = |body: &str| {
        let source = format!("import \"lib.sfr\" as lib\n\nmain {{\n{body}}}\n");
        std::fs::write(&main, &source).unwrap();
        run_source(main.to_str().unwrap(), &source)
    };
    let report = run(
        "    r := lib.Rounding.Custom(steps: [1])\n    echo(lib.take(r))\n    echo(lib.take(r))\n",
    );
    assert!(!report.ok);
    assert_eq!(
        report.diagnostics.len(),
        1,
        "{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.diagnostics[0].id, "SFR-E0028");
    assert_eq!(report.stdout, "");
    let report = run("    r := lib.Rounding.Plain\n    echo(lib.take(r))\n    echo(lib.take(r))\n");
    assert_eq!(report.diagnostics[0].id, "SFR-E0028");
    // The prelude's own is untouched next to it, and the built-ins take
    // only that one.
    let report = run("    r := Rounding.HalfUp\n    echo(mul(money(2.50d, \"EUR\"), 0.19d, r))\n    echo(mul(money(2.50d, \"EUR\"), 0.19d, r))\n    echo(lib.take(lib.Rounding.Plain))\n");
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "EUR 0.48\nEUR 0.48\n1\n");
    let report = run("    echo(mul(money(2.50d, \"EUR\"), 0.19d, lib.Rounding.Plain))\n");
    assert_eq!(report.diagnostics[0].id, "SFR-E0008");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_built_in_used_as_a_value_suggests_a_closure_that_checks() {
    for (name, closure) in [
        (
            "mul",
            "fn(m: money, by: decimal, r: Rounding) -> money { mul(m, by, r) }",
        ),
        (
            "div",
            "fn(m: money, by: decimal, r: Rounding) -> money { div(m, by, r) }",
        ),
        (
            "prorate",
            "fn(m: money, part: int, whole: int, r: Rounding) -> money { prorate(m, part, whole, r) }",
        ),
        (
            "ratio",
            "fn(a: money, b: money, places: int, r: Rounding) -> decimal { ratio(a, b, places, r) }",
        ),
        ("sign", "fn(n: int) -> int { sign(n) }"),
        (
            "convert",
            "fn(m: money, code: string, rate: decimal, r: Rounding) -> money { convert(m, code, rate, r) }",
        ),
        (
            "convert_div",
            "fn(m: money, code: string, rate: decimal, r: Rounding) -> money { convert_div(m, code, rate, r) }",
        ),
        (
            "allocate",
            "fn(m: money, weights: [int]) -> [money] { allocate(m, weights) }",
        ),
        ("round_to", "fn(d: decimal, places: int) -> decimal { round_to(d, places) }"),
        ("money", "fn(value: decimal, code: string) -> money { money(value, code) }"),
    ] {
        let d = only_static(&main_of(&format!("f := {name}\necho(1)")), "SFR-E0010");
        assert!(
            fix_of(&d).contains(&format!("`{closure}`")),
            "{name}: {}",
            fix_of(&d)
        );
        let checked = check_source("test.sfr", &main_of(&format!("f := {closure}\necho(1)")));
        assert!(checked.ok, "{name}: {}", render_human(&checked.diagnostics));
    }
    // Where the function type is known, the form that fits it.
    let d = only_static(
        &main_of("amounts := [money(1d, \"EUR\"), money(-2d, \"EUR\")]\necho(map(&amounts, sign))"),
        "SFR-E0010",
    );
    // v0.75: the amounts are a `[money[EUR]]`, and the closure is written
    // with the type the place has. The one written for any money, which
    // the fix named until v0.74, still runs.
    assert!(
        fix_of(&d).contains("`fn(m: money[EUR]) -> int { sign(m) }`"),
        "{}",
        fix_of(&d)
    );
    for closure in [
        "fn(m: money[EUR]) -> int { sign(m) }",
        "fn(m: money) -> int { sign(m) }",
    ] {
        assert_run(
            &main_of(&format!(
                "amounts := [money(1d, \"EUR\"), money(-2d, \"EUR\")]\necho(map(&amounts, {closure}))"
            )),
            "[1, -1]\n",
        );
    }
    // `split` of money as a value: a closure with the `Leftover` it needs.
    let d = only_static(
        &main_of("f: fn(money, int) -> [money] := split\necho(1)"),
        "SFR-E0010",
    );
    let fix = fix_of(&d).to_string();
    assert!(
        fix.contains("`fn(m: money, parts: int, leftover: Leftover) -> [money] { split(m, parts, leftover) }`"),
        "{fix}"
    );
}

// ------------------------------------------------------------------- docs

#[test]
fn the_money_example_and_the_rounding_table_of_grammar_md_are_true() {
    // The example at the top of "Money" in docs/grammar.md.
    let docs = include_str!("../../../docs/grammar.md");
    let example = "\
main {
    price := money(19.99d, \"USD\")
    total := price * 3 + money(5d, \"USD\")
    echo(total)
    echo(mul(total, 0.085d, Rounding.HalfUp))
    echo(div(total, 3, Rounding.HalfUp))
    echo(split(total, 3, Leftover.Spread))
    echo(split(total, 3, Leftover.Last))
    echo(allocate(total, [1, 2]))
    echo(prorate(total, 15, 31, Rounding.HalfUp))
    echo(ratio(price, total, 4, Rounding.HalfUp))
    echo(convert(price, \"EUR\", 0.92d, Rounding.HalfUp))
    echo(convert_div(price, \"EUR\", 1.0850d, Rounding.HalfUp))
}
";
    let report = run_source("test.sfr", example);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let printed: Vec<&str> = report.stdout.lines().collect();
    assert_eq!(
        printed,
        [
            "USD 64.97",
            "USD 5.52",
            "USD 21.66",
            "[USD 21.66, USD 21.66, USD 21.65]",
            "[USD 21.65, USD 21.65, USD 21.67]",
            "[USD 21.66, USD 43.31]",
            "USD 31.44",
            "0.3077",
            "EUR 18.39",
            "EUR 18.42",
        ]
    );
    // Each line of the example is in the document with its result.
    for (line, result) in example.lines().skip(3).zip(&printed) {
        let call = line.trim();
        let documented = docs
            .lines()
            .find(|l| l.trim_start().starts_with(call))
            .unwrap_or_else(|| panic!("docs/grammar.md does not show `{call}`"));
        assert!(documented.contains(&format!("(* {result}")), "{documented}");
    }
    // The table of roundings: 2.5, 3.5, -2.5, 2.4, and -2.6 to a whole
    // number.
    for rounding in ROUNDINGS {
        let body: String = ["2.5d", "3.5d", "-2.5d", "2.4d", "-2.6d"]
            .iter()
            .map(|x| format!("echo(round_to({x}, 0, Rounding.{rounding}))\n"))
            .collect();
        let report = run_source("test.sfr", &main_of(&body));
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        let cells: Vec<String> = report.stdout.lines().map(|n| format!("`{n}`")).collect();
        let row = docs
            .lines()
            .find(|l| l.starts_with(&format!("| `Rounding.{rounding}` |")))
            .unwrap_or_else(|| panic!("docs/grammar.md has no row for {rounding}"));
        assert!(row.ends_with(&format!("| {} |", cells.join(", "))), "{row}");
    }
    // Other figures the section quotes.
    assert_run(
        &main_of(
            "\
echo(money(19.999d, \"USD\", Rounding.HalfUp))
echo(mul(money(2.50d, \"EUR\"), 0.19d, Rounding.Down))
echo(div(money(119d, \"EUR\"), 1.19d, Rounding.HalfUp))
echo(split(money(-0.05d, \"USD\"), 3, Leftover.Spread))
echo(allocate(money(1d, \"USD\"), [0.5d, 1d]) == allocate(money(1d, \"USD\"), [1, 2]))",
        ),
        "USD 20.00\nEUR 0.47\nEUR 100.00\n[USD -0.02, USD -0.02, USD -0.01]\ntrue\n",
    );
}

#[test]
fn an_import_list_cannot_bring_in_a_name_of_a_new_built_in() {
    // As for every built-in since v0.60: the fix renames it in the list.
    let dir = std::env::temp_dir().join(format!(
        "sarfar-rounding-list-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "pub own_sign(n: int) -> string {\n    return \"own\"\n}\n\npub per(a: int, b: int) -> int {\n    return a / b\n}\n\npub bump(a: int) -> int {\n    return a + 1\n}\n",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    let run = |source: &str| {
        std::fs::write(&main, source).unwrap();
        run_source(main.to_str().unwrap(), source)
    };
    // Since v0.74 no file declares a function named like a built-in
    // (SFR-E0007), so a list reaches such a name only by renaming.
    let report = run("import \"lib.sfr\" (own_sign as sign)\n\nmain {\n    echo(sign(1))\n}\n");
    assert_eq!(report.diagnostics[0].id, "SFR-E0085");
    assert!(
        report.diagnostics[0].message.contains("built-in function"),
        "{}",
        report.diagnostics[0].message
    );
    let report =
        run("import \"lib.sfr\" (bump as convert_div)\n\nmain {\n    echo(convert_div(1))\n}\n");
    assert_eq!(report.diagnostics[0].id, "SFR-E0085");
    let report = run("import \"lib.sfr\" (bump)\n\nmain {\n    echo(bump(1))\n    echo(convert_div(money(1d, \"USD\"), \"EUR\", 8d, Rounding.HalfUp))\n}\n");
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "2\nEUR 0.13\n");
    // Under their own names, with an alias, or as a plain import, the
    // file's functions and the built-ins are both there.
    let report = run("import \"lib.sfr\" (own_sign as sgn, per)\n\nmain {\n    echo(sgn(1))\n    echo(sign(-1))\n    echo(per(6, 3))\n}\n");
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "own\n-1\n2\n");
    let report = run(
        "import \"lib.sfr\" as lib\n\nmain {\n    echo(lib.own_sign(1))\n    echo(sign(-1))\n}\n",
    );
    assert_eq!(report.stdout, "own\n-1\n");
    let report = run("import \"lib.sfr\"\n\nmain {\n    echo(own_sign(1))\n    echo(per(6, 3))\n    echo(bump(1))\n}\n");
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "own\n2\n2\n");
    // A library that declares one is refused where it declares it,
    // however it is imported.
    std::fs::write(
        dir.join("taken.sfr"),
        "pub sign(n: int) -> string {\n    return \"own\"\n}\n",
    )
    .unwrap();
    for import in [
        "import \"taken.sfr\" as lib\n\nmain {\n    echo(lib.sign(1))\n}\n",
        "import \"taken.sfr\"\n\nmain {\n    echo(sign(1))\n}\n",
    ] {
        let report = run(import);
        assert_eq!(report.diagnostics[0].id, "SFR-E0007", "{import}");
        assert!(
            report.diagnostics[0].file.ends_with("taken.sfr"),
            "{}",
            report.diagnostics[0].file
        );
        assert_eq!(report.stdout, "");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_type_parameter_cannot_be_named_like_a_copied_type() {
    // Values of `money`, `Rounding`, and `Leftover` are copied, and the
    // ownership checker knows those types by name. A type parameter with
    // such a name could stand for a `string`, which must be moved: before
    // v0.70, `twice[money](x: money)` with a string got past the checker
    // and stopped in the interpreter with SFR-E0025.
    for (name, what) in [
        ("money", "a built-in type"),
        ("Rounding", "an enum of the prelude"),
        ("Leftover", "an enum of the prelude"),
    ] {
        let src = format!(
            "twice[{name}](x: {name}) -> [{name}] {{\n    return [x, x]\n}}\n\nmain {{\n    echo(1)\n}}\n"
        );
        let diags = check_source("test.sfr", &src).diagnostics;
        assert_eq!(diags[0].id, "SFR-E0007", "{}", render_human(&diags));
        assert_eq!(
            diags[0].message,
            format!("`{name}` is {what} and cannot be the name of a type parameter")
        );
        assert_eq!(
            (diags[0].span.start.line, diags[0].span.start.column),
            (1, 7)
        );
        let report = run_source("test.sfr", &src.replace("echo(1)", "echo(twice(\"a\"))"));
        assert!(!report.ok);
        assert_eq!(report.stdout, "");
        assert!(
            report.diagnostics.iter().all(|d| d.id != "SFR-E0025"),
            "{}",
            render_human(&report.diagnostics)
        );
        let src =
            format!("struct Box[{name}] {{\n    item: {name}\n}}\n\nmain {{\n    echo(1)\n}}\n");
        let diags = check_source("test.sfr", &src).diagnostics;
        assert_eq!(diags[0].id, "SFR-E0007", "{}", render_human(&diags));
    }
    // Any other name is a type parameter as before, and its values move.
    let d = only_static(
        "twice[Mode](x: Mode) -> [Mode] {\n    return [x, x]\n}\n\nmain {\n    echo(twice(\"a\"))\n}\n",
        "SFR-E0028",
    );
    assert_eq!(d.span.start.line, 2);
}

#[test]
fn a_rounding_lives_in_a_constant_a_map_and_a_method() {
    assert_run(
        "\
const VAT_ROUNDING := Rounding.HalfUp
const VAT := 0.19d

impl Rounding {
    is_commercial(self: &Rounding) -> bool {
        return match self {
            HalfUp { true }
            else { false }
        }
    }
}

main {
    net := money(2.50d, \"EUR\")
    echo(mul(net, VAT, VAT_ROUNDING))
    echo(mul(net, VAT, VAT_ROUNDING))
    rules: Map[string, Rounding] := {\"de\": Rounding.HalfUp, \"jp\": Rounding.Down}
    echo(mul(net, VAT, rules.get(\"jp\").unwrap_or(VAT_ROUNDING)))
    echo(mul(net, VAT, rules.get(\"us\").unwrap_or(VAT_ROUNDING)))
    echo(VAT_ROUNDING.is_commercial())
    echo(Rounding.Floor.is_commercial())
    pick: Option[Leftover] := Option.Some(value: Leftover.Last)
    echo(split(net, 3, pick.unwrap_or(Leftover.Spread)))
}
",
        "EUR 0.48\nEUR 0.48\nEUR 0.47\nEUR 0.48\ntrue\nfalse\n[EUR 0.83, EUR 0.83, EUR 0.84]\n",
    );
}

#[test]
fn a_variant_without_its_enum_and_a_wrong_count_say_what_to_write() {
    let m = "m := money(10d, \"EUR\")\n";
    for (body, fix) in [
        ("echo(mul(m, 2d, HalfUp))", "`Rounding.HalfUp`"),
        ("echo(div(m, 2d, Down))", "`Rounding.Down`"),
        (
            "echo(convert(m, \"USD\", 1d, HalfEven))",
            "`Rounding.HalfEven`",
        ),
        ("echo(split(m, 3, First))", "`Leftover.First`"),
        ("echo(money(1d, \"EUR\", Ceiling))", "`Rounding.Ceiling`"),
    ] {
        let d = only_static(&main_of(&format!("{m}{body}")), "SFR-E0006");
        assert!(fix_of(&d).contains(fix), "{body}: {}", fix_of(&d));
    }
    // A local with a variant's name is that local.
    assert_run(
        &main_of(&format!("{m}Down := Rounding.Up\necho(div(m, 3, Down))")),
        "EUR 3.34\n",
    );
    let d = only_static(&main_of("echo(money(1d))"), "SFR-E0009");
    assert_eq!(d.message, "`money` expects 2 or 3 argument(s), found 1");
    // v0.71: `mul` has a form of two decimals with four arguments.
    let d = only_static(&main_of(&format!("{m}echo(mul(m))")), "SFR-E0009");
    assert_eq!(d.message, "`mul` expects 3 or 4 argument(s), found 1");
    let d = only_static(
        &main_of("echo(split(\"a b\", \" \", Leftover.First))"),
        "SFR-E0009",
    );
    assert_eq!(
        d.message,
        "`split` of a `string` expects 2 argument(s), found 3"
    );
    // A wrong type where the rounding goes lists the variants.
    let d = only_static(
        &main_of(&format!("{m}echo(mul(m, 2d, \"HalfUp\"))")),
        "SFR-E0008",
    );
    assert_eq!(d.message, "`mul` expects a `Rounding` here, found `string`");
    assert_eq!(d.expected_type.as_deref(), Some("Rounding"));
    for variant in ROUNDINGS {
        assert!(
            fix_of(&d).contains(&format!("`Rounding.{variant}`")),
            "{}",
            fix_of(&d)
        );
    }
}

#[test]
fn both_directions_of_a_rate_and_the_one_idiom_that_still_reads_the_amount() {
    let docs = include_str!("../../../docs/types.md");
    // The table shows the two conversions side by side.
    assert!(docs.contains("`convert(m, \"USD\", 1.0850d, Rounding.HalfUp)`"));
    assert!(docs.contains("`convert_div(m, \"EUR\", 1.0850d, Rounding.HalfUp)`"));
    assert!(!docs.contains("prorate(money(1d"));
    assert!(docs
        .contains("`money(amount(a) * 0.125d + amount(b) * 0.275d, currency(a), Rounding.Down)`"));
    // 1 EUR = 1.0850 USD. Euros to dollars multiplies, dollars to euros
    // divides: 100 * 1.085 = 108.5 and 100 / 1.085 = 92.1658...
    assert_run(
        &main_of(
            "\
rate := 1.0850d
echo(convert(money(100d, \"EUR\"), \"USD\", rate, Rounding.HalfUp))
echo(convert_div(money(100d, \"USD\"), \"EUR\", rate, Rounding.HalfUp))
echo(convert_div(convert(money(100d, \"EUR\"), \"USD\", rate, Rounding.HalfUp), \"EUR\", rate, Rounding.HalfUp))",
        ),
        "USD 108.50\nEUR 92.17\nEUR 100.00\n",
    );
    // Two tax bands, added exactly, rounded down once: 2000 * 0.125 +
    // 1234.57 * 0.275 = 250 + 339.50675 = 589.50675.
    assert_run(
        &main_of(
            "\
a := money(2000d, \"EUR\")
b := money(1234.57d, \"EUR\")
echo(money(amount(a) * 0.125d + amount(b) * 0.275d, currency(a), Rounding.Down))
echo(mul(a, 0.125d, Rounding.Down) + mul(b, 0.275d, Rounding.Down))
c := money(0.03d, \"EUR\")
echo(money(amount(c) * 0.5d + amount(c) * 0.5d, currency(c), Rounding.Down))
echo(mul(c, 0.5d, Rounding.Down) + mul(c, 0.5d, Rounding.Down))",
        ),
        // Rounding each product apart loses a cent in the last pair.
        "EUR 589.50\nEUR 589.50\nEUR 0.03\nEUR 0.02\n",
    );
}

#[test]
fn a_rounding_goes_through_borrows_collections_and_tuples_as_a_copy() {
    assert_run(
        "\
struct Policy {
    r: Rounding,
    name: string
}

set(r: &mut Rounding) -> int {
    r = Rounding.Up
    return 1
}

flip(p: &mut Policy) -> int {
    p.r = Rounding.Down
    return 1
}

first(rs: &[Rounding]) -> Rounding {
    return rs[0]
}

pick(o: Option[Rounding]) -> Rounding {
    return o.unwrap_or(Rounding.HalfUp)
}

main {
    mut r := Rounding.HalfEven
    set(&mut r)
    echo(r)
    mut p := Policy(r: r, name: \"x\")
    flip(&mut p)
    echo(p.r)
    echo(r)
    rs := [r, p.r, Rounding.Floor]
    echo(first(&rs))
    echo(rs)
    mut xs: [Rounding] := []
    push(&mut xs, r)
    push(&mut xs, r)
    echo(xs)
    o := Option.Some(value: r)
    echo(pick(o))
    echo(r)
    t := (r, 1)
    (a, b) := t
    echo(a)
    echo(contains(rs, Rounding.Floor))
    echo(clone(r))
    m: Map[string, Rounding] := {\"a\": r}
    for k, v in &m {
        echo(\"{k} {v}\")
    }
    echo(mul(money(1.5d, \"JPY\", r), 1.5d, pick(Option.None)))
}
",
        "Rounding.Up\nRounding.Down\nRounding.Up\nRounding.Up\n[Rounding.Up, Rounding.Down, Rounding.Floor]\n[Rounding.Up, Rounding.Up]\nRounding.Up\nRounding.Up\nRounding.Up\ntrue\nRounding.Up\na Rounding.Up\nJPY 3\n",
    );
}

// ---------------------------------------------- with v0.68 and v0.69

#[test]
fn a_string_and_a_rounding_read_out_of_a_borrowed_struct_are_used_twice() {
    // v0.68 and v0.70: a `string` and a `Rounding` read out of a borrowed
    // struct are copies, so each is used twice and the struct stays whole.
    assert_run(
        r#"struct Policy {
    currency: string,
    rounding: Rounding
}

vat(p: &Policy, net: decimal) -> money {
    code := p.currency
    r := p.rounding
    standard := mul(money(net, code), 0.19d, r)
    reduced := mul(money(net, code), 0.07d, r)
    echo("{code} {standard} {code} {reduced}")
    return standard + reduced
}

main {
    p := Policy(currency: "EUR", rounding: Rounding.HalfEven)
    echo(vat(&p, 33.50d))
    echo(vat(&p, 10.05d))
    echo(p.currency)
    echo(p.rounding == Rounding.HalfEven)
}
"#,
        "EUR EUR 6.36 EUR EUR 2.34\nEUR 8.70\nEUR EUR 1.91 EUR EUR 0.70\nEUR 2.61\nEUR\ntrue\n",
    );
}

#[test]
fn a_return_inside_a_loop_over_lines_leaves_the_amounts_for_the_paths_that_go_on() {
    // v0.69 and v0.70: `if bad { return add(vats) }` moves `vats` only on a
    // path that leaves the function, so the loop over `&lines` goes on
    // adding rounded amounts to it (no SFR-E0030), and `add(vats)` after it.
    assert_run(
        r#"struct Line {
    item: string,
    net: money,
    rate: decimal
}

add(xs: [money]) -> money {
    return fold(&xs, money(0d, "EUR"), fn(s: money, m: money) -> money { s + m })
}

vat_until_credit(lines: &[Line]) -> money {
    mut vats: [money] := []
    for line in &lines {
        bad := sign(line.net) < 0
        if bad {
            echo("stop at {line.item}")
            return add(vats)
        }
        push(&mut vats, mul(line.net, line.rate, Rounding.HalfUp))
        push(&mut vats, prorate(line.net, 1, 100, Rounding.HalfUp))
    }
    return add(vats)
}

main {
    lines := [Line(item: "desk", net: money(249.95d, "EUR"), rate: 0.19d), Line(item: "credit", net: money(-10d, "EUR"), rate: 0.19d), Line(item: "books", net: money(33.50d, "EUR"), rate: 0.07d)]
    echo(vat_until_credit(&lines))
    books := [Line(item: "books", net: money(33.50d, "EUR"), rate: 0.07d)]
    echo(vat_until_credit(&books))
    echo(len(lines))
}
"#,
        "stop at credit\nEUR 49.99\nEUR 2.69\n3\n",
    );
}

#[test]
fn an_early_err_inside_a_loop_that_builds_money_parts() {
    // v0.68, v0.69, and v0.70: an early `return Result.Err(...)` inside a loop
    // that builds a `[money]` with `split`; the move of `firsts` before it is
    // on a returning path, and the `string` label is passed twice.
    assert_run(
        r#"instalments(label: string, total: money, counts: [int]) -> Result[[money], string] {
    mut firsts: [money] := []
    for n in &counts {
        if n <= 0 {
            done := firsts
            return Result.Err(error: "{label}: {n} parts after {len(done)} plans")
        }
        parts := split(total, n, Leftover.First)
        push(&mut firsts, parts[0])
    }
    return Result.Ok(value: firsts)
}

main {
    label := "rent"
    total := money(1000d, "EUR")
    match instalments(label, total, [3, 7, 0, 2]) {
        Ok(value) {
            echo(value)
        }
        Err(error) {
            echo(error)
        }
    }
    match instalments(label, total, [3, 7]) {
        Ok(value) {
            echo(value)
        }
        Err(error) {
            echo(error)
        }
    }
    echo(label)
}
"#,
        "rent: 0 parts after 2 plans\n[EUR 333.34, EUR 142.90]\nrent\n",
    );
}

#[test]
fn closures_capture_a_string_and_a_rounding_by_copy() {
    // v0.68 and v0.70: closures capture a `string` and a `Rounding` by copy,
    // so both stay usable after the closures are made and called.
    assert_run(
        r#"main {
    code := "EUR"
    r := Rounding.HalfUp
    nets := [money(10.05d, code), money(33.50d, code)]
    vat := fn(m: money) -> money { mul(m, 0.19d, r) }
    label := fn(m: money) -> string { "{code} {amount(m)}" }
    for net in &nets {
        echo("{label(net)} {vat(net)} {round_to(net, 0, r)}")
    }
    echo(map(&nets, vat))
    echo(code)
    echo(r == Rounding.HalfUp)
}
"#,
        "EUR 10.05 EUR 1.91 EUR 10.00\nEUR 33.50 EUR 6.37 EUR 34.00\n[EUR 1.91, EUR 6.37]\nEUR\ntrue\n",
    );
}
