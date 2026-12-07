//! v0.38: `Set[T]`, a sorted set of `int` or `string` values: `{1, 2}`
//! literals, `insert` / `remove` / `has` / `len` / `values`, `union` /
//! `intersection` / `difference`, and `for x in &s`.

use sarfarc::{check_source, format_source, render_human, run_source};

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

// ---------------------------------------------------------------- values

#[test]
fn a_set_keeps_one_of_each_value_in_order() {
    assert_run(
        &main_of(
            "\
s := {3, 1, 2, 3, 1}
echo(s)
echo(s.len())
words := {\"pear\", \"apple\", \"pear\"}
echo(words)
echo(to_string({-1, 0}))",
        ),
        "{1, 2, 3}\n3\n{\"apple\", \"pear\"}\n{-1, 0}\n",
    );
}

#[test]
fn insert_and_remove_report_whether_anything_changed() {
    assert_run(
        &main_of(
            "\
mut seen: Set[string] := {}
echo(seen.insert(\"a\"))
echo(seen.insert(\"a\"))
echo(seen.insert(\"b\"))
echo(seen.has(\"a\"))
echo(seen.has(\"z\"))
echo(seen.remove(\"a\"))
echo(seen.remove(\"a\"))
echo(seen)
echo(seen.values())",
        ),
        "true\nfalse\ntrue\ntrue\nfalse\ntrue\nfalse\n{\"b\"}\n[\"b\"]\n",
    );
}

#[test]
fn union_intersection_and_difference_make_new_sets() {
    assert_run(
        &main_of(
            "\
a := {1, 2, 3}
b := {2, 3, 4}
echo(a.union(&b))
echo(a.intersection(&b))
echo(a.difference(&b))
echo(b.difference(&a))
echo(a)
echo(b)",
        ),
        "{1, 2, 3, 4}\n{2, 3}\n{1}\n{4}\n{1, 2, 3}\n{2, 3, 4}\n",
    );
}

#[test]
fn sets_compare_clone_and_move_like_maps() {
    assert_run(
        &main_of(
            "\
a := {1, 2}
b := clone(a)
echo(a == b)
echo(a == {2, 1})
echo(a == {1})
empty: Set[int] := {}
echo(empty == {})
echo(empty)",
        ),
        "true\ntrue\nfalse\ntrue\n{}\n",
    );
    assert_static(&main_of("a := {1}\nb := a\necho(a)"), "SFR-E0028");
}

#[test]
fn a_loop_over_a_set_goes_in_order() {
    assert_run(
        &main_of(
            "\
s := {\"c\", \"a\", \"b\"}
for x in &s {
    echo(x)
}
for i, x in &s {
    echo(\"{i}: {x}\")
}
mut total := 0
for n in {5, 1, 5, 2} {
    total = total + n
}
echo(total)
echo(s.len())",
        ),
        "a\nb\nc\n0: a\n1: b\n2: c\n8\n3\n",
    );
}

#[test]
fn sets_work_in_structs_functions_and_generics() {
    assert_run(
        "\
struct Tags {
    names: Set[string]
}

common(a: &Set[int], b: &Set[int]) -> int {
    return a.intersection(&b).len()
}

size[T](xs: [T]) -> int {
    return len(xs)
}

main {
    mut t := Tags(names: {\"x\"})
    t.names.insert(\"y\")
    echo(t)
    a := {1, 2, 3}
    b := {3, 4}
    echo(common(&a, &b))
    echo(size(a.values()))
}
",
        "Tags(names: {\"x\", \"y\"})\n1\n3\n",
    );
}

#[test]
fn a_set_cannot_change_while_a_loop_borrows_it() {
    assert_static(
        &main_of("mut s := {1}\nfor x in &s {\n    s.insert(x + 1)\n}"),
        "SFR-E0035",
    );
}

// ---------------------------------------------------------------- static rules

#[test]
fn set_elements_are_ints_or_strings() {
    assert_static(&main_of("s := {1.5, 2.5}\necho(s)"), "SFR-E0008");
    assert_static(&main_of("s: Set[bool] := {}\necho(s)"), "SFR-E0008");
    assert_static(&main_of("s := {1, \"two\"}\necho(s)"), "SFR-E0008");
}

#[test]
fn set_methods_are_checked() {
    assert_static(&main_of("s := {1}\ns.insert(2)"), "SFR-E0033");
    assert_static(&main_of("mut s := {1}\ns.insert(\"two\")"), "SFR-E0008");
    assert_static(&main_of("s := {1}\necho(s.get(1))"), "SFR-E0040");
    assert_static(&main_of("s := {1}\necho(s.has())"), "SFR-E0009");
    assert_static(
        &main_of("a := {1}\nb := {2}\necho(a.union(b))"),
        "SFR-E0008",
    );
    assert_static(
        &main_of("a := {1}\nb := {\"x\"}\necho(a.union(&b))"),
        "SFR-E0008",
    );
}

#[test]
fn a_set_is_not_iterated_mutably() {
    assert_static(
        &main_of("mut s := {1}\nfor x in &mut s {\n    echo(x)\n}"),
        "SFR-E0011",
    );
}

#[test]
fn an_empty_literal_needs_a_type() {
    assert_static(&main_of("s := {}\necho(s)"), "SFR-E0048");
}

#[test]
fn set_is_a_built_in_type_name() {
    assert_static(
        "struct Set {\n    x: int\n}\n\nmain {\n    echo(1)\n}\n",
        "SFR-E0007",
    );
    assert_static(
        "main {\n    s: Set[int, int] := {}\n    echo(s)\n}\n",
        "SFR-E0048",
    );
}

#[test]
fn a_map_literal_and_a_set_literal_do_not_mix() {
    assert_static(&main_of("x := {1: 2, 3}\necho(x)"), "SFR-E0005");
    assert_static(&main_of("x := {1, 2: 3}\necho(x)"), "SFR-E0005");
}

// ---------------------------------------------------------- constants (v0.36)

#[test]
fn a_set_literal_is_a_constant_expression() {
    // Like an array or map literal: built from literals and other constants,
    // declared in any order, copied fresh at every use.
    assert_run(
        "\
const SMALL := {7, LOW, 2, LOW}
const LOW := 1
const NAMES := {\"bo\", \"{PREFIX}al\"}
const PREFIX := \"x\"
const NONE: Set[string] := {}

main {
    echo(SMALL)
    echo(SMALL.has(2))
    echo(NAMES)
    echo(NONE == {})
    mut mine := SMALL
    echo(mine.insert(9))
    echo(SMALL.union(&mine))
    for x in SMALL {
        echo(x)
    }
    echo(SMALL)
}
",
        "{1, 2, 7}\ntrue\n{\"bo\", \"xal\"}\ntrue\ntrue\n{1, 2, 7, 9}\n1\n2\n7\n{1, 2, 7}\n",
    );
}

#[test]
fn a_set_constant_is_checked_like_other_constants() {
    assert_static(
        "f() -> int {\n    return 1\n}\n\nconst S := {1, f()}\n\nmain {\n    echo(S)\n}\n",
        "SFR-E0062",
    );
    assert_static(
        "const S: Set[int] := {\"a\"}\n\nmain {\n    echo(S)\n}\n",
        "SFR-E0008",
    );
    assert_static("const S := {}\n\nmain {\n    echo(S)\n}\n", "SFR-E0048");
    assert_static(
        "const S := {1, 2}\n\nmain {\n    S.insert(3)\n}\n",
        "SFR-E0033",
    );
    // `Set` is a built-in type, so it is not free for a constant either.
    assert_static("const Set := 1\n\nmain {\n    echo(Set)\n}\n", "SFR-E0007");
}

// ------------------------------------------- string built-ins and combinators

#[test]
fn set_methods_sit_beside_string_built_ins_and_option_combinators() {
    // The set methods are `Set.*` built-ins: they do not take the names of
    // the v0.34 string built-ins or the v0.35 prelude methods, and those
    // still work on what a set gives back.
    assert_run(
        &main_of(
            "\
mut seen: Set[string] := {}
for w in words(\"to be or not to be\") {
    seen.insert(w)
}
echo(seen)
maybe := Option.Some(value: clone(seen))
echo(maybe.map(fn(s: Set[string]) -> int { s.len() }))
echo(maybe.filter(fn(s: Set[string]) -> bool { s.has(\"or\") }).ok_or(\"none\").is_ok())
for w in seen.values() {
    echo(pad_start(w, 4, \".\"))
}",
        ),
        "{\"be\", \"not\", \"or\", \"to\"}\nOption.Some(value: 4)\ntrue\n..be\n.not\n..or\n..to\n",
    );
}

// ---------------------------------------------------------------- tuple patterns

#[test]
fn tuple_patterns_take_apart_tuples_that_hold_sets() {
    // Tuple patterns (v0.37) over tuples with sets in them: the names are
    // copies over `&pairs`, owners over `pairs`, and `match` binds copies.
    assert_run(
        "\
const PAIR := ({2, 1}, \"odd\")

main {
    pairs := [({1, 2}, \"a\"), ({3}, \"b\")]
    for (s, name) in &pairs {
        echo(\"{name}: {s.len()}\")
    }
    for i, (s, name) in pairs {
        mut t := s
        t.insert(9)
        echo(\"{i} {name} {t}\")
    }
    mut (u, (v, _)) := ({\"b\"}, ({\"a\"}, 0))
    u.insert(\"c\")
    echo(u.union(&v))
    w := {1, 2}
    match (w, true) {
        (t, true) {
            echo(t.has(1))
        }
        (_, false) {
            echo(0)
        }
    }
    echo(w)
    (x, label) := PAIR
    echo(\"{label} {x}\")
    m := {\"k\": ({5}, 6)}
    for key, (set, n) in &m {
        echo(\"{key} {set} {n}\")
    }
}
",
        "a: 2\nb: 1\n0 a {1, 2, 9}\n1 b {3, 9}\n{\"a\", \"b\", \"c\"}\ntrue\n{1, 2}\nodd {1, 2}\nk {5} 6\n",
    );
}

#[test]
fn a_set_is_not_taken_apart_by_a_tuple_pattern() {
    // A set's values are `int` or `string`, never tuples.
    assert_static(
        &main_of("s := {1, 2}\nfor (a, b) in &s {\n    echo(a)\n}"),
        "SFR-E0008",
    );
    assert_static(
        &main_of("s := {\"x\"}\nfor i, (a, b) in s {\n    echo(a)\n}"),
        "SFR-E0008",
    );
    // A set literal is not a pattern: one parse error, and the arm goes on.
    let src = main_of(
        "s := {1, 2}\nmatch (s, 1) {\n    ({1, 2}, _) {\n        echo(1)\n    }\n    _ {\n        echo(0)\n    }\n}",
    );
    let report = check_source("test.sfr", &src);
    let ids: Vec<&str> = report.diagnostics.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["SFR-E0005"], "{}", render_human(&report.diagnostics));
    let report = check_source(
        "test.sfr",
        &main_of("for (a, {b}) in [(1, 2)] {\n    echo(a)\n}"),
    );
    let ids: Vec<&str> = report.diagnostics.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["SFR-E0005"], "{}", render_human(&report.diagnostics));
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_prints_set_literals() {
    let src = "\
main {
    s: Set[int] := {3,1 , 2}
    t: Set[string] := {}
    echo(s)
    echo(t)
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
main {
    s: Set[int] := {3, 1, 2}
    t: Set[string] := {}
    echo(s)
    echo(t)
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert_run(&formatted, "{1, 2, 3}\n{}\n");
}
