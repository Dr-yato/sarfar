//! v0.50: methods and associated functions as values. `Type.name` without
//! a call is a function value: the receiver of a method becomes its first
//! parameter, with the borrow kind `self` has. Where a function or method
//! named as a value takes `&T` and the expected function type takes `T`,
//! the value lends its owned argument for the call. `value.method` without
//! a call is SFR-E0073.

use sarfarc::{check_source, format_source, render_human, run_source, type_at, Diagnostic};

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

/// The hover type at the `nth` occurrence of `needle`, `offset` scalars in.
fn hover(src: &str, needle: &str, nth: usize, offset: u32) -> Option<String> {
    let index = src
        .match_indices(needle)
        .nth(nth)
        .unwrap_or_else(|| panic!("`{needle}` #{nth} not found"))
        .0;
    let before = &src[..index];
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() as u32 + 1;
    type_at("test.sfr", src, line, column + offset).map(|(_, ty)| ty)
}

const POINT: &str = "\
struct Point {
    x: int,
    y: int
}

struct Counter {
    n: int
}

impl Point {
    origin() -> Point {
        return Point(x: 0, y: 0)
    }

    at(x: int, y: int) -> Point {
        return Point(x: x, y: y)
    }

    norm(self: &Point) -> int {
        return self.x * self.x + self.y * self.y
    }

    manhattan(self: &Point) -> int {
        return abs(self.x) + abs(self.y)
    }

    is_far(self: &Point) -> bool {
        return self.norm() > 3
    }

    scaled(self: &Point, k: int) -> Point {
        return Point(x: self.x * k, y: self.y * k)
    }

    closer(self: &Point, other: &Point) -> bool {
        return self.norm() < other.norm()
    }

    shift(self: &mut Point, dx: int) -> int {
        self.x = self.x + dx
        return self.x
    }

    into_pair(self: Point) -> [int] {
        return [self.x, self.y]
    }
}

impl Counter {
    bump(self: &mut Counter) -> int {
        self.n = self.n + 1
        return self.n
    }
}
";

fn with_point(body: &str) -> String {
    format!("{POINT}\n{body}")
}

// ---------------------------------------------------------------- values

#[test]
fn an_associated_function_is_a_value() {
    assert_run(
        &with_point(
            "\
main {
    make := Point.origin
    at := Point.at
    echo(make())
    echo(at(3, 4))
    echo(make)
}
",
        ),
        "Point(x: 0, y: 0)\nPoint(x: 3, y: 4)\n<fn Point.origin>\n",
    );
}

#[test]
fn a_method_value_takes_its_receiver_first_with_the_borrow_kind_of_self() {
    let src = with_point(
        "\
main {
    mut p := Point.at(3, 4)
    norm := Point.norm
    shift := Point.shift
    scaled: fn(&Point, int) -> Point := Point.scaled
    echo(norm(&p))
    echo(shift(&mut p, 1))
    echo(scaled(&p, 2))
    echo(p)
    echo(norm)
}
",
    );
    assert_run(
        &src,
        "25\n4\nPoint(x: 8, y: 8)\nPoint(x: 4, y: 4)\n<fn Point.norm>\n",
    );
    assert_eq!(
        hover(&src, "Point.norm", 0, 7).as_deref(),
        Some("fn(&Point) -> int")
    );
    assert_eq!(
        hover(&src, "Point.shift", 0, 7).as_deref(),
        Some("fn(&mut Point, int) -> int")
    );
    assert_eq!(
        hover(&src, "norm(&p)", 0, 0).as_deref(),
        Some("fn(&Point) -> int")
    );
}

