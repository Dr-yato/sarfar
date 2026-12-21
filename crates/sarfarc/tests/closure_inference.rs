//! v0.45: closures with inferred signatures. A closure's parameter types and
//! result type may be left out where an expected function type gives them:
//! an argument (generic ones included), a `:=` with a declared type, a
//! `return`, a struct field, an assignment, an element of a typed array.
//! The result type is inferred from the body when nothing gives it.

use sarfarc::{
    check_source, format_source, render_human, run_source, test_source_opts, type_at, Category,
    Diagnostic, RunOptions, TestOptions,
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

// ---------------------------------------------------------------- the prelude

#[test]
fn map_filter_and_fold_take_closures_without_types() {
    assert_run(
        "\
main {
    nums := [1, 2, 3, 4]
    echo(map(&nums, fn(x) { x * 2 }))
    echo(filter(&nums, fn(n) { n % 2 == 0 }))
    echo(fold(&nums, 0, fn(sum, n) { sum + n }))
    echo(any(&nums, fn(n) { n > 3 }))
    echo(all(&nums, fn(n) { n > 3 }))
    echo(count(&nums, fn(n) { n > 1 }))
    echo(position(&nums, fn(n) { n == 3 }))
}
",
        "[2, 4, 6, 8]\n[2, 4]\n10\ntrue\nfalse\n3\nOption.Some(value: 2)\n",
    );
}

