//! Borrow rules from docs/memory-safety.md (v0.4). Positive and negative.
//!
//! References are second-class: `&T` and `&mut T` only appear as parameter
//! types, and `&x` / `&mut x` only appear as a call argument or as the source of
//! a `for` loop. A loan therefore never outlives the call or loop that made it.

use sarfarc::{check_source, format_source, render_human, run_source, Report};

fn assert_run(src: &str, expected: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        report.ok,
        "expected success, got\n{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected);
}

fn assert_static(src: &str, id: &str) -> Report {
    let report = check_source("test.sfr", src);
    assert!(
        report.diagnostics.iter().any(|d| d.id == id),
        "expected {id} in {}",
        render_human(&report.diagnostics)
    );
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert_eq!(executed.stdout, "");
    report
}

// ---------------------------------------------------------------- allowed

#[test]
fn shared_borrow_leaves_the_caller_owner_usable() {
    assert_run(
        "\
shout(s: &string) -> string {
    return \"{s}!\"
}

main {
    title := \"hi\"
    echo(shout(&title))
    echo(title)
}
",
        "hi!\nhi\n",
    );
}

#[test]
fn mutable_borrow_writes_an_element_back_to_the_caller() {
    assert_run(
        "\
bump(xs: &mut [int]) -> int {
    xs[0] = xs[0] + 1
    return xs[0]
}

main {
    mut nums := [1, 2]
    echo(bump(&mut nums))
    echo(nums)
}
",
        "2\n[2, 2]\n",
    );
}

#[test]
fn mutable_borrow_can_replace_the_whole_value() {
    assert_run(
        "\
rename(s: &mut string) -> int {
    s = \"new\"
    return 0
}

main {
    mut name := \"old\"
    rename(&mut name)
    echo(name)
}
",
        "new\n",
    );
}

#[test]
fn borrowing_an_outer_value_inside_a_loop_is_not_a_move() {
    assert_run(
        "\
shout(s: &string) -> string {
    return \"{s}!\"
}

main {
    title := \"go\"
    repeat 2 {
        echo(shout(&title))
    }
    for n in [1, 2] {
        echo(shout(&title))
    }
    echo(title)
}
",
        "go!\ngo!\ngo!\ngo!\ngo\n",
    );
}

#[test]
fn a_borrow_can_be_passed_on() {
    assert_run(
        "\
inner(s: &string) -> string {
    return clone(s)
}

outer(s: &string) -> string {
    return inner(&s)
}

set_second(xs: &mut [int]) -> int {
    xs[1] = 7
    return 0
}

relay(xs: &mut [int]) -> int {
    return set_second(&mut xs)
}

main {
    word := \"pass\"
    echo(outer(&word))
    mut nums := [1, 2, 3]
    relay(&mut nums)
    echo(nums)
}
",
        "pass\n[1, 7, 3]\n",
    );
}

#[test]
fn two_shared_borrows_of_one_value_are_allowed() {
    assert_run(
        "\
same(a: &string, b: &string) -> bool {
    return a == b
}

main {
    t := \"x\"
    echo(same(&t, &t))
}
",
        "true\n",
    );
}

#[test]
fn borrowed_values_are_read_like_their_owner() {
    assert_run(
        "\
add_one(n: &int) -> int {
    return n + 1
}

first(xs: &[string]) -> string {
    return clone(xs[0])
}

is_pair(xs: &[int]) -> bool {
    return xs == [1, 2]
}

main {
    n := 41
    echo(add_one(&n))
    words := [\"a\", \"b\"]
    echo(first(&words))
    nums := [1, 2]
    echo(is_pair(&nums))
}
",
        "42\na\ntrue\n",
    );
}

#[test]
fn for_over_a_borrow_keeps_the_array() {
    assert_run(
        "\
main {
    words := [\"red\", \"blue\"]
    for w in &words {
        echo(\"color {w}\")
    }
    echo(words)
}
",
        "color red\ncolor blue\n[\"red\", \"blue\"]\n",
    );
}

#[test]
fn for_over_a_borrow_can_run_inside_another_loop() {
    assert_run(
        "\
main {
    nums := [1, 2]
    repeat 2 {
        for n in &nums {
            echo(n)
        }
    }
}
",
        "1\n2\n1\n2\n",
    );
}

