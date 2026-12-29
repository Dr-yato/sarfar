//! v0.93: loops that work with `decimal`, `money`, days, structs, enums, texts, and
//! maps, in registers and in place (`src/interpreter/flat`, `reads`, `append`). A
//! program must not show it. As in `registers.rs`, each here turns often enough to
//! be compiled and runs four ways, and what it prints, where it stops, and its
//! steps are written down as v0.91 gave them. `scripts/fuzz_business.py` looks for
//! more.

use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

use sarfarc::{
    render_human, run_source_with, AuditOptions, AuditTo, Report, RunOptions, DEFAULT_AUDIT_BYTES,
    DEFAULT_AUDIT_RECORDS,
};

fn run(src: &str, max_steps: Option<u64>, max_memory: Option<u64>, audited: bool) -> Report {
    let options = RunOptions {
        max_steps,
        max_memory,
        audit: audited.then_some(AuditOptions {
            to: AuditTo::Report,
            max_records: DEFAULT_AUDIT_RECORDS,
            max_bytes: DEFAULT_AUDIT_BYTES,
        }),
        ..RunOptions::default()
    };
    run_source_with("p.sfr", src, &options)
}

/// The steps and the memory peak that the audit log ends with.
fn end(report: &Report) -> (u64, u64) {
    let end = serde_json::to_value(report.audit.last().unwrap()).unwrap();
    let number = |name: &str| end[name].as_u64().unwrap();
    (number("steps"), number("memory_peak"))
}

/// The run of `src`, which is the same whatever is counted. `steps`: those of
/// a run with an audit log alone, and those under limits, where what a value
/// holds costs steps too.
#[track_caller]
fn whatever_counts(src: &str, steps: (u64, u64)) -> Report {
    let free = run(src, None, None, false);
    for (max_steps, max_memory, audited) in [
        (Some(100_000_000), None, false),
        (None, Some(1 << 30), false),
        (None, None, true),
        (Some(100_000_000), Some(1 << 30), true),
    ] {
        let counted = run(src, max_steps, max_memory, audited);
        assert_eq!(free.stdout, counted.stdout);
        assert_eq!(
            render_human(&free.diagnostics),
            render_human(&counted.diagnostics)
        );
        if audited {
            let steps = if max_steps.is_some() {
                steps.1
            } else {
                steps.0
            };
            assert_eq!(end(&counted).0, steps, "steps");
        }
    }
    free
}

#[track_caller]
fn prints(src: &str, stdout: &str, steps: (u64, u64)) {
    let report = whatever_counts(src, steps);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, stdout);
}

fn place(report: &Report) -> (&str, u32, u32) {
    report.diagnostics.first().map_or(("", 0, 0), |diag| {
        let start = diag.span.start;
        (&diag.id, start.line, start.column)
    })
}

/// Prints `stdout`, then stops with that error, at that line and column.
#[track_caller]
fn stops(src: &str, stdout: &str, at: (&str, u32, u32), steps: (u64, u64)) {
    let report = whatever_counts(src, steps);
    assert_eq!(report.stdout, stdout);
    assert_eq!(report.diagnostics.len(), 1, "{report:?}");
    assert_eq!(place(&report), at);
}

/// Stopped at each of these steps, the program is where v0.91 was: `expected`
/// is a hash of the error, its line and column, and how much was printed.
#[track_caller]
fn at_each_step(src: &str, steps: RangeInclusive<u64>, expected: u64) {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut add = |number: u64| hash = (hash ^ number).wrapping_mul(0x100_0000_01b3);
    for limit in steps {
        let report = run(src, Some(limit), None, false);
        let (id, line, column) = place(&report);
        add(id.trim_start_matches("SFR-E").parse().unwrap_or(0));
        add(u64::from(line));
        add(u64::from(column));
        add(report.stdout.len() as u64);
    }
    assert_eq!(hash, expected, "{hash:#x}");
}

/// The peak of `src`, and after how many steps it stops under each limit: as
/// v0.91 did, or, where the estimate is above the count, a little before.
#[track_caller]
fn under_memory_limits(src: &str, peak: u64, limits: &[(u64, u64)]) {
    let largest = end(&run(src, None, None, true)).1;
    assert!(largest <= peak && largest >= peak - (peak / 8).max(1024));
    for &(limit, steps) in limits {
        let report = run(src, None, Some(limit), true);
        assert_eq!(place(&report).0, "SFR-E0109", "limit {limit}");
        let stopped = end(&report).0;
        assert!(
            stopped <= steps && steps - stopped < 20,
            "limit {limit}: after {stopped} steps, not {steps}"
        );
    }
}

/// A `decimal` fits in a register up to 2^58 units of its last place: past that,
/// the ops go on, and it comes back.
#[test]
fn decimals_past_a_register_and_back() {
    let src = r#"main {
    mut d := 288230376151711700d
    mut e := -0.288230376151711700d
    for i in 0..120 {
        d = d + 1d
        if i % 50 == 49 {
            d = d - 45d
        }
        e = e - 0.000000000000000001d
        if d > 288230376151711743d || d == 288230376151711743d {
            echo("{i} {d} {e}")
        }
    }
    echo("{d} {e}")
}
"#;
    prints(src, "42 288230376151711743 -0.288230376151711743\n43 288230376151711744 -0.288230376151711744\n44 288230376151711745 -0.288230376151711745\n45 288230376151711746 -0.288230376151711746\n46 288230376151711747 -0.288230376151711747\n47 288230376151711748 -0.288230376151711748\n48 288230376151711749 -0.288230376151711749\n87 288230376151711743 -0.288230376151711788\n88 288230376151711744 -0.288230376151711789\n89 288230376151711745 -0.288230376151711790\n90 288230376151711746 -0.288230376151711791\n91 288230376151711747 -0.288230376151711792\n92 288230376151711748 -0.288230376151711793\n93 288230376151711749 -0.288230376151711794\n94 288230376151711750 -0.288230376151711795\n95 288230376151711751 -0.288230376151711796\n96 288230376151711752 -0.288230376151711797\n97 288230376151711753 -0.288230376151711798\n98 288230376151711754 -0.288230376151711799\n288230376151711730 -0.288230376151711820\n", (3668, 3668));
}

