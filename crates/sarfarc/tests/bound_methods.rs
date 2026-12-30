//! v0.65: bound methods and variant constructors as values.
//!
//! `p.norm` without a call is a function value that holds its receiver:
//! the closure `fn(args) { p.norm(args) }`, with the method's parameters
//! after `self`. How it holds the receiver follows `self`:
//!
//! - `self: &T`: a copy of the receiver's local, taken when the value is
//!   made. The local is read, not moved, and may itself be a borrow.
//! - `self: T`: the local moves in (a copy type is copied), as a closure's
//!   capture does.
//! - `self: &mut T`: a `&mut` loan of the local (v0.62), so the value must
//!   be written straight as an argument for a call-only parameter.
//!
//! The receiver is a local, or fields of one; anything else is SFR-E0091.
//! A variant with fields, `Shape.Circle`, is a function that takes the
//! fields in their declared order.

use sarfarc::{
    check_source, definition_at, format_source, references_at, render_human, run_source, type_at,
    Diagnostic,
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

/// The one diagnostic a program reports, which must have id `id`; the
/// program must not run either.
fn only(src: &str, id: &str) -> Diagnostic {
    let report = check_source("test.sfr", src);
    assert_eq!(
        report.diagnostics.len(),
        1,
        "expected only {id}, got\n{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(
        report.diagnostics[0].id,
        id,
        "{}",
        render_human(&report.diagnostics)
    );
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert_eq!(executed.stdout, "");
    report.diagnostics[0].clone()
}

fn pos(src: &str, needle: &str, nth: usize, offset: u32) -> (u32, u32) {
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

const POINT: &str = "\
struct Point {
    x: int,
    y: int
}

struct Counter {
    n: int
}

struct Game {
    player: Point,
    name: string
}

impl Point {
    origin() -> Point {
        return Point(x: 0, y: 0)
    }

    norm(self: &Point) -> int {
        return self.x * self.x + self.y * self.y
    }

    dist(self: &Point, other: &Point) -> int {
        return abs(self.x - other.x) + abs(self.y - other.y)
    }

    scaled(self: &Point, k: int) -> Point {
        return Point(x: self.x * k, y: self.y * k)
    }

    into_pair(self: Point) -> [int] {
        return [self.x, self.y]
    }

    shift(self: &mut Point, dx: int) -> int {
        self.x = self.x + dx
        return self.x
    }
}

impl Counter {
    bump(self: &mut Counter) -> int {
        self.n = self.n + 1
        return self.n
    }
}

times(n: int, f: fn() -> int) -> int {
    mut last := 0
    for i in 0..n {
        last = f()
    }
    return last
}

each(xs: &[int], f: fn(int) -> int) -> int {
    mut last := 0
    for x in &xs {
        last = f(clone(x))
    }
    return last
}

both(f: fn() -> int, g: fn() -> int) -> int {
    return f() + g()
}

with_counter(c: &mut Counter, f: fn() -> int) -> int {
    return f()
}

keep(f: fn() -> int) -> [fn() -> int] {
    return [f]
}
";

fn with_point(body: &str) -> String {
    format!("{POINT}\n{body}")
}

// ---------------------------------------------------------------- &self

#[test]
fn a_bound_method_holds_a_copy_of_its_receiver() {
    assert_run(
        &with_point(
            "\
main {
    p := Point(x: 3, y: 4)
    f := p.norm
    echo(f())
    echo(f())
    // `p` was read, not moved.
    echo(p.x)
    d := p.dist
    o := Point(x: 0, y: 0)
    echo(d(&o))
}
",
        ),
        "25\n25\n3\n7\n",
    );
}

#[test]
fn a_change_to_the_receiver_after_binding_is_not_seen() {
    // The value holds a copy, not a loan: no alias of `p` survives.
    assert_run(
        &with_point(
            "\
main {
    mut p := Point(x: 1, y: 0)
    f := p.norm
    p.x = 10
    p = Point(x: 5, y: 5)
    echo(f())
    echo(p.norm())
}
",
        ),
        "1\n50\n",
    );
}

#[test]
fn a_bound_method_lends_each_argument_to_map() {
    assert_run(
        &with_point(
            "\
main {
    origin := Point(x: 1, y: 1)
    points := [Point(x: 3, y: 4), Point(x: 1, y: 0)]
    echo(map(&points, origin.dist))
    echo(origin)
    k := 3
    scale: fn(int) -> Point := origin.scaled
    echo(scale(k))
}
",
        ),
        "[5, 1]\nPoint(x: 1, y: 1)\nPoint(x: 3, y: 3)\n",
    );
}

#[test]
fn a_bound_method_outlives_its_receiver_and_can_be_kept() {
    // Returned, stored in an array and a struct: the copy goes along.
    assert_run(
        &with_point(
            "\
struct Probe {
    measure: fn() -> int
}

measure_of(x: int) -> fn() -> int {
    p := Point(x: x, y: 0)
    return p.norm
}

main {
    a := Point(x: 1, y: 1)
    b := Point(x: 2, y: 0)
    fs := [a.norm, b.norm, measure_of(3)]
    for f in &fs {
        echo(f())
    }
    probe := Probe(measure: a.norm)
    echo(probe.measure())
    echo(len(keep(b.norm)))
}
",
        ),
        "2\n4\n9\n2\n1\n",
    );
}

#[test]
fn a_borrowed_receiver_is_copied_for_a_shared_method() {
    assert_run(
        &with_point(
            "\
nearest(p: &Point, others: &[Point]) -> [int] {
    return map(&others, p.dist)
}

impl Game {
    score(self: &Game) -> int {
        f := self.player.norm
        return f()
    }
}

main {
    p := Point(x: 0, y: 0)
    others := [Point(x: 1, y: 2), Point(x: 3, y: 3)]
    echo(nearest(&p, &others))
    g := Game(player: Point(x: 2, y: 2), name: \"g\")
    echo(g.score())
    // A field path: the local it starts from is copied.
    h := g.player.norm
    echo(h())
    echo(g.name)
    for q in &others {
        n := q.norm
        echo(n())
    }
}
",
        ),
        "[3, 6]\n8\n8\ng\n5\n18\n",
    );
}