#[test]
fn reading_a_string_element_does_not_move_it() {
    assert_run(
        "\
main {
    words := [\"a\", \"b\"]
    echo(words[1])
    echo(\"first is {words[0]}\")
    echo(words[0] == \"a\")
    echo(words)
}
",
        "b\nfirst is a\ntrue\n[\"a\", \"b\"]\n",
    );
}

#[test]
fn formatter_keeps_borrow_syntax() {
    let src = "\
bump(xs: &mut [int], label: &string) -> int {
    xs[0] = 1
    return 0
}

main {
    mut nums := [0]
    name := \"n\"
    bump(&mut nums, &name)
    for x in &nums {
        echo(x)
    }
}
";
    let formatted = format_source("test.sfr", src).expect("formats");
    assert_eq!(formatted, src);
}

// ---------------------------------------------------------------- rejected

#[test]
fn reference_types_are_only_parameter_types() {
    assert_static(
        "\
main {
    x: [&int] := []
    echo(1)
}
",
        "SFR-E0031",
    );
    assert_static(
        "\
count(xs: [&int]) -> int {
    return 0
}

main {
    echo(1)
}
",
        "SFR-E0031",
    );
}

#[test]
fn a_borrow_is_only_a_call_argument_or_a_for_source() {
    assert_static(
        "\
main {
    x := \"a\"
    y := [&x]
    echo(1)
}
",
        "SFR-E0032",
    );
    assert_static(
        "\
main {
    x := \"a\"
    echo(&x)
}
",
        "SFR-E0032",
    );
    assert_static(
        "\
show(n: &int) -> int {
    return n
}

main {
    echo(show(&(1 + 2)))
}
",
        "SFR-E0032",
    );
}

#[test]
fn mutable_borrow_needs_a_mutable_owner() {
    assert_static(
        "\
clear(s: &mut string) -> int {
    s = \"\"
    return 0
}

main {
    name := \"fixed\"
    clear(&mut name)
}
",
        "SFR-E0033",
    );
    assert_static(
        "\
nested(s: &string) -> int {
    return clear(&mut s)
}

clear(s: &mut string) -> int {
    s = \"\"
    return 0
}

main {
    echo(1)
}
",
        "SFR-E0033",
    );
}

#[test]
fn a_shared_borrow_cannot_be_written_through() {
    assert_static(
        "\
clear(s: &string) -> int {
    s = \"\"
    return 0
}

main {
    echo(1)
}
",
        "SFR-E0033",
    );
    assert_static(
        "\
zero(xs: &[int]) -> int {
    xs[0] = 0
    return 0
}

main {
    echo(1)
}
",
        "SFR-E0033",
    );
}

#[test]
fn a_value_cannot_be_moved_out_of_a_borrow() {
    assert_static(
        "\
take(s: [string]) -> [string] {
    return s
}

relay(s: &[string]) -> [string] {
    return take(s)
}

main {
    echo(1)
}
",
        "SFR-E0034",
    );
    assert_static(
        "\
keep(s: &[string]) -> [string] {
    t := s
    return t
}

main {
    echo(1)
}
",
        "SFR-E0034",
    );
    // `for x in xs` over a borrow loops over the borrow since v0.72 (see
    // `friction.rs`); its element is then a borrow, and keeping one that
    // is not copied still moves it out.
    assert_static(
        "\
each(xs: &[[int]]) -> [[int]] {
    out: [[int]] := []
    mut all := out
    for x in xs {
        push(&mut all, x)
    }
    return all
}

main {
    echo(1)
}
",
        "SFR-E0034",
    );
    assert_static(
        "\
take(s: [string]) -> [string] {
    return s
}

main {
    words := [[\"a\"]]
    for w in &words {
        echo(take(w))
    }
}
",
        "SFR-E0034",
    );
}

#[test]
fn a_mutable_borrow_is_exclusive_within_its_call() {
    assert_static(
        "\
both(a: &mut [int], b: &[int]) -> int {
    return 0
}

main {
    mut xs := [1]
    echo(both(&mut xs, &xs))
}
",
        "SFR-E0035",
    );
    // Since v0.72 an argument after a `&mut` first argument may read the
    // value (the read is done before the callee runs), but the value is
    // still not moved next to the loan, and a `&mut` loan that is not the
    // first argument is still the only mention.
    assert_static(
        "\
set(a: &mut [int], n: int) -> int {
    return 0
}

size(xs: [int]) -> int {
    return len(xs)
}