#[test]
fn the_result_type_of_map_comes_from_the_closure_body() {
    assert_run(
        "\
main {
    nums := [1, 2]
    labels := map(&nums, fn(n) { \"#{n}\" })
    echo(labels)
    echo(fold(&labels, \"\", fn(acc, s) { acc + s }))
    pairs := map(&nums, fn(n) { (n, n * n) })
    echo(pairs)
}
",
        "[\"#1\", \"#2\"]\n#1#2\n[(1, 1), (2, 4)]\n",
    );
}

#[test]
fn sort_by_takes_a_comparison_without_types() {
    assert_run(
        "\
struct Person {
    name: string,
    age: int
}

main {
    mut people := [Person(name: \"Ada\", age: 36), Person(name: \"Bo\", age: 9), Person(name: \"Cy\", age: 20)]
    sort_by(&mut people, fn(a, b) { a.age < b.age })
    names := map(&people, fn(p) { clone(p.name) })
    echo(names)
}
",
        "[\"Bo\", \"Cy\", \"Ada\"]\n",
    );
}

#[test]
fn an_expected_result_type_fixes_the_closure_result() {
    assert_run(
        "\
main {
    nums := [3, 4]
    words: [string] := map(&nums, fn(n) { to_string(n) })
    echo(words)
}
",
        "[\"3\", \"4\"]\n",
    );
}

// ---------------------------------------------------------------- combinators

#[test]
fn option_combinators_take_closures_without_types() {
    assert_run(
        "\
main {
    some := Option.Some(value: 41)
    none: Option[int] := Option.None
    echo(some.map(fn(n) { n + 1 }))
    echo(some.map(fn(n) { \"n={n}\" }))
    echo(some.and_then(fn(n) { if n > 40 { Option.Some(value: n * 2) } else { Option.None } }))
    echo(some.filter(fn(n) { n % 2 == 0 }))
    echo(none.map(fn(n) { n + 1 }).is_none())
    echo(none.unwrap_or_else(fn() { 7 }))
}
",
        "Option.Some(value: 42)\nOption.Some(value: \"n=41\")\nOption.Some(value: 82)\nOption.None\ntrue\n7\n",
    );
}

#[test]
fn a_result_literal_learns_the_known_part_of_the_expected_result() {
    // `and_then` expects `fn(int) -> Result[U, string]`: `Result.Ok` takes
    // `string` for its error type from there, and gives `U`.
    assert_run(
        "\
main {
    r := parse_int(\"20\")
    echo(r.and_then(fn(n) { Result.Ok(value: n + 1) }))
    checked := r.and_then(fn(n) {
        if n < 0 {
            return Result.Ok(value: 0)
        }
        if n > 10 { Result.Ok(value: n * 2) } else { Result.Err(error: \"too small\") }
    })
    echo(checked)
    echo(parse_int(\"5\").and_then(fn(n) { if n > 10 { Result.Ok(value: n) } else { Result.Err(error: \"too small\") } }))
}
",
        "Result.Ok(value: 21)\nResult.Ok(value: 40)\nResult.Err(error: \"too small\")\n",
    );
}

#[test]
fn result_combinators_take_closures_without_types() {
    assert_run(
        "\
main {
    good := parse_int(\"21\")
    bad := parse_int(\"x\")
    echo(good.map(fn(n) { n * 2 }))
    echo(bad.map_err(fn(e) { len(e) }).is_err())
    echo(bad.unwrap_or_else(fn(e) { 0 - len(e) }) < 0)
    echo(good.and_then(fn(n) -> Result[int, string] { Result.Ok(value: n + 1) }))
}
",
        "Result.Ok(value: 42)\ntrue\ntrue\nResult.Ok(value: 22)\n",
    );
}

// ---------------------------------------------------------------- other sites

#[test]
fn a_declared_function_type_on_a_binding_gives_the_types() {
    assert_run(
        "\
main {
    double: fn(int) -> int := fn(x) { x * 2 }
    join: fn(string, int) -> string := fn(s, n) { \"{s}{n}\" }
    echo(double(21))
    echo(join(\"v\", 2))
}
",
        "42\nv2\n",
    );
}

#[test]
fn a_returned_closure_takes_the_function_s_result_type() {
    assert_run(
        "\
adder(n: int) -> fn(int) -> int {
    return fn(x) { x + n }
}

main {
    add5 := adder(5)
    echo(add5(10))
}
",
        "15\n",
    );
}

#[test]
fn a_struct_field_of_function_type_gives_the_types() {
    assert_run(
        "\
struct Rule {
    name: string,
    check: fn(int) -> bool
}

main {
    rules := [Rule(name: \"adult\", check: fn(n) { n >= 18 }), Rule(name: \"even\", check: fn(n) { n % 2 == 0 })]
    for rule in &rules {
        echo(\"{rule.name}: {rule.check(20)}\")
    }
}
",
        "adult: true\neven: true\n",
    );
}

#[test]
fn assignments_typed_arrays_and_function_values_give_the_types() {
    assert_run(
        "\
main {
    mut step: fn(int) -> int := fn(x) { x + 1 }
    step = fn(x) { x * 10 }
    echo(step(4))
    steps: [fn(int) -> int] := [fn(x) { x + 1 }, fn(x) { x * 2 }]
    echo(steps[1](8))
    twice: fn(fn(int) -> int, int) -> int := fn(f, x) { f(f(x)) }
    echo(twice(fn(x) { x + 3 }, 1))
}
",
        "40\n16\n7\n",
    );
}

#[test]
fn places_maps_tuples_variants_and_branches_give_the_types() {
    assert_run(
        "\
struct Button {
    label: string,
    on_press: fn(int) -> int
}

main {
    mut button := Button(label: \"ok\", on_press: fn(n) { n })
    button.on_press = fn(n) { n * 100 }
    echo(button.on_press(2))
    table: Map[string, fn(int) -> int] := {\"inc\": fn(x) { x + 1 }, \"neg\": fn(x) { 0 - x }}
    echo(table.get(\"neg\").map(fn(f) { f(5) }))
    pair: (fn(int) -> bool, int) := (fn(n) { n > 1 }, 2)
    test := pair.0
    echo(test(pair.1))
    maybe: Option[fn(string) -> int] := Option.Some(value: fn(s) { len(s) })
    echo(maybe.map(fn(f) { f(\"four\") }))
    loud := true
    shout: fn(string) -> string := if loud { fn(s) { s + \"!\" } } else { fn(s) { s } }
    echo(shout(\"hey\"))
}
",
        "200\nOption.Some(value: -5)\ntrue\nOption.Some(value: 4)\nhey!\n",
    );
}

#[test]
fn a_closure_returning_a_closure_passes_the_expected_type_down() {
    assert_run(
        "\
main {
    add: fn(int) -> fn(int) -> int := fn(a) { fn(b) { a + b } }
    echo(add(2)(3))
    make := fn(n: int) { fn(x: int) { x * n } }
    echo(make(4)(5))
}
",
        "5\n20\n",
    );
}

#[test]
fn only_the_result_type_may_be_left_out_without_an_expected_type() {
    assert_run(
        "\
main {
    triple := fn(x: int) { x * 3 }
    echo(triple(5))
    sign := fn(n: int) {
        if n < 0 {
            return \"negative\"
        }
        \"not negative\"
    }
    echo(sign(-1))
    echo(sign(1))
}
",
        "15\nnegative\nnot negative\n",
    );
}

#[test]
fn a_return_sets_the_result_type_for_the_rest_of_the_body() {
    assert_run(
        "\
main {
    first_big := fn(xs: [int]) {
        for x in xs {
            if x > 10 {
                return Option.Some(value: x)
            }
        }
        Option.None
    }
    echo(first_big([3, 12, 40]))
    echo(first_big([1]))
}
",
        "Option.Some(value: 12)\nOption.None\n",
    );
}

#[test]
fn question_mark_works_in_a_closure_whose_result_is_inferred() {
    assert_run(
        "\
main {
    half := fn(text: string) {
        n := parse_int(text).ok()?
        Option.Some(value: n / 2)
    }
    echo(half(\"8\"))
    echo(half(\"x\"))
}
",
        "Option.Some(value: 4)\nOption.None\n",
    );
}

// ---------------------------------------------------------------- generics

#[test]
fn a_closure_before_the_argument_that_fixes_its_type_still_infers() {
    assert_run(
        "\
apply[T](f: fn(T) -> T, x: T) -> T {
    return f(x)
}

struct Check[T] {
    test: fn(T) -> bool,
    sample: T
}

main {
    echo(apply(fn(x) { x + 1 }, 41))
    echo(apply(fn(s) { s + \"!\" }, \"hi\"))
    check := Check(test: fn(v) { v > 2 }, sample: 5)
    echo(check.test(check.sample))
}
",
        "42\nhi!\ntrue\n",
    );
}

#[test]
fn one_closure_s_result_can_fix_another_closure_s_parameters() {
    assert_run(
        "\
pipe[A, B, C](g: fn(B) -> C, f: fn(A) -> B, x: A) -> C {
    return g(f(x))
}

main {
    echo(pipe(fn(b) { \"<{b}>\" }, fn(a) { a * 2 }, 21))
}
",
        "<42>\n",
    );
}

#[test]
fn waiting_closures_do_not_change_the_order_arguments_run_in() {
    assert_run(
        "\
say(n: int) -> int {
    echo(n)
    return n
}

first[T](f: fn(T) -> T, a: T, b: T) -> T {
    return f(a)
}

main {
    echo(first(fn(x) { x * 10 }, say(1), say(2)))
}
",
        "1\n2\n10\n",
    );
}

#[test]
fn a_user_generic_function_learns_its_result_from_the_closure() {
    assert_run(
        "\
pick[U](f: fn(int) -> U, fallback: U) -> U {
    if f(0) == fallback {
        return fallback
    }
    return f(1)
}

main {
    echo(pick(fn(n) { [n] }, []))
    echo(pick(fn(n) { n > 0 }, false))
}
",
        "[1]\nfalse\n",
    );
}

#[test]
fn closures_with_inferred_types_work_inside_bounded_generic_functions() {
    assert_run(
        "\
trait Show {
    show(self: &Self) -> string
}

struct Dot {
    x: int
}

impl Show for Dot {
    show(self: &Dot) -> string {
        return \"dot {self.x}\"
    }
}

show_all[T: Show](xs: &[T]) -> [string] {
    return map(&xs, fn(x) { x.show() })
}

main {
    dots := [Dot(x: 1), Dot(x: 2)]
    echo(show_all(&dots))
}
",
        "[\"dot 1\", \"dot 2\"]\n",
    );
}

// ---------------------------------------------------------------- mixing

#[test]
fn some_parameters_may_be_annotated_and_others_not() {
    assert_run(
        "\
main {
    words := [\"ab\", \"cde\"]
    echo(fold(&words, 0, fn(total: int, w) { total + len(w) }))
    mut nums := [2, 9, 4]
    sort_by(&mut nums, fn(a: int, b) -> bool { a > b })
    echo(nums)
    f: fn(int, int) -> int := fn(a, b: int) { a - b }
    echo(f(5, 3))
}
",
        "5\n[9, 4, 2]\n2\n",
    );
}

#[test]
fn an_annotation_can_fix_a_type_parameter_for_the_other_parameters() {
    assert_run(
        "\
first_true[T](a: T, b: T, before: fn(T, T) -> bool) -> int {
    if before(a, b) {
        return 0
    }
    return 1
}

pair_count[T](f: fn(T, T) -> bool) -> int {
    return 2
}

main {
    echo(first_true(1, 2, fn(a, b) { a < b }))
    echo(pair_count(fn(a: string, b) { a == b }))
}
",
        "0\n2\n",
    );
}

#[test]
fn a_closure_with_every_type_written_is_unchanged() {
    assert_run(
        "\
main {
    nums := [1, 2]
    echo(map(&nums, fn(n: int) -> int { n + 1 }))
    f := fn(a: int, b: int) -> int { a * b }
    echo(f(6, 7))
}
",
        "[2, 3]\n42\n",
    );
}

// ---------------------------------------------------------------- errors

#[test]
fn a_closure_with_no_expected_function_type_is_sfr_e0069() {
    let d = only(
        "main {\n    f := fn(x) { x }\n    echo(f(1))\n}\n",
        "SFR-E0069",
    );
    assert_eq!((d.span.start.line, d.span.start.column), (2, 13));
    assert!(d.message.contains("`x`"), "{}", d.message);
    let fix = d.suggested_fix.unwrap_or_default();
    assert!(fix.contains("fn(x: int)"), "{fix}");
    assert_eq!(d.category, Category::Type);
}

#[test]
fn closures_without_a_function_type_around_them_are_sfr_e0069() {
    only("main {\n    echo(fn(x) { x })\n}\n", "SFR-E0069");
    only("main {\n    echo(fn(a, b) { a }(1, 2))\n}\n", "SFR-E0069");
}

#[test]
fn every_parameter_left_out_is_named_once() {
    let d = only(
        "main {\n    f := fn(a, b: int, c) { b }\n    echo(f)\n}\n",
        "SFR-E0069",
    );
    assert!(
        d.message.contains("`a`") && d.message.contains("`c`") && !d.message.contains("`b`"),
        "{}",
        d.message
    );
}

#[test]
fn a_type_parameter_nothing_fixes_is_sfr_e0069() {
    let d = only(
        "\
consume[T](f: fn(T) -> int) -> int {
    return 0
}

main {
    echo(consume(fn(x) { 1 }))
}
",
        "SFR-E0069",
    );
    assert_eq!(d.expected_type.as_deref(), Some("fn(T) -> int"));
    assert_eq!(d.span.start.line, 6);
}

#[test]
fn an_unknown_type_parameter_as_the_whole_expected_type_is_sfr_e0069() {
    let d = only(
        "\
hold[F](f: F) -> int {
    return 0
}

main {
    echo(hold(fn(x) { x }))
}
",
        "SFR-E0069",
    );
    assert_eq!(d.expected_type.as_deref(), Some("F"));
    // With every parameter type written, the closure gives `F` its type.
    assert_run(
        "\
hold[F](f: F) -> int {
    return 0
}

main {
    echo(hold(fn(x: int) { x }))
}
",
        "0\n",
    );
}

#[test]
fn a_closure_with_the_wrong_number_of_parameters_is_sfr_e0009() {
    let d = only(
        "main {\n    nums := [1]\n    echo(map(&nums, fn(a, b) { a }))\n}\n",
        "SFR-E0009",
    );
    assert!(d.message.contains("2 parameter"), "{}", d.message);
    assert!(d.message.contains("fn(int) -> U"), "{}", d.message);
    only(
        "main {\n    f: fn(int) -> int := fn() { 1 }\n    echo(f(1))\n}\n",
        "SFR-E0009",
    );
}

#[test]
fn an_annotation_that_conflicts_with_the_expected_type_is_sfr_e0008() {
    let d = only(
        "main {\n    nums := [1]\n    echo(map(&nums, fn(x: string) { x }))\n}\n",
        "SFR-E0008",
    );
    assert!(d.message.contains("`x`"), "{}", d.message);
    assert_eq!(d.expected_type.as_deref(), Some("int"));
    assert_eq!(d.actual_type.as_deref(), Some("string"));
    only(
        "main {\n    f: fn(int) -> int := fn(x) -> string { \"a\" }\n    echo(f(1))\n}\n",
        "SFR-E0008",
    );
}

#[test]
fn a_body_that_disagrees_with_the_expected_result_is_sfr_e0008() {
    let d = only(
        "main {\n    nums := [1]\n    echo(filter(&nums, fn(n) { n + 1 }))\n}\n",
        "SFR-E0008",
    );
    assert_eq!(d.expected_type.as_deref(), Some("bool"));
    assert_eq!(d.actual_type.as_deref(), Some("int"));
    only(
        "main {\n    nums := [1]\n    words: [string] := map(&nums, fn(n) { n })\n}\n",
        "SFR-E0008",
    );
}

#[test]
fn an_inferred_result_that_does_not_fit_the_expected_one_is_sfr_e0008() {
    let d = only(
        "main {\n    r := parse_int(\"7\")\n    echo(r.and_then(fn(n) { n }))\n}\n",
        "SFR-E0008",
    );
    assert_eq!(
        d.expected_type.as_deref(),
        Some("fn(int) -> Result[U, string]")
    );
    assert_eq!(d.actual_type.as_deref(), Some("fn(int) -> int"));
}

#[test]
fn a_type_parameter_learned_from_a_closure_cannot_be_a_borrow() {
    only(
        "\
consume[T](f: fn(T) -> int) -> int {
    return 0
}

main {
    echo(consume(fn(x: &int) { 1 }))
}
",
        "SFR-E0031",
    );
}

#[test]
fn returns_and_the_body_value_must_agree() {
    let d = only(
        "\
main {
    f := fn(n: int) {
        if n > 0 {
            return 1
        }
        \"none\"
    }
    echo(f(1))
}
",
        "SFR-E0008",
    );
    assert_eq!(d.span.start.line, 6);
    assert_eq!(d.expected_type.as_deref(), Some("int"));
}

#[test]
fn question_mark_still_needs_a_result_that_can_carry_the_failure() {
    only(
        "main {\n    f := fn(t: string) {\n        n := parse_int(t)?\n        n\n    }\n    echo(f(\"1\"))\n}\n",
        "SFR-E0049",
    );
}

#[test]
fn a_closure_where_a_value_of_another_type_is_expected_is_sfr_e0008() {
    let d = only("main {\n    n: int := fn(x) { x }\n}\n", "SFR-E0008");
    assert_eq!(d.expected_type.as_deref(), Some("int"));
}

#[test]
fn a_body_without_a_value_is_still_sfr_e0015() {
    only(
        "main {\n    f: fn(int) -> int := fn(x) {\n        echo(x)\n    }\n    echo(f(1))\n}\n",
        "SFR-E0015",
    );
    only(
        "main {\n    f := fn(x: int) {\n        echo(x)\n    }\n    echo(f(1))\n}\n",
        "SFR-E0015",
    );
}

#[test]
fn a_closure_inside_a_failed_call_adds_no_second_error() {
    only("main {\n    echo(nope(fn(x) { x }))\n}\n", "SFR-E0006");
    only(
        "main {\n    nums := [1]\n    echo(map(&nums, fn(x) { x }, 3))\n}\n",
        "SFR-E0009",
    );
}

#[test]
fn a_value_that_names_no_unknown_type_still_needs_one() {
    // `Option.None` alone says nothing about `U` in `fn(T) -> Option[U]`.
    only(
        "main {\n    o := Option.Some(value: 1)\n    echo(o.and_then(fn(n) { Option.None }))\n}\n",
        "SFR-E0048",
    );
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_prints_closures_as_written() {
    let src = "\
main {
    nums := [1, 2]
    echo(map(&nums, fn(x) { x * 2 }))
    f: fn(int, int) -> bool := fn(a: int, b) -> bool { a < b }
    g := fn() { 1 }
    h := fn(n: int) {
        if n > 0 {
            return n
        }
        0
    }
}
";
    assert_eq!(format_source("test.sfr", src).unwrap(), src);
}

#[test]
fn the_formatter_does_not_insert_inferred_types() {
    let messy = "main {\n    nums := [1]\n    echo(map( &nums ,fn( x ){x*2}))\n}\n";
    let tidy = "main {\n    nums := [1]\n    echo(map(&nums, fn(x) { x * 2 }))\n}\n";
    assert_eq!(format_source("test.sfr", messy).unwrap(), tidy);
}

// ---------------------------------------------------------------- hover

#[test]
fn hover_shows_the_inferred_closure_type_and_parameter_types() {
    let src = "main {\n    nums := [1]\n    echo(map(&nums, fn(x) { x > 0 }))\n}\n";
    let (_, ty) = type_at("test.sfr", src, 3, 21).expect("a type at the closure");
    assert_eq!(ty, "fn(int) -> bool");
    let (_, ty) = type_at("test.sfr", src, 3, 24).expect("a type at `x`");
    assert_eq!(ty, "int");
}

// ---------------------------------------------------------------- ownership

#[test]
fn an_inferred_parameter_may_be_a_borrow() {
    assert_run(
        "\
main {
    total: fn(&[int]) -> int := fn(v) { fold(&v, 0, fn(a, b) { a + b }) }
    nums := [1, 2, 3]
    echo(total(&nums))
    grow: fn(&mut [int]) -> int := fn(v) { push(&mut v, 4) }
    mut more := [1]
    echo(grow(&mut more))
    echo(more)
}
",
        "6\n2\n[1, 4]\n",
    );
}

#[test]
fn an_inferred_borrow_parameter_follows_the_borrow_rules() {
    // Moving out of it, as for a written `&[int]` parameter.
    let written = diagnostics(
        "main {\n    f := fn(v: &[int]) -> [int] { v }\n    one := [1]\n    echo(f(&one))\n}\n",
    );
    let inferred = diagnostics(
        "main {\n    f: fn(&[int]) -> [int] := fn(v) { v }\n    one := [1]\n    echo(f(&one))\n}\n",
    );
    assert_eq!(inferred[0].id, written[0].id);
    // Capturing it in a closure: SFR-E0060.
    only(
        "main {\n    f: fn(&[int]) -> int := fn(v) {\n        g := fn() { len(v) }\n        g()\n    }\n    one := [1]\n    echo(f(&one))\n}\n",
        "SFR-E0060",
    );
    // A shared borrow cannot be lent as `&mut`.
    only(
        "main {\n    f: fn(&[int]) -> int := fn(v) { push(&mut v, 1) }\n    one := [1]\n    echo(f(&one))\n}\n",
        "SFR-E0033",
    );
}

#[test]
fn captures_of_inferred_closures_move_as_before() {
    only(
        "\
main {
    names := [\"ada\"]
    f: fn(int) -> [string] := fn(n) { names }
    echo(f(1))
    echo(names)
}
",
        "SFR-E0028",
    );
    only(
        "\
main {
    count := 0
    f: fn(int) -> int := fn(n) {
        count = n
        n
    }
    echo(f(1))
}
",
        "SFR-E0012",
    );
    // A `mut` one may be changed only by a closure passed straight to a
    // call (v0.62); this one is kept.
    only(
        "\
main {
    mut count := 0
    f: fn(int) -> int := fn(n) {
        count = n
        n
    }
    echo(f(1))
}
",
        "SFR-E0088",
    );
}

// ---------------------------------------------------------------- with v0.37 to v0.44

#[test]
fn inferred_closures_take_apart_values_with_patterns_and_read_sets() {
    // v0.42 or-, range, and `@` patterns and a v0.37 tuple in closure
    // bodies whose parameter types are inferred; a v0.38 set's values; a
    // v0.41 struct built with a default.
    assert_run(
        "enum Shape {
    Circle(r: int),
    Square(side: int),
    Empty
}

struct Window {
    title: string,
    size: (int, int) := (800, 600)
}

main {
    shapes := [Shape.Circle(r: 2), Shape.Square(side: 3), Shape.Empty]
    sizes := map(&shapes, fn(s) {
        match s {
            Circle(r: n) | Square(side: n) { n }
            Empty { 0 }
        }
    })
    echo(sizes)
    tags := {\"red\", \"blue\", \"green\"}
    all := tags.values()
    long := filter(&all, fn(t) { len(t) > 3 })
    echo(long)
    wins := [Window(title: \"a\"), Window(title: \"b\", size: (1920, 1080))]
    wide := filter(&wins, fn(w) {
        match w.size {
            (x @ 1000.., _) | (_, x @ 1000..) { x > 0 }
            _ { false }
        }
    })
    echo(len(wide))
    pairs := [(1, \"one\"), (2, \"two\")]
    names := map(&pairs, fn(p) { clone(p.1) })
    echo(names)
}
",
        "[2, 3, 0]\n[\"blue\", \"green\"]\n1\n[\"one\", \"two\"]\n",
    );
}

#[test]
fn a_closure_is_not_a_constant_default_or_constant() {
    // v0.41: a field default is a constant expression; v0.36: so is a
    // constant. An inferred closure there is reported once, as not constant.
    let d = only(
        "\
struct Rule {
    name: string,
    check: fn(int) -> bool := fn(n) { n > 0 }
}

main {
    r := Rule(name: \"positive\")
    echo(r.name)
}
",
        "SFR-E0041",
    );
    assert_eq!(
        d.message,
        "the default of `check` is not a constant: a closure is not a constant"
    );
    let d = only(
        "\
const DOUBLE: fn(int) -> int := fn(n) { n * 2 }

main {
    echo(1)
}
",
        "SFR-E0062",
    );
    assert!(
        d.message.ends_with("a closure is not a constant"),
        "{}",
        d.message
    );
}

#[test]
fn an_argument_that_already_failed_leaves_a_waiting_closure_alone() {
    // `&tags.values()` borrows a temporary (SFR-E0032), so nothing fixes
    // `T`; the closure gets the poison type rather than SFR-E0069.
    only(
        "\
main {
    tags := {\"a\", \"bb\"}
    long := filter(&tags.values(), fn(t) { len(t) > 1 })
    echo(long)
}
",
        "SFR-E0032",
    );
    // Without the failed argument, nothing fixes it: SFR-E0069.
    let d = only(
        "\
main {
    bump := fn(n) { n + 1 }
    echo(bump(1))
}
",
        "SFR-E0069",
    );
    assert!(d.message.contains("`n`"), "{}", d.message);
}

#[test]
fn the_step_limit_counts_calls_of_inferred_closures() {
    // v0.40: a call is where an endless loop is stopped, a closure's call
    // too, and the prelude's work for a closure counts.
    let src = "\
test \"calls forever\" {
    bump: fn(int) -> int := fn(n) { n + 1 }
    mut n := 0
    while n >= 0 {
        n = bump(n)
    }
}

test \"maps a big array\" {
    xs := chars(repeated(\"ab\", 5000))
    lengths := map(&xs, fn(c) { len(c) })
    assert_eq(len(lengths), 10000)
}

test \"a few calls\" {
    bump: fn(int) -> int := fn(n) { n + 1 }
    mut n := 0
    while n < 100 {
        n = bump(n)
    }
    assert_eq(n, 100)
}
";
    let limited = |steps: u64| TestOptions {
        max_steps: Some(steps),
        run: RunOptions::default(),
        ..TestOptions::default()
    };
    let report = test_source_opts("t.sfr", src, &limited(100_000));
    let endless = &report.tests[0];
    assert!(!endless.ok);
    assert_eq!(endless.diagnostics[0].id, "SFR-E0064");
    // v0.79: the limit stops the op that spends the last step; inside a
    // loop the stop points at the loop, as a jump back always did.
    assert_eq!(endless.diagnostics[0].span.start.line, 4);
    let mapped = &report.tests[1];
    assert_eq!(mapped.diagnostics[0].id, "SFR-E0064", "{mapped:?}");
    assert!(report.tests[2].ok, "{:?}", report.tests[2]);
    let report = test_source_opts("t.sfr", src, &limited(10_000_000));
    assert!(report.tests[1].ok, "{:?}", report.tests[1]);
}

#[test]
fn hover_on_a_closure_that_spans_lines_shows_the_closure() {
    // v0.47: the expression under the cursor is the innermost one that
    // holds it, not the one that spans the fewest columns: the call around
    // a closure spans as many lines as the closure does.
    let src = "\
main {
    nums := [1, 2]
    doubled := map(&nums, fn(x) {
        y := x * 2
        y + 1
    })
    total := fold(&doubled, 0, fn(acc: int, n: int) -> int {
        acc + n
    })
    found := Option.Some(value: 3).map(fn(n) {
        n > 2
    })
    echo(total)
    echo(found)
}
";
    let ty = |line: u32, column: u32| type_at("test.sfr", src, line, column).map(|(_, ty)| ty);
    // `fn`, `(` and `)` of the parameter list, and the `{` of the body.
    for column in [27, 29, 31, 33] {
        assert_eq!(
            ty(3, column).as_deref(),
            Some("fn(int) -> int"),
            "column {column}"
        );
    }
    // A parameter is still its own type, and the body its own expressions.
    assert_eq!(ty(3, 30).as_deref(), Some("int"));
    assert_eq!(ty(4, 14).as_deref(), Some("int"));
    // The call itself, at its name.
    assert_eq!(ty(3, 16).as_deref(), Some("[int]"));
    // Written types and a return type.
    for column in [32, 34, 51, 53, 56, 60] {
        assert_eq!(
            ty(7, column).as_deref(),
            Some("fn(int, int) -> int"),
            "column {column}"
        );
    }
    // A closure passed to a method.
    assert_eq!(ty(10, 40).as_deref(), Some("fn(int) -> bool"));
}