// ---------------------------------------------------------------- self

#[test]
fn a_by_value_method_moves_its_receiver_in() {
    assert_run(
        &with_point(
            "\
main {
    p := Point(x: 1, y: 2)
    pair := p.into_pair
    echo(pair())
    // Each call starts from a fresh copy, as for any closure.
    echo(pair())
}
",
        ),
        "[1, 2]\n[1, 2]\n",
    );
}

#[test]
fn attack_using_the_receiver_after_a_by_value_bind_is_sfr_e0028() {
    let d = only(
        &with_point(
            "\
main {
    p := Point(x: 1, y: 2)
    pair := p.into_pair
    echo(p.x)
    echo(pair())
}
",
        ),
        "SFR-E0028",
    );
    assert!(d.message.contains("`p`"), "{}", d.message);
}

#[test]
fn attack_a_by_value_method_of_a_borrow_is_sfr_e0060() {
    only(
        &with_point(
            "\
pairs(p: &Point) -> int {
    f := p.into_pair
    return 0
}

main {
    p := Point(x: 1, y: 2)
    echo(pairs(&p))
}
",
        ),
        "SFR-E0060",
    );
}

#[test]
fn attack_a_copy_of_a_borrowed_receiver_does_not_alias_its_owner() {
    // The value outlives the loan it was made from, and the owner changes
    // afterwards: the value still sees the copy taken when it was made.
    assert_run(
        &with_point(
            "\
snapshot(p: &Point) -> fn() -> int {
    return p.norm
}

main {
    mut q := Point(x: 1, y: 0)
    f := snapshot(&q)
    q.x = 9
    echo(f())
    echo(q.norm())
}
",
        ),
        "1\n81\n",
    );
}

// ---------------------------------------------------------------- &mut self

#[test]
fn a_mut_method_changes_its_receiver_through_a_call_only_parameter() {
    assert_run(
        &with_point(
            "\
main {
    mut c := Counter(n: 0)
    echo(times(3, c.bump))
    echo(c.n)
    mut p := Point(x: 0, y: 0)
    steps := [1, 2, 3]
    echo(each(&steps, p.shift))
    echo(p)
}
",
        ),
        "3\n3\n6\nPoint(x: 6, y: 0)\n",
    );
}

#[test]
fn attack_keeping_a_mut_bound_method_is_sfr_e0088() {
    // Bound to a name. The message names the bound method.
    let d = only(
        &with_point(
            "\
main {
    mut c := Counter(n: 0)
    f := c.bump
    c.n = 5
    echo(f())
}
",
        ),
        "SFR-E0088",
    );
    assert!(
        d.message.contains("the bound method `c.bump` changes `c`"),
        "{}",
        d.message
    );
    let fix = d.suggested_fix.unwrap_or_default();
    assert!(fix.contains("`c.bump()`"), "{fix}");
    // Returned.
    only(
        &with_point(
            "\
leak() -> fn() -> int {
    mut c := Counter(n: 0)
    return c.bump
}

main {
    f := leak()
    echo(f())
}
",
        ),
        "SFR-E0088",
    );
    // Stored in an array, and in a struct.
    only(
        &with_point(
            "\
main {
    mut c := Counter(n: 0)
    fs := [c.bump]
    echo(len(fs))
}
",
        ),
        "SFR-E0088",
    );
    only(
        &with_point(
            "\
struct Holder {
    f: fn() -> int
}

main {
    mut c := Counter(n: 0)
    h := Holder(f: c.bump)
    echo(h.f())
}
",
        ),
        "SFR-E0088",
    );
    // Passed to a function that keeps its parameter.
    only(
        &with_point(
            "\
main {
    mut c := Counter(n: 0)
    fs := keep(c.bump)
    echo(len(fs))
}
",
        ),
        "SFR-E0088",
    );
}

#[test]
fn attack_changing_the_receiver_while_a_mut_bound_method_is_lent_is_refused() {
    // `&mut c` and the bound method's loan of `c` in one call.
    only(
        &with_point(
            "\
main {
    mut c := Counter(n: 0)
    echo(with_counter(&mut c, c.bump))
}
",
        ),
        "SFR-E0035",
    );
    // Two bound methods changing one local in one call.
    only(
        &with_point(
            "\
main {
    mut c := Counter(n: 0)
    echo(both(c.bump, c.bump))
}
",
        ),
        "SFR-E0089",
    );
}

#[test]
fn attack_a_mut_method_of_an_immutable_local_or_a_borrow_is_refused() {
    only(
        &with_point(
            "\
main {
    c := Counter(n: 0)
    echo(times(2, c.bump))
}
",
        ),
        "SFR-E0033",
    );
    only(
        &with_point(
            "\
twice(c: &mut Counter) -> int {
    return times(2, c.bump)
}

main {
    mut c := Counter(n: 0)
    echo(twice(&mut c))
}
",
        ),
        "SFR-E0060",
    );
}

// ---------------------------------------------------------------- other receivers