main {
    mut xs := [1]
    echo(set(&mut xs, size(xs)))
}
",
        "SFR-E0035",
    );
    assert_static(
        "\
set(n: int, a: &mut [int]) -> int {
    return 0
}

main {
    mut xs := [1]
    echo(set(xs[0], &mut xs))
}
",
        "SFR-E0035",
    );
    assert_run(
        "\
set(a: &mut [int], n: int) -> int {
    a[0] = n + 1
    return a[0]
}

main {
    mut xs := [1]
    echo(set(&mut xs, xs[0]))
    echo(xs)
}
",
        "2\n[2]\n",
    );
    assert_static(
        "\
twice(a: &mut string, b: &mut string) -> int {
    return 0
}

main {
    mut s := \"a\"
    echo(twice(&mut s, &mut s))
}
",
        "SFR-E0035",
    );
}

#[test]
fn a_shared_borrow_cannot_be_moved_in_the_same_call() {
    assert_static(
        "\
take(s: [string]) -> [string] {
    return s
}

pair(a: &[string], b: [string]) -> int {
    return 0
}

main {
    s := [\"a\"]
    echo(pair(&s, take(s)))
}
",
        "SFR-E0035",
    );
}

#[test]
fn a_loop_borrow_blocks_mutation_of_the_array() {
    assert_static(
        "\
main {
    mut xs := [1, 2]
    for x in &xs {
        xs[0] = x
    }
}
",
        "SFR-E0035",
    );
    assert_static(
        "\
main {
    mut xs := [1, 2]
    for x in &xs {
        xs = [3]
    }
}
",
        "SFR-E0035",
    );
    assert_static(
        "\
grow(xs: &mut [int]) -> int {
    return 0
}

main {
    mut xs := [1, 2]
    for x in &xs {
        grow(&mut xs)
    }
}
",
        "SFR-E0035",
    );
}

#[test]
fn a_shadowing_binding_inside_a_loop_borrow_may_be_mutated() {
    assert_run(
        "\
main {
    xs := [1, 2]
    for x in &xs {
        mut xs := [0]
        xs[0] = x
        echo(xs)
    }
}
",
        "[1]\n[2]\n",
    );
}

#[test]
fn passing_an_owner_where_a_borrow_is_expected_suggests_the_borrow() {
    // Since v0.72 a place is lent where `&T` is expected, so the borrow
    // that still has to be written is `&mut`.
    let report = assert_static(
        "\
shout(s: &mut string) -> string {
    s = \"{s}!\"
    return s
}

main {
    mut title := \"hi\"
    echo(shout(title))
}
",
        "SFR-E0008",
    );
    let diag = &report.diagnostics[0];
    assert_eq!(diag.expected_type.as_deref(), Some("&mut string"));
    assert_eq!(diag.actual_type.as_deref(), Some("string"));
    assert!(
        diag.suggested_fix
            .as_deref()
            .unwrap_or("")
            .contains("&mut title"),
        "{:?}",
        diag.suggested_fix
    );
    // A value without a name is not lent: the fix says to name it.
    let report = assert_static(
        "\
shout(s: &string) -> string {
    return \"{s}!\"
}

main {
    echo(shout(\"hi\" + \"!\"))
}
",
        "SFR-E0008",
    );
    let diag = &report.diagnostics[0];
    assert_eq!(diag.expected_type.as_deref(), Some("&string"));
    assert!(
        diag.suggested_fix
            .as_deref()
            .unwrap_or("")
            .contains("`&name`"),
        "{:?}",
        diag.suggested_fix
    );
    // The place itself is lent, and stays usable.
    assert_run(
        "\
shout(s: &string) -> string {
    return \"{s}!\"
}

main {
    title := \"hi\"
    echo(shout(title))
    echo(title)
}
",
        "hi!\nhi\n",
    );
}

#[test]
fn borrow_kinds_must_match_the_parameter() {
    assert_static(
        "\
shout(s: &string) -> string {
    return \"{s}!\"
}

main {
    mut title := \"hi\"
    echo(shout(&mut title))
}
",
        "SFR-E0008",
    );
}

#[test]
fn borrowing_a_moved_value_is_use_after_move() {
    assert_static(
        "\
take(s: [string]) -> [string] {
    return s
}

show(s: &[string]) -> [string] {
    return clone(s)
}

main {
    s := [\"a\"]
    t := take(s)
    echo(show(&s))
}
",
        "SFR-E0028",
    );
}