#[test]
fn map_filter_count_and_sort_by_lend_each_element_to_a_borrowing_method() {
    let src = with_point(
        "\
main {
    mut points := [Point.at(3, 4), Point.at(1, 0), Point.at(0, 2)]
    echo(map(&points, Point.norm))
    echo(filter(&points, Point.is_far))
    echo(count(&points, Point.is_far))
    echo(any(&points, Point.is_far))
    sort_by(&mut points, Point.closer)
    echo(points)
}
",
    );
    assert_run(
        &src,
        "[25, 1, 4]\n[Point(x: 3, y: 4), Point(x: 0, y: 2)]\n2\ntrue\n\
[Point(x: 1, y: 0), Point(x: 0, y: 2), Point(x: 3, y: 4)]\n",
    );
    // Hover shows the method's own type, also where it lends.
    assert_eq!(
        hover(&src, "Point.norm", 0, 6).as_deref(),
        Some("fn(&Point) -> int")
    );
    assert_eq!(
        hover(&src, "Point.closer", 0, 6).as_deref(),
        Some("fn(&Point, &Point) -> bool")
    );
}

#[test]
fn a_declared_function_named_as_a_value_lends_too() {
    assert_run(
        &with_point(
            "\
size(p: &Point) -> int {
    return p.x + p.y
}

main {
    points := [Point.at(3, 4), Point.at(1, 0)]
    echo(map(&points, size))
    f: fn(Point) -> int := size
    echo(f(Point.at(2, 2)))
}
",
        ),
        "[7, 1]\n4\n",
    );
}

#[test]
fn a_by_value_method_value_consumes_its_argument() {
    assert_run(
        &with_point(
            "\
main {
    points := [Point.at(1, 2), Point.at(3, 4)]
    echo(map(&points, Point.into_pair))
    pair := Point.into_pair
    echo(pair(Point.at(5, 6)))
    echo(points)
}
",
        ),
        "[[1, 2], [3, 4]]\n[5, 6]\n[Point(x: 1, y: 2), Point(x: 3, y: 4)]\n",
    );
    only(
        &with_point(
            "\
main {
    p := Point.at(1, 2)
    pair := Point.into_pair
    echo(pair(p))
    echo(p)
}
",
        ),
        "SFR-E0028",
    );
    // A borrowing method used where it takes its argument by value takes
    // it like any `fn(Point)`, so the argument is moved.
    only(
        &with_point(
            "\
main {
    p := Point.at(1, 2)
    norm: fn(Point) -> int := Point.norm
    echo(norm(p))
    echo(p)
}
",
        ),
        "SFR-E0028",
    );
}

#[test]
fn a_mutating_method_value_needs_a_mutable_borrow() {
    assert_run(
        &with_point(
            "\
main {
    mut c := Counter(n: 0)
    bump := Counter.bump
    bump(&mut c)
    echo(bump(&mut c))
}
",
        ),
        "2\n",
    );
    only(
        &with_point(
            "main {\n    mut c := Counter(n: 0)\n    bump := Counter.bump\n    echo(bump(c))\n}\n",
        ),
        "SFR-E0008",
    );
    only(
        &with_point(
            "main {\n    mut c := Counter(n: 0)\n    bump := Counter.bump\n    echo(bump(&c))\n}\n",
        ),
        "SFR-E0008",
    );
    only(
        &with_point(
            "main {\n    c := Counter(n: 0)\n    bump := Counter.bump\n    echo(bump(&mut c))\n}\n",
        ),
        "SFR-E0033",
    );
    // A change to a copy would be lost, so `&mut` is never lent a copy.
    let d = only(
        &with_point(
            "main {\n    counters := [Counter(n: 1)]\n    echo(map(&counters, Counter.bump))\n}\n",
        ),
        "SFR-E0008",
    );
    assert!(d.message.contains("&mut Counter"), "{}", d.message);
    let fix = d.suggested_fix.unwrap_or_default();
    assert!(fix.contains("for "), "{fix}");
    let d = only(
        &with_point("main {\n    f: fn(Counter) -> int := Counter.bump\n    echo(1)\n}\n"),
        "SFR-E0008",
    );
    assert!(d.message.contains("&mut Counter"), "{}", d.message);
}

#[test]
fn method_values_pass_through_generic_functions_and_combinators() {
    assert_run(
        &with_point(
            "\
apply[T, U](f: fn(T) -> U, x: T) -> U {
    return f(x)
}

apply_ref[T, U](f: fn(&T) -> U, x: &T) -> U {
    return f(&x)
}

main {
    p := Point.at(3, 4)
    echo(apply(Point.norm, clone(p)))
    echo(apply_ref(Point.norm, &p))
    echo(apply(Point.into_pair, clone(p)))
    found := Option.Some(value: p)
    echo(found.map(Point.norm))
    more := [Point.at(1, 1), Point.at(2, 0)]
    echo(fold(&more, 0, fn(sum, q) { sum + q.norm() }))
}
",
        ),
        "25\n25\n[3, 4]\nOption.Some(value: 25)\n6\n",
    );
}

