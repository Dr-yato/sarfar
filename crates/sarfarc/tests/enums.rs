//! v0.13: enums and `match`.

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

const SHAPE: &str = "\
enum Shape {
    Circle(r: int),
    Rect(w: int, h: int),
    Empty
}
";

fn with_shape(body: &str) -> String {
    format!("{SHAPE}\n{body}")
}

#[test]
fn build_print_and_compare_variants() {
    assert_run(
        &with_shape(
            "\
main {
    a := Shape.Circle(r: 2)
    b := Shape.Rect(h: 3, w: 4)
    e := Shape.Empty
    echo(a)
    echo(b)
    echo(e)
    echo([clone(a), clone(e)])
    echo(a == Shape.Circle(r: 2))
    echo(a == Shape.Circle(r: 5))
    echo(a != e)
    echo(\"got {e}\")
}
",
        ),
        "Shape.Circle(r: 2)\nShape.Rect(w: 4, h: 3)\nShape.Empty\n[Shape.Circle(r: 2), Shape.Empty]\ntrue\nfalse\ntrue\ngot Shape.Empty\n",
    );
}

#[test]
fn match_picks_the_arm_and_binds_fields() {
    assert_run(
        &with_shape(
            "\
area(s: &Shape) -> int {
    match s {
        Circle(r) {
            return 3 * r * r
        }
        Rect(w, h: height) {
            return w * height
        }
        Empty {
            return 0
        }
    }
}

main {
    for s in [Shape.Circle(r: 2), Shape.Rect(w: 4, h: 5), Shape.Empty] {
        echo(area(&s))
    }
}
",
        ),
        "12\n20\n0\n",
    );
}

#[test]
fn else_arm_catches_the_rest() {
    assert_run(
        &with_shape(
            "\
main {
    shapes := [Shape.Empty, Shape.Rect(w: 1, h: 1), Shape.Circle(r: 1)]
    for s in &shapes {
        match s {
            Circle(r) {
                echo(\"circle {r}\")
            }
            else {
                echo(\"other\")
            }
        }
    }
}
",
        ),
        "other\nother\ncircle 1\n",
    );
}

#[test]
fn match_works_with_loops_break_and_nesting() {
    assert_run(
        "\
enum Op {
    Push(n: int),
    Add,
    Stop
}

enum Wrap {
    One(op: Op),
    None
}

main {
    prog := [Op.Push(n: 2), Op.Push(n: 3), Op.Add, Op.Stop, Op.Push(n: 9)]
    mut stack: [int] := []
    for op in &prog {
        match op {
            Push(n) {
                push(&mut stack, n)
            }
            Add {
                b := pop(&mut stack)
                a := pop(&mut stack)
                push(&mut stack, a + b)
            }
            Stop {
                break
            }
        }
    }
    echo(stack)
    w := Wrap.One(op: Op.Push(n: 7))
    match w {
        One(op) {
            match op {
                Push(n) {
                    echo(n)
                }
                else {
                    echo(0)
                }
            }
        }
        None {
            echo(-1)
        }
    }
}
",
        "[5]\n7\n",
    );
}

#[test]
fn recursive_enums_build_and_walk() {
    assert_run(
        "\
enum List {
    Cons(head: int, tail: List),
    Nil
}

add(l: &List) -> int {
    match l {
        Cons(head, tail) {
            return head + add(&tail)
        }
        Nil {
            return 0
        }
    }
}

main {
    l := List.Cons(head: 1, tail: List.Cons(head: 2, tail: List.Nil))
    echo(add(&l))
    echo(l)
}
",
        "3\nList.Cons(head: 1, tail: List.Cons(head: 2, tail: List.Nil))\n",
    );
}

#[test]
fn enums_move_like_structs() {
    assert_static(
        &with_shape("main {\n    a := Shape.Empty\n    b := a\n    echo(a)\n}\n"),
        "SFR-E0028",
    );
    assert_run(
        &with_shape(
            "main {\n    a := Shape.Circle(r: 1)\n    b := clone(a)\n    echo(a == b)\n}\n",
        ),
        "true\n",
    );
}

#[test]
fn match_must_be_exhaustive() {
    assert_static(
        &with_shape(
            "main {\n    s := Shape.Empty\n    match s {\n        Circle(r) {\n            echo(r)\n        }\n    }\n}\n",
        ),
        "SFR-E0044",
    );
    // A function whose match returns in every arm returns on every path.
    assert_run(
        &with_shape(
            "\
kind(s: Shape) -> string {
    match s {
        Circle(r) {
            return \"round\"
        }
        else {
            return \"flat\"
        }
    }
}

main {
    echo(kind(Shape.Empty))
}
",
        ),
        "flat\n",
    );
}

