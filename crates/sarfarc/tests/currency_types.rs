//! v0.75: the currency in the type. `money[EUR]` is an amount that is
//! always in euros; plain `money` is an amount whose currency is known
//! only while the program runs. Two known currencies that meet are a
//! compile error (`SFR-E0107`); a plain amount that enters a `money[EUR]`
//! place is checked right there while the program runs (`SFR-E0108`); a
//! `money[EUR]` amount goes anywhere plain `money` goes.
//!
//! The one rule every test here is about: no value whose currency is not
//! `X` ever sits in a place of type `money[X]`.

use sarfarc::{
    check_source, completions_at, format_source, render_human, run_source, signature_help_at,
    type_at, Diagnostic,
};

fn assert_run(src: &str, expected: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        report.ok,
        "expected success, got\n{}\n{src}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected, "{src}");
}

/// The diagnostics of a program that must not check, and that must not
/// run either.
fn statics(src: &str) -> Vec<Diagnostic> {
    let diags = check_source("test.sfr", src).diagnostics;
    assert!(!diags.is_empty(), "expected a compile error:\n{src}");
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok, "{src}");
    assert_eq!(executed.stdout, "", "{src}");
    diags
}

/// The one diagnostic of a program that must not check.
fn only_static(src: &str, id: &str) -> Diagnostic {
    let diags = statics(src);
    assert_eq!(diags.len(), 1, "{src}\n{}", render_human(&diags));
    assert_eq!(diags[0].id, id, "{src}\n{}", render_human(&diags));
    diags[0].clone()
}

/// A program that checks and then stops with `id`; also what it printed
/// before it stopped.
fn stops(src: &str, id: &str) -> (Diagnostic, String) {
    let checked = check_source("test.sfr", src);
    assert!(
        checked.ok,
        "expected the program to check:\n{src}\n{}",
        render_human(&checked.diagnostics)
    );
    let report = run_source("test.sfr", src);
    assert!(
        !report.ok,
        "expected a runtime error, got {}\n{src}",
        report.stdout
    );
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(
        report.diagnostics[0].id,
        id,
        "{src}\n{}",
        render_human(&report.diagnostics)
    );
    (report.diagnostics[0].clone(), report.stdout)
}

fn fix_of(d: &Diagnostic) -> &str {
    d.suggested_fix.as_deref().unwrap_or_default()
}

/// The type an editor shows for the local that `binding` declares
/// (`"fee :="`): a line that reads the local is added right after its
/// declaration, and the type is asked for there.
fn hover(src: &str, binding: &str) -> String {
    let name = binding
        .trim_end_matches(":=")
        .trim()
        .trim_start_matches("mut ");
    let at = src
        .find(binding)
        .unwrap_or_else(|| panic!("no `{binding}` in\n{src}"));
    // The end of the statement: the first line end at which every bracket
    // opened since the binding is closed.
    let mut depth = 0i32;
    let mut end = src.len();
    for (i, c) in src[at..].char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '\n' if depth == 0 => {
                end = at + i;
                break;
            }
            _ => {}
        }
    }
    let probe = format!("{}\n    echo({name})\n{}", &src[..end], &src[end + 1..]);
    let line = src[..end].matches('\n').count() as u32 + 2;
    type_at("test.sfr", &probe, line, 10)
        .unwrap_or_else(|| panic!("no type for `{name}` in\n{probe}"))
        .1
}

/// A plain `money` amount in the currency `code`, which the type checker
/// cannot see through: what data read while the program runs is.
const DATA: &str = r#"data(amount: decimal, code: string) -> money {
    return money(amount, code)
}
"#;

// ------------------------------------------------------------ the type

#[test]
fn money_with_a_code_is_a_type_wherever_a_type_goes() {
    let src = r#"struct Invoice {
    net: money[EUR],
    lines: [money[EUR]],
    by_month: Map[string, money[EUR]],
    paid: Option[money[EUR]],
    pair: (money[EUR], money[USD])
}

fee(net: money[EUR], rate: decimal) -> money[EUR] {
    return mul(net, rate, Rounding.HalfUp)
}

apply(f: fn(money[EUR]) -> money[EUR], m: money[EUR]) -> money[EUR] {
    return f(m)
}

main {
    net := money(100d, "EUR")
    inv := Invoice(
        net: net,
        lines: [net, net],
        by_month: {"2026-01": net},
        paid: Option.Some(value: net),
        pair: (net, money(1d, "USD"))
    )
    echo(fee(inv.net, 0.02d))
    echo(apply(fn(m: money[EUR]) -> money[EUR] { m + m }, inv.lines[0]))
    typed: money[EUR] := net
    echo(typed)
}
"#;
    assert_run(src, "EUR 2.00\nEUR 200.00\nEUR 100.00\n");
}

#[test]
fn an_unknown_code_is_refused_and_names_near_matches() {
    let d = only_static(
        "pay(m: money[EUX]) -> money { return m }\nmain { echo(1) }\n",
        "SFR-E0071",
    );
    assert!(d.message.contains("`EUX`"), "{}", d.message);
    assert!(fix_of(&d).contains("`money[EUR]`"), "{}", fix_of(&d));

    let d = only_static(
        "pay(m: money[eur]) -> money { return m }\nmain { echo(1) }\n",
        "SFR-E0071",
    );
    assert!(fix_of(&d).contains("`money[EUR]`"), "{}", fix_of(&d));

    // Not a code at all.
    let d = only_static(
        "pay(m: money[int]) -> money { return m }\nmain { echo(1) }\n",
        "SFR-E0071",
    );
    assert!(fix_of(&d).contains("money[EUR]"), "{}", fix_of(&d));

    // One currency, not a set of them.
    let d = only_static(
        "pay(m: money[EUR, USD]) -> money { return m }\nmain { echo(1) }\n",
        "SFR-E0048",
    );
    assert!(fix_of(&d).contains("plain `money`"), "{}", fix_of(&d));
}

#[test]
fn a_type_named_like_a_code_does_not_change_what_the_code_means() {
    // A struct or a type parameter named `EUR` is not what `money[EUR]`
    // names: after `money`, the brackets hold a currency code.
    let src = format!(
        "{DATA}struct EUR {{
    cents: int
}}

keep[USD](m: money[USD], other: USD) -> money[USD] {{
    return m
}}

main {{
    e := EUR(cents: 1)
    echo(keep(data(1d, \"EUR\"), e))
}}
"
    );
    let (d, _) = stops(&src, "SFR-E0108");
    assert!(d.message.contains("`money[USD]`"), "{}", d.message);
    assert!(d.message.contains("in `EUR`"), "{}", d.message);
}

// ------------------------------------------------------- what is known

#[test]
fn a_literal_code_and_every_built_in_keep_the_currency() {
    let src = r#"main {
    net := money(100d, "EUR")
    rounded := money(1.005d, "EUR", Rounding.HalfUp)
    fee := mul(net, 0.02d, Rounding.HalfUp)
    part := div(net, 3, Rounding.HalfUp)
    share := prorate(net, 1, 3, Rounding.HalfUp)
    whole := round_to(net, 0, Rounding.HalfUp)
    pos := abs(net)
    low := min(net, fee)
    high := max(net, fee)
    neg := -net
    twice := net * 2
    thrice := 3 * net
    added := net + fee
    less := net - fee
    parts := split(net, 3, Leftover.Spread)
    shares := allocate(net, [1, 2])
    total := sum(parts)
    from_zero := sum(parts, money(0d, "EUR"))
    usd := convert(net, "USD", 1.1d, Rounding.HalfUp)
    back := convert_div(usd, "EUR", 1.1d, Rounding.HalfUp)
    code := "EUR"
    unknown := money(1d, code)
    moved := convert(net, code, 1d, Rounding.HalfUp)
    echo(net)
}
"#;
    for name in [
        "net",
        "rounded",
        "fee",
        "part",
        "share",
        "whole",
        "pos",
        "low",
        "high",
        "neg",
        "twice",
        "thrice",
        "added",
        "less",
        "total",
        "from_zero",
        "back",
    ] {
        assert_eq!(hover(src, &format!("{name} :=")), "money[EUR]", "{name}");
    }
    assert_eq!(hover(src, "parts :="), "[money[EUR]]");
    assert_eq!(hover(src, "shares :="), "[money[EUR]]");
    assert_eq!(hover(src, "usd :="), "money[USD]");
    // A code that is computed is known only while the program runs.
    assert_eq!(hover(src, "unknown :="), "money");
    assert_eq!(hover(src, "moved :="), "money");
    assert!(check_source("test.sfr", src).ok);
}