/// The same for an amount, up to 2^57 of its minor unit.
#[test]
fn amounts_past_a_register_and_back() {
    let src = r#"main {
    mut m := money(1441151880758558.20d, "EUR")
    cent := money(0.01d, "EUR")
    mut low := -m
    for i in 0..120 {
        m = m + cent
        low = low - cent * 2
        if i % 40 == 39 {
            echo("{i} {m} {low} {m + low} {m > money(1441151880758558.71d, "EUR")}")
            m = m - cent * 30
        }
    }
    echo("{m} {low} {m * 100}")
}
"#;
    prints(src, "39 EUR 1441151880758558.60 EUR -1441151880758559.00 EUR -0.40 false\n79 EUR 1441151880758558.70 EUR -1441151880758559.80 EUR -1.10 false\n119 EUR 1441151880758558.80 EUR -1441151880758560.60 EUR -1.80 true\nEUR 1441151880758558.50 EUR -1441151880758560.60 EUR 144115188075855850.00\n", (2932, 2932));
}

/// An amount says its currency itself, so one in another is found wherever it
/// comes from.
#[test]
fn another_currency_after_many_turns() {
    let src = r#"rest(m: money, i: int) -> money {
    if i == 90 {
        return money(1d, "USD")
    }
    return m
}
main {
    mut sum := money(0d, "EUR")
    part: money := money(1.10d, "EUR")
    for i in 0..100 {
        sum = sum + rest(part, i)
        if i % 30 == 0 {
            echo(sum)
        }
    }
}
"#;
    stops(
        src,
        "EUR 1.10\nEUR 34.10\nEUR 67.10\n",
        ("SFR-E0070", 11, 15),
        (2210, 2210),
    );
}

#[test]
fn a_comparison_of_two_currencies() {
    let src = r#"main {
    mut most: money := money(0d, "EUR")
    all := [money(3d, "EUR"), money(4d, "EUR"), money(5d, "USD")]
    for i in 0..200 {
        m := all[if i == 150 { 2 } else { i % 2 }]
        if m > most {
            most = m
            echo(most)
        }
    }
}
"#;
    stops(
        src,
        "EUR 3.00\nEUR 4.00\n",
        ("SFR-E0070", 6, 12),
        (3056, 3509),
    );
}

#[test]
fn a_decimal_that_overflows_after_many_turns() {
    let src = r#"main {
    mut d := 1.5d
    for i in 0..200 {
        d = d * 3d
        if i % 25 == 0 {
            echo(d)
        }
    }
}
"#;
    stops(src, "4.5\n3812798742493.5\n3230540944613336649466120.5\n2737200544710109691038577966784875881.5\n", ("SFR-E0020", 4, 13), (1108, 1108));
}

#[test]
fn a_product_with_too_many_places() {
    let src = r#"main {
    mut d := 1.1d
    for i in 0..100 {
        d = if i < 60 { round_to(d * 1.1d, 4) } else { d * 1.001d }
        if i % 20 == 0 {
            echo(d)
        }
    }
}
"#;
    stops(
        src,
        "1.2100\n8.1409\n54.7683\n335.2929580\n",
        ("SFR-E0100", 4, 56),
        (1515, 1515),
    );
}

/// Each rule, of halves and of what is just beside them, on both sides of zero.
#[test]
fn every_rounding_of_ties() {
    let src = r#"main {
    modes := [Rounding.HalfUp, Rounding.HalfEven, Rounding.Up, Rounding.Down, Rounding.Ceiling, Rounding.Floor, Rounding.HalfDown]
    for mode in &modes {
        mut a := 0d
        mut b := money(0d, "EUR")
        mut text := ""
        for i in -25..25 {
            d := to_decimal(i) * 0.005d
            r := round_to(d, 2, mode)
            m := mul(money(1d, "EUR"), d, mode)
            q := div(to_decimal(i), 8d, 2, mode)
            p := prorate(money(0.35d, "EUR"), i, 70, mode)
            h := div(money(0.05d, "EUR") * i, 2d, mode)
            a = a * 1d + r - q
            b = b + m - p + h + money(mul(d, 1.01d, 2, mode), "EUR")
            if i > 0 && i < 6 {
                text = text + "{r} {m} {q} {p} {h};"
            }
        }
        echo("{mode} {a} {b} {text}")
    }
}
"#;
    prints(src, "Rounding.HalfUp 3.00 EUR -0.76 0.01 EUR 0.01 0.13 EUR 0.01 EUR 0.03;0.01 EUR 0.01 0.25 EUR 0.01 EUR 0.05;0.02 EUR 0.02 0.38 EUR 0.02 EUR 0.08;0.02 EUR 0.02 0.50 EUR 0.02 EUR 0.10;0.03 EUR 0.03 0.63 EUR 0.03 EUR 0.13;\nRounding.HalfEven 3.00 EUR -0.75 0.00 EUR 0.00 0.12 EUR 0.00 EUR 0.02;0.01 EUR 0.01 0.25 EUR 0.01 EUR 0.05;0.02 EUR 0.02 0.38 EUR 0.02 EUR 0.08;0.02 EUR 0.02 0.50 EUR 0.02 EUR 0.10;0.02 EUR 0.02 0.62 EUR 0.02 EUR 0.12;\nRounding.Up 3.00 EUR -0.76 0.01 EUR 0.01 0.13 EUR 0.01 EUR 0.03;0.01 EUR 0.01 0.25 EUR 0.01 EUR 0.05;0.02 EUR 0.02 0.38 EUR 0.02 EUR 0.08;0.02 EUR 0.02 0.50 EUR 0.02 EUR 0.10;0.03 EUR 0.03 0.63 EUR 0.03 EUR 0.13;\nRounding.Down 3.00 EUR -0.74 0.00 EUR 0.00 0.12 EUR 0.00 EUR 0.02;0.01 EUR 0.01 0.25 EUR 0.01 EUR 0.05;0.01 EUR 0.01 0.37 EUR 0.01 EUR 0.07;0.02 EUR 0.02 0.50 EUR 0.02 EUR 0.10;0.02 EUR 0.02 0.62 EUR 0.02 EUR 0.12;\nRounding.Ceiling 3.00 EUR -0.38 0.01 EUR 0.01 0.13 EUR 0.01 EUR 0.03;0.01 EUR 0.01 0.25 EUR 0.01 EUR 0.05;0.02 EUR 0.02 0.38 EUR 0.02 EUR 0.08;0.02 EUR 0.02 0.50 EUR 0.02 EUR 0.10;0.03 EUR 0.03 0.63 EUR 0.03 EUR 0.13;\nRounding.Floor 3.00 EUR -1.12 0.00 EUR 0.00 0.12 EUR 0.00 EUR 0.02;0.01 EUR 0.01 0.25 EUR 0.01 EUR 0.05;0.01 EUR 0.01 0.37 EUR 0.01 EUR 0.07;0.02 EUR 0.02 0.50 EUR 0.02 EUR 0.10;0.02 EUR 0.02 0.62 EUR 0.02 EUR 0.12;\nRounding.HalfDown 3.00 EUR -0.75 0.00 EUR 0.00 0.12 EUR 0.00 EUR 0.02;0.01 EUR 0.01 0.25 EUR 0.01 EUR 0.05;0.01 EUR 0.01 0.37 EUR 0.01 EUR 0.07;0.02 EUR 0.02 0.50 EUR 0.02 EUR 0.10;0.02 EUR 0.02 0.62 EUR 0.02 EUR 0.12;\n", (34971, 34978));
}