#[test]
fn method_values_are_data_like_any_function_value() {
    assert_run(
        &with_point(
            "\
struct Rule {
    name: string,
    test: fn(Point) -> bool
}

pick(far: bool) -> fn(&Point) -> int {
    return if far { Point.norm } else { Point.manhattan }
}

main {
    p := Point.at(3, 4)
    checks := [Point.norm, Point.manhattan]
    for check in checks {
        echo(check(&p))
    }
    rule := Rule(name: \"far\", test: Point.is_far)
    echo(rule.test(clone(p)))
    measure := pick(false)
    echo(measure(&p))
    norm := Point.norm
    twice := fn(q: Point) { norm(&q) * 2 }
    echo(twice(clone(p)))
}
",
        ),
        "25\n7\ntrue\n7\n50\n",
    );
}

#[test]
fn a_closure_still_cannot_keep_a_borrow_next_to_a_method_value() {
    only(
        &with_point(
            "\
later(q: &Point) -> fn() -> int {
    norm := Point.norm
    return fn() { norm(&q) }
}

main {
    echo(1)
}
",
        ),
        "SFR-E0060",
    );
}

#[test]
fn method_values_cannot_be_compared_or_be_constants() {
    only(
        &with_point("main {\n    echo(Point.norm == Point.norm)\n}\n"),
        "SFR-E0008",
    );
    only(
        &with_point("const NORM := Point.norm\n\nmain {\n    echo(1)\n}\n"),
        "SFR-E0062",
    );
    only(
        "\
enum Shape {
    Circle(r: int),
    Empty
}

impl Shape {
    area(self: &Shape) -> int {
        return 0
    }
}

const AREA := Shape.area

main {
    echo(1)
}
",
        "SFR-E0062",
    );
}

// ---------------------------------------------------------------- traits and built-in types

const DESCRIBE: &str = "\
trait Describe {
    describe(self: &Self) -> string

    shout(self: &Self) -> string {
        return self.describe() + \"!\"
    }
}

struct Square {
    side: int
}

impl Describe for Square {
    describe(self: &Square) -> string {
        return \"square {self.side}\"
    }
}
";

#[test]
fn trait_methods_and_default_methods_are_values_through_the_type() {
    assert_run(
        &format!(
            "{DESCRIBE}
main {{
    squares := [Square(side: 1), Square(side: 2)]
    echo(map(&squares, Square.describe))
    echo(map(&squares, Square.shout))
    s := Square(side: 3)
    say := Square.describe
    echo(say(&s))
}}
"
        ),
        "[\"square 1\", \"square 2\"]\n[\"square 1!\", \"square 2!\"]\nsquare 3\n",
    );
}

const LABEL: &str = "\
trait Label {
    label(self: &Self) -> string
}

impl Label for int {
    label(self: &int) -> string {
        return \"#{self}\"
    }
}

impl Label for string {
    label(self: &string) -> string {
        return \"<{self}>\"
    }
}

impl Label for money {
    label(self: &money) -> string {
        return \"[{self}]\"
    }
}
";