#[test]
fn a_known_amount_beside_a_plain_one_is_known_and_checked_as_before() {
    let src = format!(
        "{DATA}main {{
    net := money(100d, \"EUR\")
    total := net + data(5d, \"EUR\")
    other := data(5d, \"EUR\") + net
    echo(total)
    echo(other)
    echo(net < data(500d, \"EUR\"))
    echo(net + data(5d, \"USD\"))
}}
"
    );
    assert_eq!(hover(&src, "total :="), "money[EUR]");
    assert_eq!(hover(&src, "other :="), "money[EUR]");
    let (d, out) = stops(&src, "SFR-E0070");
    assert_eq!(out, "EUR 105.00\nEUR 105.00\ntrue\n");
    assert!(d.message.contains("`EUR` and `USD`"), "{}", d.message);
}

// --------------------------------------------------- SFR-E0107, static

#[test]
fn two_known_currencies_in_one_operation_are_a_compile_error() {
    for expr in [
        "a + b",
        "a - b",
        "a < b",
        "a >= b",
        "a == b",
        "a != b",
        "min(a, b)",
        "max(a, b)",
        "ratio(a, b, 4, Rounding.HalfUp)",
        "sum([a], b)",
        "contains([a], b)",
        "assert_eq(a, b)",
    ] {
        let src = format!(
            "main {{
    a := money(1d, \"EUR\")
    b := money(1d, \"USD\")
    echo({expr})
}}
"
        );
        let d = only_static(&src, "SFR-E0107");
        assert!(
            d.message.contains("`EUR`") && d.message.contains("`USD`"),
            "{expr}: {}",
            d.message
        );
        let fix = fix_of(&d);
        assert!(fix.contains("convert("), "{expr}: {fix}");
        assert!(fix.contains("convert_div("), "{expr}: {fix}");
    }
}

#[test]
fn the_fix_of_a_static_mismatch_is_the_conversion_to_paste() {
    let src = r#"main {
    eur := money(100d, "EUR")
    usd := money(10.85d, "USD")
    echo(eur + usd)
}
"#;
    let d = only_static(src, "SFR-E0107");
    let fix = fix_of(&d);
    // The fix converts the right side into the left side's currency, and
    // the rate is a placeholder no variable can be.
    assert!(
        fix.contains("`eur + convert(usd, \"EUR\", <EUR for 1 USD>, Rounding.HalfUp)`"),
        "{fix}"
    );
    assert!(
        fix.contains("`eur + convert_div(usd, \"EUR\", <USD for 1 EUR>, Rounding.HalfUp)`"),
        "{fix}"
    );
    // Pasted with the rate filled in, each gives the right amount.
    let fixed = src.replace(
        "eur + usd",
        "eur + convert_div(usd, \"EUR\", 1.0850d, Rounding.HalfUp)",
    );
    assert_run(&fixed, "EUR 110.00\n");
    let fixed = src.replace(
        "eur + usd",
        "eur + convert(usd, \"EUR\", 0.5d, Rounding.HalfUp)",
    );
    assert_run(&fixed, "EUR 105.43\n");
    // Pasted as it stands, the placeholder does not compile.
    let pasted = src.replace(
        "eur + usd",
        "eur + convert(usd, \"EUR\", <EUR for 1 USD>, Rounding.HalfUp)",
    );
    assert!(!check_source("test.sfr", &pasted).ok);
}

#[test]
fn a_known_currency_cannot_enter_a_place_of_another() {
    let cases = [
        // A parameter.
        "pay(fee: money[EUR]) -> money[EUR] { return fee }\nmain { echo(pay(money(1d, \"USD\"))) }\n",
        // A result.
        "pay() -> money[EUR] { return money(1d, \"USD\") }\nmain { echo(pay()) }\n",
        // A local with a written type.
        "main {\n    x: money[EUR] := money(1d, \"USD\")\n    echo(x)\n}\n",
        // An assignment.
        "main {\n    mut x: money[EUR] := money(1d, \"EUR\")\n    x = money(1d, \"USD\")\n    echo(x)\n}\n",
        // A field.
        "struct Inv { net: money[EUR] }\nmain {\n    i := Inv(net: money(1d, \"USD\"))\n    echo(i.net)\n}\n",
        // A field assigned.
        "struct Inv { net: money[EUR] }\nmain {\n    mut i := Inv(net: money(1d, \"EUR\"))\n    i.net = money(1d, \"USD\")\n    echo(i.net)\n}\n",
        // An element of an array with a written type.
        "main {\n    xs: [money[EUR]] := [money(1d, \"EUR\"), money(1d, \"USD\")]\n    echo(xs)\n}\n",
        // A whole array.
        "total(xs: [money[EUR]]) -> money[EUR] { return sum(xs, money(0d, \"EUR\")) }\nmain {\n    xs := [money(1d, \"USD\")]\n    echo(total(xs))\n}\n",
        // An element pushed or assigned.
        "main {\n    mut xs: [money[EUR]] := [money(1d, \"EUR\")]\n    push(&mut xs, money(1d, \"USD\"))\n    echo(xs)\n}\n",
        "main {\n    mut xs: [money[EUR]] := [money(1d, \"EUR\")]\n    xs[0] = money(1d, \"USD\")\n    echo(xs)\n}\n",
        // A map's value.
        "main {\n    mut m: Map[string, money[EUR]] := {}\n    m.insert(\"a\", money(1d, \"USD\"))\n    echo(m)\n}\n",
        // An `Option`.
        "main {\n    o: Option[money[EUR]] := Option.Some(value: money(1d, \"USD\"))\n    echo(o)\n}\n",
        // A tuple.
        "main {\n    t: (money[EUR], int) := (money(1d, \"USD\"), 1)\n    echo(t)\n}\n",
        // A closure's result.
        "main {\n    f := fn(m: money[USD]) -> money[EUR] { m }\n    echo(f(money(1d, \"USD\")))\n}\n",
    ];
    for src in cases {
        let d = only_static(src, "SFR-E0107");
        assert!(
            d.message.contains("EUR") && d.message.contains("USD"),
            "{src}: {}",
            d.message
        );
        assert!(fix_of(&d).contains("convert("), "{src}: {}", fix_of(&d));
    }
}

// -------------------------------------------------- SFR-E0108, running

#[test]
fn plain_money_is_checked_where_it_enters_a_place_with_a_currency() {
    // Each program reads an amount the checker cannot know, in the right
    // currency first and then in the wrong one.
    let cases = [
        (
            "pay(fee: money[EUR]) -> money[EUR] { return fee }\nmain {\n    echo(pay(data(1d, CODE)))\n}\n",
            "parameter `fee` of `pay`",
        ),
        (
            "pay(code: string) -> money[EUR] { return data(1d, code) }\nmain {\n    echo(pay(CODE))\n}\n",
            "the result of `pay`",
        ),
        (
            "main {\n    x: money[EUR] := data(1d, CODE)\n    echo(x)\n}\n",
            "local `x`",
        ),
        (
            "main {\n    mut x: money[EUR] := money(1d, \"EUR\")\n    x = data(1d, CODE)\n    echo(x)\n}\n",
            "local `x`",
        ),
        (
            "struct Inv { net: money[EUR] }\nmain {\n    i := Inv(net: data(1d, CODE))\n    echo(i.net)\n}\n",
            "field `net` of `Inv`",
        ),
        (
            "struct Inv { net: money[EUR] }\nmain {\n    mut i := Inv(net: money(1d, \"EUR\"))\n    i.net = data(1d, CODE)\n    echo(i.net)\n}\n",
            "`i.net`",
        ),
        (
            "main {\n    mut xs: [money[EUR]] := [money(1d, \"EUR\")]\n    push(&mut xs, data(1d, CODE))\n    echo(xs[1])\n}\n",
            "an element of `xs`",
        ),
        (
            "main {\n    mut xs: [money[EUR]] := [money(1d, \"EUR\")]\n    xs[0] = data(1d, CODE)\n    echo(xs[0])\n}\n",
            "`xs[0]`",
        ),
        (
            "main {\n    mut m: Map[string, money[EUR]] := {}\n    m.insert(\"a\", data(1d, CODE))\n    echo(m.get(\"a\").unwrap_or(money(0d, \"EUR\")))\n}\n",
            "a value of `m`",
        ),
        (
            "main {\n    f := fn(code: string) -> money[EUR] { data(1d, code) }\n    echo(f(CODE))\n}\n",
            "the result of this closure",
        ),
    ];
    for (body, place) in cases {
        let good = format!("{DATA}{}", body.replace("CODE", "\"EUR\""));
        assert_run(&good, "EUR 1.00\n");
        let bad = format!("{DATA}{}", body.replace("CODE", "\"USD\""));
        let (d, out) = stops(&bad, "SFR-E0108");
        assert_eq!(out, "", "{bad}");
        assert!(d.message.contains(place), "{bad}: {}", d.message);
        assert!(d.message.contains("`money[EUR]`"), "{}", d.message);
        assert!(d.message.contains("`USD`"), "{}", d.message);
        let fix = fix_of(&d);
        assert!(
            fix.contains("\"EUR\", <EUR for 1 USD>, Rounding.HalfUp)"),
            "{fix}"
        );
    }
}

#[test]
fn the_fix_of_a_wrong_currency_names_the_conversion_of_the_value() {
    let src = format!(
        "{DATA}pay(fee: money[EUR]) -> money[EUR] {{
    return fee
}}

main {{
    raw := data(10.85d, \"USD\")
    echo(pay(raw))
}}
"
    );
    let (d, _) = stops(&src, "SFR-E0108");
    assert_eq!(
        d.message,
        "wrong currency: parameter `fee` of `pay` is `money[EUR]`, and this amount is in `USD`"
    );
    let fix = fix_of(&d);
    assert!(
        fix.contains("`convert(raw, \"EUR\", <EUR for 1 USD>, Rounding.HalfUp)`"),
        "{fix}"
    );
    assert!(
        fix.contains("`convert_div(raw, \"EUR\", <USD for 1 EUR>, Rounding.HalfUp)`"),
        "{fix}"
    );
    // The place may be meant for any currency: the fix says what to write.
    assert!(fix.contains("`fee: money`"), "{fix}");
    // The conversion pasted with a rate runs, and converts.
    let fixed = src.replace(
        "pay(raw)",
        "pay(convert_div(raw, \"EUR\", 1.0850d, Rounding.HalfUp))",
    );
    assert_run(&fixed, "EUR 10.00\n");
}

#[test]
fn a_collection_of_plain_money_is_checked_part_by_part_where_it_enters() {
    let src = format!(
        "{DATA}struct Line {{
    label: string,
    net: money
}}

total(xs: [money[EUR]]) -> money[EUR] {{
    return sum(xs, money(0d, \"EUR\"))
}}

main {{
    good := [data(1d, \"EUR\"), data(2d, \"EUR\")]
    echo(total(good))
    bad := [data(1d, \"EUR\"), data(2d, \"EUR\"), data(3d, \"USD\")]
    echo(total(bad))
}}
"
    );
    let (d, out) = stops(&src, "SFR-E0108");
    assert_eq!(out, "EUR 3.00\n");
    assert!(
        d.message.contains("parameter `xs` of `total`"),
        "{}",
        d.message
    );
    assert!(d.message.contains("`[money[EUR]]`"), "{}", d.message);
    assert!(
        d.message.contains("and element 2 of `bad` is in `USD`"),
        "{}",
        d.message
    );

    // A borrowed array, a map, an `Option`, a tuple, and a generic struct.
    let cases = [
        "total(xs: &[money[EUR]]) -> int { return len(xs) }\nmain {\n    xs := [data(1d, CODE)]\n    echo(total(&xs))\n}\n",
        "total(xs: &[money[EUR]]) -> int { return len(xs) }\nmain {\n    xs := [data(1d, CODE)]\n    echo(total(xs))\n}\n",
        "size_of(m: Map[string, money[EUR]]) -> int { return m.len() }\nmain {\n    m := {\"a\": data(1d, CODE)}\n    echo(size_of(m))\n}\n",
        "known(o: Option[money[EUR]]) -> int { return 1 }\nmain {\n    o := Option.Some(value: data(1d, CODE))\n    echo(known(o))\n}\n",
        "known(o: Result[money[EUR], string]) -> int { return 1 }\nmain {\n    echo(known(parse_money(CODE + \" 1.00\")))\n}\n",
        "head_of(t: (int, money[EUR])) -> int { return t.0 }\nmain {\n    t := (1, data(1d, CODE))\n    echo(head_of(t))\n}\n",
        "struct Box[T] { item: T }\nopen(b: Box[[money[EUR]]]) -> int { return len(b.item) }\nmain {\n    b := Box(item: [data(1d, CODE)])\n    echo(open(b))\n}\n",
    ];
    for body in cases {
        let good = format!("{DATA}{}", body.replace("CODE", "\"EUR\""));
        assert_run(&good, "1\n");
        let bad = format!("{DATA}{}", body.replace("CODE", "\"USD\""));
        let (d, _) = stops(&bad, "SFR-E0108");
        assert!(d.message.contains("`USD`"), "{bad}: {}", d.message);
    }
}

#[test]
fn a_known_amount_goes_wherever_plain_money_goes() {
    let src = r#"struct Line {
    net: money
}

any_of(m: money) -> money {
    return m
}

all_of(xs: &[money]) -> money {
    return sum(xs)
}

owned(xs: [money]) -> int {
    return len(xs)
}

main {
    net := money(100d, "EUR")
    echo(any_of(net))
    plain: money := net
    line := Line(net: net)
    xs := [net, net]
    echo(all_of(&xs))
    echo(all_of(xs))
    echo(owned(xs))
    mut ys: [money] := []
    push(&mut ys, net)
    o: Option[money] := Option.Some(value: net)
    echo(o.unwrap_or(plain))
    echo(line.net)
}
"#;
    assert_run(
        src,
        "EUR 100.00\nEUR 200.00\nEUR 200.00\n2\nEUR 100.00\nEUR 100.00\n",
    );
}

// ---------------------------------------------------------- what joins

#[test]
fn branches_and_elements_in_two_currencies_are_plain_money() {
    let src = format!(
        "{DATA}main {{
    eur := money(1d, \"EUR\")
    usd := money(1d, \"USD\")
    both := [eur, usd]
    some := [eur, data(1d, \"JPY\")]
    same := [eur, eur]
    either := if len(both) > 1 {{ eur }} else {{ usd }}
    one := if len(both) > 1 {{ eur }} else {{ eur }}
    picked := match len(both) {{
        1 {{ eur }}
        _ {{ data(1d, \"USD\") }}
    }}
    echo(both)
    echo(some)
    echo(either)
    echo(picked)
}}
"
    );
    assert_eq!(hover(&src, "both :="), "[money]");
    assert_eq!(hover(&src, "some :="), "[money]");
    assert_eq!(hover(&src, "same :="), "[money[EUR]]");
    assert_eq!(hover(&src, "either :="), "money");
    assert_eq!(hover(&src, "one :="), "money[EUR]");
    assert_eq!(hover(&src, "picked :="), "money");
    assert_run(
        &src,
        "[EUR 1.00, USD 1.00]\n[EUR 1.00, JPY 1]\nEUR 1.00\nUSD 1.00\n",
    );
}

// -------------------------------------------------------- `&mut` loans

#[test]
fn a_mutable_loan_keeps_the_currency_exactly() {
    // Through `&mut [money]` a callee could push any currency into an
    // array of euros: the loan is refused.
    let src = r#"add(xs: &mut [money], m: money) {
    xs.push(m)
}

main {
    mut xs: [money[EUR]] := [money(1d, "EUR")]
    add(&mut xs, money(1d, "USD"))
    echo(xs)
}
"#;
    let d = only_static(src, "SFR-E0008");
    assert!(d.message.contains("`&mut [money]`"), "{}", d.message);
    assert!(d.message.contains("`&mut [money[EUR]]`"), "{}", d.message);
    let fix = fix_of(&d);
    assert!(fix.contains("`mut xs: [money] := "), "{fix}");
    assert!(fix.contains("`&mut [money[EUR]]`"), "{fix}");
    // Each fix pasted: the local declared plain, or the parameter in euros.
    let plain = src.replace("mut xs: [money[EUR]] := ", "mut xs: [money] := ");
    assert_run(&plain, "[EUR 1.00, USD 1.00]\n");
    let coded = src
        .replace(
            "xs: &mut [money], m: money",
            "xs: &mut [money[EUR]], m: money[EUR]",
        )
        .replace("\"USD\"", "\"EUR\"");
    assert_run(&coded, "[EUR 1.00, EUR 1.00]\n");

    // And the other way round.
    let src = r#"add(xs: &mut [money[EUR]]) {
    xs.push(money(1d, "EUR"))
}

main {
    mut xs: [money] := []
    add(&mut xs)
    echo(xs)
}
"#;
    let d = only_static(src, "SFR-E0008");
    assert!(
        fix_of(&d).contains("`mut xs: [money[EUR]] := "),
        "{}",
        fix_of(&d)
    );
    assert_run(
        &src.replace("mut xs: [money] := ", "mut xs: [money[EUR]] := "),
        "[EUR 1.00]\n",
    );
}

#[test]
fn a_function_type_keeps_the_currency_exactly() {
    let src = r#"any_of(m: money) -> money {
    return m
}

apply(f: fn(money[EUR]) -> money[EUR], m: money[EUR]) -> money[EUR] {
    return f(m)
}

main {
    echo(apply(any_of, money(1d, "EUR")))
}
"#;
    let d = only_static(src, "SFR-E0008");
    let fix = fix_of(&d);
    assert!(
        fix.contains("`fn(a: money[EUR]) -> money[EUR] { any_of(a) }`"),
        "{fix}"
    );
    let fixed = src.replace(
        "apply(any_of,",
        "apply(fn(a: money[EUR]) -> money[EUR] { any_of(a) },",
    );
    assert_run(&fixed, "EUR 1.00\n");
}

// ------------------------------------------------------------- attacks

#[test]
fn a_trait_impl_cannot_hand_back_another_currency_through_a_bound() {
    // `T` stands for `money`, never for `money[EUR]`: the impl is written
    // for every currency, and its result is checked where it enters a
    // place in euros.
    let src = r#"trait Twice {
    twice(self: Self) -> Self
}

impl Twice for money {
    twice(self: money) -> money {
        return money(2d, "USD")
    }
}

double[T: Twice](x: T) -> T {
    return x.twice()
}

main {
    eur := money(1d, "EUR")
    d := double(eur)
    echo(d)
    kept: money[EUR] := double(eur)
    echo(kept)
}
"#;
    assert_eq!(hover(src, "d :="), "money");
    let (d, out) = stops(src, "SFR-E0108");
    assert_eq!(out, "USD 2.00\n");
    assert!(d.message.contains("local `kept`"), "{}", d.message);

    // Called on the value itself, the method returns what it declares.
    let direct = src.replace("double(eur)", "eur.twice()");
    assert_eq!(hover(&direct, "d :="), "money");
    stops(&direct, "SFR-E0108");
}

#[test]
fn a_bounded_type_parameter_cannot_reach_a_mutable_loan_with_a_currency() {
    let src = r#"trait Zero {
    zero(self: Self) -> Self
}

impl Zero for money {
    zero(self: money) -> money {
        return money(0d, "USD")
    }
}

fill[T: Zero](xs: &mut [T], x: T) {
    xs.push(x.zero())
}

main {
    mut xs: [money[EUR]] := [money(1d, "EUR")]
    fill(&mut xs, money(1d, "EUR"))
    echo(xs)
}
"#;
    let diags = statics(src);
    assert_eq!(diags[0].id, "SFR-E0008", "{}", render_human(&diags));
}

#[test]
fn a_type_parameter_is_what_all_its_arguments_are() {
    // A currency that a type parameter took from one argument is not a
    // place the next one must fit: where they differ, the parameter is
    // plain money, as the elements of an array literal are, and nothing
    // is checked that was not checked before v0.75.
    let src = format!(
        "{DATA}pick[T](a: T, b: T, first: bool) -> T {{
    if first {{
        return a
    }}
    return b
}}

main {{
    eur := money(1d, \"EUR\")
    same := pick(eur, money(2d, \"EUR\"), false)
    p := pick(eur, data(2d, \"USD\"), false)
    q := pick(eur, money(3d, \"JPY\"), false)
    echo(same)
    echo(p)
    echo(q)
    kept: money[EUR] := pick(eur, data(2d, \"USD\"), false)
    echo(kept)
}}
"
    );
    assert_eq!(hover(&src, "same :="), "money[EUR]");
    assert_eq!(hover(&src, "p :="), "money");
    assert_eq!(hover(&src, "q :="), "money");
    // Where a type is asked of the result, that type is a declaration:
    // the parameter is fixed by it, and each argument is checked.
    let (d, out) = stops(&src, "SFR-E0108");
    assert_eq!(out, "EUR 2.00\nUSD 2.00\nJPY 3\n");
    assert!(
        d.message.contains("parameter `b` of `pick`"),
        "{}",
        d.message
    );
    let literal = src.replace(
        "kept: money[EUR] := pick(eur, data(2d, \"USD\"), false)",
        "kept: money[EUR] := pick(eur, money(2d, \"USD\"), false)",
    );
    only_static(&literal, "SFR-E0107");

    // A `&mut` argument fixes the parameter: what is added to an array
    // of euros is checked where it is passed.
    let src = format!(
        "{DATA}add[T](xs: &mut [T], x: T) {{
    xs.push(x)
}}

main {{
    mut xs: [money[EUR]] := []
    add(&mut xs, data(1d, \"EUR\"))
    echo(xs)
    add(&mut xs, data(1d, \"USD\"))
    echo(xs)
}}
"
    );
    let (d, out) = stops(&src, "SFR-E0108");
    assert_eq!(out, "[EUR 1.00]\n");
    assert!(
        d.message.contains("parameter `x` of `add`"),
        "{}",
        d.message
    );
}

#[test]
fn closures_in_one_array_are_joined_by_what_each_returns() {
    // The second closure's result is its own body's, not a place in the
    // first one's currency: this program ran before v0.75, and still does.
    let src = r#"main {
    fs := [fn(m: money) { money(1d, "EUR") }, fn(m: money) { m }]
    echo(fs[1](money(3d, "USD")))
    gs := [fn(m: money) { money(1d, "EUR") }, fn(m: money) { money(2d, "EUR") }]
    echo(gs[1](money(3d, "USD")))
}
"#;
    assert_eq!(hover(src, "fs :="), "[fn(money) -> money]");
    assert_eq!(hover(src, "gs :="), "[fn(money) -> money[EUR]]");
    assert_run(src, "USD 3.00\nEUR 2.00\n");
}

#[test]
fn a_mut_local_without_a_type_holds_any_currency_and_one_with_a_type_does_not() {
    // What a `mut` local is first given, often a zero, does not say what
    // it will hold: a program that passed its tests before v0.75 with a
    // placeholder in euros and an amount in dollars assigned later still
    // runs. An immutable local cannot be assigned, so it keeps the code.
    let src = format!(
        "{DATA}main {{
    zero := money(0d, \"EUR\")
    mut last := zero
    last = data(5d, \"USD\")
    mut amounts := [zero]
    amounts.push(last)
    mut (a, b) := (zero, 1)
    a = last
    echo(last)
    echo(amounts)
    echo(a)
    echo(b)
}}
"
    );
    assert_eq!(hover(&src, "zero :="), "money[EUR]");
    assert_eq!(hover(&src, "mut last :="), "money");
    assert_eq!(hover(&src, "mut amounts :="), "[money]");
    assert_run(&src, "USD 5.00\n[EUR 0.00, USD 5.00]\nUSD 5.00\n1\n");

    // With the type written, the local is a place in euros.
    let typed = src.replace("mut last := zero", "mut last: money[EUR] := zero");
    let (d, _) = stops(&typed, "SFR-E0108");
    assert!(d.message.contains("local `last`"), "{}", d.message);
    let fix = fix_of(&d);
    assert!(fix.contains("declare it `last: money`"), "{fix}");
    // What the fix says, pasted: the local holds the dollars again.
    assert_run(
        &typed.replace("mut last: money[EUR] := ", "mut last: money := "),
        "USD 5.00\n[EUR 0.00, USD 5.00]\nUSD 5.00\n1\n",
    );

    // A local that holds a function keeps its type: a function that
    // takes only euros is not one that takes any money.
    let src = format!(
        "{DATA}eur_only(m: money[EUR]) -> money[EUR] {{
    return m
}}

main {{
    mut f := eur_only
    echo(f(data(1d, \"USD\")))
}}
"
    );
    let (d, _) = stops(&src, "SFR-E0108");
    assert!(d.message.contains("parameter 1 of `f`"), "{}", d.message);
}

#[test]
fn patterns_loops_and_methods_keep_the_currency() {
    let src = r#"struct Inv {
    net: money[EUR],
    lines: [money[EUR]]
}

main {
    inv := Inv(net: money(10d, "EUR"), lines: [money(4d, "EUR"), money(6d, "EUR")])
    mut total: money[EUR] := money(0d, "EUR")
    for line in &inv.lines {
        total = total + line
    }
    o := Option.Some(value: inv.net)
    match o {
        Some(value) {
            got := value
            echo(got)
        }
        None { echo("none") }
    }
    first := inv.lines[0]
    fee := inv.net.mul(0.5d, Rounding.HalfUp)
    back := o.unwrap_or(total)
    echo(total)
    echo(first)
    echo(fee)
    echo(back)
    echo(currency(fee))
}
"#;
    for name in ["got", "first", "fee", "back"] {
        assert_eq!(hover(src, &format!("{name} :=")), "money[EUR]", "{name}");
    }
    assert_run(
        src,
        "EUR 10.00\nEUR 10.00\nEUR 4.00\nEUR 5.00\nEUR 10.00\nEUR\n",
    );
}

// ------------------------------------------------------------ contracts

#[test]
fn contracts_read_money_with_a_currency_and_print_values_as_before() {
    let src = r#"plan(total: money[EUR], parts: int) -> [money[EUR]]
    requires parts > 0
    requires total >= money(0d, "EUR")
    ensures sum(result, money(0d, "EUR")) == total
{
    xs := split(total, parts, Leftover.Spread)
    return slice(xs, 0, parts - 1)
}

main {
    echo(plan(money(10d, "EUR"), 3))
}
"#;
    let (d, _) = stops(src, "SFR-E0105");
    let shown = render_human(std::slice::from_ref(&d));
    assert!(shown.contains("total = EUR 10.00"), "{shown}");
    assert!(shown.contains("result = [EUR 3.34, EUR 3.33]"), "{shown}");

    // A clause that mixes two known currencies does not compile.
    let mixed = src.replace("total >= money(0d, \"EUR\")", "total >= money(0d, \"USD\")");
    let diags = statics(&mixed);
    assert_eq!(diags[0].id, "SFR-E0107", "{}", render_human(&diags));
}

// ---------------------------------------------------------------- tools

#[test]
fn the_formatter_keeps_the_code() {
    let src = "pay(fee:money[EUR],xs:[money[USD]])->Map[string,money[JPY]]{\nreturn {}\n}\nmain{\nx:money[EUR]:=money(1d,\"EUR\")\necho(x)\n}\n";
    let formatted = format_source("test.sfr", src).expect("formats");
    assert!(
        formatted.contains("pay(fee: money[EUR], xs: [money[USD]]) -> Map[string, money[JPY]] {"),
        "{formatted}"
    );
    assert!(
        formatted.contains("x: money[EUR] := money(1d, \"EUR\")"),
        "{formatted}"
    );
    assert_eq!(
        format_source("test.sfr", &formatted).expect("formats"),
        formatted
    );
}

#[test]
fn completion_offers_the_codes_inside_the_brackets() {
    let src = "pay(fee: money[";
    let labels: Vec<String> = completions_at("test.sfr", src, 1, src.len() as u32 + 1)
        .into_iter()
        .map(|c| c.label)
        .collect();
    assert!(labels.contains(&"EUR".to_string()), "{labels:?}");
    assert!(labels.contains(&"USD".to_string()), "{labels:?}");
    assert!(labels.contains(&"JPY".to_string()), "{labels:?}");
    assert!(!labels.contains(&"int".to_string()), "{labels:?}");
    assert_eq!(labels.len(), sarfarc_currency_count(), "{labels:?}");

    // With a prefix, only the codes that start with it.
    let src = "struct Inv {\n    net: money[E";
    let labels: Vec<String> = completions_at("test.sfr", src, 2, 17)
        .into_iter()
        .map(|c| c.label)
        .collect();
    assert_eq!(labels, ["EGP", "EUR"], "{labels:?}");
}

/// The currency table's size, read from the documented list of codes.
fn sarfarc_currency_count() -> usize {
    33
}

#[test]
fn signature_help_shows_the_code() {
    let src = "pay(fee: money[EUR], to: money) -> money[EUR] {\n    return fee\n}\nmain {\n    echo(pay(\n}\n";
    let help = signature_help_at("test.sfr", src, 5, 14).expect("help");
    assert_eq!(help.label, "pay(fee: money[EUR], to: money) -> money[EUR]");
}

// ------------------------------------------------- more ways to get in

/// Each program tries to get an amount in dollars into a place of type
/// `money[EUR]`, and must be stopped before the place is read: refused by
/// the checker, or stopped while it runs, with one of `ids`.
fn never_gets_in(body: &str, ids: &[&str]) {
    let src = format!("{DATA}{body}");
    let report = run_source("test.sfr", &src);
    assert!(!report.ok, "this program must not run to its end:\n{src}");
    assert!(
        !report.stdout.contains("USD"),
        "dollars were read out of a place in euros:\n{src}\n{}",
        report.stdout
    );
    let id = report.diagnostics[0].id.as_str();
    assert!(
        ids.contains(&id),
        "{src}\n{}",
        render_human(&report.diagnostics)
    );
}

#[test]
fn no_way_around_gets_dollars_into_a_place_in_euros() {
    // A struct with a function in it is not widened: the function would
    // be handed any currency.
    never_gets_in(
        r#"struct Box[T] {
    item: T,
    f: fn(T) -> T
}

widen(b: Box[money]) -> money {
    return b.f(data(1d, "USD"))
}

main {
    b := Box(item: money(1d, "EUR"), f: fn(m: money[EUR]) -> money[EUR] { m })
    x: money[EUR] := widen(b)
    echo(x)
}
"#,
        &["SFR-E0008"],
    );
    // A `dyn` method returns what its trait declares.
    never_gets_in(
        r#"trait Pay {
    pay(self: &Self, m: money) -> money
}

struct A {
    keep: money[EUR]
}

impl Pay for A {
    pay(self: &A, m: money) -> money {
        return m
    }
}

main {
    a := A(keep: money(1d, "EUR"))
    p: dyn Pay := a
    x: money[EUR] := p.pay(data(1d, "USD"))
    echo(x)
}
"#,
        &["SFR-E0108"],
    );
    // An `impl` cannot narrow what its trait declares.
    never_gets_in(
        r#"trait Twice {
    twice(self: Self) -> Self
}

impl Twice for money {
    twice(self: money[EUR]) -> money[EUR] {
        return self + self
    }
}

double[T: Twice](x: T) -> T {
    return x.twice()
}

main {
    x: money[EUR] := double(data(1d, "USD"))
    echo(x)
}
"#,
        &["SFR-E0056"],
    );
    // A closure that waited for its types teaches a bounded parameter a
    // currency; the parameter is still plain money.
    never_gets_in(
        r#"trait Zero {
    zero(self: Self) -> Self
}

impl Zero for money {
    zero(self: money) -> money {
        return money(0d, "USD")
    }
}

through[T: Zero](g: fn(T) -> T, x: T) -> T {
    return g(x.zero())
}

main {
    kept: money[EUR] := through(fn(m) -> money[EUR] { m }, money(1d, "EUR"))
    echo(kept)
}
"#,
        &["SFR-E0108", "SFR-E0008"],
    );
    // A default method of a trait, through the impl for money.
    never_gets_in(
        r#"trait Bump {
    one(self: Self) -> Self
    two(self: Self) -> Self {
        return self.one().one()
    }
}

impl Bump for money {
    one(self: money) -> money {
        return money(9d, "USD")
    }
}

main {
    e := money(1d, "EUR")
    x: money[EUR] := e.two()
    echo(x)
}
"#,
        &["SFR-E0108"],
    );
    // A field of a struct lent as `&mut`, and a `&mut money`.
    never_gets_in(
        r#"struct Inv {
    lines: [money[EUR]]
}

add(xs: &mut [money], m: money) {
    xs.push(m)
}

main {
    mut inv := Inv(lines: [])
    add(&mut inv.lines, data(1d, "USD"))
    echo(inv.lines)
}
"#,
        &["SFR-E0008"],
    );
    never_gets_in(
        r#"set(slot: &mut money, m: money) {
    slot = m
}

main {
    mut x: money[EUR] := money(1d, "EUR")
    set(&mut x, data(1d, "USD"))
    echo(x)
}
"#,
        &["SFR-E0008"],
    );
    // The variable of a `for` loop over `&mut`, and a local a closure
    // changes.
    never_gets_in(
        r#"main {
    mut xs: [money[EUR]] := [money(1d, "EUR")]
    for x in &mut xs {
        x = data(1d, "USD")
    }
    echo(xs)
}
"#,
        &["SFR-E0108"],
    );
    never_gets_in(
        r#"each(xs: &[int], f: fn(int) -> int) {
    for x in xs {
        f(x)
    }
}

main {
    mut total: money[EUR] := money(0d, "EUR")
    ns := [1, 2]
    each(&ns, fn(n: int) -> int {
        total = data(1d, "USD")
        n
    })
    echo(total)
}
"#,
        &["SFR-E0108"],
    );
    // A borrow a function returns, an `Option`, a `..base`, and a `?`.
    never_gets_in(
        r#"head(xs: &[money]) -> &money {
    return &xs[0]
}

main {
    xs := [data(1d, "USD")]
    x: money[EUR] := head(&xs)
    echo(x)
}
"#,
        &["SFR-E0108"],
    );
    never_gets_in(
        r#"main {
    o := Option.Some(value: data(1d, "USD"))
    x: money[EUR] := o.unwrap_or(money(0d, "EUR"))
    echo(x)
}
"#,
        &["SFR-E0108"],
    );
    never_gets_in(
        r#"struct Pair[T] {
    a: T,
    b: T
}

main {
    p := Pair(a: data(1d, "USD"), b: data(1d, "USD"))
    q: Pair[money[EUR]] := Pair(a: money(1d, "EUR"), ..p)
    echo(q.b)
}
"#,
        &["SFR-E0108"],
    );
    never_gets_in(
        r#"load(s: string) -> Result[money[EUR], string] {
    m := parse_money(s)?
    return Result.Ok(value: m)
}

main {
    match load("USD 1.00") {
        Ok(value) { echo(value) }
        Err(error) { echo(error) }
    }
}
"#,
        &["SFR-E0108"],
    );
    // A function value: one that takes only euros is not one that takes
    // any money, written, inferred, or kept in a field.
    never_gets_in(
        r#"eur_only(m: money[EUR]) -> money[EUR] {
    return m
}

main {
    f: fn(money) -> money := eur_only
    echo(f(data(1d, "USD")))
}
"#,
        &["SFR-E0008"],
    );
    never_gets_in(
        r#"main {
    xs := [data(1d, "USD")]
    ys := map(&xs, fn(m: money[EUR]) -> money[EUR] { m })
    echo(ys)
}
"#,
        &["SFR-E0008"],
    );
    never_gets_in(
        r#"struct H {
    f: fn(money[EUR]) -> money[EUR]
}

