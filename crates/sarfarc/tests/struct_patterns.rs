//! v0.66: struct and variant patterns everywhere. `match` takes a struct
//! value, `Point(x: 0, y) { ... }`, with exhaustiveness; `Point(x, y) := p`
//! and `for Point(x, y) in &points` take a struct (or the one variant of an
//! enum) apart; a pattern there that does not match every value is
//! SFR-E0092.

use sarfarc::{
    check_source, definition_at, format_source, references_at, rename_at, render_human, run_source,
    type_at, Diagnostic,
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

fn assert_static(src: &str, id: &str) -> Diagnostic {
    let report = check_source("test.sfr", src);
    let found = report
        .diagnostics
        .iter()
        .find(|d| d.id == id)
        .cloned()
        .unwrap_or_else(|| panic!("expected {id} in {}", render_human(&report.diagnostics)));
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert_eq!(executed.stdout, "");
    found
}

const TYPES: &str = "\
struct Point {
    x: int,
    y: int
}

struct Person {
    name: string,
    tags: [string]
}

struct Flags {
    a: bool,
    b: bool
}

struct Seg {
    from: (int, int),
    to: Point
}

struct Pair[T] {
    left: T,
    right: T
}

enum Shape {
    Circle(r: int),
    Square(side: int)
}

struct Labeled {
    label: string,
    shape: Shape
}

enum Meters {
    M(value: int)
}

";

fn with_types(body: &str) -> String {
    format!("{TYPES}{body}")
}

fn main_of(body: &str) -> String {
    let mut src = String::from("main {\n");
    for line in body.lines() {
        src.push_str("    ");
        src.push_str(line);
        src.push('\n');
    }
    src.push_str("}\n");
    with_types(&src)
}

// ------------------------------------------------------------ match on a struct