#[test]
fn enums_built_in_types_dyn_and_bounds_have_bound_methods() {
    assert_run(
        "\
trait Label {
    label(self: &Self) -> string
}

impl Label for int {
    label(self: &int) -> string {
        return \"#{self}\"
    }
}

trait Shape {
    area(self: &Self) -> int
}

struct Sq {
    side: int
}

impl Shape for Sq {
    area(self: &Sq) -> int {
        return self.side * self.side
    }
}

enum Light {
    Red,
    Green
}

impl Light {
    next(self: &Light) -> Light {
        return match self {
            Red { Light.Green }
            Green { Light.Red }
        }
    }
}

labels[T: Label](x: T) -> string {
    f := x.label
    return f()
}

main {
    n := 7
    f := n.label
    echo(f())
    s: dyn Shape := Sq(side: 3)
    a := s.area
    echo(a())
    l := Light.Red
    g := l.next
    echo(g())
    echo(labels(5))
    o := Option.Some(value: 2)
    or := o.unwrap_or
    echo(or(0))
}
",
        "#7\n9\nLight.Green\n#5\n2\n",
    );
}

#[test]
fn a_receiver_that_is_not_a_local_or_its_fields_is_sfr_e0091() {
    for (recv, fix) in [
        ("Point.origin().norm", "r := Point.origin()"),
        ("points[0].norm", "r := clone(points[0])"),
        ("clone(p).norm", "r := clone(p)"),
    ] {
        let d = only(
            &with_point(&format!(
                "main {{\n    p := Point(x: 1, y: 1)\n    points := [p]\n    f := {recv}\n    echo(1)\n}}\n"
            )),
            "SFR-E0091",
        );
        assert!(d.message.contains(recv), "{}", d.message);
        let suggested = d.suggested_fix.unwrap_or_default();
        assert!(suggested.contains(fix), "{suggested}");
        assert!(suggested.contains("r.norm"), "{suggested}");
    }
}

#[test]
fn associated_functions_and_map_methods_stay_sfr_e0073() {
    let d = only(
        &with_point("main {\n    p := Point(x: 1, y: 1)\n    f := p.origin\n    echo(1)\n}\n"),
        "SFR-E0073",
    );
    assert!(
        d.suggested_fix
            .unwrap_or_default()
            .contains("`Point.origin`"),
        "the fix names the function through its type"
    );
    let d = only(
        "main {\n    m := {\"a\": 1}\n    f := m.get\n    echo(1)\n}\n",
        "SFR-E0073",
    );
    assert!(d.suggested_fix.unwrap_or_default().contains("m.get("));
}

#[test]
fn a_bound_method_of_the_wrong_arity_is_a_type_mismatch() {
    only(
        &with_point(
            "\
main {
    p := Point(x: 1, y: 1)
    f: fn() -> int := p.dist
    echo(f())
}
",
        ),
        "SFR-E0008",
    );
}

// ---------------------------------------------------------------- variants

const SHAPE: &str = "\
enum Shape {
    Circle(r: int),
    Rect(w: int, h: int),
    Empty
}
";

#[test]
fn a_variant_with_fields_is_a_function_of_its_fields_in_order() {
    assert_run(
        &format!(
            "{SHAPE}
main {{
    radii := [1, 2]
    echo(map(&radii, Shape.Circle))
    rect: fn(int, int) -> Shape := Shape.Rect
    echo(rect(2, 3))
    circle := Shape.Circle
    echo(circle(5))
}}
"
        ),
        "[Shape.Circle(r: 1), Shape.Circle(r: 2)]\nShape.Rect(w: 2, h: 3)\nShape.Circle(r: 5)\n",
    );
}

#[test]
fn option_and_result_variants_take_their_type_from_the_expected_function() {
    assert_run(
        "\
main {
    xs := [1, 2]
    echo(map(&xs, Option.Some))
    ok: fn(int) -> Result[int, string] := Result.Ok
    echo(ok(3))
    err: fn(string) -> Result[int, string] := Result.Err
    echo(err(\"no\"))
    echo(Option.Some(value: 4).map(Option.Some))
}
",
        "[Option.Some(value: 1), Option.Some(value: 2)]\nResult.Ok(value: 3)\nResult.Err(error: \"no\")\nOption.Some(value: Option.Some(value: 4))\n",
    );
}

#[test]
fn a_generic_variant_that_nothing_fixes_is_sfr_e0010() {
    let d = only(
        "main {\n    f := Option.Some\n    echo(1)\n}\n",
        "SFR-E0010",
    );
    assert!(d.message.contains("Option.Some"), "{}", d.message);
}

#[test]
fn a_variant_where_its_enum_is_expected_still_needs_its_fields() {
    only(
        &format!("{SHAPE}\nmain {{\n    s: Shape := Shape.Circle\n    echo(s)\n}}\n"),
        "SFR-E0041",
    );
}

// ---------------------------------------------------------------- tools

const TOOLS: &str = "\
struct Point {
    x: int,
    y: int
}

impl Point {
    norm(self: &Point) -> int {
        return self.x * self.x + self.y * self.y
    }
}

enum Shape {
    Circle(r: int),
    Empty
}

main {
    p := Point(x: 3, y: 4)
    f := p.norm
    echo(f())
    make := Shape.Circle
    echo(make(1))
}
";

#[test]
fn the_formatter_keeps_bound_methods_and_variant_values() {
    assert_eq!(format_source("test.sfr", TOOLS).expect("formats"), TOOLS);
}

#[test]
fn hover_shows_the_bound_value_type_and_definition_finds_the_method() {
    let (line, column) = pos(TOOLS, "p.norm", 0, 2);
    let (_, ty) = type_at("test.sfr", TOOLS, line, column).expect("a type");
    assert_eq!(ty, "fn() -> int");
    let found = definition_at("test.sfr", TOOLS, line, column).expect("the method");
    assert_eq!(
        (found.span.start.line, found.span.start.column),
        pos(TOOLS, "norm(self", 0, 0)
    );
    // The receiver is the local.
    let (line, column) = pos(TOOLS, "p.norm", 0, 0);
    let found = definition_at("test.sfr", TOOLS, line, column).expect("the local");
    assert_eq!(
        (found.span.start.line, found.span.start.column),
        pos(TOOLS, "p := ", 0, 0)
    );
    // A variant value.
    let (line, column) = pos(TOOLS, "Shape.Circle", 0, 6);
    let (_, ty) = type_at("test.sfr", TOOLS, line, column).expect("a type");
    assert_eq!(ty, "fn(int) -> Shape");
    let found = definition_at("test.sfr", TOOLS, line, column).expect("the variant");
    assert_eq!(
        (found.span.start.line, found.span.start.column),
        pos(TOOLS, "Circle(r", 0, 0)
    );
}