#[test]
fn days_and_differences() {
    let src = r#"main {
    mut due := date(2023, 12, 28)
    mut sum := 0
    for i in 0..400 {
        next := add_days(due, i % 5)
        if month(next) != month(due) && day(next) < 4 {
            sum = sum + days_between(due, next) * weekday(next)
        }
        if next > date(2025, 2, 27) && year(next) == 2025 && day(next) == 28 {
            echo("{i} {next} {sum}")
        }
        due = next
    }
    echo("{due} {sum}")
}
"#;
    prints(src, "228 2025-03-28 182\n319 2025-09-28 229\n320 2025-09-28 229\n334 2025-10-28 235\n335 2025-10-28 235\n351 2025-11-28 238\n366 2025-12-28 247\n2026-03-07 289\n", (14695, 14695));
}

#[test]
fn a_day_past_the_last_one() {
    let src = r#"main {
    mut due := date(9998, 1, 1)
    for i in 0..100 {
        due = add_days(due, 10)
        if i % 30 == 0 {
            echo(due)
        }
    }
}
"#;
    stops(
        src,
        "9998-01-11\n9998-11-07\n9999-09-03\n",
        ("SFR-E0103", 4, 15),
        (1036, 1036),
    );
}

/// What is read before the call is what it was then, though the call changes the
/// variable.
#[test]
fn an_operand_that_a_call_changes() {
    let src = r#"struct Tin {
    left: int,
    price: money[EUR]
}
take(tin: &mut Tin, by: int) -> int {
    tin.left = tin.left - by
    tin.price = tin.price + money(0.01d, "EUR")
    return tin.left
}
bump(n: &mut int, by: int) -> int {
    n = (n + by) % 1000
    return n
}
main {
    mut tin := Tin(left: 500, price: money(1d, "EUR"))
    mut n := 5
    mut sum := 0
    mut worth := money(0d, "EUR")
    for i in 0..150 {
        sum = (sum + n - bump(&mut n, 3) + n) % 9973
        sum = (sum + tin.left * take(&mut tin, i % 4) - tin.left) % 9973
        worth = tin.price - (if take(&mut tin, 1) > 100 { worth } else { money(3d, "EUR") })
        if tin.left < 50 {
            tin.left = 500
        }
    }
    echo("{sum} {n} {tin} {worth}")
}
"#;
    prints(
        src,
        "2668 455 Tin(left: 127, price: EUR 4.00) EUR 1.50\n",
        (14143, 14145),
    );
}

#[test]
fn fields_through_loans_of_loans() {
    let src = r#"struct Line {
    count: int,
    price: money[EUR],
    note: string
}
struct Order {
    lines: [Line],
    best: Line,
    total: money[EUR]
}
raise(line: &mut Line, by: decimal) {
    line.price = mul(line.price, by, Rounding.HalfUp)
    line.count = line.count % 7 + 1
}
raise_all(lines: &mut [Line], by: decimal) -> int {
    mut n := 0
    for i in 0..len(lines) {
        raise(&mut lines[i], by)
        n = n + lines[i].count
    }
    return n
}
work(order: &mut Order, i: int) -> int {
    n := raise_all(&mut order.lines, if i % 2 == 0 { 1.01d } else { 0.99d })
    raise(&mut order.best, 1.001d)
    order.lines[i % 2].note = "{i % 10}{order.best.note}"
    order.total = order.total + order.lines[i % 2].price * order.lines[i % 2].count
    return n
}
main {
    mut order := Order(lines: [Line(count: 1, price: money(10d, "EUR"), note: "a"), Line(count: 5, price: money(0.99d, "EUR"), note: "")], best: Line(count: 2, price: money(7d, "EUR"), note: "b"), total: money(0d, "EUR"))
    mut n := 0
    for i in 0..130 {
        n = n + work(&mut order, i)
    }
    echo("{n} {order}")
}
"#;
    prints(src, "1038 Order(lines: [Line(count: 5, price: EUR 10.00, note: \"8b\"), Line(count: 2, price: EUR 0.99, note: \"9b\")], best: Line(count: 6, price: EUR 8.30, note: \"b\"), total: EUR 2864.19)\n", (19228, 20282));
    at_each_step(src, 2000..=2130, 0x8a902d04c2b7c646);
}

#[test]
fn rules_with_guards_in_a_loop() {
    let src = r#"enum Rule {
    Percent(rate: decimal, cap: money[EUR]),
    Flat(amount: money[EUR]),
    Named(code: string, weight: int),
    Free
}

fee(rule: Rule, of: money[EUR], code: string) -> money[EUR] {
    return match rule {
        Percent(rate, cap) if mul(of, rate, Rounding.HalfUp) > cap { cap }
        Percent(rate, cap) { mul(of, rate, Rounding.HalfUp) }
        Named(code: name, weight) if name == code { money(to_decimal(weight), "EUR") }
        Flat(amount) { amount }
        else { money(0d, "EUR") }
    }
}
main {
    rules := [Rule.Percent(rate: 0.1d, cap: money(5d, "EUR")), Rule.Flat(amount: money(1.5d, "EUR")), Rule.Named(code: "k3", weight: 4), Rule.Free]
    mut sum := money(0d, "EUR")
    for i in 0..60 {
        for rule in &rules {
            sum = sum + fee(clone(rule), money(to_decimal(i), "EUR"), "k{i % 5}")
        }
    }
    echo(sum)
}
"#;
    prints(src, "EUR 310.50\n", (15259, 18361));
    at_each_step(src, 1500..=1640, 0xb076a62021c1e384);
}

/// The value that is matched is the one from before.
#[test]
fn a_match_on_what_its_arm_changes() {
    let src = r#"enum Rule {
    Percent(rate: decimal, cap: money[EUR]),
    Flat(amount: money[EUR]),
    Named(code: string, weight: int),
    Free
}

