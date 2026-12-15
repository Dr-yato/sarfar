//! v0.56: trait objects. `dyn Shape` is a value of any type that implements
//! `Shape`: a concrete value is converted where a `dyn` is expected, and a
//! method call on it runs the method of the value's own type, found while
//! the program runs.

use sarfarc::{
    check_source, completions_at, definition_at, format_source, references_at, rename_at,
    render_human, run_source, type_at,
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

/// The one diagnostic `src` has, which must be `id`.
fn only(src: &str, id: &str) -> sarfarc::Diagnostic {
    let report = check_source("test.sfr", src);
    assert_eq!(
        report.diagnostics.len(),
        1,
        "expected one {id}, got\n{}",
        render_human(&report.diagnostics)
    );
    let d = report.diagnostics[0].clone();
    assert_eq!(d.id, id, "{}", render_human(&report.diagnostics));
    assert!(!run_source("test.sfr", src).ok);
    d
}

fn fix(d: &sarfarc::Diagnostic) -> &str {
    d.suggested_fix.as_deref().unwrap_or_default()
}

const SHAPES: &str = "\
trait Shape {
    name(self: &Self) -> string
    area(self: &Self) -> int

    describe(self: &Self) -> string {
        return \"{self.name()} of area {self.area()}\"
    }
}

struct Circle {
    r: int
}

struct Square {
    side: int
}

impl Circle {
    radius(self: &Circle) -> int {
        return self.r
    }
}

impl Shape for Circle {
    name(self: &Circle) -> string {
        return \"circle\"
    }

    area(self: &Circle) -> int {
        return 3 * self.r * self.r
    }
}

impl Shape for Square {
    name(self: &Square) -> string {
        return \"square\"
    }

    area(self: &Square) -> int {
        return self.side * self.side
    }

    describe(self: &Square) -> string {
        return \"a {self.side} by {self.side} square\"
    }
}
";

fn with_shapes(rest: &str) -> String {
    format!("{SHAPES}\n{rest}")
}

// ---------------------------------------------------------------- running

#[test]
fn one_array_holds_shapes_of_different_types() {
    assert_run(
        &with_shapes(
            "\
main {
    shapes: [dyn Shape] := [Circle(r: 1), Square(side: 2), Circle(r: 2)]
    mut total := 0
    for s in &shapes {
        total = total + s.area()
        echo(s.name())
    }
    echo(total)
}
",
        ),
        "circle\nsquare\ncircle\n19\n",
    );
}

#[test]
fn a_default_method_runs_for_the_concrete_type_and_an_override_wins() {
    assert_run(
        &with_shapes(
            "\
main {
    shapes: [dyn Shape] := [Circle(r: 1), Square(side: 2)]
    for s in &shapes {
        echo(s.describe())
    }
}
",
        ),
        "circle of area 3\na 2 by 2 square\n",
    );
}