#[test]
fn references_include_bound_methods() {
    let (line, column) = pos(TOOLS, "norm(self", 0, 0);
    let found = references_at("test.sfr", TOOLS, line, column, false, &[]);
    let at: Vec<(u32, u32)> = found
        .iter()
        .map(|l| (l.span.start.line, l.span.start.column))
        .collect();
    assert_eq!(at, vec![pos(TOOLS, "p.norm", 0, 2)]);
    let (line, column) = pos(TOOLS, "p := ", 0, 0);
    let found = references_at("test.sfr", TOOLS, line, column, false, &[]);
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].span.start.line, found[0].span.start.column),
        pos(TOOLS, "p.norm", 0, 0)
    );
}

#[test]
fn rename_and_completion_follow_bound_methods() {
    // Renaming the method renames the bound use; renaming the local renames
    // the receiver.
    let (line, column) = pos(TOOLS, "norm(self", 0, 0);
    let edits = sarfarc::rename_at("test.sfr", TOOLS, line, column, "size", &[]).unwrap();
    let renamed = edits.iter().filter(|e| e.new_text == "size").count();
    assert_eq!(renamed, 2, "{edits:?}");
    let (line, column) = pos(TOOLS, "p := ", 0, 0);
    let edits = sarfarc::rename_at("test.sfr", TOOLS, line, column, "q", &[]).unwrap();
    assert_eq!(edits.len(), 2, "{edits:?}");
    // After `p.`, the methods are offered as before.
    let src = TOOLS.replace("f := p.norm", "f := p.no");
    let (line, column) = pos(&src, "p.no", 0, 4);
    let labels: Vec<String> = sarfarc::completions_at("test.sfr", &src, line, column)
        .into_iter()
        .map(|c| c.label)
        .collect();
    assert!(labels.contains(&"norm".to_string()), "{labels:?}");
}

#[test]
fn a_bound_method_or_a_variant_function_is_not_a_constant() {
    let d = only(
        &with_point(
            "const HOME := Point(x: 1, y: 1)\nconst F := HOME.norm\n\nmain {\n    echo(1)\n}\n",
        ),
        "SFR-E0062",
    );
    assert!(
        d.message.contains("`HOME.norm` is a bound method"),
        "{}",
        d.message
    );
    let d = only(
        &format!("{SHAPE}\nconst MAKE := Shape.Circle\n\nmain {{\n    echo(1)\n}}\n"),
        "SFR-E0062",
    );
    assert!(d.message.contains("`Shape.Circle`"), "{}", d.message);
}

#[test]
fn bound_methods_inside_methods_closures_and_generic_types() {
    assert_run(
        &with_point(
            "\
struct Pair[A, B] {
    a: A,
    b: B
}

impl Pair {
    first(self: &Pair[A, B]) -> A {
        return clone(self.a)
    }
}

impl Point {
    grow(self: &mut Point) -> int {
        // `self` is a `&mut` loan; a `&self` method copies what it lends.
        before := self.norm
        self.x = self.x + 2
        return before()
    }
}

main {
    mut g := Point(x: 3, y: 0)
    echo(g.grow())
    echo(g.x)
    pr := Pair(a: \"x\", b: 2)
    first := pr.first
    echo(first())
    p := Point(x: 1, y: 2)
    plus := fn(n: int) -> int {
        f := p.norm
        f() + n
    }
    echo(plus(1))
}
",
        ),
        "9\n5\nx\n6\n",
    );
}

#[test]
fn attack_binding_a_by_value_method_in_a_loop_is_sfr_e0030() {
    // Each turn would move the same receiver again.
    only(
        &with_point(
            "\
main {
    p := Point(x: 1, y: 2)
    for i in 0..2 {
        pair := p.into_pair
        echo(pair())
    }
}
",
        ),
        "SFR-E0030",
    );
    // A `&self` method only reads it, so the loop is fine.
    assert_run(
        &with_point(
            "\
main {
    p := Point(x: 1, y: 2)
    for i in 0..2 {
        f := p.norm
        echo(f() + i)
    }
}
",
        ),
        "5\n6\n",
    );
}

#[test]
fn a_generic_method_takes_its_own_type_arguments_from_the_expected_type() {
    assert_run(
        "\
main {
    o := Option.Some(value: 2)
    g: fn(fn(int) -> string) -> Option[string] := o.map
    echo(g(fn(n) { \"<{n}>\" }))
}
",
        "Option.Some(value: \"<2>\")\n",
    );
    let d = only(
        "main {\n    o := Option.Some(value: 2)\n    f := o.map\n    echo(1)\n}\n",
        "SFR-E0010",
    );
    assert!(d.message.contains("`Option.map`"), "{}", d.message);
    assert!(d.message.contains("U"), "{}", d.message);
}

/// The header every program of the integration attacks starts with: a
/// struct with a `&mut self`, a `&self`, and a `self` method, two that
/// take a function while they hold the receiver, and two call-only
/// functions.
const ATTACK_HEADER: &str = r#"struct C {
    n: int,
    xs: [int]
}

impl C {
    bump(self: &mut C, k: int) -> int {
        self.n = self.n + k
        return self.n
    }

    get(self: &C, k: int) -> int {
        return self.n + k
    }

    take(self: C, k: int) -> int {
        return [self][0].n + k
    }

    apply(self: &mut C, f: fn(int) -> int) -> int {
        self.n = 100
        r := f(1)
        return r + self.n
    }

    look(self: &C, f: fn(int) -> int) -> int {
        before := self.n
        r := f(1)
        return before * 1000 + self.n * 10 + r
    }
}

run(f: fn(int) -> int) -> int {
    return f(1)
}

run2(f: fn(int) -> int, g: fn(int) -> int) -> int {
    return f(1) + g(1)
}

"#;

/// A trait with a `&mut self` and a `&self` method, implemented for `C`.
const ATTACK_TRAIT: &str = r#"trait Counter {
    tick(self: &mut Self, k: int) -> int
    peek(self: &Self, k: int) -> int
}