main {
    mut rule := Rule.Flat(amount: money(2d, "EUR"))
    mut seen := ""
    mut flats := 0
    for i in 0..90 {
        match rule {
            Flat(amount) {
                rule = Rule.Named(code: "n{i}", weight: i)
                flats = flats + 1
                if amount == money(2d, "EUR") {
                    seen = seen + "f"
                }
            }
            Named(code, weight) if weight % 3 == 0 {
                rule = Rule.Free
                seen = seen + code
            }
            Named(code, weight) {
                rule = Rule.Percent(rate: 0.5d, cap: money(to_decimal(weight), "EUR"))
            }
            Percent(rate, cap) {
                rule = if cap > money(40d, "EUR") { Rule.Free } else { Rule.Flat(amount: cap) }
            }
            Free {
                rule = Rule.Flat(amount: money(2d, "EUR"))
            }
        }
    }
    echo("{seen} {flats} {rule}")
}
"#;
    prints(src, "fn0fn3fn6fn9fn12fn15fn18fn21fn24fn27fn30fn33fn36fn39fn42fn45fn48fn51fn54fn57fn60fn63fn66fn69fn72fn75fn78fn81fn84fn87 30 Rule.Flat(amount: EUR 2.00)\n", (3841, 4232));
}

/// The arms after it look at the value from before.
#[test]
fn a_guard_that_changes_what_is_matched() {
    let src = r#"enum Rule {
    Flat(amount: int),
    Named(code: string),
    Free
}
free(r: &mut Rule) -> bool {
    r = Rule.Free
    return false
}
main {
    mut n := 0
    mut k := 0
    mut s := ""
    for i in 0..100 {
        mut r := if i % 2 == 0 { Rule.Flat(amount: i) } else { Rule.Named(code: "a{i}") }
        match r {
            Flat(amount) if free(&mut r) { n = n + 1 }
            Named(code) if (if i > 3 {
                r = Rule.Flat(amount: 5)
                false } else { true }) { s = s + "x" }
            Flat(amount) { n = n + amount }
            Named(code) { s = s + code }
            Free { k = k + 1 }
        }
    }
    echo("{n} {k} {s}")
}
"#;
    prints(src, "2450 0 xxa5a7a9a11a13a15a17a19a21a23a25a27a29a31a33a35a37a39a41a43a45a47a49a51a53a55a57a59a61a63a65a67a69a71a73a75a77a79a81a83a85a87a89a91a93a95a97a99\n", (6096, 6740));
}

#[test]
fn calls_that_return_early_with_a_question_mark() {
    let src = r#"struct Row {
    id: int,
    amount: decimal
}
read(text: string) -> Result[Row, string] {
    parts := split(text, ":")
    if len(parts) != 2 {
        return Result.Err(error: "parts: {len(parts)}")
    }
    id := parse_int(parts[0])?
    return Result.Ok(value: Row(id: id, amount: parse_decimal(parts[1])?))
}
main {
    mut good := 0
    mut sum := 0.0d
    mut why := ""
    for i in 0..120 {
        text := if i % 7 == 0 { "{i}" } else { if i % 11 == 0 { "x:{i}" } else { "{i}:{i}.5" } }
        match read(text) {
            Ok(row) {
                good = good + row.id
                sum = sum + row.amount
            }
            Err(error) {
                if i > 105 {
                    why = why + error + "|"
                }
            }
        }
    }
    echo("{good} {sum} {why}")
}
"#;
    prints(
        src,
        "5541 5587.5 `x` is not an integer|parts: 1|parts: 1|\n",
        (9263, 10559),
    );
    at_each_step(src, 3000..=3120, 0x79de1c4328ac19c7);
}

/// The frames that the calls have are there for the message.
#[test]
fn an_error_in_a_function_with_a_frame() {
    let src = r#"struct Line {
    count: int,
    parts: [int]
}
per(line: &Line, by: int) -> int {
    return line.count / line.parts[by]
}
two(line: &Line, i: int) -> int {
    return per(line, i % 3) + per(line, (i + 1) % 3)
}
main {
    mut line := Line(count: 60, parts: [2, 3, 4])
    mut sum := 0
    for i in 0..100 {
        sum = sum + two(&line, i)
        if i == 80 {
            echo(sum)
            line.parts[1] = 0
        }
    }
}
"#;
    stops(src, "3510\n", ("SFR-E0019", 6, 12), (3615, 3615));
}

#[test]
fn recursion_over_structs() {
    let src = r#"enum Tree {
    Leaf,
    Node(left: int, right: int, value: money[EUR])
}
worth(trees: &[Tree], at: int, deep: int) -> money[EUR] {
    if deep > 30 {
        return money(0d, "EUR")
    }
    return match trees[at] {
        Leaf { money(0.01d, "EUR") }
        Node(left, right, value) { value + worth(trees, left, deep + 1) - worth(trees, right, deep + 1) }
    }
}
main {
    mut trees: [Tree] := [Tree.Leaf]
    for i in 1..60 {
        push(&mut trees, Tree.Node(left: i / 2, right: i / 3, value: money(to_decimal(i), "EUR")))
    }
    mut sum := money(0d, "EUR")
    for i in 0..60 {
        sum = sum + worth(&trees, i, 0)
    }
    echo(sum)
}
"#;
    prints(src, "EUR 2114.12\n", (91211, 112595));
    at_each_step(src, 9000..=9100, 0x9509dc2924f58254);
}

#[test]
fn accounts_in_a_map() {
    let src = r#"struct Account {
    name: string,
    balance: money[EUR],
    moves: int
}
main {
    zero := Account(name: "", balance: money(0d, "EUR"), moves: 0)
    mut books: Map[string, Account] := {}
    mut sums: Map[string, money[EUR]] := {"k1": money(1d, "EUR")}
    mut old := 0
    for i in 0..140 {
        key := "k{i % 6}"
        before := books.get(key).unwrap_or(clone(zero))
        worth := before.balance
        after := Account(name: key, balance: before.balance + money(0.50d, "EUR") * (i % 3), moves: before.moves + 1)
        match books.insert(clone(key), after) {
            Some(gone) { old = old + gone.moves }
            None { echo("new {key}") }
        }
        sums.insert(clone(key), sums.get(key).unwrap_or(money(0d, "EUR")) + worth)
        if i % 50 == 49 {
            books.remove("k2")
        }
    }
    echo("{old} {books} {sums}")
}
"#;
    prints(src, "new k0\nnew k1\nnew k2\nnew k3\nnew k4\nnew k5\nnew k2\nnew k2\n1390 {\"k0\": Account(name: \"k0\", balance: EUR 0.00, moves: 24), \"k1\": Account(name: \"k1\", balance: EUR 12.00, moves: 24), \"k2\": Account(name: \"k2\", balance: EUR 6.00, moves: 6), \"k3\": Account(name: \"k3\", balance: EUR 0.00, moves: 23), \"k4\": Account(name: \"k4\", balance: EUR 11.50, moves: 23), \"k5\": Account(name: \"k5\", balance: EUR 23.00, moves: 23)} {\"k0\": EUR 0.00, \"k1\": EUR 139.00, \"k2\": EUR 79.00, \"k3\": EUR 0.00, \"k4\": EUR 126.50, \"k5\": EUR 253.00}\n", (15947, 20105));
    at_each_step(src, 4000..=4130, 0x4fca2dcc1182a06b);
    under_memory_limits(
        src,
        14116,
        &[(4940, 42), (8469, 121), (11292, 729), (13692, 15937)],
    );
}