#[test]
fn dyn_values_in_locals_parameters_fields_maps_options_and_returns() {
    assert_run(
        &with_shapes(
            "\
struct Scene {
    title: string,
    items: [dyn Shape]
}

pick(big: bool) -> dyn Shape {
    if big {
        return Square(side: 10)
    }
    return Circle(r: 1)
}

area_of(s: dyn Shape) -> int {
    return s.area()
}

main {
    one: dyn Shape := Circle(r: 2)
    echo(one.area())
    echo(pick(true).area())
    echo(area_of(pick(false)))
    scene := Scene(title: \"demo\", items: [Square(side: 3), Circle(r: 1)])
    echo(scene.items[0].name())
    m: Map[string, dyn Shape] := {\"a\": Circle(r: 1), \"b\": Square(side: 4)}
    echo(m.get(\"b\").unwrap_or(Circle(r: 0)).area())
    found: Option[dyn Shape] := Option.Some(value: Square(side: 5))
    match found {
        Some(value) { echo(value.describe()) }
        None { echo(\"none\") }
    }
    mut slot := pick(true)
    slot = Circle(r: 3)
    echo(slot.area())
    either: dyn Shape := if one.area() > 5 { Square(side: 1) } else { Circle(r: 1) }
    echo(either.name())
}
",
        ),
        "12\n100\n3\nsquare\n16\na 5 by 5 square\n27\nsquare\n",
    );
}

#[test]
fn a_borrowed_concrete_value_converts_to_a_borrowed_dyn() {
    assert_run(
        &with_shapes(
            "\
show(s: &dyn Shape) -> string {
    return s.describe()
}

main {
    c := Circle(r: 1)
    echo(show(&c))
    echo(c.radius())
    shapes: [dyn Shape] := [Square(side: 2)]
    echo(show(&shapes[0]))
    sq := Square(side: 3)
    r := &sq
    echo(show(&r))
}
",
        ),
        "circle of area 3\n1\na 2 by 2 square\na 3 by 3 square\n",
    );
}

#[test]
fn methods_that_take_mut_self_change_the_value_behind_the_dyn() {
    assert_run(
        "\
trait Counter {
    bump(self: &mut Self, by: int) -> int
    value(self: &Self) -> int
}

struct Clicks {
    n: int
}

struct Steps {
    taken: [int]
}

impl Counter for Clicks {
    bump(self: &mut Clicks, by: int) -> int {
        self.n = self.n + by
        return self.n
    }

    value(self: &Clicks) -> int {
        return self.n
    }
}

impl Counter for Steps {
    bump(self: &mut Steps, by: int) -> int {
        push(&mut self.taken, by)
        return len(self.taken)
    }

    value(self: &Steps) -> int {
        return len(self.taken)
    }
}

bump_all(xs: &mut [dyn Counter]) -> int {
    for x in &mut xs {
        x.bump(5)
    }
    return len(xs)
}

twice(c: &mut dyn Counter) -> int {
    c.bump(1)
    return c.bump(1)
}

main {
    mut counters: [dyn Counter] := [Clicks(n: 0), Steps(taken: [])]
    bump_all(&mut counters)
    for c in &mut counters {
        c.bump(2)
    }
    echo(counters[0].value())
    echo(counters[1].value())
    mut one: dyn Counter := Clicks(n: 10)
    echo(twice(&mut one))
    echo(twice(&mut counters[1]))
    echo(counters)
}
",
        "7\n2\n12\n4\n[Clicks(n: 7), Steps(taken: [5, 2, 1, 1])]\n",
    );
}

#[test]
fn a_method_that_takes_self_consumes_the_dyn() {
    let src = "\
trait Named {
    into_name(self: Self) -> string
}

struct Tag {
    label: string
}

impl Named for Tag {
    into_name(self: Tag) -> string {
        return clone(self.label)
    }
}

main {
    n: dyn Named := Tag(label: \"x\")
    echo(n.into_name())
    echo(n.into_name())
}
";
    let d = only(src, "SFR-E0028");
    assert_eq!(d.span.start.line, 18);
    assert_run(&src.replace("    echo(n.into_name())\n}", "}"), "x\n");
}

#[test]
fn echo_and_interpolation_print_the_concrete_value() {
    assert_run(
        &with_shapes(
            "\
main {
    s: dyn Shape := Circle(r: 2)
    echo(s)
    echo(\"got {s}\")
    echo(to_string(s))
    shapes: [dyn Shape] := [Square(side: 1), clone(s)]
    echo(shapes)
}
",
        ),
        "Circle(r: 2)\ngot Circle(r: 2)\nCircle(r: 2)\n[Square(side: 1), Circle(r: 2)]\n",
    );
}

#[test]
fn enums_and_built_in_types_can_be_behind_a_dyn() {
    assert_run(
        "\
trait Label {
    label(self: &Self) -> string
}

enum Tile {
    Floor,
    Wall(height: int)
}

impl Label for Tile {
    label(self: &Tile) -> string {
        return match self {
            Floor { \"floor\" }
            Wall(height) { \"wall {height}\" }
        }
    }
}

impl Label for int {
    label(self: &int) -> string {
        return \"#{self}\"
    }
}

impl Label for string {
    label(self: &string) -> string {
        return \"'{self}'\"
    }
}

main {
    n := 7
    labels: [dyn Label] := [Tile.Wall(height: 3), n, \"hi\", Tile.Floor]
    for l in &labels {
        echo(l.label())
    }
    echo(n + 1)
}
",
        "wall 3\n#7\n'hi'\nfloor\n8\n",
    );
}

#[test]
fn a_dyn_satisfies_a_bound_of_its_trait() {
    assert_run(
        &with_shapes(
            "\
announce[T: Shape](x: &T) -> string {
    return \"<{x.describe()}>\"
}

total[T: Shape](xs: &[T]) -> int {
    mut sum := 0
    for x in &xs {
        sum = sum + x.area()
    }
    return sum
}

main {
    s: dyn Shape := Square(side: 2)
    echo(announce(&s))
    shapes: [dyn Shape] := [Circle(r: 1), Square(side: 1)]
    echo(total(&shapes))
    c := Circle(r: 1)
    echo(announce(&c))
}
",
        ),
        "<a 2 by 2 square>\n4\n<circle of area 3>\n",
    );
}

#[test]
fn a_dyn_does_not_satisfy_a_bound_of_another_trait() {
    let src = with_shapes(
        "\
trait Other {
    other(self: &Self) -> int
}

use_other[T: Other](x: &T) -> int {
    return x.other()
}

main {
    s: dyn Shape := Square(side: 2)
    echo(use_other(&s))
}
",
    );
    let d = only(&src, "SFR-E0057");
    assert_eq!(d.actual_type.as_deref(), Some("dyn Shape"));
}

#[test]
fn generic_code_compares_dyn_values_by_their_concrete_values() {
    assert_run(
        &with_shapes(
            "\
same[T](a: &T, b: &T) -> bool {
    return a == b
}

main {
    a: dyn Shape := Circle(r: 1)
    b: dyn Shape := Circle(r: 1)
    c: dyn Shape := Square(side: 1)
    echo(same(&a, &b))
    echo(same(&a, &c))
}
",
        ),
        "true\nfalse\n",
    );
}

#[test]
fn closures_and_the_prelude_take_dyn_elements() {
    assert_run(
        &with_shapes(
            "\
main {
    shapes: [dyn Shape] := [Circle(r: 1), Square(side: 3)]
    echo(map(&shapes, fn(s) { s.area() }))
    echo(count(&shapes, fn(s) { s.area() > 5 }))
    make := fn(n: int) -> dyn Shape { Square(side: n) }
    echo(make(4).area())
}
",
        ),
        "[3, 9]\n1\n16\n",
    );
}

#[test]
fn two_traits_after_dyn_give_the_methods_of_both() {
    assert_run(
        &with_shapes(
            "\
trait Colored {
    color(self: &Self) -> string
}

impl Colored for Circle {
    color(self: &Circle) -> string {
        return \"red\"
    }
}

impl Colored for Square {
    color(self: &Square) -> string {
        return \"blue\"
    }
}

paint(x: &dyn Colored) -> string {
    return x.color()
}

main {
    xs: [dyn Shape + Colored] := [Circle(r: 1), Square(side: 2)]
    for x in &xs {
        echo(\"{x.color()} {x.name()}\")
        echo(paint(&x))
    }
    same: dyn Colored + Shape := Circle(r: 3)
    narrow: dyn Shape := same
    echo(narrow.area())
}
",
        ),
        "red circle\nred\nblue square\nblue\n27\n",
    );
}

#[test]
fn a_group_of_shapes_is_a_shape() {
    assert_run(
        &with_shapes(
            "\
struct Group {
    items: [dyn Shape]
}

impl Shape for Group {
    name(self: &Group) -> string {
        return \"group of {len(self.items)}\"
    }

    area(self: &Group) -> int {
        mut sum := 0
        for item in &self.items {
            sum = sum + item.area()
        }
        return sum
    }
}

main {
    inner := Group(items: [Circle(r: 1), Square(side: 1)])
    all: [dyn Shape] := [inner, Square(side: 2)]
    outer := Group(items: all)
    echo(outer.describe())
}
",
        ),
        "group of 2 of area 8\n",
    );
}