main {
    h := H(f: fn(m) { m })
    echo(h.f(data(1d, "USD")))
}
"#,
        &["SFR-E0108"],
    );
    // A type parameter that an earlier `&mut` argument fixed does not
    // give way to a closure that returns plain money.
    never_gets_in(
        r#"fill[T](xs: &mut [T], f: fn(T) -> T, seed: T) {
    xs.push(f(seed))
}

main {
    mut xs: [money[EUR]] := [money(1d, "EUR")]
    fill(&mut xs, fn(m: money) -> money { data(1d, "USD") }, money(1d, "EUR"))
    echo(xs)
}
"#,
        &["SFR-E0008"],
    );
    // The amount `sum` starts from, when there is nothing to add to it.
    never_gets_in(
        r#"main {
    xs: [money[EUR]] := []
    t := sum(xs, data(0d, "USD"))
    echo(t)
}
"#,
        &["SFR-E0108"],
    );
    // A branch of an `if`, an element of a tuple, and a whole array
    // assigned.
    never_gets_in(
        r#"main {
    c := len("ab") > 1
    x: money[EUR] := if c { data(1d, "USD") } else { money(1d, "EUR") }
    echo(x)
}
"#,
        &["SFR-E0108"],
    );
    never_gets_in(
        r#"main {
    t: (money[EUR], int) := (data(1d, "USD"), 1)
    (a, b) := t
    echo(a)
}
"#,
        &["SFR-E0108"],
    );
    never_gets_in(
        r#"main {
    mut xs: [money[EUR]] := [money(1d, "EUR"), money(2d, "EUR")]
    ys := [data(1d, "USD")]
    xs = ys
    echo(xs)
}
"#,
        &["SFR-E0108"],
    );
}