/// A loop lends its element: a copy that is kept is one of its own.
#[test]
fn elements_that_the_body_keeps() {
    let src = r#"struct Item {
    name: string,
    tags: [string]
}
main {
    items := [Item(name: "a", tags: ["x"]), Item(name: "b", tags: ["y", "z"])]
    mut kept: [Item] := []
    mut names := ""
    for i in 0..60 {
        for at, item in &items {
            if len(kept) < 5 {
                push(&mut kept, clone(item))
                kept[len(kept) - 1].name = "{item.name}{i}{at}"
            }
            names = names + item.name + item.tags[len(item.tags) - 1]
            if len(names) > 30 {
                names = "-"
            }
        }
    }
    echo("{names} {kept} {items}")
}
"#;
    prints(src, "-axbzaxbzaxbzaxbzaxbzaxbzaxbz [Item(name: \"a00\", tags: [\"x\"]), Item(name: \"b01\", tags: [\"y\", \"z\"]), Item(name: \"a10\", tags: [\"x\"]), Item(name: \"b11\", tags: [\"y\", \"z\"]), Item(name: \"a20\", tags: [\"x\"])] [Item(name: \"a\", tags: [\"x\"]), Item(name: \"b\", tags: [\"y\", \"z\"])]\n", (3564, 7572));
    under_memory_limits(
        src,
        9049,
        &[(3167, 30), (5429, 43), (7239, 145), (8777, 245)],
    );
}

#[test]
fn texts_added_to_themselves() {
    let src = r#"main {
    mut a := "ab"
    mut b := ""
    mut c := "c"
    for i in 0..100 {
        a = a + a
        if len(a) > 40 {
            a = "é"
        }
        b = b + "{i % 10}" + c + "."
        c = "{c}{len(b) % 7}"
        if len(c) > 9 {
            c = ""
        }
        b = b + ""
        if len(b) > 300 {
            b = c + b + c
            b = slice(b, 3, 20)
        }
    }
    echo("{a} {b} {c}")
}
"#;
    prints(src, "éééééééééééééééééééééééééééééééé 55610c.1c3.2c30.7162.2620.36205.462054.5620544.66205445.762054450.8620544503.9. 2\n", (5520, 5554));
    at_each_step(src, 1800..=1960, 0xd4f9f0ded7f26223);
    under_memory_limits(
        src,
        3476,
        &[(1216, 6), (2085, 15), (2780, 559), (3371, 2381)],
    );
}

/// A function that leaves on the way leaves the text that it was lent as it was.
#[test]
fn texts_added_to_through_a_loan() {
    let src = r#"digit(n: int) -> Result[string, string] {
    if n % 9 == 8 {
        return Result.Err(error: "no {n}")
    }
    return Result.Ok(value: "{n % 9}")
}
add(out: &mut string, n: int) -> Result[int, string] {
    out = out + "<" + digit(n)? + ">"
    return Result.Ok(value: len(out))
}
main {
    mut out := "start"
    mut mine := ""
    mut last := 0
    for i in 0..80 {
        match add(&mut out, i) {
            Ok(n) { last = n }
            Err(e) { mine = mine + e + ";" }
        }
    }
    echo("{out} {mine} {last}")
}
"#;
    prints(src, "start<0><1><2><3><4><5><6><7><0><1><2><3><4><5><6><7><0><1><2><3><4><5><6><7><0><1><2><3><4><5><6><7><0><1><2><3><4><5><6><7><0><1><2><3><4><5><6><7><0><1><2><3><4><5><6><7><0><1><2><3><4><5><6><7><0><1><2><3><4><5><6><7> no 8;no 17;no 26;no 35;no 44;no 53;no 62;no 71; 221\n", (4604, 4772));
    at_each_step(src, 2400..=2500, 0x925496148855e49a);
}

/// The variable is read again before it is assigned.
#[test]
fn a_text_that_is_added_to_and_read() {
    let src = r#"twice(s: string) -> string {
    return s + s
}
main {
    mut s := "x"
    mut n := 0
    for i in 0..80 {
        s = s + twice(clone(s)) + "{i}"
        n = n + len(s)
        s = slice(s, 0, 3)
    }
    echo("{s} {n}")
}
"#;
    prints(src, "xxx 864\n", (2421, 2421));
    under_memory_limits(src, 3369, &[(1179, 6), (2021, 11), (2695, 14), (3267, 14)]);
}

/// What they read of it costs steps, though nothing is copied.
#[test]
fn built_ins_that_read_a_loan() {
    let src = r#"all_of(words: &[string], n: int) -> int {
    return len(join(words, ",")) + n
}
main {
    words := ["a", "bc", repeated("x", 3000)]
    mut n := 0
    for i in 0..50 {
        if contains(&words, "bc") && !contains(&words, "{i}") {
            n = n + len(join(&words, "-")) + all_of(&words, i) + len(&words)
        }
    }
    echo(n)
}
"#;
    prints(src, "301875\n", (2522, 5074));
    at_each_step(src, 500..=640, 0x34f1cf3b53e2d548);
}