#[test]
fn constants_and_default_fields_may_be_dyn() {
    assert_run(
        &with_shapes(
            "\
const UNIT: dyn Shape := Square(side: 1)

struct Holder {
    shape: dyn Shape := Circle(r: 1)
}

main {
    echo(UNIT.area())
    h := Holder()
    echo(h.shape.name())
}
",
        ),
        "1\ncircle\n",
    );
}

#[test]
fn dyn_is_only_a_keyword_in_a_type_before_a_name() {
    // A struct may still be called `dyn`, and a local too.
    assert_run(
        "\
struct dyn {
    x: int
}

main {
    d: dyn := dyn(x: 1)
    dyn := [d]
    echo(dyn)
}
",
        "[dyn(x: 1)]\n",
    );
}

// ---------------------------------------------------------------- errors

#[test]
fn an_array_of_two_types_without_a_type_suggests_a_dyn() {
    let d = only(
        &with_shapes(
            "\
main {
    xs := [Circle(r: 1), Square(side: 2)]
    echo(len(xs))
}
",
        ),
        "SFR-E0008",
    );
    assert_eq!(d.expected_type.as_deref(), Some("Circle"));
    assert_eq!(d.actual_type.as_deref(), Some("Square"));
    assert!(fix(&d).contains("xs: [dyn Shape] := [...]"), "{}", fix(&d));
    // Without a trait both implement, the usual fix.
    let d = only(
        &with_shapes("main {\n    xs := [Circle(r: 1), 5]\n    echo(len(xs))\n}\n"),
        "SFR-E0008",
    );
    assert!(!fix(&d).contains("dyn"), "{}", fix(&d));
}

#[test]
fn a_value_whose_type_does_not_implement_the_trait_is_sfr_e0008() {
    let d = only(
        &with_shapes("main {\n    s: dyn Shape := 5\n    echo(s.area())\n}\n"),
        "SFR-E0008",
    );
    assert_eq!(d.expected_type.as_deref(), Some("dyn Shape"));
    assert_eq!(d.actual_type.as_deref(), Some("int"));
    assert!(fix(&d).contains("impl Shape for int"), "{}", fix(&d));
}

#[test]
fn values_are_converted_where_they_are_written_not_inside_containers() {
    let d = only(
        &with_shapes(
            "\
main {
    circles := [Circle(r: 1)]
    shapes: [dyn Shape] := circles
    echo(len(shapes))
}
",
        ),
        "SFR-E0008",
    );
    assert_eq!(d.expected_type.as_deref(), Some("[dyn Shape]"));
    assert_eq!(d.actual_type.as_deref(), Some("[Circle]"));
}

#[test]
fn a_mut_borrow_of_a_concrete_value_does_not_convert() {
    let d = only(
        &with_shapes(
            "\
grow(s: &mut dyn Shape) -> int {
    return s.area()
}

main {
    mut c := Circle(r: 1)
    echo(grow(&mut c))
}
",
        ),
        "SFR-E0008",
    );
    assert_eq!(d.expected_type.as_deref(), Some("&mut dyn Shape"));
    assert_eq!(d.actual_type.as_deref(), Some("&mut Circle"));
    assert!(fix(&d).contains("dyn Shape"), "{}", fix(&d));
}

#[test]
fn an_owned_value_where_a_borrowed_dyn_is_expected_suggests_a_borrow() {
    let d = only(
        &with_shapes(
            "\
show(s: &dyn Shape) -> int {
    return s.area()
}

main {
    echo(show(Circle(r: 1)))
}
",
        ),
        "SFR-E0008",
    );
    assert!(fix(&d).contains("`&name`"), "{}", fix(&d));
    // A named value is lent since v0.72, as `&c` is: `c` stays usable.
    let lent = with_shapes(
        "\
show(s: &dyn Shape) -> int {
    return s.area()
}

main {
    c := Circle(r: 1)
    echo(show(c) == show(&c))
    echo(c.area() == show(c))
}
",
    );
    let report = run_source("test.sfr", &lent);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "true\ntrue\n");
}

#[test]
fn a_dyn_moves_like_any_value_that_is_not_copied() {
    let d = only(
        &with_shapes(
            "\
main {
    s: dyn Shape := Circle(r: 1)
    t := s
    echo(s.area())
    echo(t.area())
}
",
        ),
        "SFR-E0028",
    );
    assert_eq!(d.span.start.line, 51);
    // Behind a `dyn`, even an `int` moves; the `int` itself was copied in.
    let label = "\
trait Label {
    label(self: &Self) -> string
}

impl Label for int {
    label(self: &int) -> string {
        return \"#{self}\"
    }
}