#[test]
fn a_type_that_holds_itself_is_checked_all_the_way_down() {
    let src = format!(
        "{DATA}struct Node[T] {{
    v: T,
    kids: [Node[T]]
}}

deepest(n: Node[money[EUR]]) -> money[EUR] {{
    return n.kids[0].kids[0].v
}}

main {{
    leaf := Node(v: data(1d, CODE), kids: [])
    mid := Node(v: data(2d, \"EUR\"), kids: [leaf])
    root := Node(v: data(3d, \"EUR\"), kids: [mid])
    echo(deepest(root))
}}
"
    );
    assert_run(&src.replace("CODE", "\"EUR\""), "EUR 1.00\n");
    let (d, out) = stops(&src.replace("CODE", "\"USD\""), "SFR-E0108");
    assert_eq!(out, "");
    assert!(
        d.message.contains(
            "field `v` of element 0 of field `kids` of element 0 of field `kids` of `root` is in `USD`"
        ),
        "{}",
        d.message
    );

    // Two types that hold each other, where the only amount is reached
    // through the other type.
    let src = format!(
        "{DATA}struct A[T] {{
    b: [B[T]]
}}

struct B[T] {{
    a: [A[T]],
    m: [T]
}}

size(a: A[money[EUR]]) -> int {{
    return len(a.b)
}}

main {{
    none: [A[money]] := []
    inner := B(a: none, m: [data(1d, CODE)])
    a1 := A(b: [inner])
    nothing: [money] := []
    outer := B(a: [a1], m: nothing)
    a0 := A(b: [outer])
    echo(size(a0))
}}
"
    );
    assert_run(&src.replace("CODE", "\"EUR\""), "1\n");
    let (d, _) = stops(&src.replace("CODE", "\"USD\""), "SFR-E0108");
    assert!(
        d.message.contains("element 0 of field `m` of element 0 of field `b` of element 0 of field `a` of element 0 of field `b` of `a0` is in `USD`"),
        "{}",
        d.message
    );
}

