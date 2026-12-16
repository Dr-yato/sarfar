//! v0.73: a built-in `date` type. A calendar day of the proleptic Gregorian
//! calendar, years 1 to 9999, copied like an `int`, compared, sorted, used
//! as a map key and a set element, and printed as ISO `2026-12-15`. Every
//! convention that could go two ways is named in the call: `MonthEnd` for
//! `add_months` and `add_years`, `DayCount` for `day_count`. An impossible
//! date stops the program (SFR-E0103), and `+` and `-` on a date name the
//! function to call (SFR-E0104).

use sarfarc::{
    check_source, format_source, render_human, run_source, test_source, type_at, Diagnostic,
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

// ------------------------------------------------- against Python's datetime

/// `data/date-vectors.txt`, written by `scripts/date_vectors.py` from
/// Python's `datetime` and `calendar`: an expression, a tab, and what `echo`
/// prints for it.
const VECTORS: &str = include_str!("data/date-vectors.txt");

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
fn making_and_reading_dates_agrees_with_pythons_datetime() {
    let mut checked = 0;
    for prefix in [
        "date(",
        "year(",
        "month(",
        "day(",
        "weekday(",
        "day_of_year(",
        "days_in_month(",
        "start_of_month(",
        "end_of_month(",
        "is_leap_year(",
        "parse_date(",
    ] {
        let n = check_vectors(prefix);
        assert!(n > 0, "{prefix}");
        checked += n;
    }
    assert!(checked > 9000, "{checked}");
}

#[test]
fn adding_days_agrees_with_pythons_datetime() {
    assert!(check_vectors("add_days(") > 2000);
}

#[test]
fn adding_months_and_years_agrees_with_the_rule_written_in_python() {
    assert!(check_vectors("add_months(") > 4000);
    assert!(check_vectors("add_years(") > 1500);
}

#[test]
fn spans_and_day_counts_agree_with_python() {
    assert!(check_vectors("days_between(") > 900);
    assert!(check_vectors("months_between(") > 900);
    assert!(check_vectors("day_count(") > 1500);
}

#[test]
fn the_vectors_cover_leap_years_month_ends_and_the_range_limits() {
    for needle in [
        "date(1900, 2, 28)",
        "date(2000, 2, 29)",
        "date(2024, 2, 29)",
        "date(2100, 2, 28)",
        "date(1, 1, 1)",
        "date(9999, 12, 31)",
        "is_leap_year(1900)\tfalse",
        "is_leap_year(2000)\ttrue",
        "is_leap_year(2024)\ttrue",
        "is_leap_year(2100)\tfalse",
        "add_months(date(2024, 1, 31), 1, MonthEnd.Clamp)\t2024-02-29",
        "add_years(date(2024, 2, 29), 1, MonthEnd.Clamp)\t2025-02-28",
        "days_between(date(9999, 12, 31), date(1, 1, 1))\t-3652058",
        "DayCount.Thirty360European",
        "DayCount.Thirty360US",
        "DayCount.Thirty360BondBasis",
        "MonthEnd.Clamp)\t",
        "date(2023, 2, 28), date(2024, 2, 29), DayCount.Thirty360US)\t360",
        ", -1)",
        "MonthEnd.Reject",
    ] {
        assert!(VECTORS.contains(needle), "{needle}");
    }
    // A comparison of every kind, the printed form of a date, and a few
    // results that went the other way in Python.
    assert!(check_vectors("date(") > 1000);
    let negative = VECTORS
        .lines()
        .filter(|l| l.starts_with("days_between(") && l.contains("\t-"))
        .count();
    assert!(negative > 100, "{negative}");
}

// ------------------------------------------------------------ day counts

#[test]
fn the_three_thirty_360_conventions_on_hand_checked_examples() {
    // 360 * (Y2 - Y1) + 30 * (M2 - M1) + (D2 - D1) after each convention's
    // day rules, applied in this order:
    // - 30E/360, ISDA 2006 4.16(g): D1 = 31 becomes 30; D2 = 31 becomes 30.
    // - 30/360 Bond Basis, ISDA 2006 4.16(f): D1 = 31 becomes 30; D2 = 31
    //   becomes 30 when D1 is then 30. Nothing for February.
    // - 30/360 US, SIA Standard Securities Calculation Methods (1993): when
    //   D1 and D2 are both the last day of February, D2 becomes 30; when D1
    //   is the last day of February, D1 becomes 30; D2 = 31 becomes 30 when
    //   D1 is then 30 or 31; D1 = 31 becomes 30.
    // Each figure below was worked by hand from those rules.
    let cases = [
        // (start, end, actual, 30E/360, Bond Basis, 30/360 US)
        ((2007, 1, 15), (2007, 1, 30), 15, 15, 15, 15),
        ((2007, 2, 15), (2007, 7, 15), 150, 150, 150, 150),
        ((2007, 9, 30), (2008, 3, 31), 183, 180, 180, 180),
        ((2007, 9, 15), (2008, 3, 31), 198, 195, 196, 196),
        ((2007, 1, 31), (2007, 2, 28), 28, 28, 28, 28),
        ((2006, 8, 31), (2007, 2, 28), 181, 178, 178, 178),
        ((2007, 2, 28), (2007, 8, 31), 184, 182, 183, 180),
        ((2008, 2, 29), (2009, 2, 28), 365, 359, 359, 360),
        ((2007, 3, 31), (2007, 3, 31), 0, 0, 0, 0),
        ((2007, 1, 31), (2007, 3, 31), 59, 60, 60, 60),
        ((2026, 1, 1), (2027, 1, 1), 365, 360, 360, 360),
        // The three cases the review named, where only the February rules
        // of 30/360 US give a whole number of months.
        ((2023, 2, 28), (2024, 2, 29), 366, 361, 361, 360),
        ((2007, 2, 28), (2007, 3, 31), 31, 32, 33, 30),
        ((2024, 2, 29), (2024, 8, 31), 184, 181, 182, 180),
        // A February that is not the month's end is a plain day.
        ((2024, 2, 28), (2024, 3, 31), 32, 32, 33, 33),
        ((2023, 1, 30), (2023, 2, 28), 29, 28, 28, 28),
    ];
    let mut src = String::from("main {\n");
    let mut expected = String::new();
    for (a, b, actual, euro, bond, us) in cases {
        let a = format!("date({}, {}, {})", a.0, a.1, a.2);
        let b = format!("date({}, {}, {})", b.0, b.1, b.2);
        for convention in [
            "Actual",
            "Thirty360European",
            "Thirty360BondBasis",
            "Thirty360US",
        ] {
            src.push_str(&format!(
                "    echo(day_count({a}, {b}, DayCount.{convention}))\n"
            ));
        }
        expected.push_str(&format!("{actual}\n{euro}\n{bond}\n{us}\n"));
    }
    src.push_str("}\n");
    assert_run(&src, &expected);
}

#[test]
fn interest_for_a_period_uses_the_named_day_count() {
    // 5% on 1,000,000.00 for 2007-02-28 to 2007-08-31: 183 days under
    // Bond Basis, 180 under 30/360 US, 182 under 30E/360, 184 actual.
    assert_run(
        "\
interest(principal: money, start: date, end: date, convention: DayCount) -> money {
    days := day_count(start, end, convention)
    return prorate(principal, 5 * days, 100 * 360, Rounding.HalfUp)
}

main {
    p := money(1000000d, \"USD\")
    start := date(2007, 2, 28)
    end := date(2007, 8, 31)
    echo(interest(p, start, end, DayCount.Thirty360BondBasis))
    echo(interest(p, start, end, DayCount.Thirty360US))
    echo(interest(p, start, end, DayCount.Thirty360European))
    echo(interest(p, start, end, DayCount.Actual))
}
",
        "USD 25416.67\nUSD 25000.00\nUSD 25277.78\nUSD 25555.56\n",
    );
}

// ------------------------------------------------------------- the type

#[test]
fn a_date_prints_as_iso_everywhere() {
    assert_run(
        "\
struct Invoice {
    number: int,
    due: date
}

main {
    d := date(2026, 12, 15)
    echo(d)
    echo(to_string(d))
    echo(\"due {d}, paid {date(2027, 1, 5)}\")
    echo([d, date(1, 1, 1), date(9999, 12, 31)])
    echo(Invoice(number: 7, due: d))
    echo(Option.Some(value: d))
    echo(len(to_string(date(33, 2, 3))))
    print(d)
    echo(\"\")
}
",
        "2026-12-15\n2026-12-15\ndue 2026-12-15, paid 2027-01-05\n[2026-12-15, 0001-01-01, 9999-12-31]\nInvoice(number: 7, due: 2026-12-15)\nOption.Some(value: 2026-12-15)\n10\n2026-12-15\n",
    );
}

#[test]
fn dates_compare_sort_and_key_maps_and_sets() {
    assert_run(
        "\
main {
    a := date(2026, 1, 31)
    b := date(2026, 2, 1)
    echo(a < b)
    echo(a <= a)
    echo(b > a)
    echo(a >= b)
    echo(a == date(2026, 1, 31))
    echo(a != b)
    echo(min(a, b))
    echo(max(a, b))
    mut ds := [b, date(2025, 12, 31), a, date(2026, 1, 1)]
    sort(&mut ds)
    echo(ds)
    echo(contains(ds, a))
    mut paid: Map[date, money] := {}
    paid.insert(b, money(10d, \"EUR\"))
    paid.insert(a, money(5d, \"EUR\"))
    paid.insert(b, money(12d, \"EUR\"))
    echo(paid)
    echo(paid.get(a))
    echo(paid.keys())
    mut days: Set[date] := {}
    days.insert(b)
    days.insert(a)
    days.insert(a)
    echo(days.len())
    echo(days.has(date(2026, 2, 1)))
    echo(days.values())
    assert_eq(add_days(a, 1), b)
    echo(sort_by(&mut ds, fn(x: date, y: date) -> bool { x > y }))
    echo(ds[0])
}
",
        "true\ntrue\ntrue\nfalse\ntrue\ntrue\n2026-01-31\n2026-02-01\n[2025-12-31, 2026-01-01, 2026-01-31, 2026-02-01]\ntrue\n{2026-01-31: EUR 5.00, 2026-02-01: EUR 12.00}\nOption.Some(value: EUR 5.00)\n[2026-01-31, 2026-02-01]\n2\ntrue\n[2026-01-31, 2026-02-01]\n4\n2026-02-01\n",
    );
}

#[test]
fn a_date_is_copied_like_an_int() {
    // Passed twice, read out of a borrowed struct and an array, captured by
    // a closure, and bound in a pattern: the original stays usable.
    assert_run(
        "\
struct Period {
    start: date,
    end: date
}

length(p: &Period) -> int {
    s := p.start
    return days_between(s, p.end) + days_between(p.start, s)
}

later(d: date, n: int) -> date {
    return add_days(d, n)
}

main {
    d := date(2026, 3, 1)
    e := d
    echo(later(d, 1))
    echo(later(d, 2))
    echo(e)
    p := Period(start: d, end: date(2026, 3, 31))
    echo(length(&p))
    s := p.start
    echo(s)
    echo(p)
    ds := [d, e]
    first := ds[0]
    echo(first)
    echo(ds)
    shift := fn(n: int) -> date { add_days(d, n) }
    echo(shift(10))
    echo(d)
    o := Option.Some(value: d)
    match o {
        Some(value) { echo(value) }
        None { echo(\"none\") }
    }
    echo(o)
    t := (d, 1)
    echo(t.0)
    echo(t)
}
",
        "2026-03-02\n2026-03-03\n2026-03-01\n30\n2026-03-01\nPeriod(start: 2026-03-01, end: 2026-03-31)\n2026-03-01\n[2026-03-01, 2026-03-01]\n2026-03-11\n2026-03-01\n2026-03-01\nOption.Some(value: 2026-03-01)\n2026-03-01\n(2026-03-01, 1)\n",
    );
}

#[test]
fn generic_code_and_traits_take_dates() {
    assert_run(
        "\
trait Label {
    label(self: &Self) -> string
}

impl Label for date {
    label(self: &date) -> string {
        return \"day {day_of_year(self)} of {year(self)}\"
    }
}

latest[T](xs: &[T], later: fn(T, T) -> bool) -> T {
    mut best := clone(xs[0])
    for x in &xs {
        if later(clone(x), clone(best)) {
            best = clone(x)
        }
    }
    return best
}

main {
    ds := [date(2026, 3, 1), date(2027, 1, 2), date(2026, 12, 31)]
    echo(latest(&ds, fn(a: date, b: date) -> bool { a > b }))
    echo(date(2026, 2, 1).label())
    echo(map(&ds, fn(d: date) -> int { month(d) }))
    echo(filter(&ds, fn(d: date) -> bool { year(d) == 2026 }))
    echo(fold(&ds, 0, fn(n: int, d: date) -> int { n + day(d) }))
}
",
        "2027-01-02\nday 32 of 2026\n[3, 1, 12]\n[2026-03-01, 2026-12-31]\n34\n",
    );
}

#[test]
fn a_ticket_with_due_dates_months_and_a_service_period() {
    // What the benchmark's tasks hand-roll from split strings: days late,
    // the months of a service period, a due date one month on, and the
    // month end of a period.
    assert_run(
        "\
struct Invoice {
    number: int,
    date: date,
    due: date
}

days_late(inv: &Invoice, paid: date) -> int {
    return max(0, days_between(inv.due, paid))
}

main {
    inv := Invoice(number: 1, date: date(2026, 1, 31), due: add_months(date(2026, 1, 31), 1, MonthEnd.Clamp))
    echo(inv.due)
    echo(days_late(&inv, date(2026, 3, 2)))
    echo(days_late(&inv, date(2026, 2, 1)))
    start := date(2026, 1, 15)
    end := date(2026, 12, 31)
    echo(months_between(start, end, MonthEnd.Clamp))
    echo(months_between(end, start, MonthEnd.Clamp))
    mut month_start := start_of_month(start)
    mut n := 0
    while month_start <= end {
        n = n + 1
        month_start = add_months(month_start, 1, MonthEnd.Reject)
    }
    echo(n)
    echo(end_of_month(date(2024, 2, 10)))
    echo(add_years(date(2024, 2, 29), 1, MonthEnd.Clamp))
    echo(weekday(date(2026, 12, 15)))
    echo(inv.date)
}
",
        "2026-02-28\n2\n0\n11\n-11\n12\n2024-02-29\n2025-02-28\n2\n2026-01-31\n",
    );
}

#[test]
fn parse_date_is_strict_and_returns_a_result() {
    assert_run(
        "\
main {
    for s in [\"2026-12-15\", \"2026-02-29\", \"2026-2-1\", \" 2026-12-15\", \"2026-13-01\", \"0000-01-01\", \"2026/12/15\", \"\"] {
        match parse_date(s) {
            Ok(value) { echo(\"ok {value}\") }
            Err(error) { echo(error) }
        }
    }
}
",
        "ok 2026-12-15\n\
`2026-02-29` is not a date: February 2026 has 28 days\n\
`2026-2-1` is not a date: write it as YYYY-MM-DD, such as 2026-12-15\n\
` 2026-12-15` is not a date: write it as YYYY-MM-DD, such as 2026-12-15\n\
`2026-13-01` is not a date: a month is from 1 to 12, found 13\n\
`0000-01-01` is not a date: a year is from 1 to 9999, found 0\n\
`2026/12/15` is not a date: write it as YYYY-MM-DD, such as 2026-12-15\n\
`` is not a date: write it as YYYY-MM-DD, such as 2026-12-15\n",
    );
}

#[test]
fn hover_types_of_the_date_calls() {
    let src = "\
main {
    a := date(2026, 1, 31)
    b := parse_date(\"2026-02-01\")
    c := add_months(a, 1, MonthEnd.Clamp)
    d := days_between(a, c)
    e := DayCount.Thirty360US
    f := is_leap_year(2024)
    echo(a)
    echo(b)
    echo(c)
    echo(d)
    echo(e)
    echo(f)
}
";
    assert!(check_source("test.sfr", src).ok);
    for (line, expected) in [
        (8, "date"),
        (9, "Result[date, string]"),
        (10, "date"),
        (11, "int"),
        (12, "DayCount"),
        (13, "bool"),
    ] {
        let (_, ty) = type_at("test.sfr", src, line, 10).expect("a type");
        assert_eq!(ty, expected, "line {line}");
    }
}

#[test]
fn the_formatter_keeps_date_programs() {
    let src = "\
struct Loan {
    start:date,
    rule:MonthEnd
}

main {
    d:date := date(2026,1,31)
    l := Loan(start:d,rule:MonthEnd.Clamp)
    echo(add_months( l.start ,1,l.rule))
    echo(day_count(d,date(2026,7,31),DayCount.Thirty360US))
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
struct Loan {
    start: date,
    rule: MonthEnd
}

main {
    d: date := date(2026, 1, 31)
    l := Loan(start: d, rule: MonthEnd.Clamp)
    echo(add_months(l.start, 1, l.rule))
    echo(day_count(d, date(2026, 7, 31), DayCount.Thirty360US))
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert_run(&formatted, "2026-02-28\n180\n");
}

#[test]
fn dates_work_in_test_blocks() {
    let report = test_source(
        "test.sfr",
        "\
test \"due date\" {
    assert_eq(add_months(date(2026, 1, 31), 1, MonthEnd.Clamp), date(2026, 2, 28))
}

test \"wrong due date\" {
    assert_eq(add_days(date(2026, 1, 31), 30), date(2026, 2, 28))
}

test \"stops\" {
    assert_eq(add_months(date(2026, 1, 31), 1, MonthEnd.Reject), date(2026, 2, 28))
}
",
    );
    assert_eq!(report.passed, 1);
    assert_eq!(report.failed, 2);
    let failed = &report.tests[1].diagnostics[0];
    assert_eq!(failed.id, "SFR-E0059");
    assert!(
        failed
            .message
            .contains("(left: 2026-03-02, right: 2026-02-28)"),
        "{}",
        failed.message
    );
    assert_eq!(report.tests[2].diagnostics[0].id, "SFR-E0103");
}

// ------------------------------------------------------------- shadowing

#[test]
fn fields_and_locals_named_like_the_date_built_ins_still_work_and_functions_are_refused() {
    // The benchmark's declarations use these names for fields and their
    // own helpers. Fields and locals keep their meaning; since v0.74 a
    // function of the program named like a built-in is SFR-E0007, with a
    // name of its own in the fix, so `ensures days_between(a, b) >= 0`
    // always means the built-in.
    let source = "\
struct Entry {
    date: string,
    day: int,
    month: int,
    year: int
}

parse_date(s: string) -> [int] {
    parts := split(s, \"-\")
    return [parse_int(parts[0]).unwrap_or(0), parse_int(parts[1]).unwrap_or(0), parse_int(parts[2]).unwrap_or(0)]
}

days_in_month(y: int, m: int) -> int {
    if m == 2 {
        return 28
    }
    return 30
}

is_leap_year(y: int) -> string {
    return \"own\"
}

add_months(s: string, n: int) -> string {
    return s + \"+\" + to_string(n)
}

main {
    e := Entry(date: \"2026-03-04\", day: 4, month: 3, year: 2026)
    echo(e.date)
    echo(e.day + e.month + e.year)
    echo(parse_date(e.date))
    echo(days_in_month(2026, 2))
    echo(is_leap_year(2024))
    echo(add_months(\"x\", 2))
    day := 5
    month := \"May\"
    year := 2026
    echo(\"{day} {month} {year}\")
    date := \"today\"
    echo(date)
}
";
    let diags = check_source("test.sfr", source).diagnostics;
    let refused: Vec<(&str, String)> = diags
        .iter()
        .filter(|d| d.id == "SFR-E0007")
        .map(|d| (d.id.as_str(), d.message.clone()))
        .collect();
    let wanted: Vec<(&str, String)> = ["parse_date", "days_in_month", "is_leap_year", "add_months"]
        .iter()
        .map(|name| {
            (
                "SFR-E0007",
                format!("`{name}` is a built-in function, and a program cannot declare a function of that name"),
            )
        })
        .collect();
    assert_eq!(refused, wanted, "{}", render_human(&diags));
    for (d, name) in diags
        .iter()
        .zip(["parse_date", "days_in_month", "is_leap_year", "add_months"])
    {
        assert!(fix_of(d).contains(&format!("`{name}_of`")), "{}", fix_of(d));
    }
    // Renamed as the fix says, the fields, the locals, and the program's
    // own helpers run as before.
    let mut renamed = source.to_string();
    for name in ["parse_date", "days_in_month", "is_leap_year", "add_months"] {
        renamed = renamed.replace(&format!("{name}("), &format!("{name}_of("));
    }
    assert_run(
        &renamed,
        "2026-03-04\n2033\n[2026, 3, 4]\n28\nown\nx+2\n5 May 2026\ntoday\n",
    );
}

#[test]
fn a_parameter_named_date_of_type_date() {
    assert_run(
        "\
next(date: date) -> date {
    return add_days(date, 1)
}

struct Row {
    date: date
}

main {
    r := Row(date: date(2026, 12, 31))
    echo(next(r.date))
    day := day(r.date)
    echo(day)
}
",
        "2027-01-01\n31\n",
    );
}

#[test]
fn date_month_end_and_day_count_are_reserved() {
    for src in [
        "struct date {\n    n: int\n}\n\nmain {\n    echo(1)\n}\n",
        "enum date {\n    A\n}\n\nmain {\n    echo(1)\n}\n",
        "enum MonthEnd {\n    Clamp\n}\n\nmain {\n    echo(1)\n}\n",
        "struct DayCount {\n    n: int\n}\n\nmain {\n    echo(1)\n}\n",
        "trait date {\n    go(self: &Self) -> int\n}\n\nmain {\n    echo(1)\n}\n",
        "const MonthEnd := 3\n\nmain {\n    echo(1)\n}\n",
    ] {
        only_static(src, "SFR-E0007");
    }
    // A type parameter with one of these names could stand for a value
    // that moves, which the ownership checker would copy.
    for name in ["date", "MonthEnd", "DayCount"] {
        let src = format!(
            "twice[{name}](x: {name}) -> [{name}] {{\n    return [x, x]\n}}\n\nmain {{\n    echo(1)\n}}\n"
        );
        let d = only_static(&src, "SFR-E0007");
        assert!(
            d.message.contains(&format!("`{name}` is ")),
            "{}",
            d.message
        );
    }
    // `date` takes no type arguments.
    let d = only_static(
        "f(d: date[int]) -> int {\n    return 1\n}\n\nmain {\n    echo(1)\n}\n",
        "SFR-E0048",
    );
    assert!(fix_of(&d).contains("`date`"), "{}", fix_of(&d));
}

// ------------------------------------------------------------- the rules

#[test]
fn a_month_end_or_day_count_left_out_is_sfr_e0098_with_the_call_to_write() {
    for (call, written) in [
        ("add_months(d, 1)", "add_months(d, 1, MonthEnd.Clamp)"),
        ("add_years(d, -2)", "add_years(d, -2, MonthEnd.Clamp)"),
        (
            "day_count(d, date(2026, 7, 31))",
            "day_count(d, date(2026, 7, 31), DayCount.Actual)",
        ),
        (
            "months_between(d, date(2026, 7, 31))",
            "months_between(d, date(2026, 7, 31), MonthEnd.Clamp)",
        ),
    ] {
        let src = main_of(&format!("d := date(2026, 1, 31)\necho({call})"));
        let d = only_static(&src, "SFR-E0098");
        let fix = fix_of(&d);
        assert!(fix.contains(&format!("`{written}`")), "{fix}");
        if call.starts_with("day_count") {
            assert!(fix.contains("DayCount.Thirty360European"), "{fix}");
            assert!(fix.contains("DayCount.Thirty360US"), "{fix}");
            assert!(fix.contains("DayCount.Thirty360BondBasis"), "{fix}");
            assert_eq!(d.expected_type.as_deref(), Some("DayCount"));
        } else {
            assert!(fix.contains("MonthEnd.Reject"), "{fix}");
            if call.starts_with("months_between") {
                assert!(d.message.contains("whole month"), "{}", d.message);
            } else {
                assert!(d.message.contains("does not exist"), "{}", d.message);
            }
            assert_eq!(d.expected_type.as_deref(), Some("MonthEnd"));
        }
    }
    // A bare variant says to write its enum; a value of another type says
    // what to pass.
    let d = only_static(
        &main_of("echo(add_months(date(2026, 1, 31), 1, Clamp))"),
        "SFR-E0006",
    );
    assert!(fix_of(&d).contains("`MonthEnd.Clamp`"), "{}", fix_of(&d));
    let d = only_static(
        &main_of("echo(day_count(date(2026, 1, 1), date(2026, 2, 1), Thirty360US))"),
        "SFR-E0006",
    );
    assert!(
        fix_of(&d).contains("`DayCount.Thirty360US`"),
        "{}",
        fix_of(&d)
    );
    let d = only_static(
        &main_of("echo(add_months(date(2026, 1, 31), 1, Rounding.HalfUp))"),
        "SFR-E0008",
    );
    assert!(fix_of(&d).contains("MonthEnd.Clamp"), "{}", fix_of(&d));
    let d = only_static(
        &main_of("echo(add_months(date(2026, 1, 31), 1, MonthEnd.Clamp, 2))"),
        "SFR-E0009",
    );
    assert!(d.message.contains("expects 3"), "{}", d.message);
}

#[test]
fn arithmetic_on_a_date_is_sfr_e0104_with_the_call_to_write() {
    for (expr, written) in [
        ("paid - due", "days_between(due, paid)"),
        ("due + 30", "add_days(due, 30)"),
        ("due - 7", "add_days(due, -7)"),
        ("30 + due", "add_days(due, 30)"),
        ("due - n", "add_days(due, -n)"),
        ("due + n * 2", "add_days(due, n * 2)"),
        ("due - (n + 1)", "add_days(due, -(n + 1))"),
    ] {
        let src = main_of(&format!(
            "due := date(2026, 1, 31)\npaid := date(2026, 3, 2)\nn := 3\necho({expr})\necho(paid)\necho(n)"
        ));
        let d = only_static(&src, "SFR-E0104");
        assert!(
            fix_of(&d).contains(&format!("`{written}`")),
            "{expr}: {}",
            fix_of(&d)
        );
    }
    for (expr, needle) in [
        ("due + paid", "days_between(due, paid)"),
        ("due * 2", "add_days"),
        ("due / 2", "add_days"),
        ("due % 7", "weekday(due)"),
        ("due + 1.5d", "an `int`"),
        ("n - due", "days_between"),
    ] {
        let src = main_of(&format!(
            "due := date(2026, 1, 31)\npaid := date(2026, 3, 2)\nn := 3\necho({expr})\necho(paid)\necho(n)"
        ));
        let d = only_static(&src, "SFR-E0104");
        assert!(fix_of(&d).contains(needle), "{expr}: {}", fix_of(&d));
    }
    // A negated date is a type error, as for any other non-number.
    only_static(&main_of("d := date(2026, 1, 1)\necho(-d)"), "SFR-E0008");
}

#[test]
fn a_date_is_not_a_string_and_says_how_to_convert() {
    let d = only_static(
        &main_of("d := date(2026, 1, 1)\necho(d == \"2026-01-01\")"),
        "SFR-E0008",
    );
    assert!(fix_of(&d).contains("to_string(d)"), "{}", fix_of(&d));
    let d = only_static(
        "f(d: date) -> date {\n    return d\n}\n\nmain {\n    echo(f(\"2026-01-01\"))\n}\n",
        "SFR-E0008",
    );
    assert!(fix_of(&d).contains("parse_date("), "{}", fix_of(&d));
    let d = only_static(&main_of("d := date(2026, 1, 1)\necho(d < 3)"), "SFR-E0008");
    assert!(d.message.contains("`date`"), "{}", d.message);
    // The arguments of each built-in are checked.
    for (body, id) in [
        ("echo(date(2026, 1))", "SFR-E0009"),
        ("echo(date(\"2026\", 1, 1))", "SFR-E0008"),
        ("echo(year(2026))", "SFR-E0008"),
        ("echo(add_days(date(2026, 1, 1), 1.5d))", "SFR-E0008"),
        ("echo(days_between(date(2026, 1, 1), \"x\"))", "SFR-E0008"),
        ("echo(is_leap_year(date(2026, 1, 1)))", "SFR-E0008"),
        ("echo(parse_date(20261215))", "SFR-E0008"),
    ] {
        only_static(&main_of(body), id);
    }
}

// ------------------------------------------------------------- stopping

#[test]
fn an_impossible_date_written_as_literals_is_reported_before_the_run() {
    for (call, message, fix) in [
        (
            "date(2026, 2, 30)",
            "2026-02-30 is not a date: February 2026 has 28 days",
            "`date(2026, 2, 28)`",
        ),
        (
            "date(2026, 4, 31)",
            "2026-04-31 is not a date: April 2026 has 30 days",
            "`end_of_month(date(2026, 4, 1))`",
        ),
        (
            "date(2026, 13, 1)",
            "a month is from 1 to 12, found 13",
            "from 1 to 12",
        ),
        (
            "date(0, 1, 1)",
            "a year is from 1 to 9999, found 0",
            "from 1 to 9999",
        ),
        (
            "date(2026, 1, -1)",
            "a day of the month is from 1 to 31 in January 2026, found -1",
            "`date(2026, 1, 1)`",
        ),
    ] {
        let d = only_static(&main_of(&format!("echo({call})")), "SFR-E0103");
        assert_eq!(d.message, message);
        assert!(fix_of(&d).contains(fix), "{call}: {}", fix_of(&d));
    }
    // The leap day of a leap year is a date.
    assert_run(&main_of("echo(date(2024, 2, 29))"), "2024-02-29\n");
}

#[test]
fn an_impossible_date_stops_the_program_with_sfr_e0103() {
    let d = assert_runtime(
        &main_of("y := 2026\necho(\"before\")\necho(date(y, 2, 29))\necho(\"after\")"),
        "SFR-E0103",
    );
    assert_eq!(
        d.message,
        "2026-02-29 is not a date: February 2026 has 28 days"
    );
    assert!(fix_of(&d).contains("`date(2026, 2, 28)`"), "{}", fix_of(&d));
    assert!(fix_of(&d).contains("parse_date"), "{}", fix_of(&d));
    let report = run_source(
        "test.sfr",
        &main_of("y := 2026\necho(\"before\")\necho(date(y, 2, 29))\necho(\"after\")"),
    );
    assert_eq!(report.stdout, "before\n");
    for body in [
        "m := 13\necho(date(2026, m, 1))",
        "y := 10000\necho(date(y, 1, 1))",
        "y := 2024\necho(is_leap_year(y - 2024))",
    ] {
        assert_runtime(&main_of(body), "SFR-E0103");
    }
}

#[test]
fn month_end_reject_stops_where_clamp_moves_to_the_last_day() {
    let d = assert_runtime(
        &main_of("d := date(2026, 1, 31)\necho(add_months(d, 1, MonthEnd.Reject))"),
        "SFR-E0103",
    );
    assert!(
        d.message
            .contains("2026-02-31 is not a date: February 2026 has 28 days"),
        "{}",
        d.message
    );
    assert!(fix_of(&d).contains("`MonthEnd.Clamp`"), "{}", fix_of(&d));
    let d = assert_runtime(
        &main_of("d := date(2024, 2, 29)\necho(add_years(d, 1, MonthEnd.Reject))"),
        "SFR-E0103",
    );
    assert!(d.message.contains("2025-02-29"), "{}", d.message);
    // A rule held in a variable is followed the same way.
    assert_run(
        &main_of(
            "rules := [MonthEnd.Clamp, MonthEnd.Reject]\nfor r in &rules {\n    echo(add_months(date(2026, 3, 15), -1, r))\n}\nr := rules[0]\necho(add_months(date(2026, 3, 31), -1, r) == date(2026, 2, 28))",
        ),
        "2026-02-15\n2026-02-15\ntrue\n",
    )
}

#[test]
fn leaving_the_range_of_years_stops_the_program_and_never_wraps() {
    for body in [
        "echo(add_days(date(9999, 12, 31), 1))",
        "echo(add_days(date(1, 1, 1), -1))",
        "n := 9223372036854775807\necho(add_days(date(2026, 1, 1), n))",
        "n := -9223372036854775807 - 1\necho(add_days(date(2026, 1, 1), n))",
        "echo(add_months(date(9999, 12, 1), 1, MonthEnd.Clamp))",
        "echo(add_months(date(1, 1, 31), -1, MonthEnd.Clamp))",
        "n := 9223372036854775807\necho(add_months(date(2026, 1, 1), n, MonthEnd.Clamp))",
        "n := 9223372036854775807\necho(add_years(date(2026, 1, 1), n, MonthEnd.Clamp))",
        "echo(add_years(date(9999, 1, 1), 1, MonthEnd.Reject))",
    ] {
        let d = assert_runtime(&main_of(body), "SFR-E0103");
        assert!(
            d.message.contains("0001-01-01 to 9999-12-31"),
            "{body}: {}",
            d.message
        );
    }
    assert_run(
        &main_of(
            "echo(add_days(date(9999, 12, 30), 1))\necho(add_days(date(1, 1, 2), -1))\necho(days_between(date(1, 1, 1), date(9999, 12, 31)))",
        ),
        "9999-12-31\n0001-01-01\n3652058\n",
    );
}

#[test]
fn a_day_count_with_the_end_before_the_start_stops() {
    let d = assert_runtime(
        &main_of(
            "a := date(2026, 3, 1)\nb := date(2026, 1, 1)\necho(day_count(a, b, DayCount.Actual))",
        ),
        "SFR-E0103",
    );
    assert!(
        d.message.contains("2026-01-01 is before 2026-03-01"),
        "{}",
        d.message
    );
    assert!(fix_of(&d).contains("days_between(a, b)"), "{}", fix_of(&d));
    // `days_between` and `months_between` count either way.
    assert_run(
        &main_of("a := date(2026, 3, 1)\nb := date(2026, 1, 1)\necho(days_between(a, b))\necho(months_between(a, b, MonthEnd.Clamp))"),
        "-59\n-2\n",
    );
}

#[test]
fn the_new_diagnostics_are_json_views_of_the_same_struct() {
    let src = main_of("d := date(2026, 1, 31)\necho(d + 1)\necho(add_months(d, 1))");
    let report = check_source("test.sfr", &src);
    assert!(!report.ok);
    let json = serde_json::to_value(&report).unwrap();
    let ids: Vec<&str> = json["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["SFR-E0104", "SFR-E0098"]);
    for (i, d) in report.diagnostics.iter().enumerate() {
        let view = &json["diagnostics"][i];
        assert_eq!(view["category"], "type");
        assert_eq!(view["message"], d.message.as_str());
        assert_eq!(view["suggested_fix"], fix_of(d));
        assert_eq!(view["docs"], d.docs.as_str());
    }
    let report = run_source("test.sfr", &main_of("y := 2026\necho(date(y, 2, 30))"));
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["diagnostics"][0]["id"], "SFR-E0103");
    assert_eq!(json["diagnostics"][0]["category"], "runtime");
    assert_eq!(
        json["diagnostics"][0]["docs"],
        "docs/diagnostics.md#sfr-e0103"
    );
}

#[test]
fn a_date_built_in_used_as_a_value_suggests_a_closure_that_checks() {
    let d = only_static(
        &main_of("f := add_days\necho(f(date(2026, 1, 1), 1))"),
        "SFR-E0010",
    );
    let fix = fix_of(&d);
    let start = fix.find("fn(").expect("a closure");
    let closure = fix[start..].split('`').next().unwrap();
    assert_run(
        &main_of(&format!("f := {closure}\necho(f(date(2026, 1, 1), 1))")),
        "2026-01-02\n",
    );
}

#[test]
fn every_date_built_in_used_as_a_value_suggests_a_closure_that_checks() {
    for name in [
        "date",
        "parse_date",
        "year",
        "month",
        "day",
        "weekday",
        "day_of_year",
        "days_in_month",
        "is_leap_year",
        "start_of_month",
        "end_of_month",
        "days_between",
        "add_days",
        "add_months",
        "add_years",
        "months_between",
        "day_count",
    ] {
        let d = only_static(&main_of(&format!("f := {name}\necho(1)")), "SFR-E0010");
        let fix = fix_of(&d);
        let start = fix.find("fn(").expect("a closure");
        let closure = fix[start..].split('`').next().unwrap();
        let report = check_source("test.sfr", &main_of(&format!("f := {closure}\necho(1)")));
        assert!(
            report.ok,
            "{name}: {closure}\n{}",
            render_human(&report.diagnostics)
        );
    }
}

#[test]
fn the_dates_example_of_grammar_md_is_true() {
    let docs = include_str!("../../../docs/grammar.md");
    let start = docs.find("### Dates (v0.73)").expect("a Dates section");
    let section = &docs[start..];
    let code_start = section.find("```sfr\n").unwrap() + "```sfr\n".len();
    let code_end = code_start + section[code_start..].find("```").unwrap();
    let example = &section[code_start..code_end];
    assert_run(example, "2026-02-28\n2\n183\n");
    assert!(section.contains("prints `2026-02-28`, `2`, and `183`"));
    // The figures the section quotes.
    assert_run(
        &main_of(
            "\
echo(days_between(date(2026, 1, 31), date(2026, 3, 2)))
echo(add_months(date(2026, 1, 31), 1, MonthEnd.Clamp))
echo(add_months(date(2024, 1, 31), 1, MonthEnd.Clamp))
echo(add_years(date(2024, 2, 29), 1, MonthEnd.Clamp))
echo(months_between(date(2026, 1, 15), date(2026, 2, 15), MonthEnd.Clamp))
echo(months_between(date(2026, 1, 15), date(2026, 2, 14), MonthEnd.Clamp))
echo(months_between(date(2026, 1, 31), date(2026, 2, 28), MonthEnd.Clamp))
echo(months_between(date(2026, 1, 31), date(2026, 2, 28), MonthEnd.Reject))
a := date(2007, 2, 28)
b := date(2007, 8, 31)
echo(day_count(a, b, DayCount.Actual))
echo(day_count(a, b, DayCount.Thirty360European))
echo(day_count(a, b, DayCount.Thirty360BondBasis))
echo(day_count(a, b, DayCount.Thirty360US))
echo(date(33, 2, 3))",
        ),
        "30\n2026-02-28\n2024-02-29\n2025-02-28\n1\n0\n1\n0\n184\n182\n183\n180\n0033-02-03\n",
    );
    for figure in [
        "2026-01-31 to 2026-03-02 is 30",
        "2024-01-31 plus one month 2024-02-29",
        "184 days `Actual`, 182 `Thirty360European`, 183 `Thirty360BondBasis`, and 180 `Thirty360US`",
    ] {
        assert!(section.contains(figure), "{figure}");
    }
}

#[test]
fn a_date_cannot_be_matched_on_but_binds_in_patterns() {
    let d = only_static(
        &main_of("d := date(2026, 1, 1)\nr := match d {\n    x { 1 }\n}\necho(r)"),
        "SFR-E0043",
    );
    assert!(d.message.contains("found `date`"), "{}", d.message);
    assert_run(
        &main_of(
            "\
t := (date(2026, 1, 1), 3)
r := match t {
    (d, 3) if d < date(2027, 1, 1) { add_days(d, 3) }
    (d, n) { d }
}
echo(r)
(start, n) := t
echo(add_days(start, n))",
        ),
        "2026-01-04\n2026-01-04\n",
    );
}

#[test]
fn maps_keyed_by_date_loop_in_calendar_order() {
    assert_run(
        &main_of(
            "\
mut paid: Map[date, int] := {date(2026, 3, 1): 5, date(2025, 12, 31): 7}
paid.insert(date(2026, 1, 15), 9)
for day, n in &paid {
    echo(\"{day} {n} {weekday(day)}\")
}
for day, n in &mut paid {
    n = n + day_of_year(day)
}
echo(paid)
days: Set[date] := {date(2026, 2, 1), date(2026, 1, 1)}
for d in days {
    echo(end_of_month(d))
}",
        ),
        "2025-12-31 7 3\n2026-01-15 9 4\n2026-03-01 5 7\n{2025-12-31: 372, 2026-01-15: 24, 2026-03-01: 65}\n2026-01-31\n2026-02-28\n",
    );
}

#[test]
fn a_date_is_not_a_constant_and_an_import_list_cannot_take_a_date_name() {
    // A call runs only when the program does, as for `money(...)`.
    let diags = check_source(
        "test.sfr",
        "const START := date(2026, 1, 1)\n\nmain {\n    echo(START)\n}\n",
    )
    .diagnostics;
    assert_eq!(diags.len(), 1, "{}", render_human(&diags));
    assert!(diags[0].message.contains("call"), "{}", diags[0].message);
    // As for every built-in since v0.60: the fix renames it in the list.
    let dir = std::env::temp_dir().join(format!(
        "sarfar-dates-list-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "pub month_days(y: int, m: int) -> int {\n    return 30\n}\n",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    let run = |source: &str| {
        std::fs::write(&main, source).unwrap();
        run_source(main.to_str().unwrap(), source)
    };
    // Since v0.74 no file declares a function named like a built-in
    // (SFR-E0007), so a list reaches such a name only by renaming.
    let report = run(
        "import \"lib.sfr\" (month_days as days_in_month)\n\nmain {\n    echo(days_in_month(2026, 2))\n}\n",
    );
    assert_eq!(report.diagnostics[0].id, "SFR-E0085");
    let report = run("import \"lib.sfr\" (month_days as dim)\n\nmain {\n    echo(dim(2026, 2))\n    echo(days_in_month(date(2026, 2, 1)))\n}\n");
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "30\n28\n");
    let report = run("import \"lib.sfr\"\n\nmain {\n    echo(month_days(2026, 2))\n    echo(days_in_month(date(2026, 2, 1)))\n}\n");
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "30\n28\n");
    // A library that declares one is refused where it declares it,
    // however it is imported.
    std::fs::write(
        dir.join("taken.sfr"),
        "pub days_in_month(y: int, m: int) -> int {\n    return 30\n}\n",
    )
    .unwrap();
    for import in [
        "import \"taken.sfr\" as lib\n\nmain {\n    echo(lib.days_in_month(2026, 2))\n}\n",
        "import \"taken.sfr\"\n\nmain {\n    echo(days_in_month(2026, 2))\n}\n",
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

// ------------------------------------------------- review of v0.73 (fixes)

#[test]
fn months_between_names_its_month_end_rule() {
    assert_run(
        &main_of(
            "\
a := date(2024, 1, 31)
echo(months_between(a, date(2024, 2, 29), MonthEnd.Clamp))
echo(months_between(a, date(2024, 2, 29), MonthEnd.Reject))
echo(months_between(a, date(2024, 2, 28), MonthEnd.Clamp))
echo(months_between(a, date(2024, 3, 31), MonthEnd.Clamp))
echo(months_between(a, date(2024, 3, 30), MonthEnd.Clamp))
echo(months_between(a, date(2024, 3, 30), MonthEnd.Reject))
echo(months_between(date(2024, 2, 29), a, MonthEnd.Clamp))
echo(months_between(date(2024, 2, 29), a, MonthEnd.Reject))
echo(months_between(a, a, MonthEnd.Clamp))",
        ),
        "1\n0\n0\n2\n1\n1\n-1\n0\n0\n",
    );
}

#[test]
fn months_between_with_clamp_undoes_add_months_with_clamp() {
    // For every start and every n >= 0:
    // months_between(a, add_months(a, n, Clamp), Clamp) == n. The starts
    // are every day of 2023 and 2024 and the month ends of 1999 to 2001;
    // n runs to 30 months.
    let src = "\
main {
    mut starts: [date] := []
    mut d := date(2023, 1, 1)
    while d <= date(2024, 12, 31) {
        push(&mut starts, d)
        d = add_days(d, 1)
    }
    mut m := date(1999, 1, 31)
    while m <= date(2001, 12, 31) {
        push(&mut starts, end_of_month(m))
        m = add_months(m, 1, MonthEnd.Clamp)
    }
    mut checked := 0
    mut wrong := 0
    for a in starts {
        for n in 0..=30 {
            b := add_months(a, n, MonthEnd.Clamp)
            if months_between(a, b, MonthEnd.Clamp) != n {
                wrong = wrong + 1
            }
            if months_between(b, a, MonthEnd.Clamp) != -n {
                wrong = wrong + 1
            }
            checked = checked + 1
        }
    }
    echo(checked)
    echo(wrong)
}
";
    assert_run(src, "23777\n0\n");
}

#[test]
fn a_schedule_computed_from_the_start_keeps_the_month_end() {
    // Chaining one month at a time drifts to the 28th after February;
    // `add_months(start, k, ...)` from the start keeps the 31st and 30th.
    assert_run(
        &main_of(
            "\
start := date(2026, 1, 31)
mut chained := start
for k in 1..=3 {
    chained = add_months(chained, 1, MonthEnd.Clamp)
    echo(\"{chained} {add_months(start, k, MonthEnd.Clamp)}\")
}",
        ),
        "2026-02-28 2026-02-28\n2026-03-28 2026-03-31\n2026-04-28 2026-04-30\n",
    );
    let grammar = include_str!("../../../docs/grammar.md");
    for needle in [
        "2026-02-28, 2026-03-28, 2026-04-28",
        "2026-02-28, 2026-03-31, 2026-04-30",
        "from the start date",
    ] {
        assert!(grammar.contains(needle), "{needle}");
    }
}

/// Runs `main` next to `files` in a fresh directory.
fn run_with_files(files: &[(&str, &str)], main: &str) -> sarfarc::Report {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-dates-fix-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let path = dir.join("main.sfr");
    std::fs::write(&path, main).unwrap();
    let report = run_source(path.to_str().unwrap(), main);
    let _ = std::fs::remove_dir_all(&dir);
    report
}

#[test]
fn a_library_function_named_date_or_money_is_refused_and_the_types_stay() {
    // v0.73 let a function named `date` or `money` in a file imported with
    // an alias live beside the types of those names. Since v0.74 the names
    // of the built-in functions are reserved (SFR-E0007) in every file, so
    // the library is refused where it declares them; renamed, its `date`
    // and `money` in type positions are the built-in types.
    let lib = "\
pub next(a: date) -> date {
    return add_days(a, 1)
}
pub date(y: int) -> date {
    return add_days(parse_date(\"2026-01-01\").expect(\"a date\"), y)
}
pub struct Ev {
    on: date,
    price: money
}
pub money(y: int) -> money {
    return parse_money(\"USD 1.00\").expect(\"money\")
}
pub total(e: Ev) -> money {
    return e.price
}
";
    let main = "\
import \"l.sfr\" as l

main {
    e := l.Ev(on: l.next(date(2026, 1, 1)), price: l.money(1))
    echo(e.on)
    echo(l.total(e))
    echo(l.date(3))
}
";
    let refused = |report: &sarfarc::Report, lines: &[(u32, &str)]| {
        assert!(!report.ok);
        assert_eq!(report.stdout, "");
        let found: Vec<(u32, String)> = report
            .diagnostics
            .iter()
            .map(|d| {
                assert!(d.file.ends_with("l.sfr"), "{}", d.file);
                (d.span.start.line, format!("{}: {}", d.id, d.message))
            })
            .collect();
        let wanted: Vec<(u32, String)> = lines
            .iter()
            .map(|(line, name)| {
                (
                    *line,
                    format!("SFR-E0007: `{name}` is a built-in function, and a program cannot declare a function of that name"),
                )
            })
            .collect();
        assert_eq!(found, wanted, "{}", render_human(&report.diagnostics));
        for d in &report.diagnostics {
            assert!(fix_of(d).contains("_of`"), "{}", fix_of(d));
        }
    };
    refused(
        &run_with_files(&[("l.sfr", lib)], main),
        &[(4, "date"), (11, "money")],
    );
    let renamed = lib
        .replace("pub date(", "pub day_after_new_year(")
        .replace("pub money(", "pub one_usd(");
    let report = run_with_files(
        &[("l.sfr", &renamed)],
        &main
            .replace("l.money(1)", "l.one_usd(1)")
            .replace("l.date(3)", "l.day_after_new_year(3)"),
    );
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "2026-01-02\nUSD 1.00\n2026-01-04\n");
    // The same with the functions private to the library.
    let private = "\
date(y: int) -> date {
    return parse_date(\"2026-01-01\").expect(\"a date\")
}
money(y: int) -> money {
    return parse_money(\"USD 2.00\").expect(\"money\")
}
pub first() -> date {
    return date(1)
}
pub cost() -> money {
    return money(1)
}
";
    let main = "import \"l.sfr\" as l\n\nmain {\n    echo(l.first())\n    echo(l.cost())\n}\n";
    refused(
        &run_with_files(&[("l.sfr", private)], main),
        &[(1, "date"), (4, "money")],
    );
    let renamed = private
        .replace("date(y", "new_year(y")
        .replace("date(1)", "new_year(1)")
        .replace("money(y", "two_usd(y")
        .replace("money(1)", "two_usd(1)");
    let report = run_with_files(&[("l.sfr", &renamed)], main);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "2026-01-01\nUSD 2.00\n");
}

#[test]
fn a_library_enum_named_like_a_rule_enum_says_to_rename_it() {
    let lib = "\
pub enum MonthEnd {
    Clamp,
    Reject
}
pub enum DayCount {
    Actual
}
pub roll(d: date) -> date {
    return add_months(d, 1, MonthEnd.Clamp)
}
pub roll2(d: date) -> date {
    return add_months(d, 1)
}
pub cnt(d: date) -> int {
    return day_count(d, d, DayCount.Actual)
}
";
    let report = run_with_files(
        &[("cal.sfr", lib)],
        "import \"cal.sfr\" as cal\n\nmain {\n    echo(cal.roll(date(2024, 1, 31)))\n}\n",
    );
    assert!(!report.ok);
    let diags = &report.diagnostics;
    assert_eq!(diags.len(), 3, "{}", render_human(diags));
    for (d, kind, rename) in [
        (&diags[0], "MonthEnd", "MonthEndRule"),
        (&diags[1], "MonthEnd", "MonthEndRule"),
        (&diags[2], "DayCount", "DayCountBasis"),
    ] {
        let fix = fix_of(d);
        assert!(
            fix.contains(&format!(
                "This file's enum `{kind}` hides the built-in `{kind}`"
            )),
            "{fix}"
        );
        assert!(fix.contains(&format!("e.g. `{rename}`")), "{fix}");
    }
    assert_eq!(diags[0].id, "SFR-E0008");
    assert_eq!(diags[1].id, "SFR-E0098");
    assert!(fix_of(&diags[1]).contains("`add_months(d, 1, MonthEnd.Clamp)`"));
    // Renamed as the fix says, the library checks and runs.
    let fixed = lib
        .replace("enum MonthEnd", "enum MonthEndRule")
        .replace("enum DayCount", "enum DayCountBasis")
        .replace("add_months(d, 1)", "add_months(d, 1, MonthEnd.Clamp)");
    let report = run_with_files(
        &[("cal.sfr", &fixed)],
        "import \"cal.sfr\" as cal\n\nmain {\n    echo(cal.roll(date(2024, 1, 31)))\n    echo(cal.roll2(date(2024, 1, 31)))\n    echo(cal.cnt(date(2024, 1, 31)))\n}\n",
    );
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "2024-02-29\n2024-02-29\n0\n");
}

#[test]
fn a_date_built_in_written_as_a_method_or_field_names_the_call() {
    // Since v0.72 a built-in may be written as a method of its first
    // argument, so `d.year()` is `year(d)`, with the same value.
    for (expr, call, value) in [
        ("d.year()", "year(d)", "2024\n"),
        ("d.weekday()", "weekday(d)", "3\n"),
        ("d.add_days(3)", "add_days(d, 3)", "2024-03-02\n"),
        (
            "d.add_months(1, MonthEnd.Clamp)",
            "add_months(d, 1, MonthEnd.Clamp)",
            "2024-03-28\n",
        ),
        ("d.to_string()", "to_string(d)", "2024-02-28\n"),
    ] {
        assert_run(
            &main_of(&format!("d := date(2024, 2, 28)\necho({expr})")),
            value,
        );
        assert_run(
            &main_of(&format!("d := date(2024, 2, 28)\necho({call})")),
            value,
        );
    }
    // A date has no fields: `d.year` names the call, both ways, and each
    // compiles and gives the value.
    for (expr, method, call, value) in [
        ("d.year", "d.year()", "year(d)", "2024\n"),
        ("d.weekday", "d.weekday()", "weekday(d)", "3\n"),
    ] {
        let src = main_of(&format!("d := date(2024, 2, 28)\necho({expr})"));
        let d = only_static(&src, "SFR-E0040");
        let fix = fix_of(&d);
        assert!(
            fix.contains(&format!("`{method}`")) && fix.contains(&format!("`{call}`")),
            "{expr}: {fix}"
        );
        assert_run(
            &main_of(&format!("d := date(2024, 2, 28)\necho({method})")),
            value,
        );
        assert_run(
            &main_of(&format!("d := date(2024, 2, 28)\necho({call})")),
            value,
        );
    }
}

#[test]
fn a_date_compared_with_text_or_a_number_names_parse_date_and_date() {
    for (expr, needle) in [
        ("d < \"2026-01-01\"", "`d < date(2026, 1, 1)`"),
        ("d < \"2026-01-01\"", "`parse_date(s)`"),
        ("d >= 20260101", "`date(year, month, day)`"),
        ("\"2026-01-01\" > d", "`date(2026, 1, 1) > d`"),
        ("\"2026-02-30\" > d", "`parse_date(s)`"),
    ] {
        let src = main_of(&format!("d := date(2026, 1, 1)\necho({expr})"));
        let d = only_static(&src, "SFR-E0008");
        let fix = fix_of(&d);
        assert!(fix.contains(needle), "{expr}: {fix}");
        assert!(!fix.contains("to_float"), "{expr}: {fix}");
    }
    assert_run(
        &main_of("d := date(2026, 1, 1)\necho(d < parse_date(\"2026-01-01\").expect(\"a date\"))"),
        "false\n",
    );
}

#[test]
fn the_span_of_sfr_e0104_takes_the_parentheses_of_an_operand() {
    for (expr, written) in [
        ("d - (x + 1)", "d - (x + 1)"),
        ("(if c { d } else { e }) - 1", "(if c { d } else { e }) - 1"),
        ("d - (-3)", "d - (-3)"),
        ("(x) + d", "(x) + d"),
    ] {
        let src = main_of(&format!(
            "d := date(2024, 3, 31)\ne := date(2024, 1, 31)\nx := 4\nc := true\necho({expr})\necho(e)\necho(x)\necho(c)"
        ));
        let d = only_static(&src, "SFR-E0104");
        let line = src.lines().nth(5).unwrap();
        assert_eq!(d.span.start.line, 6);
        assert_eq!(d.span.end.line, 6);
        let chars: Vec<char> = line.chars().collect();
        let a = d.span.start.column as usize - 1;
        let b = d.span.end.column as usize - 1;
        let marked: String = chars[a..b].iter().collect();
        assert_eq!(marked, written, "{expr}");
        // The fix pasted over the span checks.
        let fix = fix_of(&d);
        let call = fix.split('`').nth(1).unwrap();
        let pasted: String = chars[..a]
            .iter()
            .chain(call.chars().collect::<Vec<_>>().iter())
            .chain(chars[b..].iter())
            .collect();
        let fixed = src.replace(line, &pasted);
        let report = check_source("test.sfr", &fixed);
        assert!(
            report.ok,
            "{expr} -> {pasted}\n{}",
            render_human(&report.diagnostics)
        );
    }
}

#[test]
fn a_local_named_like_a_built_in_says_it_hides_it() {
    let d = only_static(
        &main_of("date := date(2020, 1, 1)\necho(date(2020, 1, 2))\necho(date)"),
        "SFR-E0010",
    );
    let fix = fix_of(&d);
    assert!(
        fix.contains("The local `date` hides the built-in `date`"),
        "{fix}"
    );
    assert!(fix.contains("Rename the local"), "{fix}");
    let d = only_static(
        "f(date: date) -> date {\n    return date(2020, 1, 1)\n}\nmain {\n    echo(f(date(2020, 1, 1)))\n}\n",
        "SFR-E0010",
    );
    assert!(
        fix_of(&d).contains("The local `date` hides the built-in `date`"),
        "{}",
        fix_of(&d)
    );
}

#[test]
fn parse_date_of_day_zero_says_the_days_run_from_one() {
    assert_run(
        "\
main {
    for s in [\"2024-01-00\", \"2024-02-30\"] {
        match parse_date(s) {
            Ok(value) { echo(\"ok {value}\") }
            Err(error) { echo(error) }
        }
    }
}
",
        "`2024-01-00` is not a date: a day of the month is from 1 to 31 in January 2024, found 0\n\
`2024-02-30` is not a date: February 2024 has 29 days\n",
    );
}

#[test]
fn interest_example_of_grammar_md_is_true() {
    let docs = include_str!("../../../docs/grammar.md");
    let start = docs
        .find("Interest for a period")
        .expect("the interest example");
    let section = &docs[start..];
    let code_start = section.find("```sfr\n").unwrap() + "```sfr\n".len();
    let code_end = code_start + section[code_start..].find("```").unwrap();
    assert_run(
        &section[code_start..code_end],
        "USD 25138.89\nUSD 24794.52\nUSD 25000.00\n",
    );
    for needle in [
        "`day_count` returns days",
        "the divisor, 360 or 365, is the caller's",
    ] {
        assert!(section.contains(needle), "{needle}");
    }
}

#[test]
fn the_docs_name_date_for_map_keys_and_set_values() {
    let grammar = include_str!("../../../docs/grammar.md");
    assert!(!grammar.contains("no sets of anything but `int` or `string`"));
    let diagnostics = include_str!("../../../docs/diagnostics.md");
    assert!(!diagnostics.contains("on either side"));
    assert!(!diagnostics.contains("in a guard"));
}

// v0.73 with v0.71 and v0.72, on the integration.

/// The call a fix starts with, "Write `call`...".
fn written(fix: &str) -> &str {
    let start = fix.find('`').expect("a call in backticks") + 1;
    let end = start + fix[start..].find('`').expect("a closing backtick");
    &fix[start..end]
}

#[test]
fn the_date_built_ins_are_methods_with_the_same_rules() {
    let start = "a := date(2026, 1, 31)\nb := date(2026, 3, 1)\n";
    for (method, value) in [
        ("a.year()", "2026"),
        ("a.month()", "1"),
        ("a.day()", "31"),
        ("a.weekday()", "6"),
        ("a.day_of_year()", "31"),
        ("a.days_in_month()", "31"),
        ("a.start_of_month()", "2026-01-01"),
        ("a.end_of_month()", "2026-01-31"),
        ("a.add_days(3)", "2026-02-03"),
        ("a.add_days(-31)", "2025-12-31"),
        ("a.add_months(1, MonthEnd.Clamp)", "2026-02-28"),
        ("a.add_years(-2, MonthEnd.Clamp)", "2024-01-31"),
        ("a.days_between(b)", "29"),
        ("a.months_between(b, MonthEnd.Clamp)", "1"),
        ("a.day_count(b, DayCount.Thirty360European)", "31"),
        ("a.max(b)", "2026-03-01"),
        ("2024.is_leap_year()", "true"),
        ("\"2026-02-03\".parse_date().unwrap_or(a)", "2026-02-03"),
        ("a.add_days(3).add_months(1, MonthEnd.Clamp).year()", "2026"),
    ] {
        assert_run(
            &main_of(&format!("{start}echo({method})")),
            &format!("{value}\n"),
        );
    }
    // Leaving out the rule in method form is SFR-E0098, and the fix, the
    // plain call, pastes and runs.
    for (method, value) in [
        ("a.add_months(1)", "2026-02-28"),
        ("a.add_years(1)", "2027-01-31"),
        ("a.months_between(b)", "1"),
        ("a.day_count(b)", "29"),
    ] {
        let d = only_static(&main_of(&format!("{start}echo({method})")), "SFR-E0098");
        let call = written(fix_of(&d));
        assert_run(
            &main_of(&format!("{start}echo({call})")),
            &format!("{value}\n"),
        );
    }
    // `date(y, m, d)` builds a date and is not a method of an `int`.
    let d = only_static(&main_of("echo(2026.date(1, 31))"), "SFR-E0040");
    assert!(d.message.contains("date"), "{}", d.message);
}

#[test]
fn a_fix_of_date_arithmetic_pastes_and_names_a_months_between_that_compiles() {
    let start = "due := date(2026, 1, 31)\npaid := date(2026, 3, 2)\n";
    let d = only_static(&main_of(&format!("{start}echo(paid - due)")), "SFR-E0104");
    let fix = fix_of(&d);
    assert_eq!(written(fix), "days_between(due, paid)");
    assert!(
        fix.contains("`months_between(due, paid, MonthEnd.Clamp)`"),
        "{fix}"
    );
    assert_run(
        &main_of(&format!("{start}echo(days_between(due, paid))")),
        "30\n",
    );
    assert_run(
        &main_of(&format!(
            "{start}echo(months_between(due, paid, MonthEnd.Clamp))"
        )),
        "1\n",
    );
    // Parentheses around the operands: the fix is the same and pastes.
    let d = only_static(
        &main_of(&format!("{start}echo((paid) - (due))")),
        "SFR-E0104",
    );
    assert_eq!(written(fix_of(&d)), "days_between(due, paid)");
}

#[test]
fn spans_with_parentheses_keep_the_money_and_decimal_fixes_whole() {
    // v0.73 made a binary expression's span take the parentheses of its
    // operands. The chain of v0.71, `m * 0.5d * 2d`, is one SFR-E0097
    // whatever parentheses its operands have, and the fix pastes.
    for chain in [
        "m * 0.5d * 2d",
        "(m) * 0.5d * 2d",
        "(m * 0.5d) * 2d",
        "((m)) * 0.5d * (2d)",
    ] {
        let src = main_of(&format!("m := money(10.05d, \"EUR\")\necho({chain})"));
        let d = only_static(&src, "SFR-E0097");
        assert_eq!(
            written(fix_of(&d)),
            "mul(m, 0.5d * 2d, Rounding.HalfUp)",
            "{chain}"
        );
        // The span covers the product as written, so the fix replaces it.
        let line = src.lines().nth(2).unwrap();
        let start = d.span.start.column as usize - 1;
        let end = d.span.end.column as usize - 1;
        let covered: String = line.chars().skip(start).take(end - start).collect();
        assert_eq!(
            covered.matches('(').count(),
            covered.matches(')').count(),
            "{chain}: {covered}"
        );
        assert_run(
            &main_of("m := money(10.05d, \"EUR\")\necho(mul(m, 0.5d * 2d, Rounding.HalfUp))"),
            "EUR 10.05\n",
        );
    }
    // SFR-E0099 and SFR-E0100 quote and rewrite the operands as written.
    let src = main_of(
        "m := money(10.05d, \"EUR\")\nrate := 4d\necho(mul(m, (rate / 1200d), Rounding.HalfUp))",
    );
    let d = only_static(&src, "SFR-E0099");
    assert_eq!(
        written(fix_of(&d)),
        "prorate(m, rate, 1200d, Rounding.HalfUp)"
    );
    assert_run(
        &main_of("m := money(10.05d, \"EUR\")\nrate := 4d\necho(prorate(m, rate, 1200d, Rounding.HalfUp))"),
        "EUR 0.03\n",
    );
    let src = main_of("tiny := 0.0000000001d\necho((tiny) * (tiny))");
    let d = assert_runtime(&src, "SFR-E0100");
    assert!(
        fix_of(&d).contains("`mul(tiny, tiny, 18, Rounding.HalfUp)`"),
        "{}",
        fix_of(&d)
    );
}