main {
    n := 5
    s: dyn Label := n
    echo(n)
    t := s
    echo(t.label())
    echo(s.label())
}
";
    let d = only(label, "SFR-E0028");
    assert_eq!(d.span.start.line, 17);
    let fixed = label.replace("    echo(s.label())\n", "");
    assert_run(&fixed, "5\n#5\n");
    // Into a `dyn`, a value moves as its own type does.
    let d = only(
        &with_shapes("main {\n    c := Circle(r: 1)\n    s: dyn Shape := c\n    echo(c)\n}\n"),
        "SFR-E0028",
    );
    assert_eq!(d.span.start.line, 51);
    let d = only(
        &with_shapes(
            "main {\n    xs: [dyn Shape] := [Circle(r: 1)]\n    x := xs[0]\n    echo(x.area())\n}\n",
        ),
        "SFR-E0029",
    );
    assert_eq!(d.span.start.line, 50);
}

#[test]
fn only_the_traits_methods_can_be_called_on_a_dyn() {
    let d = only(
        &with_shapes("main {\n    s: dyn Shape := Circle(r: 1)\n    echo(s.radius())\n}\n"),
        "SFR-E0040",
    );
    assert!(d.message.contains("dyn Shape"), "{}", d.message);
    assert!(fix(&d).contains("area"), "{}", fix(&d));
    let d = only(
        &with_shapes("main {\n    s: dyn Shape := Circle(r: 1)\n    echo(s.r)\n}\n"),
        "SFR-E0040",
    );
    assert!(d.message.contains("dyn Shape"), "{}", d.message);
}

#[test]
fn a_method_both_traits_declare_is_ambiguous() {
    let d = only(
        "\
trait A {
    go(self: &Self) -> int
}

trait B {
    go(self: &Self) -> int
}

run(x: &dyn A + B) -> int {
    return x.go()
}

main {
    echo(1)
}
",
        "SFR-E0040",
    );
    assert!(d.message.contains("A, B"), "{}", d.message);
}

#[test]
fn a_trait_whose_method_mentions_self_elsewhere_cannot_be_dyn() {
    let src = "\
trait Same {
    id(self: &Self) -> int
    same(self: &Self, other: &Self) -> bool
}

struct A {
    n: int
}

impl Same for A {
    id(self: &A) -> int {
        return self.n
    }

    same(self: &A, other: &A) -> bool {
        return self.n == other.n
    }
}

main {
    x: dyn Same := A(n: 1)
    echo(x.id())
}
";
    let d = only(src, "SFR-E0079");
    assert_eq!(d.span.start.line, 21);
    assert!(d.message.contains("`same`"), "{}", d.message);
    assert!(d.message.contains("dyn Same"), "{}", d.message);
    assert!(fix(&d).contains("[T: Same]"), "{}", fix(&d));
    // A result of type `Self` too, also nested in another type.
    for (method, text) in [
        ("copy", "copy(self: &Self) -> Self"),
        ("all", "all(self: &Self) -> [Self]"),
        ("pair", "pair(self: &Self, other: Option[Self]) -> int"),
    ] {
        let src = format!(
            "trait T {{\n    {text}\n}}\n\nshow(x: &dyn T) -> int {{\n    return 1\n}}\n\nmain {{\n    echo(1)\n}}\n"
        );
        let d = only(&src, "SFR-E0079");
        assert!(d.message.contains(&format!("`{method}`")), "{}", d.message);
        assert_eq!(d.span.start.line, 5, "{method}");
    }
    // A trait that is never used as `dyn` is fine.
    let ok = check_source(
        "test.sfr",
        &src.replace("x: dyn Same := A(n: 1)", "x := A(n: 1)"),
    );
    assert!(ok.ok, "{}", render_human(&ok.diagnostics));
}

#[test]
fn a_match_on_a_dyn_is_sfr_e0080() {
    let d = only(
        &with_shapes(
            "\
main {
    s: dyn Shape := Circle(r: 1)
    match s {
        x { echo(x.area()) }
    }
}
",
        ),
        "SFR-E0080",
    );
    assert_eq!(d.span.start.line, 50);
    assert!(fix(&d).contains("enum"), "{}", fix(&d));
    // Looking inside a `dyn` field of a variant is the same error.
    let d = only(
        &with_shapes(
            "\
enum Slot {
    Full(item: dyn Shape),
    Empty
}

main {
    s := Slot.Full(item: Circle(r: 1))
    match s {
        Full(item: Circle(r)) { echo(r) }
        else { echo(0) }
    }
}
",
        ),
        "SFR-E0080",
    );
    assert_eq!(d.span.start.line, 56);
    // Binding the field is fine.
    assert_run(
        &with_shapes(
            "\
enum Slot {
    Full(item: dyn Shape),
    Empty
}

main {
    s := Slot.Full(item: Circle(r: 1))
    match s {
        Full(item) { echo(item.area()) }
        Empty { echo(0) }
    }
}
",
        ),
        "3\n",
    );
}

#[test]
fn dyn_values_cannot_be_compared_ordered_or_used_as_keys() {
    let cases = [
        "    echo(a == b)",
        "    echo(a != b)",
        "    echo(a < b)",
        "    assert_eq(a, b)",
        "    xs: [dyn Shape] := [Circle(r: 1)]\n    echo(contains(xs, b))",
        "    xs: [dyn Shape] := [Circle(r: 1)]\n    ys: [dyn Shape] := [Circle(r: 1)]\n    echo(xs == ys)",
        "    m: Map[dyn Shape, int] := {}\n    echo(m)",
        "    s: Set[dyn Shape] := {}\n    echo(s)",
    ];
    for case in cases {
        let src = with_shapes(&format!(
            "main {{\n    a: dyn Shape := Circle(r: 1)\n    b: dyn Shape := Circle(r: 1)\n{case}\n}}\n"
        ));
        let report = check_source("test.sfr", &src);
        assert!(
            report.diagnostics.iter().any(|d| d.id == "SFR-E0008"),
            "{case}: {}",
            render_human(&report.diagnostics)
        );
    }
}

