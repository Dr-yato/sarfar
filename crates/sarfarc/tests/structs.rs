//! v0.12: structs. Declaration, named construction, field reads and writes,
//! moves, borrows through fields, and the new diagnostics.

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
    assert!(!run_source("test.sfr", src).ok);
}

const POINT: &str = "\
struct Point {
    x: int,
    y: int
}
";

fn with_point(body: &str) -> String {
    format!("{POINT}\n{body}")
}

#[test]
fn construct_read_and_print() {
    assert_run(
        "\
struct User {
    name: string,
    age: int,
    tags: [string]
}

main {
    u := User(name: \"ada\", age: 36, tags: [\"math\", \"code\"])
    echo(u.name)
    echo(u.age + 1)
    echo(u.tags[1])
    echo(u)
    echo(\"user {u.name} is {u.age}\")
    echo([u.age, len(u.tags)])
}
",
        "ada\n37\ncode\nUser(name: \"ada\", age: 36, tags: [\"math\", \"code\"])\nuser ada is 36\n[36, 2]\n",
    );
}

#[test]
fn nested_structs_and_arrays_of_structs() {
    assert_run(
        &with_point(
            "\
struct Line {
    a: Point,
    b: Point
}

main {
    l := Line(a: Point(x: 0, y: 1), b: Point(x: 2, y: 3))
    echo(l.b.x)
    echo(l)
    ps := [Point(x: 1, y: 2), Point(x: 3, y: 4)]
    echo(ps[1].y)
    echo(ps)
}
",
        ),
        "2\nLine(a: Point(x: 0, y: 1), b: Point(x: 2, y: 3))\n4\n[Point(x: 1, y: 2), Point(x: 3, y: 4)]\n",
    );
}

#[test]
fn literal_fields_run_in_source_order_and_print_in_declaration_order() {
    assert_run(
        &with_point(
            "\
say(n: int) -> int {
    echo(n)
    return n
}

main {
    p := Point(y: say(2), x: say(1))
    echo(p)
}
",
        ),
        "2\n1\nPoint(x: 1, y: 2)\n",
    );
}

#[test]
fn field_assignment_in_place_and_nested() {
    assert_run(
        &with_point(
            "\
struct Shape {
    corners: [Point],
    name: string
}

main {
    mut p := Point(x: 1, y: 2)
    p.x = 10
    echo(p)
    mut s := Shape(corners: [Point(x: 0, y: 0), Point(x: 5, y: 5)], name: \"sq\")
    s.corners[1].y = 9
    s.name = \"box\"
    echo(s)
    mut ps := [Point(x: 1, y: 1)]
    ps[0].x = 7
    echo(ps)
}
",
        ),
        "Point(x: 10, y: 2)\nShape(corners: [Point(x: 0, y: 0), Point(x: 5, y: 9)], name: \"box\")\n[Point(x: 7, y: 1)]\n",
    );
}

#[test]
fn structs_compare_by_value() {
    assert_run(
        &with_point(
            "\
main {
    a := Point(x: 1, y: 2)
    b := Point(x: 1, y: 2)
    echo(a == b)
    echo(a != Point(x: 1, y: 3))
    echo(contains([a], b))
}
",
        ),
        "true\ntrue\ntrue\n",
    );
}

#[test]
fn structs_move_and_clone_deep_copies() {
    assert_run(
        &with_point(
            "\
shift(p: Point) -> Point {
    mut q := p
    q.x = q.x + 100
    return q
}

main {
    a := Point(x: 1, y: 2)
    mut b := clone(a)
    b.y = 50
    echo(a)
    echo(shift(b))
}
",
        ),
        "Point(x: 1, y: 2)\nPoint(x: 101, y: 50)\n",
    );
    assert_static(
        &with_point(
            "\
main {
    a := Point(x: 1, y: 2)
    b := a
    echo(a)
}
",
        ),
        "SFR-E0028",
    );
}

#[test]
fn reading_a_field_copies_but_moving_one_out_is_rejected() {
    let user = "\
struct User {
    name: string,
    age: int
}

struct Team {
    lead: User,
    names: [string]
}
";
    assert_run(
        &format!(
            "{user}
main {{
    u := User(name: \"ada\", age: 36)
    echo(u.name)
    n := clone(u.name)
    age := u.age
    m := u.name
    echo(n)
    echo(u)
    echo(age)
    echo(m)
}}
"
        ),
        "ada\nada\nUser(name: \"ada\", age: 36)\n36\nada\n",
    );
    assert_static(
        &format!(
            "{user}
main {{
    u := User(name: \"ada\", age: 36)
    t := Team(lead: u, names: [\"ada\"])
    n := t.names
}}
"
        ),
        "SFR-E0029",
    );
}

#[test]
fn borrows_through_fields() {
    assert_run(
        "\
struct Bag {
    items: [int],
    count: int
}

inc(n: &mut int) -> int {
    n = n + 1
    return n
}

total(b: &Bag) -> int {
    mut sum := 0
    for x in &b.items {
        sum = sum + x
    }
    return sum
}

add(b: &mut Bag, v: int) -> int {
    push(&mut b.items, v)
    b.count = b.count + 1
    return b.count
}

first(b: &Bag) -> &int {
    return &b.items[0]
}

main {
    mut bag := Bag(items: [1, 2], count: 2)
    add(&mut bag, 3)
    inc(&mut bag.count)
    echo(bag)
    echo(total(&bag))
    echo(first(&bag))
    {
        c := &mut bag.items[2]
        c = c * 10
    }
    echo(bag.items)
}
",
        "Bag(items: [1, 2, 3], count: 4)\n6\n1\n[1, 2, 30]\n",
    );
}

#[test]
fn a_field_loan_is_a_loan_of_the_whole_struct() {
    assert_static(
        &with_point(
            "\
both(a: &mut int, b: &int) -> int {
    return a + b
}

main {
    mut p := Point(x: 1, y: 2)
    echo(both(&mut p.x, &p.y))
}
",
        ),
        "SFR-E0035",
    );
    assert_static(
        &with_point(
            "\
main {
    mut p := Point(x: 1, y: 2)
    r := &mut p.x
    p.y = 3
    r = 4
}
",
        ),
        "SFR-E0035",
    );
}