#[test]
fn bad_patterns_are_rejected() {
    for arms in [
        "Triangle {\n        }\n        else {\n        }",
        "Circle(radius) {\n        }\n        else {\n        }",
        "Empty {\n        }\n        Empty {\n        }\n        else {\n        }",
        "else {\n        }\n        Empty {\n        }",
    ] {
        assert_static(
            &with_shape(&format!(
                "main {{\n    s := Shape.Empty\n    match s {{\n        {arms}\n    }}\n}}\n"
            )),
            "SFR-E0043",
        );
    }
    // An `int` can be matched since v0.27; an array still cannot.
    assert_static(
        "main {\n    n := [3]\n    match n {\n        else {\n        }\n    }\n}\n",
        "SFR-E0043",
    );
}

#[test]
fn bad_variants_are_rejected() {
    assert_static(
        &with_shape("main {\n    s := Shape.Square(w: 1)\n}\n"),
        "SFR-E0040",
    );
    assert_static(&with_shape("main {\n    s := Shape.Nope\n}\n"), "SFR-E0040");
    assert_static(
        &with_shape("main {\n    s := Shape.Circle(r: 1, z: 2)\n}\n"),
        "SFR-E0041",
    );
    assert_static(
        &with_shape("main {\n    s := Shape.Circle(3)\n}\n"),
        "SFR-E0041",
    );
    assert_static(
        &with_shape("main {\n    s: Shape := Shape.Circle\n}\n"),
        "SFR-E0041",
    );
    assert_static(
        &with_shape("main {\n    s := Shape.Empty()\n}\n"),
        "SFR-E0041",
    );
    assert_static(
        &with_shape("main {\n    s := Shape.Circle(r: 1)\n    echo(s.r)\n}\n"),
        "SFR-E0040",
    );
    assert_static(&with_shape("main {\n    echo(Shape)\n}\n"), "SFR-E0006");
}

#[test]
fn declarations_are_checked() {
    assert_static("enum E {\n    A,\n    A\n}\nmain {\n}\n", "SFR-E0007");
    assert_static(
        "enum E {\n    A\n}\nstruct E {\n    x: int\n}\nmain {\n}\n",
        "SFR-E0007",
    );
    // No variant can ever be built.
    assert_static(
        "enum Loop {\n    More(next: Loop)\n}\nmain {\n}\n",
        "SFR-E0042",
    );
    assert_static("enum E {\n    A(x: Missing)\n}\nmain {\n}\n", "SFR-E0039");
    assert_static("enum E {\n}\nmain {\n}\n", "SFR-E0005");
    assert_static("main {\n    enum := 1\n}\n", "SFR-E0005");
    assert_static("main {\n    match := 1\n}\n", "SFR-E0005");
}

#[test]
fn enums_in_structs_and_signatures() {
    assert_run(
        &with_shape(
            "\
struct Layer {
    name: string,
    shape: Shape
}

grow(s: Shape) -> Shape {
    match s {
        Circle(r) {
            return Shape.Circle(r: r + 1)
        }
        else {
            return s
        }
    }
}

main {
    mut l := Layer(name: \"bg\", shape: Shape.Circle(r: 1))
    l.shape = grow(clone(l.shape))
    echo(l)
}
",
        ),
        "Layer(name: \"bg\", shape: Shape.Circle(r: 2))\n",
    );
}

#[test]
fn formatter_prints_enums_and_match() {
    let src = "\
enum Shape {  Circle( r: int ),
  Empty }

main {
    s := Shape.Circle( r: 1 )
    match s {
        Circle( r ) {
            echo(r)
        }
        else {
            echo(0)
        }
    }
}
";
    let formatted = format_source("test.sfr", src).expect("formats");
    assert_eq!(
        formatted,
        "\
enum Shape {
    Circle(r: int),
    Empty
}

main {
    s := Shape.Circle(r: 1)
    match s {
        Circle(r) {
            echo(r)
        }
        else {
            echo(0)
        }
    }
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
}

#[test]
fn an_enum_named_like_a_built_in_takes_the_name() {
    // Same crash as v0.12's `struct len`: the type checker must agree with the
    // interpreter that the enum owns the name.
    assert_static(
        "enum len {\n    A\n}\nmain {\n    xs := [1]\n    echo(len(xs))\n}\n",
        "SFR-E0010",
    );
}

#[test]
fn deeply_nested_values_do_not_overflow_the_host_stack() {
    // Found in review: clone, ==, printing, and dropping recursed once per
    // nesting level, so a long recursive-enum list crashed the interpreter.
    // The test thread's stack is small, which makes this a strict check.
    assert_run(
        "\
enum L {
    C(h: int, t: L),
    N
}

build(n: int) -> L {
    if n == 0 {
        return L.N
    }
    return L.C(h: n, t: build(n - 1))
}

main {
    l := build(50000)
    copy := clone(l)
    echo(copy == l)
    echo(len(\"{l}\") > 50000)
}
",
        "true\ntrue\n",
    );
}