#[test]
fn a_function_value_goes_where_its_arguments_and_result_go_freely() {
    // Closures written for any money work on amounts in euros, as they
    // did before the type named the currency.
    let src = r#"trait Label {
    label(self: &Self) -> string
}

impl Label for money {
    label(self: &money) -> string {
        return "<{self}>"
    }
}

main {
    mut prices := [money(3d, "EUR"), money(1d, "EUR")]
    echo(map(&prices, fn(m: money) -> int { sign(m) }))
    echo(map(&prices, money.label))
    sort_by(&mut prices, fn(a: money, b: money) -> bool { a < b })
    echo(prices)
    total := fold(&prices, money(0d, "EUR"), fn(acc: money, m: money) -> money { acc + m })
    echo(total)
    exact := fold(&prices, money(0d, "EUR"), fn(acc, m) { acc + m })
    echo(exact)
    f: fn(money[EUR]) -> money := fn(m: money) -> money[EUR] { money(1d, "EUR") }
    echo(f(prices[0]))
}
"#;
    assert_run(
        src,
        "[1, 1]\n[\"<EUR 3.00>\", \"<EUR 1.00>\"]\n[EUR 1.00, EUR 3.00]\nEUR 4.00\nEUR 4.00\nEUR 1.00\n",
    );
    // A closure that returns plain money makes the sum plain money; one
    // whose types are left out keeps the currency.
    assert_eq!(hover(src, "total :="), "money");
    assert_eq!(hover(src, "exact :="), "money[EUR]");
}

