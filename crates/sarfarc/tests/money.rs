//! v0.46: `money`, an exact `decimal` amount in one currency from a fixed
//! ISO 4217 table: built with `money(amount, code)`, added and compared
//! only within one currency, multiplied with half-even rounding to the
//! currency's minor units, and divided with `split` and `allocate`, whose
//! parts always add up to the whole.
//!
//! Since v0.70 the calls name their rounding (`tests/rounding.rs`), so the
//! tests here write what v0.46 did silently: `mul(m, d, Rounding.HalfEven)`
//! for `m * d`, `convert(m, to, rate, Rounding.HalfEven)`, and
//! `split(m, n, Leftover.Spread)`. Their expected values are unchanged.

use sarfarc::{
    check_source, format_source, render_human, run_source, run_source_with, test_source, type_at,
    Category, RunOptions,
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

fn assert_runtime(src: &str, id: &str) -> sarfarc::Diagnostic {
    assert!(
        check_source("test.sfr", src).ok,
        "expected the program to check"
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
        "{}",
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

// ---------------------------------------------------------------- building

#[test]
fn money_is_built_from_a_decimal_and_a_currency_code() {
    assert_run(
        &main_of(
            "\
price := money(19.99d, \"USD\")
echo(price)
echo(money(5d, \"USD\"))
echo(money(500d, \"JPY\"))
echo(money(1.25d, \"KWD\"))
echo(money(-5d, \"EUR\"))
echo(money(5.000d, \"USD\"))
echo(money(0d, \"GBP\"))
echo(amount(price))
echo(amount(money(5d, \"USD\")))
echo(amount(money(7d, \"TND\")))
echo(currency(price))
echo(\"due: {price}\")
echo(to_string(money(3d, \"CHF\")))",
        ),
        "USD 19.99\nUSD 5.00\nJPY 500\nKWD 1.250\nEUR -5.00\nUSD 5.00\nGBP 0.00\n19.99\n5.00\n7.000\nUSD\ndue: USD 19.99\nCHF 3.00\n",
    );
}

#[test]
fn the_currency_table_fixes_each_currencys_minor_units() {
    assert_run(
        "\
main {
    for code in [\"USD\", \"EUR\", \"GBP\", \"JPY\", \"CHF\", \"CAD\", \"AUD\", \"CNY\", \"INR\", \"MAD\", \"AED\", \"SAR\", \"KWD\", \"BHD\", \"TND\"] {
        echo(money(1d, code))
    }
}
",
        "USD 1.00\nEUR 1.00\nGBP 1.00\nJPY 1\nCHF 1.00\nCAD 1.00\nAUD 1.00\nCNY 1.00\nINR 1.00\nMAD 1.00\nAED 1.00\nSAR 1.00\nKWD 1.000\nBHD 1.000\nTND 1.000\n",
    );
}

#[test]
fn an_unknown_currency_is_sfr_e0071() {
    let d = assert_runtime(&main_of("echo(money(1d, \"XYZ\"))"), "SFR-E0071");
    assert!(d.message.contains("`XYZ`"), "{}", d.message);
    let d = assert_runtime(&main_of("echo(money(1d, \"usd\"))"), "SFR-E0071");
    assert!(
        d.suggested_fix
            .as_deref()
            .is_some_and(|f| f.contains("`USD`")),
        "{:?}",
        d.suggested_fix
    );
    assert_runtime(
        &main_of("echo(convert(money(1d, \"USD\"), \"XYZ\", 1d, Rounding.HalfEven))"),
        "SFR-E0071",
    );
}

#[test]
fn an_amount_finer_than_the_currency_allows_is_sfr_e0071_not_rounded() {
    let d = assert_runtime(&main_of("echo(money(19.999d, \"USD\"))"), "SFR-E0071");
    assert!(
        d.message.contains("19.999") && d.message.contains("USD") && d.message.contains('2'),
        "{}",
        d.message
    );
    // v0.70: the fix names the form of `money` that rounds, where v0.46
    // pointed at `round_to` and a hard-coded number of places.
    assert!(
        d.suggested_fix
            .as_deref()
            .is_some_and(|f| f.contains("`money(x, \"USD\", Rounding.HalfUp)`")),
        "{:?}",
        d.suggested_fix
    );
    assert_runtime(&main_of("echo(money(0.5d, \"JPY\"))"), "SFR-E0071");
    assert_runtime(&main_of("echo(money(1.0005d, \"KWD\"))"), "SFR-E0071");
    // Output written before the error is kept.
    let report = run_source(
        "test.sfr",
        &main_of("echo(money(1.10d, \"USD\"))\necho(money(1.101d, \"USD\"))"),
    );
    assert_eq!(report.stdout, "USD 1.10\n");
}

// ---------------------------------------------------------------- arithmetic

#[test]
fn adding_and_multiplying_by_an_int_are_exact() {
    assert_run(
        &main_of(
            "\
a := money(19.99d, \"USD\")
b := money(0.01d, \"USD\")
echo(a + b)
echo(a - b)
echo(b - a)
echo(-a)
echo(a * 3)
echo(3 * a)
echo(a * 0)
echo(money(1000d, \"JPY\") * -2)
mut total := money(0d, \"EUR\")
for p in [money(1.10d, \"EUR\"), money(2.20d, \"EUR\")] {
    total = total + p
}
echo(total)",
        ),
        "USD 20.00\nUSD 19.98\nUSD -19.98\nUSD -19.99\nUSD 59.97\nUSD 59.97\nUSD 0.00\nJPY -2000\nEUR 3.30\n",
    );
}

#[test]
fn multiplying_by_a_decimal_rounds_half_to_even() {
    // v0.70: the same products and results as `m * d` had, with the
    // rounding it used written out.
    assert_run(
        &main_of(
            "\
echo(mul(money(0.05d, \"USD\"), 0.5d, Rounding.HalfEven))
echo(mul(money(0.15d, \"USD\"), 0.5d, Rounding.HalfEven))
echo(mul(money(0.03d, \"USD\"), 0.5d, Rounding.HalfEven))
echo(mul(money(0.01d, \"USD\"), 0.5d, Rounding.HalfEven))
echo(mul(money(-0.05d, \"USD\"), 0.5d, Rounding.HalfEven))
echo(mul(money(-0.15d, \"USD\"), 0.5d, Rounding.HalfEven))
echo(mul(money(1d, \"USD\"), 0.125d, Rounding.HalfEven))
echo(mul(money(1d, \"USD\"), 0.135d, Rounding.HalfEven))
echo(mul(money(1d, \"USD\"), 0.1251d, Rounding.HalfEven))
echo(mul(money(1d, \"USD\"), 0.1249d, Rounding.HalfEven))
echo(mul(money(19.99d, \"USD\"), 1.5d, Rounding.HalfEven))
echo(mul(money(5d, \"JPY\"), 0.5d, Rounding.HalfEven))
echo(mul(money(15d, \"JPY\"), 0.5d, Rounding.HalfEven))
echo(mul(money(0.005d, \"KWD\"), 0.5d, Rounding.HalfEven))
echo(mul(money(2d, \"USD\"), 1.000d, Rounding.HalfEven))
echo(round_to(amount(money(0.05d, \"USD\")) * 0.5d, 2))",
        ),
        "USD 0.02\nUSD 0.08\nUSD 0.02\nUSD 0.00\nUSD -0.02\nUSD -0.08\nUSD 0.12\nUSD 0.14\nUSD 0.13\nUSD 0.12\nUSD 29.98\nJPY 2\nJPY 8\nKWD 0.002\nUSD 2.00\n0.03\n",
    );
}

#[test]
fn a_result_too_large_is_sfr_e0020() {
    assert_runtime(
        &main_of("big := money(100000000000000000000d, \"USD\")\necho(big * 9223372036854775807)"),
        "SFR-E0020",
    );
    assert_runtime(
        &main_of("echo(money(100000000000000000000000000000000000000d, \"USD\"))"),
        "SFR-E0020",
    );
}

// ---------------------------------------------------------------- comparison

#[test]
fn money_compares_within_one_currency() {
    assert_run(
        &main_of(
            "\
a := money(1.50d, \"USD\")
b := money(2d, \"USD\")
echo(a < b)
echo(a >= b)
echo(a == money(1.5d, \"USD\"))
echo(a != b)
echo(min(a, b))
echo(max(a, b))
echo(abs(money(-3d, \"USD\")))
mut xs := [b, money(-1d, \"USD\"), a]
sort(&mut xs)
echo(xs)
echo(contains(xs, a))
echo([a, b] == [a, b])",
        ),
        "true\nfalse\ntrue\ntrue\nUSD 1.50\nUSD 2.00\nUSD 3.00\n[USD -1.00, USD 1.50, USD 2.00]\ntrue\ntrue\n",
    );
}

#[test]
fn mixing_currencies_is_sfr_e0070() {
    // v0.75: the two locals are declared plain `money`, an amount whose
    // currency is known only while the program runs, so that this is still
    // the run-time check; two amounts whose types name their currencies
    // are `SFR-E0107` before the run (tests/currency_types.rs).
    let usd_eur = "a: money := money(1d, \"USD\")\nb: money := money(1d, \"EUR\")\n";
    for body in [
        "echo(a + b)",
        "echo(a - b)",
        "echo(a < b)",
        "echo(a >= b)",
        "echo(a == b)",
        "echo(a != b)",
        "echo(min(a, b))",
        "echo(max(a, b))",
        "mut xs := [a, b]\nsort(&mut xs)",
        "echo(contains([a], b))",
        "echo([a] == [b])",
        "assert_eq(a, b)",
    ] {
        let d = assert_runtime(&main_of(&format!("{usd_eur}{body}")), "SFR-E0070");
        assert!(
            d.message.contains("USD") && d.message.contains("EUR"),
            "{body}: {}",
            d.message
        );
    }
    // Arrays and structs compare first to last and stop at the first
    // difference, so later parts in other currencies are never reached.
    assert_run(
        &main_of(&format!(
            "{usd_eur}echo([money(2d, \"USD\"), a] == [a, b])\necho((1, b) == (2, a))"
        )),
        "false\nfalse\n",
    );
    let d = assert_runtime(&main_of(&format!("{usd_eur}echo(a + b)")), "SFR-E0070");
    assert!(
        d.suggested_fix
            .as_deref()
            .is_some_and(|f| f.contains("convert")),
        "{:?}",
        d.suggested_fix
    );
}

// ---------------------------------------------------------------- splitting

#[test]
fn allocate_hands_out_every_minor_unit_by_largest_remainder() {
    assert_run(
        &main_of(
            "\
echo(allocate(money(100d, \"USD\"), [1, 1, 1]))
echo(allocate(money(1d, \"USD\"), [1, 2]))
echo(allocate(money(0.05d, \"USD\"), [3, 7]))
echo(allocate(money(10d, \"USD\"), [70, 20, 10]))
echo(allocate(money(0.10d, \"USD\"), [1, 0, 1]))
echo(allocate(money(-1d, \"USD\"), [1, 2]))
echo(allocate(money(1000d, \"JPY\"), [1, 1, 1]))
echo(allocate(money(1d, \"KWD\"), [1, 1, 1]))
echo(allocate(money(47.20d, \"EUR\"), [3, 2, 2]))
ratios := [1, 3]
echo(allocate(money(1d, \"GBP\"), ratios))
echo(ratios)",
        ),
        "[USD 33.34, USD 33.33, USD 33.33]\n[USD 0.33, USD 0.67]\n[USD 0.02, USD 0.03]\n[USD 7.00, USD 2.00, USD 1.00]\n[USD 0.05, USD 0.00, USD 0.05]\n[USD -0.33, USD -0.67]\n[JPY 334, JPY 333, JPY 333]\n[KWD 0.334, KWD 0.333, KWD 0.333]\n[EUR 20.23, EUR 13.49, EUR 13.48]\n[GBP 0.25, GBP 0.75]\n[1, 3]\n",
    );
}

#[test]
fn split_makes_equal_parts_and_the_first_parts_get_the_extra_units() {
    assert_run(
        &main_of(
            "\
echo(split(money(100d, \"USD\"), 3, Leftover.Spread))
echo(split(money(0.01d, \"USD\"), 3, Leftover.Spread))
echo(split(money(-0.05d, \"USD\"), 3, Leftover.Spread))
echo(split(money(7d, \"JPY\"), 2, Leftover.Spread))
echo(split(money(10d, \"EUR\"), 1, Leftover.Spread))
echo(split(\"a,b\", \",\"))",
        ),
        "[USD 33.34, USD 33.33, USD 33.33]\n[USD 0.01, USD 0.00, USD 0.00]\n[USD -0.02, USD -0.02, USD -0.01]\n[JPY 4, JPY 3]\n[EUR 10.00]\n[\"a\", \"b\"]\n",
    );
}

#[test]
fn parts_always_add_up_to_the_whole_including_negative_amounts() {
    assert_run(
        "\
sum_of(parts: [money], zero: money) -> money {
    mut total := zero
    for p in parts {
        total = total + p
    }
    return total
}

main {
    mut checked := 0
    for cents in -250..251 {
        m := money(to_decimal(cents) / 100d, \"USD\")
        zero := money(0d, \"USD\")
        for n in 1..8 {
            parts := split(m, n, Leftover.Spread)
            assert(len(parts) == n)
            assert(max(parts[0], parts[n - 1]) - min(parts[0], parts[n - 1]) <= money(0.01d, \"USD\"))
            assert(sum_of(parts, zero) == m)
            checked = checked + 1
        }
        for ratios in [[3, 0, 5, 2], [1, 1], [7], [0, 1], [2, 3, 5, 7, 11, 13]] {
            parts := allocate(m, ratios)
            assert(sum_of(parts, zero) == m)
            checked = checked + 1
        }
    }
    echo(checked)
}
",
        "6012\n",
    );
}

#[test]
fn bad_ratios_or_part_counts_are_sfr_e0047() {
    let m = "m := money(10d, \"USD\")\n";
    for body in [
        "echo(allocate(m, []))",
        "echo(allocate(m, [0, 0]))",
        "echo(allocate(m, [1, -1]))",
        "echo(split(m, 0, Leftover.Spread))",
        "echo(split(m, -2, Leftover.Spread))",
        "echo(split(m, 1000001, Leftover.Spread))",
        "echo(convert(m, \"EUR\", 0d, Rounding.HalfEven))",
        "echo(convert(m, \"EUR\", -0.9d, Rounding.HalfEven))",
    ] {
        assert_runtime(&main_of(&format!("{m}{body}")), "SFR-E0047");
    }
}

// ---------------------------------------------------------------- converting

#[test]
fn convert_rounds_half_to_even_in_the_target_currency() {
    assert_run(
        &main_of(
            "\
usd := money(100d, \"USD\")
echo(convert(usd, \"EUR\", 0.9234d, Rounding.HalfEven))
echo(convert(usd, \"JPY\", 151.235d, Rounding.HalfEven))
echo(convert(money(1d, \"USD\"), \"KWD\", 0.30745d, Rounding.HalfEven))
echo(convert(money(500d, \"JPY\"), \"USD\", 0.0065d, Rounding.HalfEven))
echo(convert(money(0.01d, \"USD\"), \"EUR\", 0.5d, Rounding.HalfEven))
echo(convert(money(0.03d, \"USD\"), \"EUR\", 0.5d, Rounding.HalfEven))
echo(currency(convert(usd, \"GBP\", 0.79d, Rounding.HalfEven)))
echo(usd)",
        ),
        "EUR 92.34\nJPY 15124\nKWD 0.307\nUSD 3.25\nEUR 0.00\nEUR 0.02\nGBP\nUSD 100.00\n",
    );
}

#[test]
fn parse_money_reads_the_printed_form() {
    assert_run(
        &main_of(
            "\
echo(parse_money(\"USD 19.99\"))
echo(parse_money(\"JPY 500\"))
echo(parse_money(\"USD 5\"))
echo(parse_money(\"EUR -1.50\"))
echo(parse_money(\"USD 1.999\"))
echo(parse_money(\"usd 1\").is_err())
echo(parse_money(\"XYZ 1\").is_err())
echo(parse_money(\"USD\").is_err())
echo(parse_money(\"19.99 USD\").is_err())
echo(parse_money(\"USD  1\").is_err())
echo(parse_money(\" USD 1\").is_err())
echo(parse_money(\"USD 1e3\").is_err())
m := money(12.30d, \"CHF\")
echo(parse_money(to_string(m))? == m)",
        ),
        "Result.Ok(value: USD 19.99)\nResult.Ok(value: JPY 500)\nResult.Ok(value: USD 5.00)\nResult.Ok(value: EUR -1.50)\nResult.Err(error: \"`1.999` has more places than `USD` allows (2)\")\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\n",
    );
}

// ---------------------------------------------------------------- ownership

#[test]
fn money_is_copied_like_a_decimal() {
    assert_run(
        "\
struct Line {
    item: string,
    price: money
}

times(price: money, qty: int) -> money {
    return price * qty
}

main {
    m := money(2.50d, \"EUR\")
    n := m
    echo(times(m, 2))
    echo(m + n)
    parts := split(m, 2, Leftover.Spread)
    first := parts[0]
    echo(first)
    echo(parts)
    f := fn() -> money { m * 2 }
    echo(f())
    l := Line(item: \"tea\", price: m)
    echo(l)
    echo(m)
}
",
        "EUR 5.00\nEUR 5.00\nEUR 1.25\n[EUR 1.25, EUR 1.25]\nEUR 5.00\nLine(item: \"tea\", price: EUR 2.50)\nEUR 2.50\n",
    );
    // An array of money is still an array: it moves.
    assert_static(
        &main_of("xs := [money(1d, \"USD\")]\nys := xs\necho(xs)\necho(ys)"),
        "SFR-E0028",
    );
}

#[test]
fn money_lives_in_options_maps_tests_and_hover() {
    assert_run(
        &main_of(
            "\
o: Option[money] := Option.None
echo(o.unwrap_or(money(1d, \"USD\")))
prices: Map[string, money] := {\"tea\": money(3.20d, \"GBP\")}
echo(prices.get(\"tea\").unwrap_or(money(0d, \"GBP\")))
xs: [money] := []
echo(len(xs))",
        ),
        "USD 1.00\nGBP 3.20\n0\n",
    );
    let report = test_source(
        "test.sfr",
        "\
test \"thirds\" {
    assert_eq(split(money(1d, \"USD\"), 3, Leftover.Spread), [money(0.34d, \"USD\"), money(0.33d, \"USD\"), money(0.33d, \"USD\")])
}

test \"wrong\" {
    assert_eq(money(1d, \"USD\"), money(2d, \"USD\"))
}
",
    );
    assert_eq!(report.passed, 1);
    assert_eq!(report.failed, 1);
    let failed = &report.tests[1].diagnostics[0];
    assert_eq!(failed.id, "SFR-E0059");
    assert!(
        failed.message.contains("(left: USD 1.00, right: USD 2.00)"),
        "{}",
        failed.message
    );
    let src = "main {\n    price := money(1d, \"USD\")\n    echo(price)\n}\n";
    // v0.75: the literal code is in the type.
    let (_, ty) = type_at("test.sfr", src, 3, 10).expect("a type at price");
    assert_eq!(ty, "money[USD]");
    let src = "main {\n    code := \"USD\"\n    price := money(1d, code)\n    echo(price)\n}\n";
    let (_, ty) = type_at("test.sfr", src, 4, 10).expect("a type at price");
    assert_eq!(ty, "money");
}

#[test]
fn money_in_a_constant_is_sfr_e0062_but_a_rate_may_be_one() {
    assert_static(
        "const PRICE := money(1d, \"USD\")\n\nmain {\n    echo(PRICE)\n}\n",
        "SFR-E0062",
    );
    assert_run(
        "const RATE := 0.5d\n\nmain {\n    echo(convert(money(3d, \"USD\"), \"EUR\", RATE, Rounding.HalfEven))\n}\n",
        "EUR 1.50\n",
    );
}

// ---------------------------------------------------------------- types

#[test]
fn money_does_not_mix_with_numbers_or_itself() {
    let m = "m := money(1d, \"USD\")\n";
    for body in [
        "echo(m * m)",
        "echo(m + 1d)",
        "echo(1d + m)",
        "echo(m + 1)",
        "echo(m - 1d)",
        "echo(m / 2)",
        "echo(m % 2)",
        "echo(m < 1d)",
        "echo(m == 1d)",
        "echo(m * 1.5)",
        "echo(to_float(m))",
        "echo(pow(m, 2))",
        "echo(split(m, \"x\"))",
        "echo(amount(5d))",
        "x: money := 5d\necho(x)",
        "echo(money(5, \"USD\"))",
        "echo(money(5d, 1))",
        "k: Map[money, int] := {}\necho(k)",
    ] {
        assert_static(&main_of(&format!("{m}{body}")), "SFR-E0008");
    }
    let fix = |body: &str| {
        check_source("test.sfr", &main_of(&format!("{m}{body}"))).diagnostics[0]
            .suggested_fix
            .clone()
            .unwrap_or_default()
    };
    assert!(fix("echo(m + 1d)").contains("money(1d, currency(m))"));
    assert!(fix("echo(m / 2)").contains("split"));
    assert!(fix("echo(money(5, \"USD\"))").contains("to_decimal"));
}

#[test]
fn money_is_a_built_in_type_name_but_not_a_reserved_word() {
    assert_static("struct money {\n    x: int\n}\n\nmain {\n}\n", "SFR-E0007");
    assert_static("enum money {\n    A\n}\n\nmain {\n}\n", "SFR-E0007");
    // v0.75: after `money` the brackets hold a currency code, so a type
    // there is not a code (`SFR-E0071`), and two codes are one too many.
    assert_static(
        &main_of("x: money[int] := money(1d, \"USD\")\necho(x)"),
        "SFR-E0071",
    );
    assert_static(
        &main_of("x: money[USD, EUR] := money(1d, \"USD\")\necho(x)"),
        "SFR-E0048",
    );
    assert_static(
        "trait money {\n    f(self: &Self) -> int\n}\n\nmain {\n}\n",
        "SFR-E0007",
    );
    assert_static("const money := 1\n\nmain {\n}\n", "SFR-E0007");
    assert_static(
        &main_of("m := money(1d, \"USD\")\nmatch m {\n    x {\n        echo(x)\n    }\n}"),
        "SFR-E0043",
    );
    assert_run(&main_of("money := 5\necho(money)"), "5\n");
    assert_run(
        "\
double(m: money) -> money {
    return m * 2
}

main {
    echo(double(money(1.25d, \"AUD\")))
}
",
        "AUD 2.50\n",
    );
}

#[test]
fn money_can_implement_a_trait_like_int() {
    assert_run(
        "\
trait Label {
    label(self: &Self) -> string

    framed(self: &Self) -> string {
        return \"[\" + self.label() + \"]\"
    }
}

impl Label for money {
    label(self: &money) -> string {
        return \"{amount(self)} {currency(self)}\"
    }
}

show[T: Label](x: &T) -> string {
    return x.label()
}

main {
    m := money(2.5d, \"EUR\")
    echo(m.label())
    echo(m.framed())
    echo(show(&m))
}
",
        "2.50 EUR\n[2.50 EUR]\n2.50 EUR\n",
    );
    assert_static(
        "impl money {\n    f(self: &money) -> int {\n        return 1\n    }\n}\n\nmain {\n}\n",
        "SFR-E0039",
    );
}

// ---------------------------------------------------------------- diagnostics

#[test]
fn money_errors_are_json_views_of_the_same_diagnostic() {
    // v0.75: plain `money`, as in `mixing_currencies_is_sfr_e0070`.
    let src =
        main_of("a: money := money(1d, \"USD\")\nb: money := money(1d, \"EUR\")\necho(a + b)");
    let report = run_source("test.sfr", &src);
    assert!(!report.ok);
    let d = &report.diagnostics[0];
    assert_eq!(d.category, Category::Runtime);
    assert_eq!((d.span.start.line, d.span.start.column), (4, 10));
    let json = serde_json::to_value(&report).unwrap();
    let first = &json["diagnostics"][0];
    assert_eq!(first["id"], "SFR-E0070");
    assert_eq!(first["category"], "runtime");
    assert_eq!(first["docs"], "docs/diagnostics.md#sfr-e0070");
    assert_eq!(first["message"], d.message.as_str());
    assert!(first["suggested_fix"].is_string());
    assert!(render_human(&report.diagnostics).contains("error[SFR-E0070]"));

    let report = run_source("test.sfr", &main_of("echo(money(1d, \"XYZ\"))"));
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["diagnostics"][0]["id"], "SFR-E0071");
    assert_eq!(json["diagnostics"][0]["category"], "runtime");
    assert_eq!(
        json["diagnostics"][0]["docs"],
        "docs/diagnostics.md#sfr-e0071"
    );
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_keeps_money_types_and_calls() {
    let src = "\
main {
    a: money := money(19.99d,\"USD\")
    xs: [money] := split(a,2,Leftover.Spread)
    echo(a*2+xs[0])
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
main {
    a: money := money(19.99d, \"USD\")
    xs: [money] := split(a, 2, Leftover.Spread)
    echo(a * 2 + xs[0])
}
"
    );
    assert_run(&formatted, "USD 49.98\n");
}

// ---------------------------------------------------------------- with v0.37 to v0.45

/// The one diagnostic a program that must not check reports.
fn only_static(src: &str, id: &str) -> sarfarc::Diagnostic {
    assert_static(src, id);
    let diags = check_source("test.sfr", src).diagnostics;
    assert_eq!(diags.len(), 1, "{}", render_human(&diags));
    diags[0].clone()
}

#[test]
fn split_and_allocate_count_their_parts_under_a_step_limit() {
    // v0.40: what a built-in builds is charged, so a few huge splits in a
    // loop are stopped, while the same program runs without a limit.
    let src = main_of(
        "\
m := money(10000.00d, \"USD\")
mut i := 0
while i < 3 {
    parts := split(m, 1000000, Leftover.Spread)
    shares := allocate(m, [1, 1, 1])
    i = i + len(parts) / 1000000 + len(shares) - 3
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
    assert_eq!(report.diagnostics[0].span.start.line, 4);
    let report = run_source_with("test.sfr", &src, &limited(10_000_000));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "3\n");
    // `allocate` is charged for its parts: with 100,000 ratios, 20 calls go
    // past a limit that 20 copies of the ratios alone stay under.
    let ratios = vec!["1"; 100_000].join(", ");
    let src = main_of(&format!(
        "\
m := money(10000.00d, \"USD\")
ratios := [{ratios}]
mut i := 0
while i < 20 {{
    shares := allocate(m, ratios)
    i = i + len(shares) / 100000
}}
echo(i)"
    ));
    let report = run_source_with("test.sfr", &src, &limited(4_000_000));
    assert!(!report.ok);
    assert_eq!(report.diagnostics[0].id, "SFR-E0064");
    assert_eq!(report.diagnostics[0].span.start.line, 5);
    let report = run_source_with("test.sfr", &src, &limited(20_000_000));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "20\n");
    let copies = src.replace(
        "        shares := allocate(m, ratios)\n        i = i + len(shares) / 100000\n",
        "        i = i + len(ratios) / 100000\n",
    );
    assert!(copies != src, "the loop was not found");
    let report = run_source_with("test.sfr", &copies, &limited(4_000_000));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "20\n");
}

#[test]
fn money_is_not_a_set_value_or_a_match_scrutinee() {
    // v0.38: sets hold `int` or `string` (and `date` since v0.73).
    let d = only_static(&main_of("s: Set[money] := {}\necho(s)"), "SFR-E0008");
    assert_eq!(
        d.message,
        "set values must be `int`, `string`, or `date`, found `money`"
    );
    let d = only_static(
        &main_of("s := {money(1.00d, \"USD\"), money(2.00d, \"USD\")}\necho(s)"),
        "SFR-E0008",
    );
    // v0.75: the type of a literal amount names its currency.
    assert_eq!(
        d.message,
        "set values must be `int`, `string`, or `date`, found `money[USD]`"
    );
    // v0.42: a `match` on money, with or-, range, and `@` patterns, is one
    // clean error; inside a tuple, money may only be bound.
    let d = only_static(
        &main_of(
            "\
m := money(1.00d, \"USD\")
r := match m {
    x @ 0..=5 | 7 { \"small\" }
    else { \"other\" }
}
echo(r)",
        ),
        "SFR-E0043",
    );
    assert_eq!(
        d.message,
        "`match` needs an enum, struct, `int`, `string`, `bool`, or tuple value, found `money[USD]`"
    );
    let d = only_static(
        &main_of(
            "\
pair := (money(1.00d, \"USD\"), 3)
r := match pair {
    (1, n) { \"one\" }
    else { \"other\" }
}
echo(r)",
        ),
        "SFR-E0043",
    );
    assert_eq!(
        d.message,
        "a field of type `money[USD]` cannot be matched against a value"
    );
    assert_run(
        &main_of(
            "\
pair := (money(1.00d, \"USD\"), 3)
r := match pair {
    (m, 1 | 2) { \"few {m}\" }
    (m, n @ 3..) if m < money(5.00d, \"USD\") { \"{n} at {m}\" }
    else { \"other\" }
}
echo(r)",
        ),
        "3 at USD 1.00\n",
    );
}

#[test]
fn closures_with_inferred_types_sort_and_fold_money() {
    // v0.45: the closure's `a`, `b`, and `sum` are inferred as `money`.
    assert_run(
        &main_of(
            "\
mut prices := [money(3.50d, \"EUR\"), money(1.25d, \"EUR\"), money(2.00d, \"EUR\")]
sort_by(&mut prices, fn(a, b) { a < b })
echo(prices)
total := fold(&prices, money(0.00d, \"EUR\"), fn(sum, p) { sum + p })
echo(total)
fee := money(0.10d, \"EUR\")
echo(map(&prices, fn(p) { p + fee }))
echo(fee)",
        ),
        "[EUR 1.25, EUR 2.00, EUR 3.50]\nEUR 6.75\n[EUR 1.35, EUR 2.10, EUR 3.60]\nEUR 0.10\n",
    );
    // Two currencies meet inside the closure: SFR-E0070 at the `<`.
    let d = assert_runtime(
        &main_of(
            "\
mut mixed := [money(3.50d, \"EUR\"), money(1.25d, \"USD\")]
sort_by(&mut mixed, fn(a, b) { a < b })
echo(mixed)",
        ),
        "SFR-E0070",
    );
    assert_eq!(
        d.message,
        "`<` needs money in one currency, found `USD` and `EUR`"
    );
    assert_eq!(d.span.start.line, 3);
}

#[test]
fn money_is_not_a_constant_field_default() {
    // v0.41: a default is a constant expression, and `money(...)` is a call.
    let d = only_static(
        "\
struct Invoice {
    customer: string,
    fee: money := money(5.00d, \"USD\")
}

main {
    i := Invoice(customer: \"ada\")
    echo(i.fee)
}
",
        "SFR-E0041",
    );
    assert_eq!(
        d.message,
        "the default of `fee` is not a constant: a call runs only when the program does"
    );
    // A `decimal` default, made money where the literal is built, is fine.
    assert_run(
        "\
struct Invoice {
    customer: string,
    fee: decimal := 5.00d
}

main {
    i := Invoice(customer: \"ada\")
    echo(money(i.fee, \"USD\"))
}
",
        "USD 5.00\n",
    );
}
