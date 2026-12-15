//! v0.68: `string` is a plain value, copied like `int`, `decimal`, and
//! `money`. Passing, assigning, returning, capturing, or binding a string
//! never moves it, and a string can be read out of a borrowed array, map,
//! struct, tuple, `Option`, or enum payload. Arrays, maps, sets, structs,
//! tuples, enums, and `dyn` values that hold strings still move as a whole.
//! Several programs here are reduced from first attempts in the accounting
//! benchmark (bench/accounting) that failed only on string moves.

use sarfarc::{check_source, render_human, run_source};

fn assert_run(src: &str, expected: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        report.ok,
        "expected success, got\n{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected);
}

fn assert_static(src: &str, id: &str) -> sarfarc::Diagnostic {
    let report = check_source("test.sfr", src);
    let found = report.diagnostics.iter().find(|d| d.id == id).cloned();
    let Some(found) = found else {
        panic!("expected {id} in {}", render_human(&report.diagnostics));
    };
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert_eq!(executed.stdout, "");
    found
}

#[test]
fn passing_a_string_to_a_function_leaves_it_usable() {
    // Reduced from t01_invoice_vat r1 a1: `currency` passed twice.
    assert_run(
        "\
minor_places(currency: string) -> int {
    if currency == \"JPY\" {
        return 0
    }
    return 2
}

main {
    currency := \"EUR\"
    places := minor_places(currency)
    net := money(round_to(10.005d, places), currency)
    vat := money(round_to(1.9d, places), currency)
    echo(net)
    echo(vat)
    echo(currency)
}
",
        "EUR 10.01\nEUR 1.90\nEUR\n",
    );
}

#[test]
fn assigning_and_returning_a_string_copies_it() {
    assert_run(
        "\
keep(s: string) -> string {
    return s
}

main {
    a := \"hi\"
    b := a
    c := keep(a)
    d := keep(keep(b))
    echo(\"{a} {b} {c} {d}\")
}
",
        "hi hi hi hi\n",
    );
}

#[test]
fn changing_one_string_never_changes_another() {
    assert_run(
        "\
append(s: string) -> string {
    mut t := s
    t = t + \"!\"
    return t
}

main {
    mut a := \"x\"
    b := a
    a = a + \"y\"
    mut c := b
    c = c + \"z\"
    d := append(c)
    mut names := [a, b]
    names[0] = names[0] + \"0\"
    echo(\"{a} {b} {c} {d} {names}\")
}
",
        "xy x xz xz! [\"xy0\", \"x\"]\n",
    );
}

