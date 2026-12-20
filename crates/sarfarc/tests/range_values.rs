//! v0.58: ranges as values, and steps. `a..b` and `a..=b` with `int`
//! bounds are values of the built-in copy type `range`, anywhere an
//! expression goes. `step(r, n)` gives the range with step `n`; a negative
//! step counts down. `len`, `contains`, `to_array`, `r.start`, `r.end`,
//! `r.step`, `==`, and `echo` work on them. An open range (`..5`, `10..`)
//! stays a pattern, and is `SFR-E0082` as a value; so is a step of a
//! literal `0`. A step of 0 found at run time is `SFR-E0047`.

use sarfarc::{
    check_source, completions_at, definition_at, format_source, references_at, rename_at,
    render_human, run_source, run_source_with, type_at, CompletionKind, Diagnostic, RunOptions,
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

/// The diagnostics of a program that must not check, after making sure it
/// does not run either.
fn diagnostics(src: &str) -> Vec<Diagnostic> {
    let report = check_source("test.sfr", src);
    assert!(!report.ok, "expected diagnostics for\n{src}");
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert_eq!(executed.stdout, "");
    report.diagnostics
}

/// The one diagnostic a program reports, which must have id `id`.
fn only(src: &str, id: &str) -> Diagnostic {
    let diags = diagnostics(src);
    assert_eq!(
        diags.len(),
        1,
        "expected only {id}, got\n{}",
        render_human(&diags)
    );
    assert_eq!(diags[0].id, id, "{}", render_human(&diags));
    diags[0].clone()
}

/// A program that checks but stops at run time with `id`, after printing
/// `stdout`.
fn stops(src: &str, id: &str, stdout: &str) -> Diagnostic {
    let checked = check_source("test.sfr", src);
    assert!(
        checked.ok,
        "expected the program to check, got\n{}",
        render_human(&checked.diagnostics)
    );
    let report = run_source("test.sfr", src);
    assert!(!report.ok, "expected a run-time error");
    assert_eq!(report.stdout, stdout);
    assert_eq!(report.diagnostics.len(), 1, "{report:?}");
    assert_eq!(
        report.diagnostics[0].id,
        id,
        "{}",
        render_human(&report.diagnostics)
    );
    report.diagnostics[0].clone()
}

/// Line and column (1-based, in Unicode scalars) of the `nth` occurrence of
/// `needle`, moved `offset` scalars into it.
fn pos_of(src: &str, needle: &str, nth: usize, offset: u32) -> (u32, u32) {
    let index = src
        .match_indices(needle)
        .nth(nth)
        .unwrap_or_else(|| panic!("`{needle}` #{nth} not found"))
        .0;
    let before = &src[..index];
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() as u32 + 1;
    (line, column + offset)
}

fn hover(src: &str, needle: &str, nth: usize, offset: u32) -> Option<String> {
    let (line, column) = pos_of(src, needle, nth, offset);
    type_at("test.sfr", src, line, column).map(|(_, ty)| ty)
}

// ---------------------------------------------------------------- values

#[test]
fn a_range_is_a_value_that_prints_as_written() {
    assert_run(
        &main_of(
            "\
r := 0..10
echo(r)
echo(1..=5)
echo(step(0..10, 2))
echo(step(10..=0, -2))
echo(step(0..10, 1))
echo(-3..3)
s: range := 2..4
echo(\"{s} and {to_string(s)}\")
echo([0..2, 5..=6])
echo((1..2, \"a\"))",
        ),
        "0..10\n1..=5\nstep(0..10, 2)\nstep(10..=0, -2)\n0..10\n-3..3\n2..4 and 2..4\n[0..2, 5..=6]\n(1..2, \"a\")\n",
    );
}

#[test]
fn a_for_loop_counts_through_a_range_value_and_its_step() {
    assert_run(
        "\
total(r: range) -> int {
    mut sum := 0
    for i in r {
        sum = sum + i
    }
    return sum
}

main {
    r := 1..=4
    echo(total(r))
    echo(total(r))
    for i in step(0..10, 3) {
        print(\"{i} \")
    }
    echo(\"\")
    for i in step(0..=9, 3) {
        print(\"{i} \")
    }
    echo(\"\")
    for i in step(10..=0, -2) {
        print(\"{i} \")
    }
    echo(\"\")
    for i in step(10..0, -3) {
        print(\"{i} \")
    }
    echo(\"\")
    for i in step(0..10, -1) {
        echo(\"never\")
    }
    for i in step(10..0, 2) {
        echo(\"never\")
    }
    empty := 5..2
    for i in empty {
        echo(\"never\")
    }
    rs := [0..2, 7..=8]
    for each in rs {
        for i in each {
            print(i)
        }
    }
    echo(\"\")
    for i in &r {
        print(i)
    }
    echo(\"\")
    echo(r)
}
",
        "10\n10\n0 3 6 9 \n0 3 6 9 \n10 8 6 4 2 0 \n10 7 4 1 \n0178\n1234\n1..=4\n",
    );
}

#[test]
fn break_and_continue_work_in_a_stepped_loop() {
    assert_run(
        &main_of(
            "\
mut seen: [int] := []
for i in step(100..=0, -5) {
    if i % 10 == 0 {
        continue
    }
    if i < 70 {
        break
    }
    push(&mut seen, i)
}
echo(seen)",
        ),
        "[95, 85, 75]\n",
    );
}

#[test]
fn len_contains_and_the_fields_of_a_range() {
    assert_run(
        &main_of(
            "\
echo(len(0..10))
echo(len(0..=10))
echo(len(5..2))
echo(len(3..=2))
echo(len(step(0..10, 3)))
echo(len(step(10..=0, -2)))
echo(len(step(0..10, -1)))
echo(contains(0..10, 0))
echo(contains(0..10, 10))
echo(contains(0..=10, 10))
echo(contains(step(0..10, 3), 9))
echo(contains(step(0..10, 3), 4))
echo(contains(step(10..=0, -2), 4))
echo(contains(step(10..=0, -2), 11))
echo(contains(step(10..=0, -2), 5))
echo(contains(-5..5, -5))
echo(contains(5..2, 3))
r := step(1..=9, 4)
echo(\"{r.start} {r.end} {r.step}\")
echo((0..3).end)
p := 2..=7
echo(p.start + p.end)
echo((0..3).step)",
        ),
        "10\n11\n0\n0\n4\n6\n0\ntrue\nfalse\ntrue\ntrue\nfalse\ntrue\nfalse\nfalse\ntrue\nfalse\n1 9 4\n3\n9\n1\n",
    );
}

#[test]
fn equal_ranges_are_written_alike() {
    assert_run(
        &main_of(
            "\
echo(0..10 == 0..10)
echo(0..=9 == 0..10)
echo(step(0..10, 1) == 0..10)
echo(step(0..10, 2) != 0..10)
echo(step(0..10, 2) == step(0..10, 2))
a := 1..3
b := a
echo(a == b)
echo(assert_eq(a, 1..3))
echo([0..1, 2..3] == [0..1, 2..3])",
        ),
        "true\nfalse\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\n",
    );
}

#[test]
fn to_array_feeds_the_prelude_functions() {
    assert_run(
        &main_of(
            "\
echo(to_array(step(1..=10, 3)))
echo(to_array(5..2))
echo(to_array(step(3..=-3, -3)))
xs := to_array(0..5)
echo(map(&xs, fn(x) { x * x }))
echo(filter(&xs, fn(x) { x % 2 == 0 }))
echo(fold(&xs, 0, fn(acc, x) { acc + x }))
echo(any(&xs, fn(x) { x > 3 }))",
        ),
        "[1, 4, 7, 10]\n[]\n[3, 0, -3]\n[0, 1, 4, 9, 16]\n[0, 2, 4]\n10\ntrue\n",
    );
}

#[test]
fn a_range_binds_looser_than_arithmetic_and_tighter_than_comparison() {
    assert_run(
        &main_of(
            "\
n := 3
echo(0..n + 1)
echo(len(0..n * 2))
r := 0..4
echo(r == 0..4)
echo(0..4 == r)
echo(-n..=n)
echo(len(-n..=n))
echo(contains(0..n, 2) && r != 0..5)",
        ),
        "0..4\n6\ntrue\ntrue\n-3..=3\n7\ntrue\n",
    );
}

#[test]
fn ranges_go_wherever_values_go() {
    assert_run(
        "\
struct Slot {
    name: string,
    hours: range
}

impl Slot {
    size(self: &Slot) -> int {
        return len(self.hours)
    }
}

widen(r: range, by: int) -> range {
    return r.start - by..r.end + by
}

trait Label {
    label(self: &Self) -> string
}

impl Label for int {
    label(self: &int) -> string {
        return \"#{self}\"
    }
}

main {
    slots := [Slot(name: \"am\", hours: 9..12), Slot(name: \"pm\", hours: 13..=17)]
    echo(map(&slots, Slot.size))
    echo(slots[1].hours.end)
    echo(slots[0])
    echo(widen(9..12, 1))
    rs := [0..2, 3..=9, step(0..10, 5)]
    echo(map(&rs, fn(r) { len(r) }))
    by_name: Map[string, range] := {\"a\": 1..2}
    echo(by_name.get(\"a\").unwrap_or(0..0))
    halve := fn(r: range) -> range { step(r, 2) }
    echo(to_array(halve(0..7)))
    for i in step(0..6, 2) {
        print(i.label())
    }
    echo(\"\")
    mut moving := 0..2
    moving = step(moving, -1)
    echo(moving)
}
",
        "[3, 5]\n17\nSlot(name: \"am\", hours: 9..12)\n8..13\n[2, 7, 2]\n1..2\n[0, 2, 4, 6]\n#0#2#4\nstep(0..2, -1)\n",
    );
}

#[test]
fn a_range_is_copied_not_moved() {
    assert_run(
        "\
show(r: range) -> int {
    return len(r)
}

grow(r: &mut range) -> int {
    r = r.start..r.end + 1
    return len(r)
}

main {
    mut r := 0..3
    a := r
    echo(show(r) + show(r) + len(a))
    f := fn() -> int { len(r) }
    echo(grow(&mut r))
    echo(f())
    echo(r)
    echo(a)
}
",
        "9\n4\n3\n0..4\n0..3\n",
    );
}

#[test]
fn a_constant_may_be_a_range() {
    assert_run(
        "\
const WEEK := 1..=7
const SHIFTS: [range] := [0..8, 8..16]

main {
    echo(len(WEEK))
    for d in WEEK {
        print(d)
    }
    echo(\"\")
    echo(SHIFTS[1].start)
}
",
        "7\n1234567\n8\n",
    );
    only(
        "const EVENS := step(0..10, 2)\n\nmain {\n    echo(EVENS)\n}\n",
        "SFR-E0062",
    );
}

#[test]
fn step_and_to_array_are_reserved_and_range_stays_a_name() {
    // Until v0.73 a program's `step` and `to_array` took the names; since
    // v0.74 a built-in function's name is reserved for it (SFR-E0007). A
    // local named like one, or like the type `range`, is still fine.
    for (source, names) in [
        (
            "step(n: int) -> int {\n    return n + 1\n}\n\nto_array(n: int) -> [int] {\n    return [n]\n}\n\nmain {\n    echo(step(1))\n    echo(to_array(4))\n}\n",
            &[("step", "a built-in function"), ("to_array", "a built-in function")][..],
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
    assert_run(
        "main {\n    range := 5\n    step := 2\n    to_array := range + step\n    echo(to_array)\n}\n",
        "7\n",
    );
}

// ---------------------------------------------------------------- errors

#[test]
fn an_open_range_is_not_a_value() {
    for (body, fix) in [
        ("x := ..5\necho(x)", "`0..5`"),
        ("x := ..=5\necho(x)", "`0..=5`"),
        ("x := 10..\necho(x)", "`10..n`"),
        ("echo(len(0..))", "`0..n`"),
        ("x := 1..=\necho(x)", "`1..=n`"),
        ("for i in 10.. {\n    echo(i)\n}", "`10..n`"),
    ] {
        let d = only(&main_of(body), "SFR-E0082");
        assert_eq!(d.category, sarfarc::Category::Type);
        assert!(d.message.contains("open range"), "{}", d.message);
        let fix_text = d.suggested_fix.clone().unwrap_or_default();
        assert!(fix_text.contains(fix), "{body}: {fix_text}");
        assert!(fix_text.contains("match"), "{fix_text}");
    }
    let d = only(&main_of("x := ..5\necho(x)"), "SFR-E0082");
    assert_eq!((d.span.start.line, d.span.start.column), (2, 10));
    // `f(..5)` reads like `Name(..base)` (v0.41), but a function takes no
    // fields, so it is an open range too.
    for src in [
        main_of("echo(len(..5))"),
        "f(n: int) -> int {\n    return n\n}\n\nmain {\n    echo(f(..5))\n}\n".to_string(),
    ] {
        let d = only(&src, "SFR-E0082");
        assert_eq!(d.message, "an open range `..5` is not a value");
        assert!(d.suggested_fix.unwrap_or_default().contains("`0..5`"));
    }
}

#[test]
fn open_ranges_stay_patterns_and_base_literals_stay_as_they_were() {
    assert_run(
        "\
struct Settings {
    port: int,
    debug: bool
}

main {
    base := Settings(port: 80, debug: false)
    dev := Settings(debug: true, ..base)
    echo(dev)
    for n in [-4, 3, 12] {
        match n {
            ..0 { echo(\"negative\") }
            0..=9 { echo(\"digit\") }
            10.. { echo(\"big\") }
            else { echo(\"never\") }
        }
    }
}
",
        "Settings(port: 80, debug: true)\nnegative\ndigit\nbig\n",
    );
}

#[test]
fn a_step_of_a_literal_zero_is_reported_before_the_run() {
    for body in [
        "echo(step(0..10, 0))",
        "echo(step(0..10, -0))",
        "for i in step(5..=1, 0) {\n    echo(i)\n}",
    ] {
        let d = only(&main_of(body), "SFR-E0082");
        assert!(d.message.contains("step of 0"), "{}", d.message);
        let fix = d.suggested_fix.unwrap_or_default();
        assert!(fix.contains("step(10..=0, -1)"), "{fix}");
    }
}

#[test]
fn a_step_of_zero_found_at_run_time_stops_the_program() {
    let d = stops(
        &main_of("n := 0\necho(\"before\")\necho(step(0..10, n))\necho(\"after\")"),
        "SFR-E0047",
        "before\n",
    );
    assert_eq!(d.category, sarfarc::Category::Runtime);
    assert!(d.message.contains("step of 0"), "{}", d.message);
    assert_eq!(d.span.start.line, 4);
}

#[test]
fn ranges_do_not_chain() {
    only(&main_of("x := 0..3..5\necho(x)"), "SFR-E0005");
}

#[test]
fn ranges_are_checked_like_other_values() {
    only(&main_of("r := 0..\"3\"\necho(r)"), "SFR-E0008");
    only(&main_of("r := 0..3.0\necho(r)"), "SFR-E0008");
    only(&main_of("r: range := [1]\necho(r)"), "SFR-E0008");
    only(&main_of("echo(0..3 < 1..4)"), "SFR-E0008");
    only(&main_of("echo(0..3 == 3)"), "SFR-E0008");
    only(&main_of("echo(contains(0..3, \"a\"))"), "SFR-E0008");
    only(&main_of("echo(step(0..3, 1.5))"), "SFR-E0008");
    only(&main_of("echo(step([1], 2))"), "SFR-E0008");
    only(&main_of("echo(to_array([1]))"), "SFR-E0008");
    only(&main_of("echo(slice(0..3, 0, 1))"), "SFR-E0008");
    only(&main_of("m: Map[range, int] := {}\necho(m)"), "SFR-E0008");
    only(&main_of("s: Set[range] := {}\necho(s)"), "SFR-E0008");
    only(&main_of("r: range[int] := 0..1\necho(r)"), "SFR-E0048");
    only(&main_of("x := -(0..3)\necho(x)"), "SFR-E0008");
    only(&main_of("x := (0..3) + (1..2)\necho(x)"), "SFR-E0008");
}

#[test]
fn a_range_has_three_read_only_fields() {
    let d = only(&main_of("r := 0..3\necho(r.size)"), "SFR-E0040");
    let fix = d.suggested_fix.unwrap_or_default();
    assert!(fix.contains("`start`, `end`, and `step`"), "{fix}");
    let d = only(&main_of("mut r := 0..3\nr.start = 1\necho(r)"), "SFR-E0012");
    let fix = d.suggested_fix.unwrap_or_default();
    assert!(fix.contains("`r = 1..r.end`"), "{fix}");
    only(
        "bump(n: &mut int) -> int {\n    n = n + 1\n    return n\n}\n\nmain {\n    mut r := 0..3\n    echo(bump(&mut r.end))\n}\n",
        "SFR-E0032",
    );
    // A range has no methods of its own; since v0.72 the built-ins that
    // take a range first can be written as methods.
    let d = only(&main_of("r := 0..3\necho(r.size())"), "SFR-E0040");
    let fix = d.suggested_fix.unwrap_or_default();
    assert!(fix.contains("len(r)"), "{fix}");
    assert_run(&main_of("r := 0..3\necho(r.len())"), "3\n");
}

#[test]
fn a_loop_over_a_range_value_has_one_name_and_no_loan() {
    let d = only(
        &main_of("r := 0..3\nfor i, x in r {\n    echo(x)\n}"),
        "SFR-E0011",
    );
    assert!(d.message.contains("no index"), "{}", d.message);
    only(
        &main_of("mut r := 0..3\nfor i in &mut r {\n    echo(i)\n}"),
        "SFR-E0011",
    );
    only(
        &main_of("r := 0..3\nfor i in r {\n    i = 2\n}"),
        "SFR-E0012",
    );
    // `for i, x in a..b` written out stays the syntax error of v0.28.
    only(&main_of("for i, x in 0..3 {\n    echo(x)\n}"), "SFR-E0005");
}

#[test]
fn a_range_implements_no_trait() {
    let src = "\
trait Show {
    show(self: &Self) -> string
}

impl Show for range {
    show(self: &Self) -> string {
        return \"r\"
    }
}

main {
    echo(1)
}
";
    let d = only(src, "SFR-E0039");
    assert_eq!(
        d.message,
        "the built-in type `range` cannot have an `impl` block"
    );
    assert_eq!((d.span.start.line, d.span.start.column), (5, 15));
    let d = only("impl range {\n    size(self: &Self) -> int {\n        return 1\n    }\n}\n\nmain {\n    echo(1)\n}\n", "SFR-E0039");
    assert!(d.suggested_fix.unwrap_or_default().contains("struct"));
}

#[test]
fn range_is_a_built_in_type_name() {
    only(
        "struct range {\n    x: int\n}\n\nmain {\n    echo(1)\n}\n",
        "SFR-E0007",
    );
}

// ---------------------------------------------------------------- limits

#[test]
fn ranges_at_the_ends_of_int_never_overflow() {
    assert_run(
        &main_of(
            "\
echo(len(0..9223372036854775807))
echo(len(step(-9223372036854775808..=9223372036854775807, 3)))
for i in step(9223372036854775800..=9223372036854775807, 3) {
    echo(i)
}
for i in step(-9223372036854775808..=9223372036854775807, 9223372036854775807) {
    echo(i)
}
for i in step(9223372036854775807..=-9223372036854775808, -9223372036854775808) {
    echo(i)
}
for i in step(-9223372036854775807..-9223372036854775808, -1) {
    echo(i)
}
echo(len(step(-9223372036854775808..=9223372036854775807, 9223372036854775807)))
echo(contains(-9223372036854775808..=9223372036854775807, 9223372036854775807))
echo(contains(step(-9223372036854775808..=9223372036854775807, 9223372036854775807), -1))
echo(contains(step(-9223372036854775808..=9223372036854775807, 9223372036854775807), 0))
echo(len(step(0..10, -9223372036854775808)))
echo(to_array(step(0..=0, -9223372036854775808)))
r := 9223372036854775807..=9223372036854775807
echo(\"{r.start} {r.end} {len(r)}\")",
        ),
        "9223372036854775807\n6148914691236517206\n9223372036854775800\n9223372036854775803\n9223372036854775806\n-9223372036854775808\n-1\n9223372036854775806\n9223372036854775807\n-1\n-9223372036854775807\n3\ntrue\ntrue\nfalse\n0\n[0]\n9223372036854775807 9223372036854775807 1\n",
    );
}

#[test]
fn a_length_beyond_int_is_an_overflow() {
    for body in [
        "echo(len(-9223372036854775808..=9223372036854775807))",
        "echo(len(-9223372036854775808..9223372036854775807))",
        "echo(len(-1..9223372036854775807))",
        "echo(len(step(-9223372036854775808..=9223372036854775807, 2)))",
    ] {
        let d = stops(
            &main_of(&format!("echo(\"x\")\n{body}")),
            "SFR-E0020",
            "x\n",
        );
        assert!(d.message.contains("len"), "{}", d.message);
    }
}

#[test]
fn to_array_refuses_more_than_a_million_numbers() {
    let src = main_of("echo(len(to_array(0..1000000)))");
    assert_run(&src, "1000000\n");
    for body in [
        "echo(to_array(0..1000001))",
        "echo(to_array(0..9223372036854775807))",
        "echo(to_array(-9223372036854775808..=9223372036854775807))",
    ] {
        let d = stops(&main_of(body), "SFR-E0047", "");
        let fix = d.suggested_fix.unwrap_or_default();
        assert!(fix.contains("for i in"), "{fix}");
    }
}

#[test]
fn the_step_limit_counts_the_turns_of_range_value_loops() {
    let options = RunOptions {
        max_steps: Some(10_000),
        ..RunOptions::default()
    };
    for body in [
        "r := 0..1000000000\nmut n := 0\nfor i in r {\n    n = n + 1\n}",
        "mut n := 0\nfor i in step(1000000000..0, -2) {\n    n = n + 1\n}",
        "mut n := 0\nfor i in 0..1000000000 {\n    n = n + 1\n}",
        // An array `to_array` builds counts its size, as other built-ins'
        // do: 100 short turns, each building 5000 numbers.
        "mut n := 0\nfor k in 0..100 {\n    xs := to_array(0..5000)\n    n = n + len(xs)\n}",
    ] {
        let report = run_source_with("loop.sfr", &main_of(body), &options);
        assert!(!report.ok);
        assert_eq!(report.diagnostics.len(), 1, "{report:?}");
        assert_eq!(report.diagnostics[0].id, "SFR-E0064");
    }
    // A short one finishes under the same limit.
    let report = run_source_with(
        "loop.sfr",
        &main_of("mut n := 0\nfor i in step(0..100, 7) {\n    n = n + i\n}\necho(n)"),
        &options,
    );
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "735\n");
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_writes_range_values_canonically() {
    let src = "\
main {
    r:range:=0 .. 10
    s := step( 10..=0 , -2 )
    echo((0..3).end)
    echo(r == (0..10))
    echo((0..10) == r)
    echo(0..(1 + 2))
    echo(s)
    for i in step(r,4) {
        echo(i)
    }
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
main {
    r: range := 0..10
    s := step(10..=0, -2)
    echo((0..3).end)
    echo(r == 0..10)
    echo(0..10 == r)
    echo(0..1 + 2)
    echo(s)
    for i in step(r, 4) {
        echo(i)
    }
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    let expected = "3\ntrue\ntrue\n0..3\nstep(10..=0, -2)\n0\n4\n8\n";
    assert_run(src, expected);
    assert_run(&formatted, expected);
}

// ---------------------------------------------------------------- editors

const NAV: &str = "\
main {
    r := step(0..10, 2)
    for i in r {
        echo(i)
    }
    echo(r.start)
    xs := to_array(r)
    echo(xs)
}
";

#[test]
fn hover_shows_range_and_the_types_of_its_parts() {
    assert_eq!(hover(NAV, "r {", 0, 0).as_deref(), Some("range"));
    assert_eq!(hover(NAV, "step(", 0, 1).as_deref(), Some("range"));
    assert_eq!(hover(NAV, "0..10", 0, 2).as_deref(), Some("range"));
    assert_eq!(hover(NAV, "start", 0, 1).as_deref(), Some("int"));
    assert_eq!(hover(NAV, "r)\n", 0, 0).as_deref(), Some("range"));
    assert_eq!(hover(NAV, "to_array", 0, 1).as_deref(), Some("[int]"));
}

#[test]
fn completion_after_a_range_offers_its_fields() {
    let src = NAV.replace("echo(r.start)", "echo(r.)");
    let (line, column) = pos_of(&src, "r.)", 0, 2);
    let found = completions_at("main.sfr", &src, line, column);
    let fields: Vec<(&str, CompletionKind, &str)> = found
        .iter()
        .map(|c| (c.label.as_str(), c.kind, c.detail.as_str()))
        .collect();
    assert_eq!(
        fields,
        vec![
            ("start", CompletionKind::Field, "int"),
            ("end", CompletionKind::Field, "int"),
            ("step", CompletionKind::Field, "int"),
        ]
    );
    let (line, column) = pos_of(NAV, "to_array", 0, 4);
    let found = completions_at("main.sfr", NAV, line, column);
    assert!(
        found
            .iter()
            .any(|c| c.label == "to_array" && c.kind == CompletionKind::Function),
        "{found:?}"
    );
    let (line, column) = pos_of(NAV, "step(", 0, 3);
    let found = completions_at("main.sfr", NAV, line, column);
    assert!(found.iter().any(|c| c.label == "step"), "{found:?}");
}

#[test]
fn definition_references_and_rename_follow_a_range_local() {
    let (line, column) = pos_of(NAV, "r.start", 0, 0);
    let loc = definition_at("main.sfr", NAV, line, column).unwrap();
    assert_eq!(
        (loc.span.start.line, loc.span.start.column),
        pos_of(NAV, "r :=", 0, 0)
    );
    let found = references_at("main.sfr", NAV, line, column, true, &[]);
    let mut starts: Vec<(u32, u32)> = found
        .iter()
        .map(|l| (l.span.start.line, l.span.start.column))
        .collect();
    starts.sort_unstable();
    let mut want = vec![
        pos_of(NAV, "r :=", 0, 0),
        pos_of(NAV, "r {", 0, 0),
        pos_of(NAV, "r.start", 0, 0),
        pos_of(NAV, "r)\n    echo(xs)", 0, 0),
    ];
    want.sort_unstable();
    assert_eq!(starts, want);
    let edits = rename_at("main.sfr", NAV, line, column, "span", &[]).unwrap();
    assert_eq!(edits.len(), 4);
    assert!(edits.iter().all(|e| e.new_text == "span"));
}

// ------------------------------------------------ with v0.56 and v0.57
//
// Added at integration: trait objects (v0.56) and symbols and signature
// help (v0.57) with range values.

#[test]
fn a_range_implements_no_trait_and_is_never_a_dyn_but_a_struct_holding_one_is() {
    let shape = "trait Shape {\n    area(self: &Self) -> int\n}\n\n";
    // `impl Trait for range` stays SFR-E0039.
    let ids: Vec<String> = diagnostics(&format!(
        "{shape}impl Shape for range {{\n    area(self: &range) -> int {{\n        return len(self)\n    }}\n}}\n\nmain {{\n    echo(1)\n}}\n"
    ))
    .into_iter()
    .map(|d| d.id)
    .collect();
    assert_eq!(ids, ["SFR-E0039"]);
    // A range does not convert to a `dyn`, alone or in an array.
    for line in ["s: dyn Shape := 0..3", "xs: [dyn Shape] := [step(0..9, 3)]"] {
        let found = diagnostics(&format!("{shape}main {{\n    {line}\n    echo(1)\n}}\n"));
        assert_eq!(found.len(), 1, "{line}: {found:?}");
        assert_eq!(found[0].id, "SFR-E0008", "{line}");
        assert_eq!(found[0].actual_type.as_deref(), Some("range"), "{line}");
        let fix = found[0].suggested_fix.clone().unwrap_or_default();
        assert!(fix.contains("A `range` cannot be a `dyn Shape`"), "{fix}");
    }
    // A struct that keeps a range implements the trait, and is a `dyn`.
    assert_run(
        &format!(
            "{shape}struct Band {{\n    r: range\n}}\n\nimpl Shape for Band {{\n    area(self: &Band) -> int {{\n        return len(self.r)\n    }}\n}}\n\nmain {{\n    xs: [dyn Shape] := [Band(r: step(0..10, 3)), Band(r: 1..=7)]\n    for x in &xs {{\n        echo(x.area())\n    }}\n    echo(xs[0])\n}}\n"
        ),
        "4\n7\nBand(r: step(0..10, 3))\n",
    );
}

#[test]
fn signature_help_and_symbols_know_the_range_built_ins_and_type() {
    let src = "const WEEK := 1..=7\n\nstruct Band {\n    r: range\n}\n\nevens(r: range) -> range {\n    return step(r, 2)\n}\n\nmain {\n    r := 0..10\n    LINE\n}\n";
    let help = |line: &str| {
        let text = src.replace("LINE", line);
        let end = text.find(line).unwrap() + line.len();
        let before = &text[..end];
        let row = before.matches('\n').count() as u32 + 1;
        let column = before.rsplit('\n').next().unwrap().chars().count() as u32 + 1;
        sarfarc::signature_help_at("main.sfr", &text, row, column)
            .map(|h| (h.label, h.active))
            .unwrap_or_else(|| panic!("no help for {line:?}"))
    };
    assert_eq!(
        help("echo(step("),
        ("step(r: range, by: int) -> range".to_string(), 0)
    );
    assert_eq!(
        help("echo(step(r, "),
        ("step(r: range, by: int) -> range".to_string(), 1)
    );
    assert_eq!(
        help("echo(to_array("),
        ("to_array(r: range) -> [int]".to_string(), 0)
    );
    // `contains` takes a string, an array, a set, or a range: the help is
    // the one the first argument picks.
    assert_eq!(
        help("echo(contains(r, "),
        ("contains(r: range, n: int) -> bool".to_string(), 1)
    );
    // `..` binds looser than `+`: the comma after `0..n + 1` is still
    // the second argument.
    assert_eq!(
        help("echo(evens(0..r.end + 1, "),
        ("evens(r: range) -> range".to_string(), 1)
    );
    // The outline: a range constant's type once the program loads, a
    // range field and parameters as written.
    let text = src.replace("LINE", "echo(evens(r))");
    let symbols = sarfarc::file_symbols_open("main.sfr", &text, &[]).unwrap();
    let signatures: Vec<&str> = symbols.iter().map(|s| s.signature.as_str()).collect();
    assert_eq!(
        signatures,
        [
            "const WEEK: range",
            "struct Band",
            "evens(r: range) -> range",
            "main"
        ]
    );
    assert_eq!(symbols[1].children[0].signature, "r: range");
    // Workspace symbols read a file with ranges. An open range as a value
    // is reported by the parser (SFR-E0082), but the file parsed whole, so
    // since v0.64 its symbols are listed too (`open_end`).
    let dir = std::env::temp_dir().join(format!(
        "sarfar-range-symbols-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.sfr"), &text).unwrap();
    std::fs::write(
        dir.join("b.sfr"),
        "open_end() -> int {\n    r := 10..\n    return 0\n}\n",
    )
    .unwrap();
    let mut names: Vec<String> = sarfarc::workspace_symbols("", std::slice::from_ref(&dir), &[])
        .into_iter()
        .map(|s| s.name)
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["Band", "WEEK", "evens", "main", "open_end", "r"]);
    let _ = std::fs::remove_dir_all(dir);
}