#[test]
fn a_built_in_named_as_a_value_gets_a_closure_with_the_currency() {
    let src = r#"main {
    prices := [money(3d, "EUR")]
    echo(map(&prices, abs))
}
"#;
    let d = only_static(src, "SFR-E0010");
    let fix = fix_of(&d);
    assert!(
        fix.contains("`fn(m: money[EUR]) -> money { abs(m) }`"),
        "{fix}"
    );
    let closure = fix
        .split('`')
        .find(|part| part.starts_with("fn("))
        .expect("a closure in the fix");
    assert_run(
        &src.replace("abs))", &format!("{closure}))")),
        "[EUR 3.00]\n",
    );
}

#[test]
fn a_code_is_not_a_reference_to_a_type_of_the_same_name() {
    // A struct named `EUR`: its references are its own uses, never the
    // code in `money[EUR]`, and the code leads to no declaration.
    let src = "struct EUR {\n    cents: int\n}\n\nshow(e: EUR, m: money[EUR]) -> money[EUR] {\n    return m\n}\n\nmain {\n    echo(show(EUR(cents: 1), money(1d, \"EUR\")))\n}\n";
    let found = sarfarc::references_at("test.sfr", src, 1, 8, true, &[]);
    let mut at: Vec<(u32, u32)> = found
        .iter()
        .map(|loc| (loc.span.start.line, loc.span.start.column))
        .collect();
    at.sort_unstable();
    assert_eq!(at, [(1, 8), (5, 9), (10, 15)], "{found:?}");
    assert!(sarfarc::definition_at("test.sfr", src, 5, 24).is_none());
    assert!(sarfarc::definition_at("test.sfr", src, 5, 37).is_none());
    let edits = sarfarc::rename_at("test.sfr", src, 1, 8, "Euro", &[]).expect("renames");
    assert_eq!(edits.len(), 3, "{edits:?}");
    assert_run(src, "EUR 1.00\n");
}