impl Counter for C {
    tick(self: &mut C, k: int) -> int {
        self.n = self.n + k
        return self.n
    }

    peek(self: &C, k: int) -> int {
        return self.n + k
    }
}

"#;

fn attack(trait_: bool, body: &str) -> String {
    format!(
        "{ATTACK_HEADER}{}{body}",
        if trait_ { ATTACK_TRAIT } else { "" }
    )
}

#[test]
fn attacks_on_bound_methods_at_integration_are_refused() {
    // Added at integration: each program tries to observe aliasing or a
    // change through a bound value, and each is refused with the id given
    // (the first diagnostic). docs/v0.65-verification.md lists them all.
    let cases: &[(&str, &str, bool, &str)] = &[
        (
            "a1_bind_mut",
            "SFR-E0088",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    f := c.bump
    echo(f(1))
}
"#,
        ),
        (
            "a2_return_mut",
            "SFR-E0088",
            false,
            r#"make() -> fn(int) -> int {
    mut c := C(n: 0, xs: [])
    return c.bump
}

main {
    f := make()
    echo(f(1))
}
"#,
        ),
        (
            "a3_struct_mut",
            "SFR-E0088",
            false,
            r#"struct Box {
    f: fn(int) -> int
}

main {
    mut c := C(n: 0, xs: [])
    b := Box(f: c.bump)
    echo((b.f)(1))
}
"#,
        ),
        (
            "a4_array_mut",
            "SFR-E0088",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    fs := [c.bump]
    echo(len(fs))
}
"#,
        ),
        (
            "a5_map_mut",
            "SFR-E0088",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    mut m: Map[string, fn(int) -> int] := {}
    m.insert("a", c.bump)
    echo(1)
}
"#,
        ),
        (
            "a6_option_mut",
            "SFR-E0088",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    o := Option.Some(value: c.bump)
    echo(o)
}
"#,
        ),
        (
            "a7_tuple_mut",
            "SFR-E0088",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    t := (c.bump, 1)
    echo(t.1)
}
"#,
        ),
        (
            "a8_keeper_mut",
            "SFR-E0088",
            false,
            r#"keep(f: fn(int) -> int) -> fn(int) -> int {
    return f
}

main {
    mut c := C(n: 0, xs: [])
    g := keep(c.bump)
    echo(g(1))
    echo(c.n)
}
"#,
        ),
        (
            "a9_push_mut",
            "SFR-E0088",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    mut fs: [fn(int) -> int] := []
    push(&mut fs, c.bump)
    echo(len(fs))
}
"#,
        ),
        (
            "a10_variant_ctor_keeps",
            "SFR-E0088",
            false,
            r#"enum Holder {
    H(f: fn(int) -> int)
}

main {
    mut c := C(n: 0, xs: [])
    h := Holder.H(f: c.bump)
    echo(1)
}
"#,
        ),
        (
            "a11_ctor_value_keeps",
            "SFR-E0088",
            false,
            r#"enum Holder {
    H(f: fn(int) -> int)
}

wrap(mk: fn(fn(int) -> int) -> Holder, f: fn(int) -> int) -> Holder {
    return mk(f)
}

main {
    mut c := C(n: 0, xs: [])
    h := wrap(Holder.H, c.bump)
    echo(1)
}
"#,
        ),
        (
            "a12_if_value_arg",
            "SFR-E0088",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    b := true
    echo(run(if b { c.bump } else { c.bump }))
    echo(c.n)
}
"#,
        ),
        (
            "b1_two_mut_same",
            "SFR-E0089",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    echo(run2(c.bump, c.bump))
}
"#,
        ),
        (
            "b2_mut_and_copy",
            "SFR-E0035",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    echo(run2(c.bump, c.get))
    echo(c.n)
}
"#,
        ),
        (
            "b3_mut_and_ref_arg",
            "SFR-E0035",
            false,
            r#"both(f: fn(int) -> int, c: &C) -> int {
    r := f(1)
    return r + c.n
}

main {
    mut c := C(n: 0, xs: [])
    echo(both(c.bump, &c))
}
"#,
        ),
        (
            "b4_mut_and_closure_reads",
            "SFR-E0035",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    echo(run2(c.bump, fn(x) { c.n + x }))
}
"#,
        ),
        (
            "b5_receiver_apply",
            "SFR-E0035",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    echo(c.apply(c.bump))
}
"#,
        ),
        (
            "b6_receiver_look",
            "SFR-E0035",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    echo(c.look(c.bump))
}
"#,
        ),
        (
            "b7_static_apply",
            "SFR-E0035",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    echo(C.apply(&mut c, c.bump))
}
"#,
        ),
        (
            "b8_field_vs_whole",
            "SFR-E0035",
            false,
            r#"struct G {
    a: C,
    b: C
}

both(f: fn(int) -> int, c: &C) -> int {
    r := f(1)
    return r + c.n
}

main {
    mut g := G(a: C(n: 0, xs: []), b: C(n: 5, xs: []))
    echo(both(g.a.bump, &g.b))
}
"#,
        ),
        (
            "b9_field_two_paths",
            "SFR-E0089",
            false,
            r#"struct G {
    a: C,
    b: C
}