#[test]
fn field_writes_need_a_mutable_owner() {
    assert_static(
        &with_point(
            "\
main {
    p := Point(x: 1, y: 2)
    p.x = 3
}
",
        ),
        "SFR-E0012",
    );
    assert_static(
        &with_point(
            "\
set(p: &Point) -> int {
    p.x = 3
    return 0
}

main {
    p := Point(x: 1, y: 2)
    set(&p)
}
",
        ),
        "SFR-E0033",
    );
}

#[test]
fn unknown_types_and_fields() {
    assert_static("main {\n    p: Pointt := 1\n}\n", "SFR-E0039");
    assert_static(
        "f(p: Missing) -> int {\n    return 0\n}\nmain {\n}\n",
        "SFR-E0039",
    );
    assert_static(
        &with_point("main {\n    p := Point(x: 1, y: 2)\n    echo(p.z)\n}\n"),
        "SFR-E0040",
    );
    assert_static(
        &with_point("main {\n    mut p := Point(x: 1, y: 2)\n    p.z = 1\n}\n"),
        "SFR-E0040",
    );
    assert_static("main {\n    n := 3\n    echo(n.x)\n}\n", "SFR-E0040");
    assert_static("main {\n    echo(Nope(a: 1))\n}\n", "SFR-E0006");
}

#[test]
fn struct_literals_name_every_field_once() {
    for literal in [
        "Point(x: 1)",
        "Point(x: 1, y: 2, z: 3)",
        "Point(x: 1, x: 2, y: 3)",
        "Point(1, 2)",
        "Point()",
    ] {
        assert_static(
            &with_point(&format!("main {{\n    p := {literal}\n}}\n")),
            "SFR-E0041",
        );
    }
    assert_static(
        &with_point("main {\n    p := Point(x: \"one\", y: 2)\n}\n"),
        "SFR-E0008",
    );
    assert_static(
        "add(a: int, b: int) -> int {\n    return a + b\n}\nmain {\n    echo(add(a: 1, b: 2))\n}\n",
        "SFR-E0041",
    );
}

#[test]
fn declarations_are_checked() {
    assert_static(
        &format!("{POINT}struct Point {{\n    z: int\n}}\nmain {{\n}}\n"),
        "SFR-E0007",
    );
    assert_static(
        &format!("{POINT}Point(a: int) -> int {{\n    return a\n}}\nmain {{\n}}\n"),
        "SFR-E0007",
    );
    assert_static(
        "struct P {\n    x: int,\n    x: int\n}\nmain {\n}\n",
        "SFR-E0007",
    );
    assert_static(
        "struct A {\n    b: B\n}\nstruct B {\n    a: A\n}\nmain {\n}\n",
        "SFR-E0042",
    );
    assert_static("struct Holder {\n    r: &int\n}\nmain {\n}\n", "SFR-E0031");
    assert_static("struct Empty {\n}\nmain {\n}\n", "SFR-E0005");
    // A struct may hold an array of itself: that is finite.
    assert_run(
        "\
struct Tree {
    value: int,
    kids: [Tree]
}

main {
    t := Tree(value: 1, kids: [Tree(value: 2, kids: [])])
    echo(t.kids[0].value)
}
",
        "2\n",
    );
}

#[test]
fn struct_is_a_reserved_word() {
    assert_static("main {\n    struct := 1\n}\n", "SFR-E0005");
}

#[test]
fn formatter_prints_structs_canonically() {
    let src = "\
struct Point {  x: int,
  y: int }

main {
    mut p := Point( x: 1,  y: 2 )
    p.x = p.y
    echo( p.x )
}
";
    let formatted = format_source("test.sfr", src).expect("formats");
    assert_eq!(
        formatted,
        "\
struct Point {
    x: int,
    y: int
}

main {
    mut p := Point(x: 1, y: 2)
    p.x = p.y
    echo(p.x)
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
}

#[test]
fn a_struct_named_like_a_built_in_takes_the_name() {
    // Found in review: the type checker treated `len(xs)` as the built-in while
    // the interpreter treated it as the struct, which crashed at run time.
    assert_static(
        "struct len {\n    a: int\n}\nmain {\n    mut xs := [1]\n    echo(len(xs))\n}\n",
        "SFR-E0041",
    );
    assert_run(
        "struct len {\n    a: int\n}\nmain {\n    echo(len(a: 2).a)\n}\n",
        "2\n",
    );
}

#[test]
fn a_local_that_shadows_a_struct_cannot_build_it() {
    assert_static(
        "struct P {\n    n: int\n}\nmain {\n    P := 3\n    r := P(n: 3)\n}\n",
        "SFR-E0041",
    );
}