/// A `match` reads the variable where it is in a run without limits: what its
/// arms bind is from before they write to it, or move it.
#[test]
fn matches_of_a_variable_that_its_arms_change() {
    let src = r#"enum Rule {
    Flat(amount: int, tags: [string]),
    Named(code: string),
    Nested(rule: [int], word: string),
    Free
}
take(r: Rule) -> int {
    match r {
        Flat(amount, tags) { return amount + len(tags) }
        Named(code) { return len(code) }
        else { return 1 }
    }
}
struct Box { r: Rule, n: int }
by_value(x: Rule, n: int) -> string {
    mut r := x
    mut out := ""
    for i in 0..6 {
        match r {
            Flat(amount, tags) {
                r = Rule.Named(code: "n{amount}{tags}")
                out = out + "{tags}{amount}"
            }
            Named(code) if n > 3 {
                moved := clone(r)
                r = Rule.Nested(rule: [i, n], word: code)
                out = out + code + "{moved}"
            }
            Named(code) { r = Rule.Free
                out = out + code }
            Nested(rule, word) {
                match r {
                    Nested(rule: a, word: b) {
                        r = Rule.Flat(amount: len(a), tags: [b, word])
                        out = out + "{a}{b}{rule}{word}"
                    }
                    else { }
                }
            }
            Free { r = Rule.Flat(amount: i, tags: ["z"]) }
        }
    }
    return out
}
main {
    mut all := 0
    mut text := ""
    mut boxes := [Box(r: Rule.Free, n: 1), Box(r: Rule.Named(code: "zz"), n: 5)]
    for i in 0..120 {
        r := if i % 3 == 0 { Rule.Flat(amount: i, tags: ["a", "b{i}"]) } else { Rule.Named(code: "c{i}") }
        first := clone(r)
        match r {
            Flat(amount, tags) {
                all = all + take(clone(r)) + len(tags) + amount
                text = tags[1]
            }
            Named(code) {
                k := r
                all = all + take(k)
                text = text + code
            }
            else { all = 0 }
        }
        mut b := clone(boxes[i % 2])
        match b {
            Box(r, n) if n > 3 { b.n = n + 1
                boxes[1] = clone(b)
                all = all + take(clone(r)) }
            Box(r, n) { b.r = Rule.Named(code: "q{n}")
                all = all + take(clone(r)) + take(clone(b.r)) }
        }
        if i % 7 == 0 { text = by_value(clone(first), i % 5) }
        if i % 10 == 9 { echo("{all} {text} {b}") }
    }
}
"#;
    prints(src, "89 b9 Box(r: Rule.Named(code: \"zz\"), n: 10)\n237 b18c19 Box(r: Rule.Named(code: \"zz\"), n: 15)\n439 c28[\"z\"]1n1[\"z\"][\"z\"]4c29 Box(r: Rule.Named(code: \"zz\"), n: 20)\n774 b39 Box(r: Rule.Named(code: \"zz\"), n: 25)\n1102 c49Rule.Named(code: \"c49\")[0, 4]c49[0, 4]c49[\"c49\", \"c49\"]2n2[\"c49\", \"c49\"]Rule.Named(code: \"n2[\\\"c49\\\", \\\"c49\\\"]\")[3, 4]n2[\"c49\", \"c49\"][3, 4]n2[\"c49\", \"c49\"][\"n2[\\\"c49\\\", \\\"c49\\\"]\", \"n2[\\\"c49\\\", \\\"c49\\\"]\"]2 Box(r: Rule.Named(code: \"zz\"), n: 30)\n1484 b57c58c59 Box(r: Rule.Named(code: \"zz\"), n: 35)\n2059 b69 Box(r: Rule.Named(code: \"zz\"), n: 40)\n2567 b78c79 Box(r: Rule.Named(code: \"zz\"), n: 45)\n3129 b87c88c89 Box(r: Rule.Named(code: \"zz\"), n: 50)\n3944 b99 Box(r: Rule.Named(code: \"zz\"), n: 55)\n4639 b108c109 Box(r: Rule.Named(code: \"zz\"), n: 60)\n5388 c119Rule.Named(code: \"c119\")[0, 4]c119[0, 4]c119[\"c119\", \"c119\"]2n2[\"c119\", \"c119\"]Rule.Named(code: \"n2[\\\"c119\\\", \\\"c119\\\"]\")[3, 4]n2[\"c119\", \"c119\"][3, 4]n2[\"c119\", \"c119\"][\"n2[\\\"c119\\\", \\\"c119\\\"]\", \"n2[\\\"c119\\\", \\\"c119\\\"]\"]2 Box(r: Rule.Named(code: \"zz\"), n: 65)\n", (23756, 29726));
    at_each_step(src, 8000..=8080, 0x569dae0e24f987c6);
}

/// What is lent is a variable, and not in a register: it has to be there when
/// compiled code calls the closure.
#[test]
fn closures_that_lend_what_they_captured() {
    let src = r#"struct Line {
    price: money[EUR],
    count: int
}
twice(m: &money[EUR]) -> money[EUR] {
    return m + m
}
main {
    base := 10
    least := money(0.5d, "EUR")
    rate := 1.25d
    name := "abc"
    xs := [1, 2, 3, 4, 5]
    lines := [Line(price: money(2d, "EUR"), count: 3), Line(price: money(0.25d, "EUR"), count: 9)]
    mut sum := 0
    mut total: money[EUR] := money(0d, "EUR")
    for i in 0..60 {
        ys := map(&xs, fn(x: int) -> int {
            lent := &base
            x - base + clone(lent)
        })
        by := fn(n: int) -> decimal {
            lent := &rate
            clone(lent) * to_decimal(n + len(name))
        }
        big := filter(&lines, fn(line: Line) -> bool { line.price > twice(&least) })
        total = fold(&lines, total, fn(all: money[EUR], line: Line) -> money[EUR] {
            all + line.price * line.count + twice(&least)
        })
        sum = sum + ys[i % 5] + len(big)
        if by(i) > 75d {
            sum = sum + 1000
        }
    }
    echo("{sum} {total}")
}
"#;
    prints(src, "2240 EUR 615.00\n", (18014, 20294));
    at_each_step(src, 1500..=1700, 0xf613240bf7351ffa);
}

#[test]
fn keys_and_values_of_a_map_in_a_struct() {
    let src = r#"struct Stock {
    counts: Map[string, int],
    name: string
}
sizes(stock: &Stock, n: int) -> int {
    return len(stock.counts.keys()) + n + len(stock.counts.values())
}
main {
    mut stock := Stock(counts: {"a": 1, "b": 2}, name: "x")
    mut n := 0
    for i in 0..60 {
        n = n + len(stock.counts.keys()) + sizes(&stock, i)
        if i % 9 == 0 {
            stock.counts.insert("k{i}", i)
        }
    }
    echo(n)
}
"#;
    prints(src, "2802\n", (2034, 4098));
    at_each_step(src, 900..=1000, 0xf406ee5c2dab8771);
}

#[test]
fn an_invariant_after_many_turns() {
    let src = r#"struct Stock {
    left: int,
    price: money[EUR]
    invariant left >= 0
}
sell(stock: &mut Stock, by: int) {
    stock.left = stock.left - by
}
main {
    mut stock := Stock(left: 500, price: money(1d, "EUR"))
    for i in 0..200 {
        sell(&mut stock, i % 9)
        if i % 40 == 0 {
            echo(stock.left)
        }
    }
}
"#;
    stops(
        src,
        "500\n346\n176\n26\n",
        ("SFR-E0105", 7, 5),
        (3929, 3929),
    );
}