main {
    mut g := G(a: C(n: 0, xs: []), b: C(n: 5, xs: []))
    echo(run2(g.a.bump, g.b.bump))
}
"#,
        ),
        (
            "b10_mut_and_changing_closure",
            "SFR-E0089",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    echo(run2(c.bump, fn(x) {
        c.n = 7
        x
    }))
}
"#,
        ),
        (
            "b11_loop_over_receiver_field",
            "SFR-E0035",
            false,
            r#"main {
    mut c := C(n: 0, xs: [1, 2])
    for x in &c.xs {
        echo(run(c.bump))
    }
}
"#,
        ),
        (
            "b12_borrow_local_alive",
            "SFR-E0035",
            false,
            r#"main {
    mut c := C(n: 0, xs: [1, 2])
    first := &c.xs
    echo(run(c.bump))
    echo(first)
}
"#,
        ),
        (
            "b14_receiver_apply_take",
            "SFR-E0035",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    echo(c.apply(c.take))
}
"#,
        ),
        (
            "c6_copy_of_element",
            "SFR-E0091",
            false,
            r#"main {
    cs := [C(n: 1, xs: [])]
    g := cs[0].get
    echo(g(0))
}
"#,
        ),
        (
            "d1_take_then_use",
            "SFR-E0028",
            false,
            r#"main {
    c := C(n: 1, xs: [])
    t := c.take
    echo(c.n)
    echo(t(0))
}
"#,
        ),
        (
            "d2_take_in_loop",
            "SFR-E0030",
            false,
            r#"main {
    c := C(n: 1, xs: [])
    for i in 0..3 {
        t := c.take
        echo(t(i))
    }
}
"#,
        ),
        (
            "d3_take_borrow",
            "SFR-E0060",
            false,
            r#"f(c: &C) -> int {
    t := c.take
    return t(0)
}

main {
    c := C(n: 1, xs: [])
    echo(f(&c))
}
"#,
        ),
        (
            "d4_take_loop_var",
            "SFR-E0060",
            false,
            r#"main {
    cs := [C(n: 1, xs: [])]
    for c in &cs {
        t := c.take
        echo(t(0))
    }
}
"#,
        ),
        (
            "d5_take_field_then_use",
            "SFR-E0029",
            false,
            r#"struct G {
    a: C,
    b: C
}

main {
    g := G(a: C(n: 0, xs: []), b: C(n: 5, xs: []))
    t := g.a.take
    echo(g.a.n)
    echo(t(0))
}
"#,
        ),
        (
            "d7_take_in_while",
            "SFR-E0030",
            false,
            r#"main {
    c := C(n: 1, xs: [])
    mut i := 0
    while i < 2 {
        t := c.take
        i = i + 1
    }
}
"#,
        ),
        (
            "d8_take_element",
            "SFR-E0091",
            false,
            r#"main {
    cs := [C(n: 1, xs: [])]
    t := cs[0].take
    echo(t(0))
}
"#,
        ),
        (
            "e1_call_receiver",
            "SFR-E0091",
            false,
            r#"mk() -> C {
    return C(n: 1, xs: [])
}

main {
    g := mk().get
    echo(g(0))
}
"#,
        ),
        (
            "e2_mut_borrow_param_bump",
            "SFR-E0060",
            false,
            r#"f(c: &mut C) -> int {
    return run(c.bump)
}

main {
    mut c := C(n: 1, xs: [])
    echo(f(&mut c))
    echo(c.n)
}
"#,
        ),
        (
            "e3_self_bump_inside_method",
            "SFR-E0060",
            false,
            r#"impl C {
    twice(self: &mut C) -> int {
        return run(self.bump)
    }
}

main {
    mut c := C(n: 1, xs: [])
    echo(c.twice())
}
"#,
        ),
        (
            "e4_immutable_bump",
            "SFR-E0033",
            false,
            r#"main {
    c := C(n: 1, xs: [])
    echo(run(c.bump))
}
"#,
        ),
        (
            "e6_mutloop_var_bump",
            "SFR-E0060",
            false,
            r#"main {
    mut cs := [C(n: 1, xs: [])]
    for c in &mut cs {
        echo(run(c.bump))
    }
}
"#,
        ),
        (
            "f1_generic_keep",
            "SFR-E0088",
            true,
            r#"keep[T: Counter](t0: T) -> fn(int) -> int {
    mut t := t0
    return t.tick
}

main {
    f := keep(C(n: 0, xs: []))
    echo(f(1))
}
"#,
        ),
        (
            "f2_generic_two",
            "SFR-E0089",
            true,
            r#"go[T: Counter](t0: T) -> int {
    mut t := t0
    return run2(t.tick, t.tick)
}

main {
    echo(go(C(n: 0, xs: [])))
}
"#,
        ),
        (
            "f4_dyn_keep",
            "SFR-E0088",
            true,
            r#"main {
    mut d: dyn Counter := C(n: 0, xs: [])
    f := d.tick
    echo(f(1))
}
"#,
        ),
        (
            "f6_dyn_array_elem",
            "SFR-E0091",
            true,
            r#"main {
    mut ds: [dyn Counter] := [C(n: 0, xs: [])]
    echo(run(ds[0].tick))
}
"#,
        ),
        (
            "f7_dyn_borrow_param",
            "SFR-E0060",
            true,
            r#"go(d: &mut dyn Counter) -> int {
    return run(d.tick)
}

main {
    mut c := C(n: 0, xs: [])
    echo(go(&mut c))
}
"#,
        ),
        (
            "f8_generic_t_param_keeps",
            "SFR-E0088",
            true,
            r#"hold[F](f: F) -> F {
    return f
}