#[test]
fn a_string_field_read_out_of_a_struct_leaves_the_struct_whole() {
    // Reduced from t05_vat_treatment r1 a1 and the `d := inv.due_date` shape.
    assert_run(
        "\
struct Invoice {
    number: int,
    due_date: string,
    treatment: string
}

year_of(date: string) -> string {
    return slice(date, 0, 4)
}

show(inv: &Invoice) -> string {
    d := inv.due_date
    return \"{inv.number} {year_of(d)} {year_of(inv.due_date)}\"
}

retag(inv: &mut Invoice, t: string) -> string {
    old := inv.treatment
    inv.treatment = t
    return old
}

main {
    treatment := \"EXPORT\"
    mut inv := Invoice(number: 7, due_date: \"2026-01-31\", treatment: treatment)
    echo(show(&inv))
    d := inv.due_date
    echo(retag(&mut inv, treatment + \"-EU\"))
    echo(\"{d} {inv.treatment} {treatment}\")
}
",
        "7 2026 2026\nEXPORT\n2026-01-31 EXPORT-EU EXPORT\n",
    );
}

#[test]
fn a_string_element_read_out_of_an_array_leaves_the_array_whole() {
    // Reduced from t04_cash_application r1 a1: `part_to_int(parts[0])`.
    assert_run(
        "\
part_to_int(s: string) -> int {
    return parse_int(s).unwrap_or(0)
}

days_of(date: string) -> int {
    parts := split(date, \"-\")
    y := part_to_int(parts[0])
    m := part_to_int(parts[1])
    first := parts[2]
    return y * 400 + m * 31 + part_to_int(first) + len(parts)
}

pick(xs: &[string], i: int) -> string {
    return xs[i]
}

main {
    echo(days_of(\"2026-03-05\"))
    words := [\"a\", \"b\"]
    w := words[1]
    echo(\"{w} {pick(&words, 0)} {words}\")
}
",
        "810501\nb a [\"a\", \"b\"]\n",
    );
}

#[test]
fn a_borrowing_loop_passes_its_strings_by_value() {
    assert_run(
        "\
shout(s: string) -> string {
    return s + \"!\"
}

main {
    names := [\"ada\", \"bob\"]
    mut out: [string] := []
    for name in &names {
        push(&mut out, shout(name))
        kept := name
        push(&mut out, kept)
    }
    for i, name in &names {
        push(&mut out, \"{i}{shout(name)}\")
    }
    echo(out)
    echo(names)
}
",
        "[\"ada!\", \"ada\", \"bob!\", \"bob\", \"0ada!\", \"1bob!\"]\n[\"ada\", \"bob\"]\n",
    );
}

#[test]
fn map_keys_and_values_read_out_of_a_borrowing_loop() {
    assert_run(
        "\
tag(s: string) -> string {
    return \"<{s}>\"
}

main {
    m: Map[string, string] := {\"a\": \"x\", \"b\": \"y\"}
    mut keys: [string] := []
    for k, v in &m {
        push(&mut keys, tag(k))
        push(&mut keys, v)
    }
    mut n: Map[string, string] := {}
    for k, v in &m {
        n.insert(k, v)
    }
    echo(keys)
    echo(m == n)
}
",
        "[\"<a>\", \"x\", \"<b>\", \"y\"]\ntrue\n",
    );
}

#[test]
fn tuple_and_option_and_enum_parts_read_out() {
    assert_run(
        "\
enum Entry {
    Debit(account: string, cents: int),
    Note(text: string)
}

account_of(e: &Entry) -> string {
    return match e {
        Debit(account, cents) { account }
        Note(text) { text }
    }
}

first(o: &Option[string]) -> string {
    match o {
        Some(value) { return value }
        None { return \"none\" }
    }
}

main {
    t := (1, \"one\")
    s := t.1
    echo(\"{s} {t}\")
    e := Entry.Debit(account: \"1200\", cents: 5)
    echo(account_of(&e))
    echo(account_of(&e))
    o := Option.Some(value: \"x\")
    echo(first(&o))
    echo(o)
}
",
        "one (1, \"one\")\n1200\n1200\nx\nOption.Some(value: \"x\")\n",
    );
}

#[test]
fn a_closure_captures_a_copy_of_a_string() {
    assert_run(
        "\
apply(f: fn(string) -> string, s: string) -> string {
    return f(s)
}

main {
    sep := \"-\"
    join := fn(s: string) -> string { s + sep + s }
    echo(join(\"a\"))
    echo(apply(join, sep))
    echo(sep)
    word := \"w\"
    ns := [1, 2]
    xs := map(&ns, fn(n: int) -> string { \"{word}{n}\" })
    echo(\"{xs} {word}\")
}
",
        "a-a\n---\n-\n[\"w1\", \"w2\"] w\n",
    );
}

#[test]
fn a_string_used_inside_a_loop_and_a_guard_is_not_moved() {
    assert_run(
        "\
keep(s: string) -> string {
    return s
}

main {
    prefix := \"n\"
    mut out: [string] := []
    for i in 0..3 {
        push(&mut out, keep(prefix))
    }
    mut k := 0
    while keep(prefix) == \"n\" && k < 2 {
        k = k + 1
    }
    word := \"a\"
    r := match 1 {
        x if keep(word) == \"a\" { x }
        else { 0 }
    }
    echo(\"{out} {k} {r} {word} {prefix}\")
}
",
        "[\"n\", \"n\", \"n\"] 2 1 a n\n",
    );
}

#[test]
fn generic_trait_object_and_bound_method_uses_copy_a_string() {
    assert_run(
        "\
trait Label {
    label(self: &Self) -> string
    shout(self: Self) -> string
}

impl Label for string {
    label(self: &string) -> string {
        return \"<{self}>\"
    }

    shout(self: string) -> string {
        return self + \"!\"
    }
}

same[T](x: T) -> T {
    return x
}

main {
    s := \"x\"
    t := same(s)
    l: dyn Label := s
    shout := s.shout
    look := s.label
    echo(\"{t} {l.label()} {shout()} {look()} {s.shout()} {s}\")
}
",
        "x <x> x! <x> x! x\n",
    );
}

#[test]
fn clone_of_a_string_still_works_without_a_diagnostic() {
    let src = "\
main {
    a := \"x\"
    b := clone(a)
    echo(b + a)
}
";
    let report = check_source("test.sfr", src);
    assert!(
        report.diagnostics.is_empty(),
        "{}",
        render_human(&report.diagnostics)
    );
    assert_run(src, "xx\n");
}

#[test]
fn composites_that_hold_strings_still_move_as_a_whole() {
    let moved = assert_static(
        "\
main {
    names := [\"a\"]
    other := names
    echo(names)
}
",
        "SFR-E0028",
    );
    assert_eq!(moved.expected_type.as_deref(), Some("[string]"));
    assert_static(
        "\
struct Person {
    name: string
}

main {
    p := Person(name: \"a\")
    q := p
    echo(p)
}
",
        "SFR-E0028",
    );
    assert_static(
        "\
main {
    t := (1, \"a\")
    u := t
    echo(t)
}
",
        "SFR-E0028",
    );
    assert_static(
        "\
main {
    o := Option.Some(value: \"a\")
    p := o
    echo(o)
}
",
        "SFR-E0028",
    );
    assert_static(
        "\
main {
    m: Map[string, string] := {\"a\": \"b\"}
    n := m
    echo(m)
}
",
        "SFR-E0028",
    );
}

#[test]
fn non_copy_parts_still_cannot_move_out_of_stored_or_borrowed_values() {
    let element = assert_static(
        "\
struct Person {
    name: string
}

main {
    people := [Person(name: \"a\")]
    p := people[0]
}
",
        "SFR-E0029",
    );
    assert!(
        element
            .suggested_fix
            .as_deref()
            .unwrap_or("")
            .contains("string"),
        "the fix names string among the copied types: {:?}",
        element.suggested_fix
    );
    assert_static(
        "\
main {
    grid := [[\"a\"]]
    row := grid[0]
}
",
        "SFR-E0029",
    );
    assert_static(
        "\
keep(xs: [string]) -> [string] {
    return xs
}

relay(xs: &[string]) -> [string] {
    return keep(xs)
}

main {
    words := [\"a\"]
    echo(relay(&words))
}
",
        "SFR-E0034",
    );
    assert_static(
        "\
main {
    words := [\"a\"]
    for i in 0..2 {
        other := words
    }
}
",
        "SFR-E0030",
    );
}

#[test]
fn a_string_read_from_a_returned_borrow_is_a_copy() {
    assert_run(
        "\
first(xs: &[string]) -> &string {
    return &xs[0]
}

keep(s: string) -> string {
    return s
}

main {
    xs := [\"a\", \"b\"]
    s := keep(first(&xs))
    echo(\"{s} {xs}\")
}
",
        "a [\"a\", \"b\"]\n",
    );
}

#[test]
fn a_struct_pattern_and_a_tuple_pattern_copy_their_string_parts_out_of_a_borrow() {
    assert_run(
        "\
struct Line {
    account: string,
    cents: int
}

main {
    lines := [Line(account: \"1200\", cents: 5), Line(account: \"4000\", cents: 7)]
    mut seen: [string] := []
    for Line(account, cents) in &lines {
        push(&mut seen, account)
    }
    pairs := [(\"a\", 1)]
    for (name, n) in &pairs {
        push(&mut seen, name)
    }
    echo(\"{seen} {len(lines)} {pairs}\")
}
",
        "[\"1200\", \"4000\", \"a\"] 2 [(\"a\", 1)]\n",
    );
}

#[test]
fn generic_code_still_moves_a_value_of_a_type_parameter() {
    // The checker reads a generic body once, for every type, so `T` moves
    // there even when the caller passes a string.
    assert_static(
        "\
twice[T](x: T) -> [T] {
    a := x
    return [a, x]
}

main {
    echo(twice(\"a\"))
}
",
        "SFR-E0028",
    );
}

#[test]
fn programs_that_copy_strings_format_unchanged() {
    let src = "\
struct Invoice {
    due_date: string
}

keep(s: string) -> string {
    return s
}

main {
    inv := Invoice(due_date: \"2026-01-31\")
    d := inv.due_date
    parts := split(d, \"-\")
    y := parts[0]
    echo(keep(y) + keep(y))
}
";
    let formatted = sarfarc::format_source("test.sfr", src).unwrap();
    assert_eq!(formatted, src);
    assert_run(src, "20262026\n");
}

#[test]
fn fixes_copy_a_string_without_clone_and_still_clone_an_array() {
    // SFR-E0060: a closure cannot keep the loop's borrow. A string is
    // copied out of it with `copy := name`; an array still needs `clone`.
    let d = assert_static(
        "\
main {
    names := [\"a\", \"b\"]
    for name in &names {
        f := fn() -> string { return name }
        echo(f())
    }
}
",
        "SFR-E0060",
    );
    let fix = d.suggested_fix.unwrap_or_default();
    assert!(fix.contains("`copy := name`"), "{fix}");
    let d = assert_static(
        "\
main {
    rows := [[1], [2]]
    for row in &rows {
        f := fn() -> int { return row[0] }
        echo(f())
    }
}
",
        "SFR-E0060",
    );
    let fix = d.suggested_fix.unwrap_or_default();
    assert!(fix.contains("`copy := clone(row)`"), "{fix}");
    // SFR-E0091: a bound method's receiver must be a local. A string
    // element is bound with `r := xs[0]` (method_values.rs keeps the
    // `clone` for an element of a type parameter).
    let d = assert_static(
        "\
trait Label {
    label(self: &Self) -> string
}

impl Label for string {
    label(self: &string) -> string {
        return \"<{self}>\"
    }
}

main {
    xs := [\"a\"]
    f := xs[0].label
    echo(f())
}
",
        "SFR-E0091",
    );
    let fix = d.suggested_fix.unwrap_or_default();
    assert!(fix.contains("`r := xs[0]`"), "{fix}");
    assert!(!fix.contains("clone"), "{fix}");
}
