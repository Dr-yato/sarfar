//! v0.14: `impl` blocks, methods, and associated functions.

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

impl Point {
    origin() -> Point {
        return Point(x: 0, y: 0)
    }

    at(x: int, y: int) -> Point {
        return Point(x: x, y: y)
    }

    dist2(self: &Point) -> int {
        return self.x * self.x + self.y * self.y
    }

    shift(self: &mut Point, dx: int) -> int {
        self.x = self.x + dx
        return self.x
    }

    into_pair(self: Point) -> [int] {
        Point(x, y) := self
        return [x, y]
    }
}
";

fn with_point(body: &str) -> String {
    format!("{POINT}\n{body}")
}

#[test]
fn methods_take_self_by_borrow_or_by_value() {
    assert_run(
        &with_point(
            "\
main {
    mut p := Point.at(3, 4)
    echo(p.dist2())
    echo(p.shift(2))
    echo(p)
    echo(Point.origin())
    echo(p.into_pair())
}
",
        ),
        "25\n5\nPoint(x: 5, y: 4)\nPoint(x: 0, y: 0)\n[5, 4]\n",
    );
}

#[test]
fn a_method_can_be_called_like_a_function() {
    assert_run(
        &with_point("main {\n    mut p := Point.at(1, 1)\n    Point.shift(&mut p, 9)\n    echo(Point.dist2(&p))\n}\n"),
        "101\n",
    );
}

#[test]
fn receivers_can_be_places_and_returned_borrows() {
    assert_run(
        &with_point(
            "\
struct Path {
    points: [Point]
}

first(ps: &[Point]) -> &Point {
    return &ps[0]
}

main {
    mut path := Path(points: [Point.at(1, 0), Point.at(2, 2)])
    path.points[1].shift(10)
    echo(path.points[1])
    echo(first(&path.points).dist2())
    for q in &mut path.points {
        q.shift(1)
    }
    echo(path)
}
",
        ),
        "Point(x: 12, y: 2)\n1\nPath(points: [Point(x: 2, y: 0), Point(x: 13, y: 2)])\n",
    );
}

#[test]
fn methods_on_enums() {
    assert_run(
        "\
enum Shape {
    Circle(r: int),
    Square(side: int)
}

impl Shape {
    unit() -> Shape {
        return Shape.Square(side: 1)
    }

    area(self: &Shape) -> int {
        match self {
            Circle(r) {
                return 3 * r * r
            }
            Square(side) {
                return side * side
            }
        }
    }
}

main {
    for s in [Shape.Circle(r: 2), Shape.unit()] {
        echo(s.area())
    }
}
",
        "12\n1\n",
    );
}

#[test]
fn the_borrow_rules_apply_to_receivers() {
    // `p.shift(len(p.into_pair()))` lends `p` as `&mut` and moves it in
    // the same call. Reading it, `p.shift(p.x)`, is fine since v0.72: the
    // argument is evaluated before `shift` runs.
    assert_static(
        &with_point("main {\n    mut p := Point.origin()\n    p.shift(len(p.into_pair()))\n}\n"),
        "SFR-E0035",
    );
    assert_run(
        &with_point("main {\n    mut p := Point.at(3, 4)\n    p.shift(p.x)\n    echo(p)\n}\n"),
        "Point(x: 6, y: 4)\n",
    );
    assert_static(
        &with_point("main {\n    p := Point.origin()\n    p.shift(1)\n}\n"),
        "SFR-E0033",
    );
    assert_static(
        &with_point("main {\n    p := Point.origin()\n    xs := p.into_pair()\n    echo(p)\n}\n"),
        "SFR-E0028",
    );
    assert_static(
        &with_point("look(p: &Point) -> int {\n    return p.shift(1)\n}\nmain {\n}\n"),
        "SFR-E0033",
    );
}

#[test]
fn a_mutating_method_needs_a_named_receiver() {
    // v0.17 lets a reading (`&self`) method borrow a temporary for one call;
    // a `&mut self` method still needs a named, `mut` receiver.
    assert_run(
        &with_point("main {\n    echo(Point.at(3, 4).dist2())\n}\n"),
        "25\n",
    );
    assert_static(
        &with_point("main {\n    echo(Point.origin().shift(1))\n}\n"),
        "SFR-E0032",
    );
    assert_run(
        &with_point("main {\n    echo(Point.at(7, 8).into_pair())\n}\n"),
        "[7, 8]\n",
    );
}