main {
    mut c := C(n: 0, xs: [])
    g := hold(c.bump)
    echo(g(1))
}
"#,
        ),
        (
            "f9_fn_value_param",
            "SFR-E0088",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    r: fn(fn(int) -> int) -> int := run
    echo(r(c.bump))
}
"#,
        ),
        (
            "f10_method_value_param",
            "SFR-E0088",
            false,
            r#"struct K {
    v: int
}

impl K {
    call(self: &K, f: fn(int) -> int) -> int {
        return f(self.v)
    }
}

main {
    mut c := C(n: 0, xs: [])
    k := K(v: 1)
    m := k.call
    echo(m(c.bump))
}
"#,
        ),
        (
            "g1_closure_captures_bound_kept",
            "SFR-E0088",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    g := fn(x: int) -> int { run(c.bump) + x }
    echo(g(1))
}
"#,
        ),
        (
            "g3_closure_returns_bound",
            "SFR-E0088",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    echo(run(fn(x) {
        f := c.bump
        f(x)
    }))
}
"#,
        ),
        (
            "i1_ctor_from_borrow_fn",
            "SFR-E0008",
            false,
            r#"enum Holder {
    H(c: C)
}

main {
    f: fn(&C) -> Holder := Holder.H
    c := C(n: 1, xs: [])
    echo(f(&c))
}
"#,
        ),
        (
            "i3_some_borrow",
            "SFR-E0008",
            false,
            r#"main {
    c := C(n: 1, xs: [])
    f: fn(&C) -> Option[C] := Option.Some
    echo(f(&c))
}
"#,
        ),
        (
            "i4_ctor_as_const",
            "SFR-E0062",
            false,
            r#"enum Holder {
    H(n: int)
}

const MK := Holder.H

main {
    echo(1)
}
"#,
        ),
        (
            "i5_ctor_where_enum_expected",
            "SFR-E0041",
            false,
            r#"enum Holder {
    H(n: int)
}

main {
    h: Holder := Holder.H
    echo(h)
}
"#,
        ),
        (
            "i6_some_no_type",
            "SFR-E0010",
            false,
            r#"main {
    f := Option.Some
    echo(1)
}
"#,
        ),
    ];
    for (name, id, trait_, body) in cases {
        let src = attack(*trait_, body);
        let report = check_source("test.sfr", &src);
        let first = report
            .diagnostics
            .first()
            .unwrap_or_else(|| panic!("{name}: accepted"));
        assert_eq!(
            first.id,
            *id,
            "{name}:\n{}",
            render_human(&report.diagnostics)
        );
        assert!(
            report.diagnostics.iter().all(|d| !d.message.contains('$')),
            "{name}: a hidden name in\n{}",
            render_human(&report.diagnostics)
        );
        assert!(!run_source("test.sfr", &src).ok, "{name} ran");
    }
}

#[test]
fn safe_programs_among_the_integration_attacks_run_with_copy_semantics() {
    // Added at integration: the attacks that are accepted, with what they
    // print. A `&self` bound value sees the receiver as it was when it was
    // made; a `&mut` one changes it through the call it is passed to.
    let cases: &[(&str, bool, &str, &str)] = &[
        (
            "a13_ok_call_only",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    echo(run(c.bump))
    ks := [1, 2, 3]
    echo(map(&ks, c.bump))
    echo(c.n)
}
"#,
            "1\n[2, 4, 7]\n7\n",
        ),
        // Refused as `SFR-E0035` until v0.71. Since v0.72 an argument may
        // read what the receiver lends as `&mut`: `c.get` takes its copy
        // of `c` before `apply` runs, so it sees `n` as 0, not the 100
        // that `apply` writes. Nothing is aliased.
        (
            "b13_receiver_apply_copy",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    echo(c.apply(c.get))
    echo(c.n)
}
"#,
            "101\n100\n",
        ),
        (
            "c1_copy_then_change",
            false,
            r#"main {
    mut c := C(n: 1, xs: [])
    g := c.get
    c.bump(10)
    echo(g(0))
    echo(c.n)
}
"#,
            "1\n11\n",
        ),
        (
            "c2_copy_of_borrow_param_kept",
            false,
            r#"make(c: &C) -> fn(int) -> int {
    return c.get
}

main {
    mut c := C(n: 1, xs: [])
    g := make(&c)
    c.bump(5)
    echo(g(0))
    echo(c.n)
}
"#,
            "1\n6\n",
        ),
        (
            "c3_copy_from_loop_var",
            false,
            r#"main {
    cs := [C(n: 1, xs: []), C(n: 2, xs: [])]
    mut gs: [fn(int) -> int] := []
    for c in &cs {
        push(&mut gs, c.get)
    }
    echo(map(&gs, fn(g) { g(0) }))
}
"#,
            "[1, 2]\n",
        ),
        (
            "c4_copy_from_mut_loop_var",
            false,
            r#"main {
    mut cs := [C(n: 1, xs: []), C(n: 2, xs: [])]
    mut gs: [fn(int) -> int] := []
    for c in &mut cs {
        push(&mut gs, c.get)
        c.bump(10)
    }
    echo(map(&gs, fn(g) { g(0) }))
    echo(cs[0].n)
}
"#,
            "[1, 2]\n11\n",
        ),
        (
            "c5_copy_from_mut_param",
            false,
            r#"touch(c: &mut C) -> fn(int) -> int {
    g := c.get
    c.bump(100)
    return g
}

main {
    mut c := C(n: 1, xs: [])
    g := touch(&mut c)
    echo(g(0))
    echo(c.n)
}
"#,
            "1\n101\n",
        ),
        (
            "c7_copy_inside_changing_closure",
            false,
            r#"main {
    mut c := C(n: 1, xs: [])
    echo(run(fn(x) {
        g := c.get
        c.n = 50
        g(x)
    }))
    echo(c.n)
}
"#,
            "2\n50\n",
        ),
        (
            "c8_copy_of_xs_then_push",
            false,
            r#"impl C {
    size(self: &C) -> int {
        return len(self.xs)
    }
}