#[test]
fn a_promise_that_is_broken_late() {
    let src = r#"struct Bill {
    net: money[EUR],
    rate: decimal
}
gross(bill: &Bill) -> money[EUR]
    ensures result >= bill.net
{
    if bill.rate < 0d {
        return bill.net - money(0.01d, "EUR")
    }
    return bill.net + mul(bill.net, bill.rate, Rounding.HalfEven)
}
main {
    mut bill := Bill(net: money(10d, "EUR"), rate: 0.5d)
    mut sum := money(0d, "EUR")
    for i in 0..100 {
        sum = sum + gross(&bill)
        bill.rate = bill.rate - 0.01d
        if i % 20 == 0 {
            echo(sum)
        }
    }
}
"#;
    stops(
        src,
        "EUR 15.00\nEUR 294.00\nEUR 533.00\n",
        ("SFR-E0105", 9, 9),
        (2356, 2358),
    );
}

/// The region goes on after them, with the operands from before.
#[test]
fn ops_that_no_region_knows() {
    let src = r#"trait Sized {
    size(self: &Self) -> int
}
struct Box {
    n: int
}
struct Bag {
    items: [int]
}
impl Sized for Box {
    size(self: &Box) -> int {
        return self.n
    }
}
impl Sized for Bag {
    size(self: &Bag) -> int {
        return len(self.items)
    }
}
of(x: &dyn Sized) -> int {
    return x.size()
}
main {
    box := Box(n: 7)
    mut bag := Bag(items: [1])
    mut sum := 0
    for i in 0..90 {
        sum = (sum * 3 + i - of(&box) * (i % 4 + of(&bag))) % 10007
        seen: Set[int] := {i % 3, sum % 5}
        by := fn(n: int) -> int { n * i + sum }
        sum = (sum + len(seen.values()) * by(2)) % 10007
        for k in 0..12 {
            sum = (sum + k) % 10007
        }
        if i % 30 == 0 {
            push(&mut bag.items, i)
        }
    }
    echo("{sum} {bag}")
}
"#;
    prints(src, "9132 Bag(items: [1, 0, 30, 60])\n", (18225, 18827));
    at_each_step(src, 5200..=5330, 0x4e29934cd3854ae3);
}

#[test]
fn variants_as_keys_of_a_decision() {
    let src = r#"enum Status {
    New,
    Open,
    Paid,
    Void
}
next(s: Status, n: int) -> Status {
    return match s {
        New { Status.Open }
        Open if n % 3 == 0 { Status.Paid }
        Open | Paid if n % 5 == 0 { Status.Void }
        Void { Status.New }
        else { s }
    }
}
main {
    mut all := [Status.New, Status.Paid, Status.Void]
    mut counts := [0, 0, 0, 0]
    for i in 0..160 {
        all[i % 3] = next(clone(all[i % 3]), i)
        at := match all[i % 3] {
            New { 0 }
            Open { 1 }
            Paid { 2 }
            Void { 3 }
        }
        counts[at] = counts[at] + 1
        if all[0] == all[1] && all[1] != Status.Void {
            counts[0] = counts[0] + 10
        }
    }
    echo("{all} {counts}")
}
"#;
    prints(
        src,
        "[Status.Paid, Status.Open, Status.New] [401, 73, 26, 30]\n",
        (13657, 13664),
    );
    at_each_step(src, 3300..=3420, 0xee2189534e50dfdf);
}

#[test]
fn an_invoice_run_at_every_step() {
    let src = r#"struct Line {
    item: string,
    price: money[EUR],
    count: int
}
struct Bill {
    lines: [Line],
    paid: bool
}
net(line: &Line) -> money[EUR] {
    full := line.price * line.count
    if line.count > 3 {
        return full - mul(full, 0.05d, Rounding.HalfUp)
    }
    return full
}
total(bill: &Bill) -> money[EUR] {
    mut sum := money(0d, "EUR")
    for line in &bill.lines {
        sum = sum + net(line)
    }
    return sum
}
main {
    mut bills: [Bill] := []
    for i in 0..12 {
        mut lines: [Line] := []
        for j in 0..i % 4 + 1 {
            push(&mut lines, Line(item: "item {j}", price: money(to_decimal(i * 7 + j) / 4d, "EUR"), count: j + 1))
        }
        push(&mut bills, Bill(lines: lines, paid: i % 3 == 0))
    }
    mut open := money(0d, "EUR")
    mut out := ""
    for round in 0..5 {
        for at, bill in &bills {
            if !bill.paid {
                open = open + total(bill)
                out = out + "{at}:{open};"
            }
        }
    }
    echo("{open} {len(out)} {out}")
}
"#;
    prints(src, "EUR 2509.50 550 1:EUR 5.75;2:EUR 28.75;4:EUR 35.75;5:EUR 62.50;7:EUR 187.40;8:EUR 201.40;10:EUR 308.40;11:EUR 501.90;1:EUR 507.65;2:EUR 530.65;4:EUR 537.65;5:EUR 564.40;7:EUR 689.30;8:EUR 703.30;10:EUR 810.30;11:EUR 1003.80;1:EUR 1009.55;2:EUR 1032.55;4:EUR 1039.55;5:EUR 1066.30;7:EUR 1191.20;8:EUR 1205.20;10:EUR 1312.20;11:EUR 1505.70;1:EUR 1511.45;2:EUR 1534.45;4:EUR 1541.45;5:EUR 1568.20;7:EUR 1693.10;8:EUR 1707.10;10:EUR 1814.10;11:EUR 2007.60;1:EUR 2013.35;2:EUR 2036.35;4:EUR 2043.35;5:EUR 2070.10;7:EUR 2195.00;8:EUR 2209.00;10:EUR 2316.00;11:EUR 2509.50;\n", (5460, 7662));
    at_each_step(src, 1500..=1900, 0xc64e1e910842c0ad);
    under_memory_limits(
        src,
        35867,
        &[(12553, 834), (21520, 1165), (28693, 1182), (34790, 1572)],
    );
}

/// Each region and each function is compiled within a budget that is so much for
/// each op of the program: many of them take time and room in proportion.
#[test]
fn very_many_matches_and_functions() {
    let mut src = String::from("enum Rule {\n");
    let names: Vec<String> = (0..60)
        .map(|i| format!("R{i}(a{i}: int, b{i}: money[EUR])"))
        .collect();
    src.push_str(&names.join(",\n"));
    src.push_str("\n}\n");
    for f in 0..40 {
        src.push_str(&format!(
            "f{f}(rule: &Rule, n: int) -> int {{\n    return match rule {{\n"
        ));
        for i in 0..60 {
            src.push_str(&format!(
                "        R{i}(a{i}: x, b{i}: y) if x > n {{ x + n % {} }}\n",
                i + f + 1
            ));
        }
        src.push_str("        else { 1 }\n    }\n}\n");
    }
    src.push_str("main {\n    rules := [");
    let made: Vec<String> = (0..60)
        .map(|i| format!("Rule.R{i}(a{i}: {i}, b{i}: money(1d, \"EUR\"))"))
        .collect();
    src.push_str(&made.join(", "));
    src.push_str("]\n    mut n := 0\n    for i in 0..60 {\n        for rule in &rules {\n");
    for f in 0..40 {
        src.push_str(&format!("            n = (n + f{f}(rule, i)) % 10007\n"));
    }
    src.push_str("        }\n    }\n    echo(n)\n}\n");
    let begun = Instant::now();
    prints(&src, "7432\n", (40_615_591, 56_039_991));
    let took = begun.elapsed();
    assert!(took < Duration::from_secs(60), "{took:?}");
}