#[test]
fn bad_impls_and_calls_are_rejected() {
    assert_static(
        &with_point("main {\n    p := Point.origin()\n    echo(p.size())\n}\n"),
        "SFR-E0040",
    );
    assert_static(
        &with_point("main {\n    echo(Point.nothing())\n}\n"),
        "SFR-E0040",
    );
    assert_static(
        &with_point("main {\n    p := Point.origin()\n    echo(p.dist2(1))\n}\n"),
        "SFR-E0009",
    );
    assert_static(
        &with_point("main {\n    n := 3\n    echo(n.dist2())\n}\n"),
        "SFR-E0040",
    );
    assert_static(
        "impl Ghost {\n    f() -> int {\n        return 1\n    }\n}\nmain {\n}\n",
        "SFR-E0039",
    );
    assert_static(
        &with_point("impl Point {\n    origin() -> Point {\n        return Point(x: 1, y: 1)\n    }\n}\nmain {\n}\n"),
        "SFR-E0007",
    );
    assert_static(
        "enum E {\n    A\n}\nimpl E {\n    A() -> E {\n        return E.A\n    }\n}\nmain {\n}\n",
        "SFR-E0007",
    );
    assert_static(
        &with_point(
            "impl Point {\n    bad(self: int) -> int {\n        return self\n    }\n}\nmain {\n}\n",
        ),
        "SFR-E0045",
    );
    assert_static("main {\n    impl := 1\n}\n", "SFR-E0005");
}

#[test]
fn formatter_prints_impl_blocks() {
    let src = "\
struct C {
    n: int
}

impl C {
    get(self: &C) -> int {
        return self.n // the count
    }
    zero() -> C {
        return C(n: 0)
    }
}

main {
    echo(C.zero().n)
}
";
    let formatted = format_source("test.sfr", src).expect("formats");
    assert_eq!(
        formatted,
        "\
struct C {
    n: int
}

impl C {
    get(self: &C) -> int {
        return self.n // the count
    }
    zero() -> C {
        return C(n: 0)
    }
}

main {
    echo(C.zero().n)
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
}

#[test]
fn long_method_chains_check_in_linear_time() {
    // Found in review: the receiver was type-checked twice per link, so a
    // chain of n calls took 2^n steps.
    let chain = ".same()".repeat(40);
    let src = format!(
        "struct P {{\n    n: int\n}}\nimpl P {{\n    same(self: P) -> P {{\n        return self\n    }}\n}}\nmain {{\n    p := P(n: 7)\n    echo(p{chain}.n)\n}}\n"
    );
    let start = std::time::Instant::now();
    assert_run(&src, "7\n");
    assert!(start.elapsed().as_secs() < 5, "took {:?}", start.elapsed());
}

#[test]
fn borrows_returned_by_methods_can_be_receivers() {
    assert_run(
        "\
struct Inner {
    n: int
}

struct Outer {
    inner: Inner
}

impl Inner {
    bump(self: &mut Inner, by: int) -> int {
        self.n = self.n + by
        return self.n
    }

    get(self: &Inner) -> int {
        return self.n
    }
}

impl Outer {
    part(self: &mut Outer) -> &mut Inner {
        return &mut self.inner
    }

    peek(self: &Outer) -> &Inner {
        return &self.inner
    }
}

main {
    mut o := Outer(inner: Inner(n: 1))
    o.part().bump(5)
    echo(o.peek().get())
    echo(\"{o.peek().get()}\")
}
",
        "6\n6\n",
    );
}

#[test]
fn an_error_in_a_receiver_is_reported_once() {
    let src = format!("{POINT}\nmain {{\n    echo(Point.at(true, 1).dist2())\n}}\n");
    let report = check_source("test.sfr", &src);
    let mismatches = report
        .diagnostics
        .iter()
        .filter(|d| d.id == "SFR-E0008")
        .count();
    assert_eq!(mismatches, 1, "{}", render_human(&report.diagnostics));
}