#[test]
fn trait_methods_of_built_in_types_are_values_through_the_type_name() {
    let src = format!(
        "{LABEL}
main {{
    nums := [1, 2]
    echo(map(&nums, int.label))
    n := 7
    echo(int.label(&n))
    show := int.label
    echo(show(&n))
    words := [\"a\"]
    echo(map(&words, string.label))
    prices := [money(1.50d, \"USD\")]
    echo(map(&prices, money.label))
}}
"
    );
    assert_run(
        &src,
        "[\"#1\", \"#2\"]\n#7\n#7\n[\"<a>\"]\n[\"[USD 1.50]\"]\n",
    );
    assert_eq!(
        hover(&src, "int.label", 0, 4).as_deref(),
        Some("fn(&int) -> string")
    );
    // The formatter keeps the type name.
    assert_eq!(format_source("test.sfr", &src).unwrap(), src);
    // A built-in type with no such method.
    let d = only("main {\n    f := int.nope\n    echo(1)\n}\n", "SFR-E0040");
    assert!(d.message.contains("`int`"), "{}", d.message);
    // `float` and `bool` too, as values and in a call through the type.
    assert_run(
        "\
trait Tag {
    tag(self: &Self) -> string
}

impl Tag for float {
    tag(self: &float) -> string {
        return \"f{self}\"
    }
}

impl Tag for bool {
    tag(self: &bool) -> string {
        return \"b{self}\"
    }
}

main {
    fs := [1.5, 2.0]
    echo(map(&fs, float.tag))
    bs := [true, false]
    echo(map(&bs, bool.tag))
    echo(bool.tag(&bs[0]))
}
",
        "[\"f1.5\", \"f2.0\"]\n[\"btrue\", \"bfalse\"]\nbtrue\n",
    );
    // A trait is not a type: it has no method values. Since v0.56 that is
    // SFR-E0073, with a type that implements it and a closure as the fix,
    // where it was an undefined name.
    only(
        &format!("{LABEL}\nmain {{\n    f := Label.label\n    echo(1)\n}}\n"),
        "SFR-E0073",
    );
}

// ---------------------------------------------------------------- generics

const PAIR: &str = "\
struct Pair[A, B] {
    first: A,
    second: B
}

impl Pair {
    swap(self: Pair[A, B]) -> Pair[B, A] {
        return Pair(first: clone(self.second), second: clone(self.first))
    }
}

same[T](x: T) -> T {
    return x
}
";

#[test]
fn methods_of_generic_types_take_their_type_arguments_from_the_expected_type() {
    let src = format!(
        "{PAIR}
main {{
    pairs := [Pair(first: 1, second: \"one\"), Pair(first: 2, second: \"two\")]
    echo(map(&pairs, Pair.swap))
    flip: fn(Pair[int, string]) -> Pair[string, int] := Pair.swap
    echo(flip(Pair(first: 3, second: \"three\")))
    opts: [Option[int]] := [Option.Some(value: 1), Option.None, Option.Some(value: 3)]
    echo(count(&opts, Option.is_some))
    echo(filter(&opts, Option.is_none))
    or_zero: fn(Option[int], int) -> int := Option.unwrap_or
    echo(or_zero(Option.Some(value: 5), 0))
    describe: fn(&Option[int], fn(int) -> string) -> Option[string] := Option.map
    echo(describe(&opts[0], fn(n) {{ \"n{{n}}\" }}))
    results: [Result[int, string]] := [Result.Ok(value: 1), Result.Err(error: \"no\")]
    echo(count(&results, Result.is_err))
}}
"
    );
    assert_run(
        &src,
        "[Pair(first: \"one\", second: 1), Pair(first: \"two\", second: 2)]\n\
Pair(first: \"three\", second: 3)\n2\n[Option.None]\n5\nOption.Some(value: \"n1\")\n1\n",
    );
    assert_eq!(
        hover(&src, "Pair.swap", 0, 5).as_deref(),
        Some("fn(Pair[int, string]) -> Pair[string, int]")
    );
}

#[test]
fn generic_functions_are_values_where_the_expected_type_fixes_them() {
    assert_run(
        &format!(
            "{PAIR}
main {{
    nums := [1, 2]
    echo(map(&nums, same))
    f: fn(string) -> string := same
    echo(f(\"hi\"))
}}
"
        ),
        "[1, 2]\nhi\n",
    );
}

#[test]
fn a_generic_value_that_nothing_fixes_is_sfr_e0010() {
    let d = only(
        &format!("{PAIR}\nmain {{\n    f := Pair.swap\n    echo(1)\n}}\n"),
        "SFR-E0010",
    );
    assert!(d.message.contains("Pair.swap"), "{}", d.message);
    assert!(d.message.contains("A, B"), "{}", d.message);
    only(
        &format!("{PAIR}\nmain {{\n    f := same\n    echo(1)\n}}\n"),
        "SFR-E0010",
    );
    // `U` appears only in the result, which `map` does not fix.
    let d = only(
        "\
nothing[T, U](x: T) -> Option[U] {
    return Option.None
}

main {
    nums := [1]
    echo(map(&nums, nothing))
}
",
        "SFR-E0010",
    );
    assert!(
        d.message
            .contains("the expected `fn(int) -> _` does not fix its type parameter U"),
        "{}",
        d.message
    );
    // A function type of another arity teaches nothing: a mismatch.
    only(
        "main {\n    opts := [Option.Some(value: 1)]\n    echo(map(&opts, Option.ok_or))\n}\n",
        "SFR-E0008",
    );
    only("main {\n    f := Option.map\n    echo(1)\n}\n", "SFR-E0010");
}

#[test]
fn a_function_or_method_with_bounds_is_not_a_value() {
    let d = only(
        &format!(
            "{LABEL}
render[T: Label](x: T) -> string {{
    return x.label()
}}

main {{
    nums := [1]
    echo(map(&nums, render))
}}
"
        ),
        "SFR-E0010",
    );
    assert!(d.message.contains("bound"), "{}", d.message);
    let fix = d.suggested_fix.unwrap_or_default();
    assert!(fix.contains("fn("), "{fix}");
}

#[test]
fn a_method_that_returns_a_borrow_is_not_a_value() {
    only(
        "\
struct Bag {
    items: [int]
}

impl Bag {
    first(self: &Bag) -> &int {
        return &self.items[0]
    }
}

main {
    f := Bag.first
    echo(1)
}
",
        "SFR-E0031",
    );
}

// ---------------------------------------------------------------- variants and unknown names

const SHAPE: &str = "\
enum Shape {
    Circle(r: int),
    Empty
}

impl Shape {
    area(self: &Shape) -> int {
        return match self {
            Circle(r) { 3 * r * r }
            Empty { 0 }
        }
    }

    unit() -> Shape {
        return Shape.Circle(r: 1)
    }
}
";

#[test]
fn enum_methods_are_values_beside_unit_variants() {
    assert_run(
        &format!(
            "{SHAPE}
main {{
    shapes := [Shape.Circle(r: 1), Shape.Empty, Shape.unit()]
    echo(map(&shapes, Shape.area))
    e := Shape.Empty
    echo(e.area())
    make := Shape.unit
    echo(make())
}}
"
        ),
        "[3, 0, 3]\n0\nShape.Circle(r: 1)\n",
    );
}

#[test]
fn a_variant_with_fields_is_not_a_function_value() {
    let d = only(
        &format!("{SHAPE}\nmain {{\n    make: fn(int) -> Shape := Shape.Circle\n    echo(1)\n}}\n"),
        "SFR-E0041",
    );
    let fix = d.suggested_fix.unwrap_or_default();
    assert!(fix.contains("fn(r) { Shape.Circle(r: r) }"), "{fix}");
}

#[test]
fn an_unknown_method_named_through_a_type_is_sfr_e0040() {
    let d = only(
        &with_point("main {\n    f := Point.nope\n    echo(1)\n}\n"),
        "SFR-E0040",
    );
    assert!(d.message.contains("nope"), "{}", d.message);
    only(
        &format!("{SHAPE}\nmain {{\n    f := Shape.nope\n    echo(1)\n}}\n"),
        "SFR-E0040",
    );
}

// ---------------------------------------------------------------- SFR-E0073

#[test]
fn a_method_taken_from_a_value_is_sfr_e0073() {
    let d = only(
        &with_point("main {\n    p := Point.at(1, 2)\n    f := p.norm\n    echo(1)\n}\n"),
        "SFR-E0073",
    );
    assert_eq!((d.span.start.line, d.span.start.column), (58, 12));
    assert!(d.message.contains("p.norm"), "{}", d.message);
    let fix = d.suggested_fix.clone().unwrap_or_default();
    assert!(fix.contains("`Point.norm`"), "{fix}");
    assert!(fix.contains("`Point.norm(&p)`"), "{fix}");
    assert!(fix.contains("`fn() { p.norm() }`"), "{fix}");
    assert_eq!(d.actual_type.as_deref(), Some("fn(&Point) -> int"));
    // The closure takes the method's other parameters, typed.
    let d = only(
        &with_point("main {\n    p := Point.at(1, 2)\n    f := p.scaled\n    echo(1)\n}\n"),
        "SFR-E0073",
    );
    let fix = d.suggested_fix.unwrap_or_default();
    assert!(fix.contains("`fn(k: int) { p.scaled(k) }`"), "{fix}");
    // A closure could not change its captured copy, so `&mut self` gets no
    // closure, only the call through the type.
    let d = only(
        &with_point("main {\n    mut c := Counter(n: 0)\n    f := c.bump\n    echo(1)\n}\n"),
        "SFR-E0073",
    );
    let fix = d.suggested_fix.unwrap_or_default();
    assert!(fix.contains("`Counter.bump(&mut c)`"), "{fix}");
    assert!(!fix.contains("fn()"), "{fix}");
    // An associated function has no receiver at all.
    let d = only(
        &with_point("main {\n    p := Point.at(1, 2)\n    f := p.origin\n    echo(1)\n}\n"),
        "SFR-E0073",
    );
    let fix = d.suggested_fix.unwrap_or_default();
    assert!(fix.contains("`Point.origin`"), "{fix}");
}

#[test]
fn sfr_e0073_covers_built_in_types_bounds_enums_and_maps() {
    only(
        &format!("{LABEL}\nmain {{\n    n := 1\n    f := n.label\n    echo(1)\n}}\n"),
        "SFR-E0073",
    );
    // A local named like a built-in type hides the type, as for a struct.
    let d = only(
        &format!("{LABEL}\nmain {{\n    money := 1\n    f := money.label\n    echo(1)\n}}\n"),
        "SFR-E0073",
    );
    assert!(d.message.contains("`int.label`"), "{}", d.message);
    let d = only(
        &format!(
            "{LABEL}
first_label[T: Label](xs: &[T]) -> int {{
    f := xs[0].label
    return 0
}}

main {{
    nums := [1]
    echo(first_label(&nums))
}}
"
        ),
        "SFR-E0073",
    );
    let fix = d.suggested_fix.unwrap_or_default();
    assert!(fix.contains("fn() {"), "{fix}");
    only(
        &format!("{SHAPE}\nmain {{\n    s := Shape.Empty\n    f := s.area\n    echo(1)\n}}\n"),
        "SFR-E0073",
    );
    let d = only(
        "main {\n    m := {\"a\": 1}\n    f := m.get\n    echo(1)\n}\n",
        "SFR-E0073",
    );
    let fix = d.suggested_fix.unwrap_or_default();
    assert!(fix.contains("m.get("), "{fix}");
    // Called, the same names are fine; a field still reads as a field.
    assert_run(
        &with_point(
            "\
struct Button {
    press: fn(int) -> int
}

main {
    p := Point.at(1, 2)
    echo(p.norm())
    b := Button(press: fn(n) { n + 1 })
    f := b.press
    echo(f(1))
}
",
        ),
        "5\n2\n",
    );
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_keeps_method_values_as_written() {
    let src = with_point(
        "\
main {
    points := [Point.at(3, 4)]
    echo(map(&points, Point.norm))
    make := Point.origin
    echo(make())
}
",
    );
    assert_eq!(format_source("test.sfr", &src).unwrap(), src);
}

// ------------------------------------------------------ with v0.47's fixes

/// Line and column (1-based, scalars) of the `nth` `needle`, `offset` in.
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

const GEO: &str = "\
struct Point {
    x: int,
    y: int
}

impl Point {
    origin() -> Point {
        return Point(x: 0, y: 0)
    }

    norm(self: &Point) -> int {
        return self.x * self.x + self.y * self.y
    }
}
";

const USES_GEO: &str = "\
import \"geo.sfr\"

main {
    points := [Point(x: 3, y: 4), Point.origin()]
    echo(map(&points, Point.norm))
    make := Point.origin
    echo(make().x)
}
";

#[test]
fn method_values_of_an_unsaved_import_check_hover_and_navigate() {
    // v0.47 reads an import that is open in the editor from its text; the
    // method values of its types work through the `*_open` functions too.
    let dir = std::env::temp_dir().join(format!(
        "sarfar-method-values-open-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    // Locations come back as resolved paths, and the temporary directory may
    // sit behind a symbolic link (`/var` on macOS), so resolve it first.
    let dir = sarfarc::paths::canonicalize(&dir).unwrap();
    let main = dir.join("main.sfr");
    std::fs::write(&main, USES_GEO).unwrap();
    let main_path = main.to_str().unwrap();
    let geo = dir.join("geo.sfr").to_str().unwrap().to_string();
    let open = vec![(geo.clone(), GEO.to_string())];

    let (report, _) = sarfarc::check_source_open(main_path, USES_GEO, &open);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    // From the disk alone, `geo.sfr` does not exist.
    assert_eq!(
        check_source(main_path, USES_GEO).diagnostics[0].id,
        "SFR-E0051"
    );

    let (line, column) = pos(USES_GEO, "Point.norm", 0, 6);
    let (_, ty) = sarfarc::type_at_open(main_path, USES_GEO, line, column, &open).expect("a type");
    assert_eq!(ty, "fn(&Point) -> int");
    let found = sarfarc::definition_at_open(main_path, USES_GEO, line, column, &open)
        .expect("the method in the buffer");
    assert_eq!(found.file, geo);
    assert_eq!(
        (found.span.start.line, found.span.start.column),
        pos(GEO, "norm(", 0, 0)
    );
    let (_, name) = sarfarc::prepare_rename_at_open(main_path, USES_GEO, line, column, &open)
        .expect("renamable");
    assert_eq!(name, "norm");
    let found = sarfarc::references_at(main_path, USES_GEO, line, column, true, &open);
    let mut in_geo: Vec<bool> = found.iter().map(|loc| loc.file == geo).collect();
    in_geo.sort_unstable();
    assert_eq!(in_geo, [false, true], "{found:?}");

    let (line, column) = pos(USES_GEO, "Point.origin\n", 0, 6);
    let labels: Vec<String> =
        sarfarc::completions_at_open(main_path, USES_GEO, line, column, &open)
            .into_iter()
            .map(|c| c.label)
            .collect();
    assert!(labels.contains(&"origin".to_string()), "{labels:?}");
    assert!(labels.contains(&"norm".to_string()), "{labels:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn hover_on_a_method_value_in_a_call_over_several_lines_shows_its_own_type() {
    // v0.47's rule: the expression spanning the fewest lines, then the one
    // starting last. A method value passed to a call written over several
    // lines shows its own type, not the call's.
    let src = with_point(
        "\
main {
    points := [Point.at(3, 4)]
    norms := map(
        &points,
        Point.norm
    )
    echo(norms)
}
",
    );
    assert_run(&src, "[25]\n");
    assert_eq!(
        hover(&src, "Point.norm", 0, 0).as_deref(),
        Some("fn(&Point) -> int")
    );
    assert_eq!(
        hover(&src, "Point.norm", 0, 7).as_deref(),
        Some("fn(&Point) -> int")
    );
    assert_eq!(hover(&src, "map(", 0, 0).as_deref(), Some("[int]"));
}

#[test]
fn method_values_navigate_in_a_file_with_lone_cr_line_ends() {
    // v0.47: a lone `\r` ends a line wherever a position is computed.
    let src = with_point(
        "\
main {
    points := [Point.at(3, 4)]
    echo(map(&points, Point.norm))
}
",
    );
    let cr = src.replace('\n', "\r");
    let (line, column) = pos(&src, "Point.norm", 0, 6);
    let report = run_source("test.sfr", &cr);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "[25]\n");
    let (_, ty) = type_at("test.sfr", &cr, line, column).expect("a type");
    assert_eq!(ty, "fn(&Point) -> int");
    let found = sarfarc::definition_at("test.sfr", &cr, line, column).expect("the method");
    assert_eq!(
        (found.span.start.line, found.span.start.column),
        pos(&src, "norm(self", 0, 0)
    );
}