#[test]
fn names_after_dyn_must_be_traits() {
    let d = only(
        &with_shapes("main {\n    s: dyn Nope := Circle(r: 1)\n    echo(1)\n}\n"),
        "SFR-E0053",
    );
    assert!(d.message.contains("Nope"), "{}", d.message);
    let d = only(
        &with_shapes("main {\n    s: dyn Circle := Circle(r: 1)\n    echo(1)\n}\n"),
        "SFR-E0053",
    );
    assert!(d.message.contains("not a trait"), "{}", d.message);
    let d = only(
        &with_shapes("main {\n    s: dyn int := 1\n    echo(1)\n}\n"),
        "SFR-E0053",
    );
    assert!(d.message.contains("not a trait"), "{}", d.message);
}

#[test]
fn a_trait_written_as_a_type_suggests_dyn() {
    let d = only(
        &with_shapes("show(x: &Shape) -> int {\n    return 1\n}\n\nmain {\n    echo(1)\n}\n"),
        "SFR-E0039",
    );
    assert!(d.message.contains("trait"), "{}", d.message);
    assert!(fix(&d).contains("&dyn Shape"), "{}", fix(&d));
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_keeps_dyn_types_as_written() {
    let src = with_shapes(
        "\
trait Colored {
    color(self: &Self) -> string
}

show(s: &dyn Shape, all: [dyn Shape + Colored]) -> Option[dyn Shape] {
    return Option.None
}

main {
    xs: [dyn Colored + Shape] := []
    f: fn(&dyn Shape) -> int := fn(s: &dyn Shape) -> int { s.area() }
    echo(len(xs))
}
",
    );
    let formatted = format_source("test.sfr", &src).expect("formats");
    assert_eq!(formatted, src);
    assert!(formatted.contains("[dyn Colored + Shape]"));
}

// ---------------------------------------------------------------- editors

fn position(src: &str, needle: &str, offset: usize) -> (u32, u32) {
    let at = src.find(needle).expect("needle") + offset;
    let before = &src[..at];
    let line = before.matches('\n').count() as u32 + 1;
    let column = (at - before.rfind('\n').map_or(0, |i| i + 1)) as u32 + 1;
    (line, column)
}

const EDITOR: &str = "\
trait Shape {
    area(self: &Self) -> int
}

struct Circle {
    r: int
}

impl Shape for Circle {
    area(self: &Circle) -> int {
        return self.r
    }
}

total(shapes: &[dyn Shape]) -> int {
    mut sum := 0
    for s in &shapes {
        sum = sum + s.area()
    }
    return sum
}

main {
    one: dyn Shape := Circle(r: 1)
    echo(one.area())
}
";

#[test]
fn hover_shows_the_dyn_type() {
    let (line, column) = position(EDITOR, "one.area", 0);
    let (_, ty) = type_at("t.sfr", EDITOR, line, column).expect("a type");
    assert_eq!(ty, "dyn Shape");
    // A loop over `&shapes` lends each element; a use reads it.
    let (line, column) = position(EDITOR, "s in &shapes", 0);
    let (_, ty) = type_at("t.sfr", EDITOR, line, column).expect("a type");
    assert_eq!(ty, "&dyn Shape");
    let (line, column) = position(EDITOR, "s.area", 0);
    let (_, ty) = type_at("t.sfr", EDITOR, line, column).expect("a type");
    assert_eq!(ty, "dyn Shape");
}

#[test]
fn definition_on_a_dyn_type_and_its_methods_goes_to_the_trait() {
    let trait_at = position(EDITOR, "Shape {", 0);
    for (needle, offset) in [("Shape]) -> int", 0), ("Shape := Circle", 0)] {
        let (line, column) = position(EDITOR, needle, offset);
        let found = definition_at("t.sfr", EDITOR, line, column).expect("a definition");
        assert_eq!(
            (found.span.start.line, found.span.start.column),
            trait_at,
            "{needle}"
        );
    }
    let method_at = position(EDITOR, "area(self: &Self)", 0);
    for needle in ["area())", "area()\n    }"] {
        let (line, column) = position(EDITOR, needle, 0);
        let found = definition_at("t.sfr", EDITOR, line, column).expect("a definition");
        assert_eq!(
            (found.span.start.line, found.span.start.column),
            method_at,
            "{needle}"
        );
    }
}

#[test]
fn completion_after_a_dyn_value_offers_the_traits_methods() {
    let src = EDITOR.replace("echo(one.area())", "echo(one.)");
    let (line, column) = position(&src, "one.)", 4);
    let labels: Vec<String> = completions_at("t.sfr", &src, line, column)
        .into_iter()
        .map(|c| c.label)
        .collect();
    assert_eq!(labels, ["area"]);
}

#[test]
fn references_and_rename_reach_the_trait_inside_dyn_types() {
    let (line, column) = position(EDITOR, "Shape {", 0);
    let found = references_at("t.sfr", EDITOR, line, column, true, &[]);
    // The declaration, the impl, and the two `dyn` types.
    assert_eq!(found.len(), 4, "{found:?}");
    let edits = rename_at("t.sfr", EDITOR, line, column, "Figure", &[]).expect("renames");
    assert_eq!(edits.len(), 4, "{edits:?}");
    assert!(edits.iter().all(|e| e.new_text == "Figure"));
    // The trait's method: its declaration and the two calls on a `dyn`.
    // The impl's method is a declaration of its own, which rename keeps in
    // step with the trait.
    let (line, column) = position(EDITOR, "area(self: &Self)", 0);
    let found = references_at("t.sfr", EDITOR, line, column, true, &[]);
    assert_eq!(found.len(), 3, "{found:?}");
    let edits = rename_at("t.sfr", EDITOR, line, column, "size", &[]).expect("renames");
    assert_eq!(edits.len(), 4, "{edits:?}");
}

