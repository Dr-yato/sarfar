//! v0.32: tuples. `(int, string)` types, `(1, "a")` values, `t.0` reads
//! and writes, and `(a, b) := t` to take one apart.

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
fn a_tuple_holds_values_of_different_types() {
    assert_run(
        &main_of(
            "\
t := (1, \"one\", true)
echo(t)
echo(t.0)
echo(t.1)
echo(t.2)
echo(\"{t.1} is {t.0}\")
nested := ((1, 2), (3.5, \"x\"))
echo(nested.0.1)
echo(nested.1.0)
echo(nested)",
        ),
        "(1, \"one\", true)\n1\none\ntrue\none is 1\n2\n3.5\n((1, 2), (3.5, \"x\"))\n",
    );
}

#[test]
fn parentheses_around_one_value_still_group() {
    assert_run(&main_of("echo((1 + 2) * 3)\necho((\"a\"))"), "9\na\n");
}

#[test]
fn functions_take_and_return_tuples() {
    assert_run(
        "\
divmod(a: int, b: int) -> (int, int) {
    return (a / b, a % b)
}

swap(p: (string, int)) -> (int, string) {
    (word, n) := p
    return (n, word)
}

main {
    (q, r) := divmod(17, 5)
    echo(\"{q} remainder {r}\")
    echo(swap((\"x\", 9)))
    result := divmod(9, 3)
    echo(result == (3, 0))
}
",
        "3 remainder 2\n(9, \"x\")\ntrue\n",
    );
}

#[test]
fn tuples_live_in_arrays_maps_generics_and_closures() {
    assert_run(
        "\
first[A, B](p: (A, B)) -> A {
    (a, b) := p
    return a
}

main {
    scores: [(string, int)] := [(\"ada\", 3), (\"lin\", 5)]
    for s in &scores {
        echo(\"{s.0}: {s.1}\")
    }
    best := fold(&scores, (\"\", 0), fn(top: (string, int), s: (string, int)) -> (string, int) {
        if s.1 > top.1 { s } else { top }
    })
    echo(best)
    echo(first((\"key\", 1.5)))
    m: Map[string, (int, int)] := {\"origin\": (0, 0)}
    echo(m.get(\"origin\").unwrap_or((1, 1)))
    pairs := map(&scores, fn(s: (string, int)) -> (int, string) { (s.1, clone(s.0)) })
    echo(pairs)
}
",
        "ada: 3\nlin: 5\n(\"lin\", 5)\nkey\n(0, 0)\n[(3, \"ada\"), (5, \"lin\")]\n",
    );
}

#[test]
fn a_tuple_element_can_be_assigned_and_borrowed() {
    assert_run(
        "\
bump(n: &mut int) -> int {
    n = n + 1
    return n
}

main {
    mut t := (1, [10])
    t.0 = 5
    push(&mut t.1, 20)
    bump(&mut t.0)
    echo(t)
}
",
        "(6, [10, 20])\n",
    );
}

#[test]
fn destructuring_with_mut_makes_every_name_mutable() {
    assert_run(
        &main_of(
            "\
mut (lo, hi) := (1, 10)
while lo < hi {
    lo = lo + 3
    hi = hi - 1
}
echo((lo, hi))",
        ),
        "(10, 7)\n",
    );
}

// ---------------------------------------------------------------- moves

#[test]
fn tuples_move_like_structs() {
    assert_static(&main_of("t := (\"a\", 1)\nu := t\necho(t)"), "SFR-E0028");
    assert_run(
        &main_of("t := (\"a\", 1)\nn := t.1\necho(t.0)\necho(n)\necho(t)"),
        "a\n1\n(\"a\", 1)\n",
    );
    assert_static(
        "\
take(s: [string]) -> int {
    return len([s][0])
}

main {
    t := ([\"a\"], 1)
    echo(take(t.0))
}
",
        "SFR-E0029",
    );
}

#[test]
fn destructuring_moves_the_tuple_and_each_name_owns_its_part() {
    assert_run(
        "\
take(s: string) -> int {
    return len(s)
}

main {
    t := (\"abc\", [1, 2])
    (word, nums) := t
    echo(take(word))
    echo(nums)
}
",
        "3\n[1, 2]\n",
    );
    assert_static(
        &main_of("t := (\"a\", 1)\n(a, b) := t\necho(t)"),
        "SFR-E0028",
    );
}

// ---------------------------------------------------------------- errors

#[test]
fn an_element_past_the_end_is_sfr_e0040() {
    assert_static(&main_of("t := (1, 2)\necho(t.2)"), "SFR-E0040");
    assert_static(&main_of("t := (1, 2)\necho(t.x)"), "SFR-E0040");
}

#[test]
fn destructuring_needs_a_tuple_of_that_many_elements() {
    assert_static(&main_of("(a, b) := (1, 2, 3)\necho(a)"), "SFR-E0008");
    assert_static(&main_of("(a, b) := 5\necho(a)"), "SFR-E0008");
    assert_static(&main_of("(a, a) := (1, 2)\necho(a)"), "SFR-E0007");
    assert_static(&main_of("(a, b) := (1, 2)\na = 3"), "SFR-E0012");
}

#[test]
fn a_tuple_has_at_least_two_elements() {
    assert_static(
        "f(x: (int)) -> int {\n    return 1\n}\n\nmain {\n    echo(1)\n}\n",
        "SFR-E0005",
    );
    assert_static(&main_of("x: () := ()\necho(1)"), "SFR-E0005");
}

#[test]
fn tuple_types_must_match() {
    assert_static(&main_of("t: (int, string) := (1, 2)\necho(t)"), "SFR-E0008");
    assert_static(&main_of("echo((1, \"a\") == (\"a\", 1))"), "SFR-E0008");
}

#[test]
fn a_struct_cannot_contain_itself_through_a_tuple() {
    assert_static(
        "struct Loop {\n    pair: (Loop, int)\n}\n\nmain {\n    echo(1)\n}\n",
        "SFR-E0042",
    );
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_prints_tuples() {
    let src = "\
pair(a:int,b:string)->(int,string) {
    return (a,b)
}

main {
    mut (x,y) := pair(1,\"a\")
    t := ( (1,2) , 3 )
    echo(t.0.1)
    echo((x, y))
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
pair(a: int, b: string) -> (int, string) {
    return (a, b)
}

main {
    mut (x, y) := pair(1, \"a\")
    t := ((1, 2), 3)
    echo(t.0.1)
    echo((x, y))
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert_run(&formatted, "2\n(1, \"a\")\n");
}