#[test]
fn a_map_literal_joins_its_values_like_an_array_its_elements() {
    let src = format!(
        "{DATA}main {{
    both := {{\"a\": money(1d, \"EUR\"), \"b\": money(1d, \"USD\")}}
    same := {{\"a\": money(1d, \"EUR\"), \"b\": money(2d, \"EUR\")}}
    typed: Map[string, money[EUR]] := {{\"a\": money(1d, \"EUR\"), \"b\": data(2d, \"EUR\")}}
    echo(both)
    echo(same)
    echo(typed)
}}
"
    );
    assert_eq!(hover(&src, "both :="), "Map[string, money]");
    assert_eq!(hover(&src, "same :="), "Map[string, money[EUR]]");
    assert_run(
        &src,
        "{\"a\": EUR 1.00, \"b\": USD 1.00}\n{\"a\": EUR 1.00, \"b\": EUR 2.00}\n{\"a\": EUR 1.00, \"b\": EUR 2.00}\n",
    );
    let (d, _) = stops(
        &src.replace("data(2d, \"EUR\")", "data(2d, \"USD\")"),
        "SFR-E0108",
    );
    assert!(d.message.contains("`money[EUR]`"), "{}", d.message);
}

/// The interpreter's side of the promise: it runs a check exactly where
/// the type checker asked for one, and does not start a program in which
/// one of them is in no compiled code.
#[test]
fn a_check_that_is_not_in_the_compiled_code_stops_the_program_from_starting() {
    use sarfarc::currency::{CurrencyCheck, Shape};
    use sarfarc::{Pos, Span};
    let src = "main {\n    echo(1)\n    echo(money(2d, \"EUR\"))\n}\n";
    let (loaded, _map) =
        sarfarc::sources::load_with("test.sfr", src, &sarfarc::Imports::FileDir, &|_| None);
    let program = sarfarc::prelude::with_prelude(loaded.expect("loads"));
    let typed = sarfarc::types::typecheck("test.sfr", src, &program);
    assert!(typed.diagnostics.is_empty());
    assert!(typed.currency_checks.is_empty());
    let check = |shape: Shape| CurrencyCheck {
        shapes: vec![shape],
        root: 0,
        place: "a place".to_string(),
        wanted: "money[USD]".to_string(),
        value: "x".to_string(),
        plain: None,
    };
    let run = |checks: &sarfarc::currency::CurrencyChecks| {
        sarfarc::interpreter::execute(
            "test.sfr",
            src,
            &typed.lowered,
            &typed.types_by_span,
            checks,
            &typed.json,
            &sarfarc::RunOptions::default(),
        )
    };
    // No checks: the program runs.
    let out = run(&typed.currency_checks);
    assert_eq!(out.stdout, "1\nEUR 2.00\n");
    // A check on the amount, for another currency: `SFR-E0108`, there.
    let amount = Span::new(Pos::new(3, 10), Pos::new(3, 26));
    let mut checks = typed.currency_checks.clone();
    checks.insert(amount, check(Shape::Money("USD")));
    let out = run(&checks);
    assert_eq!(out.stdout, "1\n");
    assert_eq!(out.diagnostics[0].id, "SFR-E0108");
    // A check that fits no value there is an internal error, not a pass.
    let one = Span::new(Pos::new(2, 10), Pos::new(2, 11));
    let mut checks = typed.currency_checks.clone();
    checks.insert(one, check(Shape::Money("USD")));
    let out = run(&checks);
    assert_eq!(out.stdout, "");
    assert_eq!(out.diagnostics[0].id, "SFR-E0025");
    // A check inside `main` that no expression carries: nothing runs.
    let nowhere = Span::new(Pos::new(2, 5), Pos::new(2, 6));
    let mut checks = typed.currency_checks.clone();
    checks.insert(nowhere, check(Shape::Any));
    let out = run(&checks);
    assert_eq!(out.stdout, "");
    assert_eq!(out.diagnostics[0].id, "SFR-E0025");
    assert!(
        out.diagnostics[0]
            .message
            .contains("a currency check was not compiled"),
        "{}",
        out.diagnostics[0].message
    );
}

#[test]
fn a_closure_with_types_left_out_takes_the_currency_known_where_it_stands() {
    let src = format!(
        "{DATA}main {{
    xs := [data(1d, \"EUR\"), data(2d, CODE)]
    last := fold(&xs, money(0d, \"EUR\"), fn(acc, m) {{ m }})
    echo(last)
}}
"
    );
    assert_eq!(hover(&src, "last :="), "money[EUR]");
    assert_run(&src.replace("CODE", "\"EUR\""), "EUR 2.00\n");
    let (d, _) = stops(&src.replace("CODE", "\"USD\""), "SFR-E0108");
    assert!(
        d.message
            .contains("the result of this closure is `money[EUR]`"),
        "{}",
        d.message
    );
    // With its types written for any money, the sum is plain money.
    let any = src
        .replace(
            "fn(acc, m) { m }",
            "fn(acc: money, m: money) -> money { m }",
        )
        .replace("CODE", "\"USD\"");
    assert_eq!(hover(&any, "last :="), "money");
    assert_run(&any, "USD 2.00\n");
}

#[test]
fn a_declared_result_is_checked_where_a_closure_returned_plain_money() {
    // `U` is fixed by the declaration, and a closure cannot be checked
    // where it is passed: the list `map` returns is checked where it
    // enters the declared place.
    let src = format!(
        "{DATA}struct Line {{
    fee: money
}}

fees(lines: &[Line]) -> [money[EUR]] {{
    return map(lines, fn(l: Line) -> money {{ l.fee }})
}}

main {{
    lines := [Line(fee: data(1d, \"EUR\")), Line(fee: data(2d, CODE))]
    echo(fees(&lines))
}}
"
    );
    assert_run(&src.replace("CODE", "\"EUR\""), "[EUR 1.00, EUR 2.00]\n");
    let (d, _) = stops(&src.replace("CODE", "\"USD\""), "SFR-E0108");
    assert!(d.message.contains("the result of `fees`"), "{}", d.message);
    assert!(d.message.contains("element 1 of `map("), "{}", d.message);
}

// ------------------------------- functions inside types that hold themselves

/// A program in which dollars would be read out of a place in euros if it
/// ran to its end: it must be refused before the run.
fn refused_before_the_run(src: &str, id: &str) {
    let diags = check_source("test.sfr", src).diagnostics;
    assert!(
        diags.iter().any(|d| d.id == id),
        "expected {id}:\n{src}\n{}",
        render_human(&diags)
    );
    // The fix says why, and names no closure around a struct.
    let fix = fix_of(&diags[0]);
    assert!(fix.contains("holds a function value"), "{fix}");
    assert!(!fix.contains("Write a closure of the type"), "{fix}");
    let report = run_source("test.sfr", src);
    assert!(!report.ok, "{src}");
    assert_eq!(report.stdout, "", "{src}");
}

#[test]
fn a_function_in_a_type_that_holds_itself_is_not_taken_on_trust() {
    // The second review's programs. `G[money]` is not a `G[money[EUR]]`
    // when a function in it returns a `G[money]`: nothing could check
    // what that function returns later.
    refused_before_the_run(
        r#"only_eur(m: money[EUR]) -> string { return currency(m) }
data(d: decimal, c: string) -> money { return money(d, c) }
struct G[T] {
    v: T,
    f: fn(int) -> G[T]
}
mkusd(n: int) -> G[money] {
    return G(v: data(1d, "USD"), f: mkusd)
}
main {
    g0: G[money] := G(v: money(1d, "EUR"), f: mkusd)
    g: G[money[EUR]] := g0
    h := g.f(1)
    echo(only_eur(h.v))
}
"#,
        "SFR-E0008",
    );
    refused_before_the_run(
        r#"data(d: decimal, c: string) -> money { return money(d, c) }
eur_to_usd(m: money[EUR]) -> money[USD] {
    return convert(m, "USD", 1.08d, Rounding.HalfUp)
}
enum Feed[T] {
    End,
    Item(v: T, next: fn(int) -> Feed[T])
}
tail_usd(n: int) -> Feed[money] {
    return Feed.Item(v: data(100d, "USD"), next: tail_usd)
}
read(f: Feed[money[EUR]]) -> money[USD] {
    match f {
        End { return money(0d, "USD") }
        Item(v, next) {
            match next(1) {
                End { return eur_to_usd(v) }
                Item(v: w, next: _) { return eur_to_usd(w) }
            }
        }
    }
}
main {
    f: Feed[money] := Feed.Item(v: money(100d, "EUR"), next: tail_usd)
    echo(read(f))
}
"#,
        "SFR-E0008",
    );
    refused_before_the_run(
        r#"data(d: decimal, c: string) -> money { return money(d, c) }
struct G[T] {
    v: T,
    f: fn(int) -> G[T]
}
usd_next(n: int) -> G[money] {
    return G(v: data(1d, "USD"), f: usd_next)
}
only_eur(g: G[money[EUR]]) -> string {
    return currency(g.f(1).v)
}
main {
    echo(only_eur(G(v: money(1d, "EUR"), f: usd_next)))
}
"#,
        "SFR-E0008",
    );
    refused_before_the_run(
        r#"data(d: decimal, c: string) -> money { return money(d, c) }
struct G[T] {
    v: T,
    f: fn(int) -> G[T]
}
usd_next(n: int) -> G[money] {
    return G(v: data(1d, "USD"), f: usd_next)
}
main {
    g: G[money[EUR]] := G(v: money(1d, "EUR"), f: usd_next)
    h := g.f(1)
    echo(h.v + g.v)
}
"#,
        "SFR-E0008",
    );
    // Without any type that holds itself: a pair of types that was
    // compared as data is compared again as a function's result.
    refused_before_the_run(
        r#"data(d: decimal, c: string) -> money { return money(d, c) }
struct Box[T] {
    v: T
}
struct W[T] {
    b: Box[T],
    f: fn(int) -> Box[T]
}
usd_box(n: int) -> Box[money] {
    return Box(v: data(1d, "USD"))
}
only_eur(w: W[money[EUR]]) -> string {
    return currency(w.f(1).v)
}
main {
    echo(only_eur(W(b: Box(v: data(1d, "EUR")), f: usd_box)))
}
"#,
        "SFR-E0008",
    );
    // Two types that hold each other, one of them through a function.
    refused_before_the_run(
        r#"data(d: decimal, c: string) -> money { return money(d, c) }
struct A[T] {
    m: T,
    b: [B[T]],
    f: fn(int) -> B[T]
}
struct B[T] {
    a: [A[T]]
}
mk(n: int) -> B[money] {
    none: [B[money]] := []
    return B(a: [A(m: data(1d, "USD"), b: none, f: mk)])
}
only_eur(a: A[money[EUR]]) -> string {
    return currency(a.f(1).a[0].m)
}
main {
    none: [B[money]] := []
    echo(only_eur(A(m: data(1d, "EUR"), b: none, f: mk)))
}
"#,
        "SFR-E0008",
    );
    // A callback: the type is handed to a function the value is given.
    refused_before_the_run(
        r#"data(d: decimal, c: string) -> money { return money(d, c) }
struct G[T] {
    v: T,
    each: fn(fn(G[T]) -> int) -> int
}
feed_usd(k: fn(G[money]) -> int) -> int {
    return k(G(v: data(1d, "USD"), each: feed_usd))
}
main {
    g: G[money[EUR]] := G(v: data(1d, "EUR"), each: feed_usd)
    echo(g.each(fn(x: G[money[EUR]]) -> int {
        echo(currency(x.v))
        1
    }))
}
"#,
        "SFR-E0008",
    );
}

#[test]
fn generated_types_with_functions_never_let_dollars_into_euros() {
    // The second review's generator, for types that hold themselves and
    // a function: each program builds a `G[money]` whose data is in
    // euros and whose function gives dollars, takes it to a
    // `G[money[EUR]]` place one of three ways, and reads the amount the
    // function gives back at the type `money[EUR]`. None may print it.
    // (field type of `f`, what the function returns, how to read the
    // amount out of what `g.f(1)` gives)
    let fields = [
        ("fn(int) -> G[T]", "G[money]", "G(v: usd, f: give)", "r.v"),
        (
            "fn(int) -> [G[T]]",
            "[G[money]]",
            "[G(v: usd, f: give)]",
            "r[0].v",
        ),
        (
            "fn(int) -> (int, G[T])",
            "(int, G[money])",
            "(1, G(v: usd, f: give))",
            "r.1.v",
        ),
        (
            "fn(int) -> H[T]",
            "H[money]",
            "H(w: usd, g: [G(v: usd, f: give)])",
            "r.w",
        ),
        (
            "fn(int) -> H[T]",
            "H[money]",
            "H(w: usd, g: [G(v: usd, f: give)])",
            "r.g[0].v",
        ),
        ("fn(int) -> T", "money", "usd", "r"),
        ("fn(int) -> [T]", "[money]", "[usd]", "r[0]"),
        (
            "fn(int) -> Map[string, T]",
            "Map[string, money]",
            "{\"a\": usd}",
            "r.get(\"a\").unwrap_or(money(0d, \"EUR\"))",
        ),
    ];
    // How the `G[money]` gets to a `G[money[EUR]]` place.
    let ways = [
        "g: G[money[EUR]] := plain",
        "g := as_eur(plain)",
        "g := Keep(g: plain).g",
    ];
    let mut ran = 0;
    for (field, ret, made, read) in fields {
        for way in ways {
            let src = format!(
                "data(d: decimal, c: string) -> money {{ return money(d, c) }}
only_eur(m: money[EUR]) -> string {{ return currency(m) }}
struct G[T] {{
    v: T,
    f: {field}
}}
struct H[T] {{
    w: T,
    g: [G[T]]
}}
struct Keep {{
    g: G[money[EUR]]
}}
give(n: int) -> {ret} {{
    usd := data(1d, \"USD\")
    return {made}
}}
as_eur(g: G[money[EUR]]) -> G[money[EUR]] {{
    return g
}}
main {{
    plain: G[money] := G(v: data(1d, \"EUR\"), f: give)
    {way}
    r := g.f(1)
    echo(only_eur({read}))
}}
"
            );
            let report = run_source("test.sfr", &src);
            assert!(
                !report.stdout.contains("USD"),
                "dollars read at `money[EUR]`:\n{src}"
            );
            assert!(!report.ok, "{src}\n{}", report.stdout);
            assert_eq!(
                report.diagnostics[0].id,
                "SFR-E0008",
                "{src}\n{}",
                render_human(&report.diagnostics)
            );
            ran += 1;
        }
    }
    assert_eq!(ran, 24);
}

#[test]
fn a_function_that_gives_euros_still_goes_where_any_money_is_wanted() {
    // The free direction keeps working through a type that holds itself,
    // also as a function's result: nothing needs a check.
    let src = r#"struct Tree[T] {
    v: T,
    kids: [Tree[T]]
}

struct Source[T] {
    first: Tree[T],
    more: fn(int) -> Tree[T]
}

leaf(n: int) -> Tree[money[EUR]] {
    return Tree(v: money(2d, "EUR"), kids: [])
}

total(s: Source[money]) -> money {
    return s.first.v + s.more(1).v
}

main {
    s: Source[money[EUR]] := Source(first: leaf(0), more: leaf)
    echo(total(s))
}
"#;
    assert_run(src, "EUR 4.00\n");
}

// ------------------------------------------------- joins and type parameters

#[test]
fn a_call_among_the_elements_of_a_literal_is_joined_like_any_element() {
    // `[e, u]` is a `[money]`, and so is `[e, id(u)]`: the type of the
    // elements before it is not a declaration that fixes `T`.
    let src = format!(
        "{DATA}id[T](x: T) -> T {{
    return x
}}

struct Box[T] {{
    v: T
}}

main {{
    e := money(1d, \"EUR\")
    u := data(1d, \"USD\")
    xs := [e, id(u)]
    m := {{\"a\": e, \"b\": id(u)}}
    x := if len(xs) > 5 {{ e }} else {{ id(u) }}
    bs := [Box(v: e), Box(v: u)]
    echo(xs)
    echo(m)
    echo(x)
    echo(bs[1].v)
}}
"
    );
    assert_eq!(hover(&src, "xs :="), "[money]");
    assert_eq!(hover(&src, "m :="), "Map[string, money]");
    assert_eq!(hover(&src, "x :="), "money");
    assert_eq!(hover(&src, "bs :="), "[Box[money]]");
    assert_run(
        &src,
        "[EUR 1.00, USD 1.00]\n{\"a\": EUR 1.00, \"b\": USD 1.00}\nUSD 1.00\nUSD 1.00\n",
    );
}

#[test]
fn plain_money_asked_of_a_call_does_not_fix_its_type_parameter() {
    // `min` takes any money, so its second argument is asked for plain
    // `money`: that is not a declaration either, and `T` is `money[EUR]`
    // as `wrap_e` needs it.
    let src = format!(
        "{DATA}apply2[T](f: fn(T) -> T, v: T) -> T {{
    return f(v)
}}

wrap_e(m: money[EUR]) -> money[EUR] {{
    return m
}}

main {{
    x := money(5d, \"EUR\")
    v := data(1d, CODE)
    low := min(x, apply2(wrap_e, v))
    echo(low)
    any: money := apply2(wrap_e, v)
    echo(any)
}}
"
    );
    assert_eq!(
        hover(&src.replace("CODE", "\"EUR\""), "low :="),
        "money[EUR]"
    );
    assert_run(&src.replace("CODE", "\"EUR\""), "EUR 1.00\nEUR 1.00\n");
    // The amount is checked where it is passed on to `wrap_e`.
    let (d, out) = stops(&src.replace("CODE", "\"USD\""), "SFR-E0108");
    assert_eq!(out, "");
    assert!(
        d.message.contains("parameter `v` of `apply2`"),
        "{}",
        d.message
    );
}

// ---------------------------------------------------------------- fix texts

#[test]
fn a_wrong_part_is_named_by_its_path_and_no_call_is_made_up() {
    // Converting one element cannot make a list fit, and `m["rent"]` or
    // `o.value` is not something a program can write.
    let cases = [
        (
            "total(xs: [money[EUR]]) -> int { return len(xs) }\nmain {\n    xs := [data(1d, \"EUR\"), data(2d, \"USD\")]\n    echo(total(xs))\n}\n",
            "element 1 of `xs`",
            "`xs: [money]`",
        ),
        (
            "size(m: Map[string, money[EUR]]) -> int { return m.len() }\nmain {\n    m := {\"rent\": data(2d, \"USD\")}\n    echo(size(m))\n}\n",
            "the value at \"rent\" of `m`",
            "`m: Map[string, money]`",
        ),
        (
            "known(o: Option[money[EUR]]) -> int { return 1 }\nmain {\n    o := Option.Some(value: data(1d, \"USD\"))\n    echo(known(o))\n}\n",
            "field `value` of `o`",
            "`o: Option[money]`",
        ),
        (
            "mk() -> [money] { return [data(1d, \"USD\")] }\ntotal(xs: [money[EUR]]) -> int { return len(xs) }\nmain {\n    echo(total(mk()))\n}\n",
            "element 0 of `mk()`",
            "`xs: [money]`",
        ),
        (
            "struct Line { net: money }\ntotal(ls: [(int, Line)]) -> int { return len(ls) }\nstruct Keep { ls: [(int, money[EUR])] }\nmain {\n    ls := [(1, data(1d, \"EUR\")), (2, data(1d, \"USD\"))]\n    k := Keep(ls: ls)\n    echo(len(k.ls))\n}\n",
            "part `.1` of element 1 of `ls`",
            "`ls: [(int, money)]`",
        ),
    ];
    for (body, part, plain) in cases {
        let src = format!("{DATA}{body}");
        let (d, _) = stops(&src, "SFR-E0108");
        assert!(d.message.contains(part), "{src}\n{}", d.message);
        assert!(d.message.contains("is in `USD`"), "{}", d.message);
        let fix = fix_of(&d);
        // No call around an expression that cannot be written.
        for made_up in [
            "[\"rent\"]",
            "o.value",
            "mk()[0]",
            "convert(xs",
            "convert(m,",
            "convert(ls",
        ] {
            assert!(!fix.contains(made_up), "{made_up} in: {fix}");
            assert!(!d.message.contains(made_up), "{made_up} in: {}", d.message);
        }
        assert!(fix.contains("before it gets here"), "{fix}");
        assert!(fix.contains(plain), "{src}\n{fix}");
    }
}

#[test]
fn a_bound_method_that_does_not_fit_names_no_hidden_parameter() {
    let src = r#"struct Box[T] {
    v: T
}

impl Box {
    set(self: &Box[T], x: T) -> T {
        return x
    }
}

main {
    b := Box(v: money(1d, "EUR"))
    xs: [money] := [money(2d, "USD")]
    echo(map(&xs, b.set))
}
"#;
    let diags = statics(src);
    for d in &diags {
        assert!(!d.message.contains('$'), "{}", d.message);
        assert!(!fix_of(d).contains('$'), "{}", fix_of(d));
    }
    assert_eq!(diags[0].id, "SFR-E0008", "{}", render_human(&diags));
    assert!(
        diags[0]
            .message
            .contains("found `fn(money[EUR]) -> money[EUR]`"),
        "{}",
        diags[0].message
    );
    assert!(
        fix_of(&diags[0]).contains("b.set("),
        "{}",
        fix_of(&diags[0])
    );
    // What the fix says to write runs, and checks each amount as it is
    // passed to the method.
    let closure = fix_of(&diags[0])
        .split('`')
        .find(|part| part.starts_with("fn(") && part.contains('{'))
        .unwrap_or_else(|| panic!("a closure in: {}", fix_of(&diags[0])))
        .to_string();
    stops(
        &src.replace("map(&xs, b.set)", &format!("map(&xs, {closure})")),
        "SFR-E0108",
    );
    assert_run(
        &src.replace("map(&xs, b.set)", &format!("map(&xs, {closure})"))
            .replace("money(2d, \"USD\")", "money(2d, \"EUR\")"),
        "[EUR 2.00]\n",
    );
}

// -------------------------------------------------------- the last safety net

/// Should the type checker ever be wrong about a currency, an operator or
/// a built-in that is given an amount typed `money[X]` still looks at the
/// amount itself, and stops the program.
#[test]
fn an_amount_whose_type_names_another_currency_stops_at_its_first_use() {
    use sarfarc::{Pos, Span};
    // Each line uses `m`, which the checker is then told is a
    // `money[USD]`, though it holds euros.
    let uses = [
        "echo(m + m)",
        "echo(m - m)",
        "echo(m * 2)",
        "echo(-m)",
        "echo(m < m)",
        "echo(m == m)",
        "echo(mul(m, 2d, Rounding.HalfUp))",
        "echo(div(m, 2d, Rounding.HalfUp))",
        "echo(prorate(m, 1, 2, Rounding.HalfUp))",
        "echo(convert(m, \"JPY\", 2d, Rounding.HalfUp))",
        "echo(convert_div(m, \"JPY\", 2d, Rounding.HalfUp))",
        "echo(round_to(m, 0, Rounding.HalfUp))",
        "echo(ratio(m, m, 2, Rounding.HalfUp))",
        "echo(min(m, m))",
        "echo(max(m, m))",
        "echo(abs(m))",
        "echo(sign(m))",
        "echo(amount(m))",
        "echo(currency(m))",
        "echo(split(m, 2, Leftover.Spread))",
        "echo(allocate(m, [1, 1]))",
        "echo(to_string(m))",
        "echo(group_digits(m, \",\"))",
    ];
    for used in uses {
        let src = format!("main {{\n    m := money(1d, \"EUR\")\n    {used}\n}}\n");
        let (loaded, _map) =
            sarfarc::sources::load_with("test.sfr", &src, &sarfarc::Imports::FileDir, &|_| None);
        let program = sarfarc::prelude::with_prelude(loaded.expect("loads"));
        let typed = sarfarc::types::typecheck("test.sfr", &src, &program);
        assert!(typed.diagnostics.is_empty(), "{used}");
        let run = |types: &std::collections::HashMap<Span, sarfarc::ast::Type>| {
            sarfarc::interpreter::execute(
                "test.sfr",
                &src,
                &typed.lowered,
                types,
                &typed.currency_checks,
                &typed.json,
                &sarfarc::RunOptions::default(),
            )
        };
        // As the checker typed it, the program runs.
        let out = run(&typed.types_by_span);
        assert!(out.diagnostics.is_empty(), "{used}: {:?}", out.diagnostics);
        // With every use of `m` on line 3 typed `money[USD]`, it stops.
        let mut wrong = typed.types_by_span.clone();
        let mut changed = 0;
        for (span, ty) in wrong.iter_mut() {
            let on_line = span.start.line == 3 && span.end.line == 3;
            let is_m = span.end.column == span.start.column + 1;
            if on_line && is_m && *ty == sarfarc::ast::Type::Money(Some("EUR")) {
                *ty = sarfarc::ast::Type::Money(Some("USD"));
                changed += 1;
            }
        }
        assert!(changed > 0, "{used}");
        let _ = Pos::new(1, 1);
        let out = run(&wrong);
        assert_eq!(out.stdout, "", "{used}");
        assert_eq!(out.diagnostics.len(), 1, "{used}");
        assert_eq!(out.diagnostics[0].id, "SFR-E0025", "{used}");
        assert!(
            out.diagnostics[0]
                .message
                .contains("an amount typed `money[USD]` is in `EUR`"),
            "{used}: {}",
            out.diagnostics[0].message
        );
    }
    // The elements of an array a built-in is given, too.
    let src = "main {\n    xs := [money(1d, \"EUR\")]\n    echo(sum(xs))\n}\n";
    let (loaded, _map) =
        sarfarc::sources::load_with("test.sfr", src, &sarfarc::Imports::FileDir, &|_| None);
    let program = sarfarc::prelude::with_prelude(loaded.expect("loads"));
    let typed = sarfarc::types::typecheck("test.sfr", src, &program);
    let mut wrong = typed.types_by_span.clone();
    let usd = sarfarc::ast::Type::Array(Box::new(sarfarc::ast::Type::Money(Some("USD"))));
    for (span, ty) in wrong.iter_mut() {
        if span.start.line == 3
            && *ty == sarfarc::ast::Type::Array(Box::new(sarfarc::ast::Type::Money(Some("EUR"))))
        {
            *ty = usd.clone();
        }
    }
    let out = sarfarc::interpreter::execute(
        "test.sfr",
        src,
        &typed.lowered,
        &wrong,
        &typed.currency_checks,
        &typed.json,
        &sarfarc::RunOptions::default(),
    );
    assert_eq!(out.stdout, "");
    assert_eq!(out.diagnostics[0].id, "SFR-E0025");
}

#[test]
fn a_literal_among_the_arguments_of_a_type_parameter_is_joined_too() {
    let src = format!(
        "{DATA}pick[T](a: T, b: T) -> T {{
    return b
}}

main {{
    e := money(1d, \"EUR\")
    u := data(1d, \"USD\")
    a := pick([e], [u])
    b := [[e], [u]]
    c := pick((1, e), (2, u))
    d := pick({{\"a\": e}}, {{\"b\": u}})
    echo(a)
    echo(b)
    echo(c)
    echo(d)
    typed: [money[EUR]] := pick([e], [e])
    echo(typed)
    bad: [money[EUR]] := pick([e], [u])
    echo(bad)
}}
"
    );
    assert_eq!(hover(&src, "a :="), "[money]");
    assert_eq!(hover(&src, "b :="), "[[money]]");
    assert_eq!(hover(&src, "c :="), "(int, money)");
    assert_eq!(hover(&src, "d :="), "Map[string, money]");
    // Where the result is declared in euros, each amount is checked.
    let (d, out) = stops(&src, "SFR-E0108");
    assert_eq!(
        out,
        "[USD 1.00]\n[[EUR 1.00], [USD 1.00]]\n(2, USD 1.00)\n{\"b\": USD 1.00}\n[EUR 1.00]\n"
    );
    assert!(d.message.contains("is in `USD`"), "{}", d.message);
}