// ---------------------------------------------------------------- more cases

#[test]
fn function_values_generic_types_and_returned_borrows_work_with_dyn() {
    assert_run(
        &with_shapes(
            "\
struct Bag[T] {
    items: [T]
}

impl Shape for Bag {
    name(self: &Bag[T]) -> string {
        return \"bag\"
    }

    area(self: &Bag[T]) -> int {
        return len(self.items)
    }
}

first(xs: &[Circle]) -> &dyn Shape {
    return &xs[0]
}

apply(f: fn(&dyn Shape) -> int, s: &dyn Shape) -> int {
    return f(&s)
}

doubled(s: &dyn Shape) -> int {
    return 2 * s.area()
}

main {
    shapes: [dyn Shape] := [Bag(items: [1, 2, 3]), Bag(items: [\"a\"])]
    for s in &shapes {
        echo(s.describe())
    }
    circles := [Circle(r: 2)]
    echo(first(&circles).area())
    echo(apply(doubled, &shapes[0]))
    echo(apply(fn(s) { s.area() + 1 }, &shapes[1]))
}
",
        ),
        "bag of area 3\nbag of area 1\n12\n6\n2\n",
    );
}

#[test]
fn a_trait_may_take_a_dyn_of_itself_and_self_converts_in_a_default() {
    assert_run(
        "\
trait Sized2 {
    size(self: &Self) -> int

    bigger(self: &Self, other: &dyn Sized2) -> bool {
        return self.size() > other.size()
    }

    report(self: &Self) -> string {
        return show(&self)
    }
}

struct Box2 {
    n: int
}

impl Sized2 for Box2 {
    size(self: &Box2) -> int {
        return self.n
    }
}

impl Sized2 for int {
    size(self: &int) -> int {
        return self
    }
}

show(s: &dyn Sized2) -> string {
    return \"size {s.size()}\"
}

main {
    b := Box2(n: 5)
    n := 9
    echo(b.bigger(&n))
    items: [dyn Sized2] := [n, b]
    echo(items[0].bigger(&items[1]))
    echo(items[1].report())
}
",
        "false\ntrue\nsize 5\n",
    );
}

#[test]
fn a_method_of_a_dyn_taken_without_a_call_is_a_bound_method() {
    // SFR-E0073 before v0.65: the value copies the `dyn` and calls the
    // method of the type it holds.
    assert_run(
        &with_shapes(
            "main {\n    s: dyn Shape := Circle(r: 1)\n    f := s.area\n    echo(f() > 0)\n}\n",
        ),
        "true\n",
    );
}

#[test]
fn a_money_parameter_is_copied() {
    // Fixed on the way (v0.56): the move checker read a written `money`
    // parameter as a type that moves.
    assert_run(
        "\
twice(m: money) -> money {
    a := m
    return a + m
}

main {
    echo(twice(money(1.25d, \"USD\")))
}
",
        "USD 2.50\n",
    );
}

#[test]
fn completion_offers_dyn() {
    let src = "struct Circle {\n    r: int\n}\n\nmain {\n    c: dy := 1\n}\n";
    let labels: Vec<String> = completions_at("t.sfr", src, 6, 10)
        .into_iter()
        .map(|c| c.label)
        .collect();
    assert!(labels.contains(&"dyn".to_string()), "{labels:?}");
}

mod aliased {
    use std::fs;
    use std::path::PathBuf;

    use sarfarc::{check_source, render_human, run_source};

    fn project(files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "sarfar-dyn-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        for (name, text) in files {
            let path = dir.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        dir
    }

    const GEO: &str = "\
pub trait Shape {
    area(self: &Self) -> int
}

trait Hidden {
    secret(self: &Self) -> int
}

pub struct Square {
    side: int
}

impl Shape for Square {
    area(self: &Square) -> int {
        return self.side * self.side
    }
}
";

    #[test]
    fn a_trait_reached_through_an_alias_can_follow_dyn() {
        let main = "\
import \"geo.sfr\" as geo

struct Dot {
    n: int
}

impl geo.Shape for Dot {
    area(self: &Dot) -> int {
        return 0
    }
}

main {
    xs: [dyn geo.Shape] := [geo.Square(side: 3), Dot(n: 1)]
    for x in &xs {
        echo(x.area())
    }
}
";
        let dir = project(&[("geo.sfr", GEO), ("main.sfr", main)]);
        let path = dir.join("main.sfr");
        let report = run_source(path.to_str().unwrap(), main);
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        assert_eq!(report.stdout, "9\n0\n");
        for (written, id) in [
            ("dyn geo.Nope", "SFR-E0006"),
            ("dyn geo.Hidden", "SFR-E0077"),
        ] {
            let text = main.replace("dyn geo.Shape", written);
            fs::write(&path, &text).unwrap();
            let report = check_source(path.to_str().unwrap(), &text);
            assert!(
                report.diagnostics.iter().any(|d| d.id == id),
                "{written}: {}",
                render_human(&report.diagnostics)
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }
}

// ------------------------------------------------ with v0.50 to v0.53
//
// Added at integration: `dyn` with method values (v0.50), `&mut` map loops
// (v0.51), `@allow` (v0.52), and import aliases (v0.53).

#[test]
fn a_trait_method_named_as_a_value_is_one_clean_error_whose_fix_runs() {
    // `Shape.area` names no code: each type has its own `area`. The error
    // is SFR-E0073 alone, and the closure its fix writes, pasted in its
    // place, runs: typed where no function type is expected, and taking
    // its types from the one that is (`map` passes copies).
    let program = |line: &str| {
        format!("{SHAPES}\napply(f: fn(&dyn Shape) -> int, s: &dyn Shape) -> int {{\n    return f(&s)\n}}\n\nmain {{\n    shapes: [dyn Shape] := [Circle(r: 1), Square(side: 2)]\n    {line}\n}}\n")
    };
    for (line, closure, then, expected) in [
        (
            "f: fn(&dyn Shape) -> int := Shape.area",
            "fn(shape) { shape.area() }",
            "echo(f(&shapes[1]))",
            "4\n",
        ),
        (
            "echo(map(&shapes, Shape.area))",
            "fn(shape) { shape.area() }",
            "",
            "[3, 4]\n",
        ),
        (
            "echo(apply(Shape.area, &shapes[0]))",
            "fn(shape) { shape.area() }",
            "",
            "3\n",
        ),
        (
            "f := Shape.area",
            "fn(shape: &dyn Shape) { shape.area() }",
            "echo(f(&shapes[0]))",
            "3\n",
        ),
    ] {
        let d = only(&program(line), "SFR-E0073");
        assert!(d.message.contains("`Shape.area`"), "{line}: {}", d.message);
        assert!(fix(&d).contains("as `Circle.area`"), "{line}: {}", fix(&d));
        assert!(
            fix(&d).contains(&format!("`{closure}`")),
            "{line}: {}",
            fix(&d)
        );
        assert_eq!(d.actual_type.as_deref(), Some("fn(&dyn Shape) -> int"));
        let pasted = format!("{}\n    {then}", line.replace("Shape.area", closure));
        assert_run(&program(&pasted), expected);
    }
    // A method that changes its receiver gets no closure in the fix.
    let counter = "trait Counter {\n    bump(self: &mut Self) -> int\n}\n\nstruct C {\n    n: int\n}\n\nimpl Counter for C {\n    bump(self: &mut C) -> int {\n        self.n = self.n + 1\n        return self.n\n    }\n}\n\nmain {\n    f := Counter.bump\n}\n";
    let d = only(counter, "SFR-E0073");
    assert_eq!(
        fix(&d),
        "Name it through a type that implements `Counter`, as `C.bump`."
    );
    // Called through the trait, or naming a method the trait does not
    // have: SFR-E0040, without a second error for the borrow.
    let d = only(&program("echo(Shape.area(&shapes[0]))"), "SFR-E0040");
    assert!(fix(&d).contains("`value.area(...)`"), "{}", fix(&d));
    assert!(fix(&d).contains("`Circle.area(...)`"), "{}", fix(&d));
    for line in ["f := Shape.volume", "echo(Shape.volume(&shapes[0]))"] {
        let d = only(&program(line), "SFR-E0040");
        assert_eq!(d.message, "trait `Shape` has no method `volume`");
        assert_eq!(
            fix(&d),
            "Trait `Shape` declares `name`, `area`, and `describe`. Check the spelling."
        );
    }
    // A type's method is still a value, of its own type, which does not
    // convert to a function of `&dyn Shape`.
    let d = only(
        &program("f: fn(&dyn Shape) -> int := Circle.area"),
        "SFR-E0008",
    );
    assert_eq!(d.expected_type.as_deref(), Some("fn(&dyn Shape) -> int"));
    assert_eq!(d.actual_type.as_deref(), Some("fn(&Circle) -> int"));
    // A local named like the trait is a value as before.
    assert_run(&program("Shape := 3\n    echo(Shape)"), "3\n");
}

#[test]
fn dyn_values_in_a_map_change_in_place_in_a_mut_loop() {
    // v0.51: `for k, v in &mut m` lends each value. For a `dyn Shape` value
    // a method that changes it runs the method of its own type, the value
    // can be lent on as `&mut s`, and assigning a value of another type
    // replaces it.
    let src = "\
trait Shape {
    area(self: &Self) -> int

    grow(self: &mut Self, by: int) -> int
}

struct Circle {
    r: int
}

struct Square {
    side: int
}

impl Shape for Circle {
    area(self: &Circle) -> int {
        return 3 * self.r * self.r
    }

    grow(self: &mut Circle, by: int) -> int {
        self.r = self.r + by
        return self.r
    }
}

impl Shape for Square {
    area(self: &Square) -> int {
        return self.side * self.side
    }

    grow(self: &mut Square, by: int) -> int {
        self.side = self.side + by
        return self.side
    }
}

enlarge(s: &mut dyn Shape) -> int {
    return s.grow(10)
}

main {
    mut shapes: Map[string, dyn Shape] := {\"c\": Circle(r: 1), \"s\": Square(side: 2)}
    for name, s in &mut shapes {
        echo(\"{name}: {s.area()}, grown to {s.grow(1)}, enlarged to {enlarge(&mut s)}\")
        if name == \"c\" {
            s = Square(side: 1)
        }
    }
    for name, s in &shapes {
        echo(\"{name}: {s.area()}\")
    }
    echo(shapes)
}
";
    assert_run(
        src,
        "c: 3, grown to 2, enlarged to 12\ns: 4, grown to 3, enlarged to 13\nc: 1\ns: 169\n{\"c\": Square(side: 1), \"s\": Square(side: 13)}\n",
    );
}

mod capabilities {
    use std::fs;
    use std::path::PathBuf;

    use sarfarc::{check_source, render_human, run_source_with, Access, RunOptions};

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "sarfar-dyn-allow-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(dir.join("data")).unwrap();
        fs::create_dir_all(dir.join("secret")).unwrap();
        sarfarc::paths::canonicalize(&dir).unwrap()
    }

    /// A path inside a SARFAR string literal.
    fn lit(path: &std::path::Path) -> String {
        path.display().to_string().replace('\\', "\\\\")
    }

    const SOURCES: &str = "\
DECLARE

trait Source {
    load(self: &Self) -> Result[string, string]
}

struct File {
    path: string
}

struct Fixed {
    text: string
}

impl Source for File {
    load(self: &File) -> Result[string, string] {
        return read_file(self.path)
    }
}

impl Source for Fixed {
    load(self: &Fixed) -> Result[string, string] {
        return Result.Ok(value: clone(self.text))
    }
}

main {
    sources: [dyn Source] := [File(path: \"IN\"), Fixed(text: \"fixed\"), File(path: \"OUT\")]
    for s in &sources {
        echo(s.load().is_ok())
    }
}
";

    #[test]
    fn a_read_through_a_dyn_method_is_declared_granted_and_confined() {
        // v0.52: the check finds `read_file` in a method only called through
        // `dyn`, and the run confines it to the declared directory.
        let dir = temp_dir();
        fs::write(dir.join("data").join("in.txt"), "in").unwrap();
        fs::write(dir.join("secret").join("s.txt"), "s").unwrap();
        let src = SOURCES
            .replace("IN", &lit(&dir.join("data").join("in.txt")))
            .replace("OUT", &lit(&dir.join("secret").join("s.txt")));
        let main = dir.join("main.sfr");
        let path = main.to_str().unwrap();
        let undeclared = src.replace("DECLARE", "@allow(write: \"data/\")");
        fs::write(&main, &undeclared).unwrap();
        let report = check_source(path, &undeclared);
        let ids: Vec<&str> = report.diagnostics.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(
            ids,
            ["SFR-E0075", "SFR-E0075"],
            "{}",
            render_human(&report.diagnostics)
        );
        assert!(report.diagnostics[1]
            .message
            .contains("calls `read_file` without declaring `@allow(read)`"));
        let declared = src.replace("DECLARE", "@allow(read: \"data/\")");
        fs::write(&main, &declared).unwrap();
        assert!(check_source(path, &declared).ok);
        // Not granted: it does not start.
        let refused = run_source_with(path, &declared, &RunOptions::default());
        assert_eq!(refused.diagnostics[0].id, "SFR-E0076");
        assert_eq!(refused.stdout, "");
        // Granted everywhere: narrowed to `data/`, through `dyn` too.
        let options = RunOptions {
            read: Access::Everywhere,
            ..RunOptions::default()
        };
        let report = run_source_with(path, &declared, &options);
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        assert_eq!(report.stdout, "true\ntrue\nfalse\n");
        let _ = fs::remove_dir_all(dir);
    }
}

mod aliased_library {
    use std::fs;
    use std::path::PathBuf;

    use sarfarc::{check_source, render_human, run_source};

    const GEO: &str = "\
pub trait Shape {
    area(self: &Self) -> int

    describe(self: &Self) -> string {
        return \"area {self.area()}\"
    }
}

pub struct Square {
    side: int
}

impl Shape for Square {
    area(self: &Square) -> int {
        return self.side * self.side
    }
}

pub total(shapes: &[dyn Shape]) -> int {
    mut sum := 0
    for s in &shapes {
        sum = sum + s.area()
    }
    return sum
}

pub biggest(a: &dyn Shape, b: &dyn Shape) -> string {
    if a.area() >= b.area() {
        return a.describe()
    }
    return b.describe()
}
";

    const MAIN: &str = "\
import \"geo.sfr\" as geo

struct Dot {
    n: int
}

impl geo.Shape for Dot {
    area(self: &Dot) -> int {
        return self.n
    }

    describe(self: &Dot) -> string {
        return \"a dot of {self.n}\"
    }
}

main {
    xs: [dyn geo.Shape] := [geo.Square(side: 3), Dot(n: 20)]
    echo(geo.total(&xs))
    d := Dot(n: 1)
    sq := geo.Square(side: 2)
    echo(geo.biggest(&d, &sq))
    echo(geo.biggest(&xs[1], &xs[0]))
    LINE
}
";

    fn project() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "sarfar-dyn-lib-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("geo.sfr"), GEO).unwrap();
        dir
    }

    #[test]
    fn a_library_takes_dyn_values_of_the_programs_own_types() {
        // v0.53: the library's functions take `dyn` values of its trait, of
        // its types and of the program's; its default method runs unless
        // the program's type writes its own.
        let dir = project();
        let main = dir.join("main.sfr");
        let path = main.to_str().unwrap();
        let src = MAIN.replace("LINE", "echo(geo.Square(side: 1).describe())");
        fs::write(&main, &src).unwrap();
        let report = run_source(path, &src);
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        assert_eq!(report.stdout, "29\narea 4\na dot of 20\narea 1\n");
        // The trait's method through the alias is not a value either, and
        // the fix's closure, as written, runs.
        let src = MAIN.replace("LINE", "f := geo.Shape.area");
        fs::write(&main, &src).unwrap();
        let report = check_source(path, &src);
        assert_eq!(
            report.diagnostics.len(),
            1,
            "{}",
            render_human(&report.diagnostics)
        );
        let d = &report.diagnostics[0];
        assert_eq!(d.id, "SFR-E0073");
        let fix = d.suggested_fix.clone().unwrap_or_default();
        let closure = "fn(shape: &dyn geo.Shape) { shape.area() }";
        assert!(fix.contains(&format!("`{closure}`")), "{fix}");
        let src = MAIN.replace(
            "LINE",
            &format!("f: fn(&dyn geo.Shape) -> int := {closure}\n    echo(f(&xs[0]))"),
        );
        fs::write(&main, &src).unwrap();
        let report = run_source(path, &src);
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        assert!(
            report.stdout.ends_with("a dot of 20\n9\n"),
            "{}",
            report.stdout
        );
        let _ = fs::remove_dir_all(dir);
    }
}