#[test]
fn match_takes_a_struct_value_with_field_patterns() {
    assert_run(
        &with_types(
            "\
where(p: Point) -> string {
    return match p {
        Point(x: 0, y: 0) { \"origin\" }
        Point(x: 0, y) { \"on the y axis at {y}\" }
        Point(x, y: 0) { \"on the x axis at {x}\" }
        Point(x: across, y) { \"at {across}, {y}\" }
    }
}

main {
    echo(where(Point(x: 0, y: 0)))
    echo(where(Point(x: 0, y: 5)))
    echo(where(Point(x: 3, y: 0)))
    echo(where(Point(x: 3, y: 4)))
}
",
        ),
        "origin\non the y axis at 5\non the x axis at 3\nat 3, 4\n",
    );
}

#[test]
fn match_on_a_struct_reads_it_through_a_borrow_too() {
    assert_run(
        &with_types(
            "\
show(p: &Point) -> string {
    return match p {
        Point(x: 1..=9, y) if y > 0 { \"small x, up\" }
        Point(x, y) { \"{x},{y}\" }
    }
}

bump(p: &mut Point) -> int {
    n := match p {
        Point(x, y: 0) { x }
        Point(y) { y }
    }
    p.x = p.x + n
    return n
}

main {
    mut p := Point(x: 2, y: 3)
    echo(show(&p))
    echo(bump(&mut p))
    echo(show(&p))
    match p {
        q { echo(q.x) }
    }
    echo(p)
}
",
        ),
        "small x, up\n3\nsmall x, up\n5\nPoint(x: 5, y: 3)\n",
    );
}

#[test]
fn struct_patterns_nest_variants_tuples_and_generics() {
    assert_run(
        &with_types(
            "\
name(l: Labeled) -> string {
    return match l {
        Labeled(shape: Circle(r: 0), label) { \"{label}: a dot\" }
        Labeled(shape: Circle(r), label) { \"{label}: circle {r}\" }
        Labeled(shape: Square(side: s), label: \"box\") { \"a box of {s}\" }
        Labeled(shape: Square(side), label) { \"{label}: square {side}\" }
    }
}

main {
    all := [
        Labeled(label: \"a\", shape: Shape.Circle(r: 0)),
        Labeled(label: \"b\", shape: Shape.Circle(r: 2)),
        Labeled(label: \"box\", shape: Shape.Square(side: 3)),
        Labeled(label: \"c\", shape: Shape.Square(side: 4))
    ]
    for l in all {
        echo(name(l))
    }
    s := Seg(from: (0, 1), to: Point(x: 2, y: 3))
    match s {
        Seg(from: (0, y), to: Point(x)) { echo(\"{y} {x}\") }
        Seg(from, to) { echo(from.0) }
    }
    pair := Pair(left: true, right: false)
    match pair {
        Pair(left: true, right) { echo(\"left {right}\") }
        Pair(left: false) { echo(\"not left\") }
    }
}
",
        ),
        "a: a dot\nb: circle 2\na box of 3\nc: square 4\n1 2\nleft false\n",
    );
}

#[test]
fn a_struct_match_is_exhaustive_when_its_arms_cover_every_value() {
    // A struct pattern whose fields all match anything covers the type,
    // and so does `Point()`, which names no field.
    let ok = [
        "Point(x: 0) { 0 }\n        Point(x, y) { x + y }",
        "Point(x: 0) { 0 }\n        Point() { 1 }",
        "Point(x: 0) { 0 }\n        _ { 1 }",
        "Point(x: 0) { 0 }\n        other { other.x }",
    ];
    for arms in ok {
        let src = with_types(&format!(
            "f(p: Point) -> int {{\n    return match p {{\n        {arms}\n    }}\n}}\n\nmain {{\n    echo(f(Point(x: 0, y: 1)))\n}}\n"
        ));
        let report = check_source("test.sfr", &src);
        assert!(report.ok, "{arms}\n{}", render_human(&report.diagnostics));
    }
    // Bool fields are covered value by value.
    let src = with_types(
        "\
f(g: Flags) -> int {
    return match g {
        Flags(a: true, b) { 1 }
        Flags(a: false, b: true) { 2 }
        Flags(a: false, b: false) { 3 }
    }
}

main {
    echo(f(Flags(a: false, b: true)))
}
",
    );
    assert_run(&src, "2\n");
    let d = assert_static(
        &with_types(
            "\
f(g: Flags) -> int {
    return match g {
        Flags(a: true, b) { 1 }
        Flags(a: false, b: true) { 2 }
    }
}

main {
    echo(f(Flags(a: false, b: true)))
}
",
        ),
        "SFR-E0044",
    );
    assert!(
        d.message
            .contains("does not cover: Flags(a: false, b: false)"),
        "{}",
        d.message
    );
    let d = assert_static(
        &main_of("p := Point(x: 0, y: 1)\nmatch p {\n    Point(x: 0, y) { echo(y) }\n}"),
        "SFR-E0044",
    );
    assert!(d.message.contains("Point(x: 1)"), "{}", d.message);
    // A variant inside: every variant needs an arm.
    let d = assert_static(
        &main_of(
            "l := Labeled(label: \"a\", shape: Shape.Circle(r: 1))\nmatch l {\n    Labeled(shape: Circle(r)) { echo(r) }\n}",
        ),
        "SFR-E0044",
    );
    assert!(d.message.contains("Square"), "{}", d.message);
}

#[test]
fn arms_after_one_that_matches_every_struct_never_run() {
    let d = assert_static(
        &main_of("p := Point(x: 0, y: 1)\nmatch p {\n    Point(x, y) { echo(x) }\n    Point(x: 0) { echo(0) }\n}"),
        "SFR-E0043",
    );
    assert!(d.message.contains("never runs"), "{}", d.message);
    assert_static(
        &main_of(
            "p := Point(x: 0, y: 1)\nmatch p {\n    Point() { echo(1) }\n    else { echo(0) }\n}",
        ),
        "SFR-E0043",
    );
}

#[test]
fn wrong_arms_on_a_struct_are_errors() {
    // Another struct's name, or a variant.
    let d = assert_static(
        &main_of(
            "p := Point(x: 0, y: 1)\nmatch p {\n    Flags(a) { echo(a) }\n    else { echo(0) }\n}",
        ),
        "SFR-E0043",
    );
    assert!(d.message.contains("`Point`"), "{}", d.message);
    assert!(
        d.suggested_fix.as_deref().unwrap_or("").contains("Point("),
        "{:?}",
        d.suggested_fix
    );
    assert_static(
        &main_of(
            "p := Point(x: 0, y: 1)\nmatch p {\n    Circle(r) { echo(r) }\n    else { echo(0) }\n}",
        ),
        "SFR-E0043",
    );
    // An unknown field.
    let d = assert_static(
        &main_of(
            "p := Point(x: 0, y: 1)\nmatch p {\n    Point(z) { echo(z) }\n    else { echo(0) }\n}",
        ),
        "SFR-E0043",
    );
    assert!(d.message.contains("has no field `z`"), "{}", d.message);
    // A literal or a tuple arm.
    assert_static(
        &main_of("p := Point(x: 0, y: 1)\nmatch p {\n    0 { echo(0) }\n    else { echo(1) }\n}"),
        "SFR-E0043",
    );
    assert_static(
        &main_of(
            "p := Point(x: 0, y: 1)\nmatch p {\n    (a, b) { echo(a) }\n    else { echo(1) }\n}",
        ),
        "SFR-E0008",
    );
    // A field pattern of the wrong type.
    assert_static(
        &main_of("p := Point(x: 0, y: 1)\nmatch p {\n    Point(x: \"a\") { echo(0) }\n    else { echo(1) }\n}"),
        "SFR-E0008",
    );
    // A name bound twice.
    assert_static(
        &main_of("p := Point(x: 0, y: 1)\nmatch p {\n    Point(x, y: x) { echo(x) }\n}"),
        "SFR-E0007",
    );
    // A struct pattern on a non-struct `match`.
    assert_static(
        &main_of("n := 1\nmatch n {\n    Point(x) { echo(x) }\n    else { echo(1) }\n}"),
        "SFR-E0043",
    );
}

#[test]
fn match_names_are_copies_and_the_struct_stays_whole() {
    assert_run(
        &with_types(
            "\
keep(tags: [string]) -> int {
    return len(tags)
}

main {
    p := Person(name: \"ana\", tags: [\"a\", \"b\"])
    match p {
        Person(name, tags) {
            echo(keep(tags))
            echo(name)
        }
    }
    echo(p.name)
}
",
        ),
        "2\nana\nana\n",
    );
}

// ------------------------------------------------------------ := destructuring

#[test]
fn colon_eq_takes_a_struct_apart() {
    assert_run(
        &main_of(
            "\
p := Point(x: 1, y: 2)
Point(x, y) := p
echo(x + y)
Point(x: a, y: _) := Point(x: 7, y: 8)
echo(a)
mut Point(x: mx, y: my) := Point(x: 3, y: 4)
mx = mx * my
echo(mx)
Point(y: only) := Point(x: 5, y: 6)
echo(only)
Seg(from: (f0, f1), to: Point(x: tx, y: ty)) := Seg(from: (1, 2), to: Point(x: 3, y: 4))
echo(\"{f0}{f1}{tx}{ty}\")
(Point(x: px), n) := (Point(x: 9, y: 0), 10)
echo(px + n)
Pair(left, right) := Pair(left: \"l\", right: \"r\")
echo(left + right)
Point() := Point(x: 0, y: 0)",
        ),
        "3\n7\n12\n6\n1234\n19\nlr\n",
    );
}

#[test]
fn colon_eq_takes_the_one_variant_of_an_enum_apart() {
    assert_run(
        &main_of("m := Meters.M(value: 12)\nM(value) := m\necho(value)\nfor M(value: v) in [Meters.M(value: 1), Meters.M(value: 2)] {\n    echo(v)\n}"),
        "12\n1\n2\n",
    );
}

#[test]
fn refutable_patterns_in_colon_eq_and_for_are_sfr_e0092() {
    let d = assert_static(
        &main_of("Point(x: 0, y) := Point(x: 0, y: 1)\necho(y)"),
        "SFR-E0092",
    );
    assert!(d.message.contains("`0`"), "{}", d.message);
    let fix = d.suggested_fix.clone().unwrap_or_default();
    assert!(fix.contains("match"), "{fix}");
    let d = assert_static(
        &main_of("o := Option.Some(value: 1)\nSome(value) := o\necho(value)"),
        "SFR-E0092",
    );
    assert!(d.message.contains("`Some(value)`"), "{}", d.message);
    assert!(
        d.suggested_fix.as_deref().unwrap_or("").contains("None"),
        "{:?}",
        d.suggested_fix
    );
    assert_static(
        &main_of("l := Labeled(label: \"a\", shape: Shape.Circle(r: 1))\nLabeled(shape: Circle(r)) := l\necho(r)"),
        "SFR-E0092",
    );
    assert_static(
        &main_of("for Point(x: 1..=3, y) in [Point(x: 1, y: 2)] {\n    echo(y)\n}"),
        "SFR-E0092",
    );
    // Tuple patterns follow the same rule since v0.66.
    assert_static(&main_of("(a, 0) := (1, 0)\necho(a)"), "SFR-E0092");
    assert_static(
        &main_of("for (a, \"x\") in [(1, \"x\")] {\n    echo(a)\n}"),
        "SFR-E0092",
    );
    // Or-patterns and `@` stay SFR-E0043 there.
    assert_static(
        &main_of("Point(x: 1 | 2) := Point(x: 1, y: 2)"),
        "SFR-E0043",
    );
    assert_static(
        &main_of("Point(x: n @ _) := Point(x: 1, y: 2)"),
        "SFR-E0043",
    );
}

#[test]
fn colon_eq_struct_patterns_check_names_and_types() {
    assert_static(
        &main_of("Flags(a) := Point(x: 1, y: 2)\necho(a)"),
        "SFR-E0043",
    );
    assert_static(
        &main_of("Point(z) := Point(x: 1, y: 2)\necho(z)"),
        "SFR-E0043",
    );
    assert_static(&main_of("Point(x) := 5\necho(x)"), "SFR-E0043");
    assert_static(
        &main_of("Point(x, y: x) := Point(x: 1, y: 2)\necho(x)"),
        "SFR-E0007",
    );
    assert_static(
        &main_of("Point(x) := Point(x: 1, y: 2)\nx = 3"),
        "SFR-E0012",
    );
    assert_static(
        &main_of("Point(x: (a, b)) := Point(x: 1, y: 2)\necho(a)"),
        "SFR-E0008",
    );
}

#[test]
fn a_field_named_twice_is_sfr_e0007() {
    // `:=` takes each field out once, so `x` cannot be taken twice.
    let d = assert_static(
        &main_of("Point(x, x: a) := Point(x: 1, y: 2)\necho(a)"),
        "SFR-E0007",
    );
    assert!(
        d.message.contains("field `x` is named twice"),
        "{}",
        d.message
    );
    assert_static(
        &main_of("for Point(y: b, y: c) in [Point(x: 1, y: 2)] {\n    echo(b + c)\n}"),
        "SFR-E0007",
    );
    // In `match` too, on structs and variants alike.
    assert_static(
        &main_of("match Point(x: 1, y: 2) {\n    Point(y: b, y: c) { echo(b + c) }\n}"),
        "SFR-E0007",
    );
    assert_static(
        &main_of("s := Shape.Circle(r: 1)\nmatch s {\n    Circle(r: 1, r: n) { echo(n) }\n    else { echo(0) }\n}"),
        "SFR-E0007",
    );
}

#[test]
fn a_bare_name_in_colon_eq_binds_even_beside_a_unit_variant() {
    assert_run(
        &main_of("Pair(left: None, right) := Pair(left: 1, right: 2)\necho(None + right)"),
        "3\n",
    );
}

// ------------------------------------------------------------ for loops

#[test]
fn for_takes_each_struct_apart() {
    assert_run(
        &main_of(
            "\
points := [Point(x: 1, y: 2), Point(x: 3, y: 4)]
for Point(x, y) in &points {
    echo(x * y)
}
for i, Point(y) in &points {
    echo(\"{i}: {y}\")
}
echo(len(points))
for Point(x: first) in points {
    echo(first)
}
m := {\"a\": Point(x: 5, y: 6)}
for k, Point(x, y) in &m {
    echo(\"{k} {x} {y}\")
}",
        ),
        "2\n12\n0: 2\n1: 4\n2\n1\n3\na 5 6\n",
    );
}

#[test]
fn for_struct_patterns_have_the_rules_of_tuple_patterns() {
    let d = assert_static(
        &main_of(
            "mut points := [Point(x: 1, y: 2)]\nfor Point(x) in &mut points {\n    echo(x)\n}",
        ),
        "SFR-E0043",
    );
    assert!(
        d.message.contains("cannot take its elements apart"),
        "{}",
        d.message
    );
    assert!(
        d.suggested_fix.as_deref().unwrap_or("").contains("p.x"),
        "{:?}",
        d.suggested_fix
    );
    // A map's keys are not structs.
    assert_static(
        &main_of("m := {\"a\": 1}\nfor Point(x) in &m {\n    echo(x)\n}"),
        "SFR-E0043",
    );
    assert_static(
        &main_of("for Point(x) in [1, 2] {\n    echo(x)\n}"),
        "SFR-E0043",
    );
    assert_static(
        &main_of("for Point(x) in [Point(x: 1, y: 2)] {\n    x = 2\n}"),
        "SFR-E0012",
    );
}

// ------------------------------------------------------------ ownership

#[test]
fn destructuring_moves_the_struct_and_each_name_owns_its_part() {
    assert_run(
        &with_types(
            "\
take(s: string) -> int {
    return len(s)
}

eat(xs: [string]) -> int {
    return len(xs)
}

main {
    p := Person(name: \"ana\", tags: [\"x\"])
    Person(name, tags) := p
    echo(take(name) + eat(tags))
}
",
        ),
        "4\n",
    );
    // `p` moved into the pattern.
    let d = assert_static(
        &main_of(
            "p := Person(name: \"ana\", tags: [])\nPerson(name) := p\necho(name)\necho(p.name)",
        ),
        "SFR-E0028",
    );
    assert!(d.message.contains("`p`"), "{}", d.message);
    // Even when only `_` and copies are taken out, the struct moves, as a
    // tuple does.
    assert_static(
        &main_of("p := Person(name: \"ana\", tags: [])\nPerson(name: _) := p\necho(p)"),
        "SFR-E0028",
    );
    // A name owns its part: moving it twice is use after move.
    assert_static(
        &with_types("take(s: [string]) -> int {\n    return len([s]) - 1\n}\n\nmain {\n    Person(tags) := Person(name: \"a\", tags: [])\n    take(tags)\n    take(tags)\n}\n"),
        "SFR-E0028",
    );
}

#[test]
fn a_borrowed_struct_cannot_be_taken_apart_with_colon_eq() {
    let d = assert_static(
        &with_types("f(p: &Person) -> string {\n    Person(name) := p\n    return name\n}\n\nmain {\n    p := Person(name: \"a\", tags: [])\n    echo(f(&p))\n}\n"),
        "SFR-E0034",
    );
    assert!(d.message.contains("`p`"), "{}", d.message);
    // The fix runs.
    assert_run(
        &with_types("f(p: &Person) -> string {\n    Person(name) := clone(p)\n    return name\n}\n\nmain {\n    p := Person(name: \"a\", tags: [])\n    echo(f(&p))\n}\n"),
        "a\n",
    );
}

#[test]
fn a_loop_over_a_borrow_binds_copies_and_keeps_the_array() {
    assert_run(
        &with_types(
            "\
keep(s: string) -> string {
    return s + \"!\"
}

main {
    people := [Person(name: \"ana\", tags: []), Person(name: \"bo\", tags: [\"t\"])]
    for Person(name, tags) in &people {
        echo(keep(name))
        echo(len(tags))
    }
    echo(len(people))
}
",
        ),
        "ana!\n0\nbo!\n1\n2\n",
    );
    // The array is lent to the loop: it cannot change inside.
    assert_static(
        &main_of(
            "mut people := [Person(name: \"a\", tags: [])]\nfor Person(name) in &people {\n    push(&mut people, Person(name: name, tags: []))\n}",
        ),
        "SFR-E0035",
    );
    // Without `&` the loop moves the array.
    assert_static(
        &main_of(
            "people := [Person(name: \"a\", tags: [])]\nfor Person(name) in people {\n    echo(name)\n}\necho(people)",
        ),
        "SFR-E0028",
    );
}

#[test]
fn destructuring_an_outer_struct_inside_a_loop_moves_it_every_time() {
    assert_static(
        &main_of("p := Person(name: \"a\", tags: [])\nfor i in 0..2 {\n    Person(name) := p\n    echo(name)\n}"),
        "SFR-E0030",
    );
}

#[test]
fn a_match_arm_may_move_its_copies_but_a_guard_may_not() {
    assert_static(
        &with_types("take(s: [string]) -> bool {\n    return true\n}\n\nmain {\n    p := Person(name: \"a\", tags: [])\n    match p {\n        Person(tags) if take(tags) { echo(1) }\n        else { echo(0) }\n    }\n}\n"),
        "SFR-E0034",
    );
}

const TEAM: &str = "\
struct Member {
    name: string,
    tags: [string]
}

struct Team {
    lead: Member,
    size: int
}

const ORIGIN := Team(lead: Member(name: \"c\", tags: []), size: 0)

first(xs: &[Member]) -> &Member {
    return &xs[0]
}

";

fn team(main_body: &str) -> String {
    let mut src = String::from(TEAM);
    src.push_str("main {\n");
    for line in main_body.lines() {
        src.push_str("    ");
        src.push_str(line);
        src.push('\n');
    }
    src.push_str("}\n");
    src
}

#[test]
fn moves_out_of_places_and_borrows_are_caught() {
    // A field or an element of a stored value: take the whole value apart.
    let d = assert_static(
        &team("t := Team(lead: Member(name: \"a\", tags: []), size: 1)\nMember(name) := t.lead\necho(name)"),
        "SFR-E0029",
    );
    assert!(d.message.contains("out of `t`"), "{}", d.message);
    assert_static(
        &team("ms := [Member(name: \"a\", tags: [])]\nMember(name) := ms[0]\necho(name)"),
        "SFR-E0029",
    );
    // The element of a borrowing loop is a borrow.
    assert_static(
        &team("ms := [Member(name: \"a\", tags: [])]\nfor m in &ms {\n    Member(name) := m\n    echo(name)\n}"),
        "SFR-E0034",
    );
    // A loop over a borrowed parameter without `&` borrows it since
    // v0.72, and binds copies of each element's fields, as with `&`.
    let src = format!(
        "{TEAM}tally(ms: &[Member]) -> int {{\n    mut n := 0\n    for Member(name) in ms {{\n        n = n + len(name)\n    }}\n    return n\n}}\n\nmain {{\n    xs := [Member(name: \"a\", tags: [])]\n    echo(tally(&xs))\n}}\n"
    );
    assert_run(&src, "1\n");
    assert_run(&src.replace("in ms {", "in &ms {"), "1\n");
    // A borrowed parameter itself is still not taken apart.
    assert_static(
        &format!(
            "{TEAM}size(m: &Member) -> int {{\n    Member(name) := m\n    return len(name)\n}}\n\nmain {{\n    x := Member(name: \"a\", tags: [])\n    echo(size(&x))\n}}\n"
        ),
        "SFR-E0034",
    );
    // What a function returns as a borrow.
    assert_static(
        &team("ms := [Member(name: \"a\", tags: [])]\nMember(name) := first(&ms)\necho(name)"),
        "SFR-E0034",
    );
    // A part taken apart again moves.
    assert_static(
        &team("t := Team(lead: Member(name: \"a\", tags: []), size: 1)\nTeam(lead) := t\nMember(tags) := lead\necho(tags)\necho(lead)"),
        "SFR-E0028",
    );
    // Writing the array a loop takes apart.
    assert_static(
        &team("mut ms := [Member(name: \"a\", tags: [])]\nfor Member(name) in &ms {\n    ms[0].name = name\n}"),
        "SFR-E0035",
    );
}

#[test]
fn a_constant_struct_is_copied_each_time_it_is_taken_apart() {
    assert_run(
        &team("Team(lead, size) := ORIGIN\necho(lead.name)\nTeam(lead: Member(name)) := ORIGIN\necho(name + ORIGIN.lead.name)\necho(size)"),
        "c\ncc\n0\n",
    );
}

#[test]
fn mut_names_own_their_parts() {
    assert_run(
        &team("m := Member(name: \"a\", tags: [])\nmut Member(name, tags) := m\npush(&mut tags, name)\nname = \"b\"\necho(tags)\necho(name)"),
        "[\"a\"]\nb\n",
    );
}

// ------------------------------------------------------------ formatter

#[test]
fn the_formatter_writes_struct_patterns_back_unchanged() {
    let src = main_of(
        "\
p := Point(x: 1, y: 2)
match p {
    Point(x: 0, y) {
        echo(y)
    }
    Point(x: n @ 1..=9, y: _) | Point(x: n, y: 0) {
        echo(n)
    }
    Point {
        echo(0)
    }
}
Point(x, y: b) := p
mut Point(x: mx) := Point(x: 1, y: 2)
mx = mx + x + b
echo(mx)
ps := [Point(x: 1, y: 2)]
for i, Point(x: px, y) in &ps {
    echo(px + y + i)
}
(Point(x: q), _) := (Point(x: 1, y: 1), 2)
echo(q)
Point() := Point(x: 0, y: 0)",
    );
    let once = format_source("test.sfr", &src).expect("formats");
    assert_eq!(once, src);
    let report = run_source("test.sfr", &once);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "1\n4\n3\n1\n");
    // `Point()` at the top of an arm is written `Point`, which on a
    // struct means the same: the struct, whatever its fields hold.
    let src = main_of("match Point(x: 1, y: 2) {\n    Point() {\n        echo(0)\n    }\n}");
    let out = format_source("test.sfr", &src).expect("formats");
    assert!(out.contains("        Point {\n"), "{out}");
    assert_run(&out, "0\n");
    // Messy spacing comes out as the canonical form.
    let messy = main_of("Point( x ,y:b ) := Point(x: 1, y: 2)\necho(x + b)");
    let out = format_source("test.sfr", &messy).expect("formats");
    assert!(
        out.contains("    Point(x, y: b) := Point(x: 1, y: 2)\n"),
        "{out}"
    );
}

// ------------------------------------------------------------ navigation

fn pos_of(src: &str, needle: &str, offset: u32) -> (u32, u32) {
    let index = src
        .find(needle)
        .unwrap_or_else(|| panic!("`{needle}` not found"));
    let before = &src[..index];
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() as u32 + 1;
    (line, column + offset)
}

const NAV: &str = "\
struct Point {
    x: int,
    y: int
}

main {
    p := Point(x: 1, y: 2)
    Point(x, y: down) := p
    echo(x + down)
    for Point(x: across) in [Point(x: 3, y: 4)] {
        echo(across)
    }
    match Point(x: 5, y: 6) {
        Point(x: 0, y) { echo(y) }
        Point(x: wide, y) { echo(wide + y) }
    }
}
";

#[test]
fn definition_and_hover_reach_fields_and_names_in_struct_patterns() {
    // A field in a pattern goes to the struct's field.
    for needle in ["Point(x, y: down)", "Point(x: across)", "Point(x: wide"] {
        let (line, column) = pos_of(NAV, needle, 6);
        let loc = definition_at("main.sfr", NAV, line, column).expect(needle);
        assert_eq!(
            (loc.span.start.line, loc.span.start.column),
            (2, 5),
            "{needle}"
        );
    }
    let (line, column) = pos_of(NAV, "y: down", 0);
    let loc = definition_at("main.sfr", NAV, line, column).expect("y");
    assert_eq!((loc.span.start.line, loc.span.start.column), (3, 5));
    // A use of a bound name goes to where the pattern binds it.
    let (line, column) = pos_of(NAV, "x + down", 4);
    let loc = definition_at("main.sfr", NAV, line, column).expect("down");
    assert_eq!(
        (loc.span.start.line, loc.span.start.column),
        pos_of(NAV, "down)", 0)
    );
    let (line, column) = pos_of(NAV, "echo(x + down", 5);
    let loc = definition_at("main.sfr", NAV, line, column).expect("x");
    assert_eq!(
        (loc.span.start.line, loc.span.start.column),
        pos_of(NAV, "x, y: down", 0)
    );
    let (line, column) = pos_of(NAV, "echo(across)", 5);
    let loc = definition_at("main.sfr", NAV, line, column).expect("across");
    assert_eq!(
        (loc.span.start.line, loc.span.start.column),
        pos_of(NAV, "across)", 0)
    );
    // Hover gives the bound names their types, and the pattern's name its struct.
    let (line, column) = pos_of(NAV, "down)", 0);
    let (_, ty) = type_at("main.sfr", NAV, line, column).expect("hover");
    assert_eq!(ty, "int");
    let (line, column) = pos_of(NAV, "across)", 0);
    let (_, ty) = type_at("main.sfr", NAV, line, column).expect("hover");
    assert_eq!(ty, "int");
    let (line, column) = pos_of(NAV, "Point(x, y: down)", 0);
    let (_, ty) = type_at("main.sfr", NAV, line, column).expect("hover");
    assert_eq!(ty, "Point");
}

fn apply_rename(src: &str, needle: &str, offset: u32, new: &str) -> String {
    let (line, column) = pos_of(src, needle, offset);
    let edits = rename_at("main.sfr", src, line, column, new, &[]).expect("rename");
    let mut sorted: Vec<_> = edits.iter().collect();
    sorted.sort_by_key(|e| std::cmp::Reverse((e.span.start.line, e.span.start.column)));
    let mut lines: Vec<String> = src.lines().map(String::from).collect();
    for edit in sorted {
        assert_eq!(edit.span.start.line, edit.span.end.line);
        let line = &mut lines[edit.span.start.line as usize - 1];
        let chars: Vec<char> = line.chars().collect();
        let from = edit.span.start.column as usize - 1;
        let to = edit.span.end.column as usize - 1;
        let mut out: String = chars[..from].iter().collect();
        out.push_str(&edit.new_text);
        out.extend(&chars[to..]);
        *line = out;
    }
    let mut out = lines.join("\n");
    out.push('\n');
    let before = run_source("main.sfr", src);
    let after = run_source("main.sfr", &out);
    assert!(after.ok, "{out}\n{}", render_human(&after.diagnostics));
    assert_eq!(before.stdout, after.stdout, "{out}");
    out
}

#[test]
fn rename_and_references_cover_struct_patterns() {
    // Renaming the field keeps each local bound by `field` alone.
    let out = apply_rename(NAV, "x: int", 0, "east");
    assert!(out.contains("    Point(east: x, y: down) := p\n"), "{out}");
    assert!(
        out.contains("for Point(east: across) in [Point(east: 3, y: 4)]"),
        "{out}"
    );
    assert!(out.contains("Point(east: 0, y) { echo(y) }"), "{out}");
    assert!(
        out.contains("Point(east: wide, y) { echo(wide + y) }"),
        "{out}"
    );
    // Renaming a local bound by `field` alone keeps the field.
    let out = apply_rename(NAV, "x + down", 0, "left");
    assert!(out.contains("    Point(x: left, y: down) := p\n"), "{out}");
    assert!(out.contains("echo(left + down)"), "{out}");
    assert!(out.contains("Point(x: across)"), "{out}");
    let out = apply_rename(NAV, "echo(across)", 5, "a2");
    assert!(out.contains("for Point(x: a2) in"), "{out}");
    assert!(out.contains("echo(a2)"), "{out}");
    // References of the field include the patterns.
    let (line, column) = pos_of(NAV, "x: int", 0);
    let found = references_at("main.sfr", NAV, line, column, true, &[]);
    let mut lines: Vec<u32> = found.iter().map(|l| l.span.start.line).collect();
    lines.sort_unstable();
    assert_eq!(lines, vec![2, 7, 8, 10, 10, 13, 14, 15], "{found:?}");
}

// ------------------------------------------------------------ an example

#[test]
fn the_example_runs() {
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("examples")
            .join("struct_patterns.sfr"),
    )
    .expect("example");
    let report = run_source("struct_patterns.sfr", &src);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(
        format_source("struct_patterns.sfr", &src).expect("formats"),
        src
    );
}

#[test]
fn pattern_bindings_have_bound_methods_and_variant_values_fill_patterns() {
    // Added at integration with v0.65: a name a struct or variant pattern
    // binds is a local like any other, so a bound method copies it (`&self`)
    // or lends it for one call (`&mut self`, from a `mut` pattern), and
    // a variant constructor value builds what a pattern takes apart.
    assert_run(
        "struct C {\n    n: int\n}\n\nstruct L {\n    a: C,\n    b: C\n}\n\nimpl C {\n    bump(self: &mut C, k: int) -> int {\n        self.n = self.n + k\n        return self.n\n    }\n\n    get(self: &C, k: int) -> int {\n        return self.n + k\n    }\n}\n\nrun(f: fn(int) -> int) -> int {\n    return f(1)\n}\n\nmain {\n    l := L(a: C(n: 1), b: C(n: 2))\n    mut L(a, b) := l\n    echo(run(a.bump))\n    echo(a.n)\n}\n",
        "2
2
",
    );
    assert_run(
        "struct C {\n    n: int\n}\n\nstruct L {\n    a: C,\n    b: C\n}\n\nimpl C {\n    bump(self: &mut C, k: int) -> int {\n        self.n = self.n + k\n        return self.n\n    }\n\n    get(self: &C, k: int) -> int {\n        return self.n + k\n    }\n}\n\nrun(f: fn(int) -> int) -> int {\n    return f(1)\n}\n\nmain {\n    ls := [L(a: C(n: 1), b: C(n: 2))]\n    mut gs: [fn(int) -> int] := []\n    for L(a, b) in &ls {\n        push(&mut gs, a.get)\n    }\n    echo(map(&gs, fn(g) { g(0) }))\n}\n",
        "[1]
",
    );
    assert_run(
        "struct C {\n    n: int\n}\n\nstruct L {\n    a: C,\n    b: C\n}\n\nimpl C {\n    bump(self: &mut C, k: int) -> int {\n        self.n = self.n + k\n        return self.n\n    }\n\n    get(self: &C, k: int) -> int {\n        return self.n + k\n    }\n}\n\nrun(f: fn(int) -> int) -> int {\n    return f(1)\n}\n\nenum W {\n    One(c: C)\n}\n\nmain {\n    w := W.One(c: C(n: 4))\n    One(c) := w\n    g := c.get\n    echo(g(1))\n    mk := W.One\n    One(c: d) := mk(C(n: 5))\n    echo(d.n)\n}\n",
        "5
5
",
    );
    // A binding through a `&mut` match is a borrow: not `mut`, and a
    // bound `&mut self` method of it is refused.
    assert_static("struct C {\n    n: int\n}\n\nstruct L {\n    a: C,\n    b: C\n}\n\nimpl C {\n    bump(self: &mut C, k: int) -> int {\n        self.n = self.n + k\n        return self.n\n    }\n\n    get(self: &C, k: int) -> int {\n        return self.n + k\n    }\n}\n\nrun(f: fn(int) -> int) -> int {\n    return f(1)\n}\n\nmain {\n    mut l := L(a: C(n: 1), b: C(n: 2))\n    r := &mut l\n    match r {\n        L(a, b) {\n            echo(run(a.bump))\n        }\n    }\n    echo(l.a.n)\n}\n", "SFR-E0033");
}