/// `to_string` of an operand asks for a place of the text while its argument's
/// place is still there: no run needs less memory than in v0.91.
#[test]
fn a_text_made_near_the_memory_limit() {
    let src = r#"const C0: (int, string) := (3 * 4 + 1, "const")
struct S0 {
    kind: (int, int)
}
impl S0 {
    change(self: &mut S0, long_name_13: money) -> string {
        return to_string((if self.kind.0 <= 12 { 12.345d } else { 2.5d }))
    }
}
main {
    mut i := S0(kind: (3, 7))
    echo(i.change((money(1d, "EUR") * 3)))
}
"#;
    let least = 3401;
    for limit in least - 80..least {
        let report = run(src, None, Some(limit), false);
        assert_eq!(place(&report).0, "SFR-E0109", "limit {limit}");
    }
    assert_eq!(run(src, None, Some(least), false).stdout, "12.345\n");
}

/// An amount that a closure captured is `money` in any currency, whatever its body
/// asks of it in one of its branches: no call looks at it.
#[test]
fn a_captured_amount_in_another_currency() {
    let src = r#"eur(m: money[EUR]) -> decimal {
    return amount(m)
}
main {
    x: money := money(3d, "USD")
    f := fn(n: int) -> decimal { 
        mut t := 0d
        if n > 150 {
            t = t + eur(x)
        }
        return t + amount(x)
    }
    mut t := 0d
    for i in 0..200 {
        t = t + f(i)
    }
    echo("{t} {x}")
}
"#;
    stops(src, "", ("SFR-E0108", 9, 25), (3353, 3353));
}

/// What is known of the currency in a variable goes when it gets a new amount,
/// also where the sum is made in its register at once.
#[test]
fn an_amount_in_another_currency_from_a_sum() {
    let src = r#"eur(m: money[EUR]) -> decimal {
    return amount(m)
}
usd(m: money[USD]) -> decimal {
    return amount(m)
}
main {
    dollars := money(3d, "USD")
    mut x: money := money(1d, "EUR")
    mut y: money := money(1d, "EUR")
    mut t := 0d
    for i in 0..200 {
        if i < 0 {
            t = t + usd(x)
        }
        t = t + eur(x)
        x = y + y
        t = t + eur(x)
        if i == 150 {
            y = dollars
        }
    }
    echo("{t} {x}")
}
"#;
    stops(src, "", ("SFR-E0108", 18, 21), (6093, 6093));
}

/// The same in a run that counts, where ops assign the sum of two variables that
/// are lent.
#[test]
fn an_amount_in_another_currency_that_ops_assign() {
    let src = r#"eur(m: money[EUR]) -> decimal {
    return amount(m)
}
touch(m: &money) -> int {
    return 1
}
main {
    dollars := money(3d, "USD")
    mut x: money := money(1d, "EUR")
    mut a: money := money(1d, "EUR")
    mut b: money := money(1d, "EUR")
    mut t := 0d
    mut n := touch(&a) + touch(&b)
    for i in 0..200 {
        x = a + b
        if i != 151 {
            t = t + eur(x)
        }
        if i == 150 {
            a = dollars
            b = dollars
        }
        if i == 155 {
            a = money(1d, "EUR")
            b = money(1d, "EUR")
        }
    }
    echo("{t} {x}")
}
"#;
    stops(src, "", ("SFR-E0108", 17, 25), (5369, 5369));
}

/// An amount too large for a register goes to a variable at the place of one that
/// is gone, whose long name is no longer there to be counted.
#[test]
fn a_variable_at_the_place_of_another_near_the_memory_limit() {
    let long = "a_very_long_name_of_a_variable_".repeat(8);
    let src = r#"touch(m: &money) -> int { return 1 }
trait T { v(self: &Self) -> int }
struct S { n: int }
impl T for S { v(self: &S) -> int { return self.n } }
main {
    mut p: money := money(5000000000000000d, "EUR")
    mut q: money := money(1d, "EUR")
    d: dyn T := S(n: 1)
    mut n := touch(&p) + touch(&q)
    mut text := ""
    for i in 0..400 {
        if i % 2 == 0 {
            mut LONG := i
            n = n + LONG + d.v()
            LONG = n
        }
        if i % 2 == 1 {
            mut z: money := q
            z = p + q
            text = text + "ab"
            n = n + len(text)
            if z < p { n = 0 }
        }
    }
    echo("{n} {len(text)}")
}
"#
    .replace("LONG", &long);
    prints(&src, "80202 400\n", (14_847, 14_921));
    under_memory_limits(&src, 6007, &[(5220, 1604), (5267, 2492), (5282, 2714)]);
}

/// A struct gets the text that a variable had before the call in its next field
/// changed it: the copy was put off, and no call that takes a frame may pass it.
#[test]
fn a_text_that_a_call_in_the_next_field_changes() {
    let src = r#"struct Noted {
    text: string,
    size: int
}
longer(text: &mut string) -> int {
    text = text + "ab"
    return len(text)
}
main {
    mut text := "x"
    mut seen := 0
    for i in 0..90 {
        noted := Noted(text: text, size: longer(&mut text))
        if len(noted.text) + 2 == noted.size {
            seen = seen + 1
        }
        if noted.size > 40 {
            text = ""
        }
    }
    echo("{seen} {text}")
}
"#;
    prints(src, "90 ababababababab\n", (3461, 3461));
}

/// The value of an `if` is read from a variable that is lent, and does not fit in a
/// register: the code leaves after the end of the inner block, which must not
/// end a second time and take the variables around it along.
#[test]
fn a_value_too_large_for_a_register_at_the_end_of_a_block() {
    let src = r#"larger(d: &mut decimal) -> decimal {
    d = d + 1.25d
    return d
}
total(from: int) -> decimal {
    mut rest := to_decimal(from)
    mut sum := 0d
    for i in 0..100 {
        step := to_decimal(i)
        v := if i == from { 7d } else { rest }
        sum = sum + v + step
        if i == 80 {
            rest = 0.000000000000000003d
        }
        larger(&mut rest)
    }
    return sum
}
main {
    before := "kept"
    echo("{total(3)} {before}")
}
"#;
    prints(src, "9480.750000000000000057 kept\n", (3635, 3635));
}