main {
    mut c := C(n: 1, xs: [1])
    s := c.size
    push(&mut c.xs, 2)
    echo(s())
    echo(len(c.xs))
}
"#,
            "1\n2\n",
        ),
        (
            "d6_take_twice_calls",
            false,
            r#"impl C {
    grow(self: C, k: int) -> int {
        mut me := self
        me.n = me.n + k
        return me.n
    }
}

main {
    c := C(n: 1, xs: [])
    g := c.grow
    echo(g(1))
    echo(g(1))
}
"#,
            "2\n2\n",
        ),
        (
            "e5_field_bump_ok",
            false,
            r#"struct G {
    a: C,
    b: C
}

main {
    mut g := G(a: C(n: 0, xs: []), b: C(n: 5, xs: []))
    echo(run(g.a.bump))
    echo(g.a.n)
}
"#,
            "1\n1\n",
        ),
        (
            "f3_generic_ok",
            true,
            r#"go[T: Counter](t0: T) -> int {
    mut t := t0
    a := run(t.tick)
    return a + t.peek(0)
}

main {
    echo(go(C(n: 0, xs: [])))
}
"#,
            "2\n",
        ),
        (
            "f5_dyn_ok_and_copy",
            true,
            r#"main {
    mut d: dyn Counter := C(n: 0, xs: [])
    p := d.peek
    echo(run(d.tick))
    echo(p(0))
    echo(d.peek(0))
}
"#,
            "1\n0\n1\n",
        ),
        (
            "g2_closure_call_only",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    echo(run(fn(x) { run(c.bump) + x }))
    echo(c.n)
}
"#,
            "2\n1\n",
        ),
        (
            "g4_copy_captured_kept",
            false,
            r#"main {
    c := C(n: 3, xs: [])
    g := c.get
    h := fn(x: int) -> int { g(x) * 2 }
    echo(h(1))
}
"#,
            "8\n",
        ),
        (
            "h1_field_named_like_method",
            false,
            r#"struct S {
    bump: int,
    n: int
}

impl S {
    bump(self: &mut S, k: int) -> int {
        self.n = self.n + k
        return self.n
    }
}

main {
    mut s := S(bump: 1, n: 0)
    echo(s.bump)
}
"#,
            "1\n",
        ),
        (
            "h2_fn_field_named_like_method",
            false,
            r#"struct S {
    go: fn(int) -> int,
    n: int
}

impl S {
    go(self: &mut S, k: int) -> int {
        self.n = self.n + k
        return self.n
    }
}

main {
    mut s := S(go: fn(x) { x }, n: 0)
    f := s.go
    echo(f(1))
}
"#,
            "1\n",
        ),
        (
            "h3_rebind_receiver",
            false,
            r#"main {
    mut c := C(n: 0, xs: [])
    g := c.get
    if true {
        c := C(n: 9, xs: [])
        echo(g(0))
        echo(c.n)
    }
    c.n = 5
    echo(g(0))
}
"#,
            "0\n9\n0\n",
        ),
        (
            "i2_ctor_map_borrowed",
            false,
            r#"enum Holder {
    H(c: C)
}

main {
    cs := [C(n: 1, xs: [])]
    hs := map(&cs, Holder.H)
    echo(hs)
    echo(cs)
}
"#,
            "[Holder.H(c: C(n: 1, xs: []))]\n[C(n: 1, xs: [])]\n",
        ),
    ];
    for (name, trait_, body, expected) in cases {
        let src = attack(*trait_, body);
        let report = run_source("test.sfr", &src);
        assert!(report.ok, "{name}:\n{}", render_human(&report.diagnostics));
        assert_eq!(report.stdout, *expected, "{name}");
    }
}

#[test]
fn a_generic_variant_where_a_function_of_a_borrow_is_expected_is_sfr_e0008() {
    // Added at integration: `Option.Some` takes its field by value, so it
    // is not a `fn(&C) -> Option[C]`. Before, the closure built for it
    // reached the move checker and SFR-E0034 named its hidden parameter,
    // `$value`; a generic call reported SFR-E0069 for it.
    let src = "struct C {\n    n: int\n}\n\nmain {\n    c := C(n: 1)\n    f: fn(&C) -> Result[C, string] := Result.Ok\n    echo(f(&c))\n}\n";
    let d = only(src, "SFR-E0008");
    assert_eq!(
        d.message,
        "type mismatch: `Result.Ok` takes its fields by value, but `fn(&C) -> Result[C, string]` lends them"
    );
    assert_eq!(d.actual_type.as_deref(), Some("fn(C) -> Result[C, string]"));
    let fixed = src.replace(":= Result.Ok", ":= fn(x) { Result.Ok(value: clone(x)) }");
    assert_run(&fixed, "Result.Ok(value: C(n: 1))\n");
    let generic = "struct C {\n    n: int\n}\n\napply[T, U](f: fn(&T) -> U, x: T) -> U {\n    return f(&x)\n}\n\nmain {\n    echo(apply(Option.Some, C(n: 1)))\n}\n";
    let report = check_source("test.sfr", generic);
    assert_eq!(
        report.diagnostics[0].id,
        "SFR-E0008",
        "{}",
        render_human(&report.diagnostics)
    );
    assert!(
        report.diagnostics.iter().all(|d| !d.message.contains('$')),
        "{}",
        render_human(&report.diagnostics)
    );
    // A user enum was already a type mismatch; by value it still works.
    assert_run(
        "struct C {\n    n: int\n}\n\nmain {\n    cs := [C(n: 1)]\n    echo(map(&cs, Option.Some))\n}\n",
        "[Option.Some(value: C(n: 1))]\n",
    );
}
