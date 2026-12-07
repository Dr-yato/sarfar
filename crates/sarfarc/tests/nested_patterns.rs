//! v0.31: nested patterns. After `field:` in a pattern comes a name, a
//! literal, a variant (`Some(value: n)`, `None`), or a struct pattern; and
//! exhaustiveness looks inside them.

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

const SHAPES: &str = "\
struct Point {
    x: int,
    y: int
}

enum Shape {
    Circle(center: Point, r: int),
    Rect(corner: Point, w: int, h: int),
    Empty
}
";

// ---------------------------------------------------------------- matching inside

#[test]
fn a_variant_inside_a_variant() {
    assert_run(
        "\
describe(o: Option[Option[int]]) -> string {
    return match o {
        Some(value: Some(value: n)) { \"some {n}\" }
        Some(value: None) { \"some none\" }
        None { \"none\" }
    }
}

main {
    echo(describe(Option.Some(value: Option.Some(value: 3))))
    echo(describe(Option.Some(value: Option.None)))
    echo(describe(Option.None))
}
",
        "some 3\nsome none\nnone\n",
    );
}

#[test]
fn literals_inside_a_variant() {
    assert_run(
        "\
enum Cmd {
    Say(text: string),
    Move(dx: int, dy: int),
    Toggle(on: bool)
}

run(c: Cmd) -> string {
    return match c {
        Say(text: \"hi\") { \"greeting\" }
        Say(text) { \"says {text}\" }
        Move(dx: 0, dy: 0) { \"stays\" }
        Move(dx: 0, dy) { \"vertical {dy}\" }
        Move(dx, dy) { \"moves {dx},{dy}\" }
        Toggle(on: true) { \"on\" }
        Toggle(on: false) { \"off\" }
    }
}

main {
    for c in [Cmd.Say(text: \"hi\"), Cmd.Say(text: \"yo\"), Cmd.Move(dx: 0, dy: 0), Cmd.Move(dx: 0, dy: -2), Cmd.Move(dx: 1, dy: 1), Cmd.Toggle(on: false)] {
        echo(run(c))
    }
}
",
        "greeting\nsays yo\nstays\nvertical -2\nmoves 1,1\noff\n",
    );
}

#[test]
fn struct_patterns_inside_a_variant() {
    let src = format!(
        "{SHAPES}
at_origin(s: &Shape) -> string {{
    match s {{
        Circle(center: Point(x: 0, y: 0), r) {{
            return \"circle of {{r}} at the origin\"
        }}
        Circle(center: Point(x, y), r) {{
            return \"circle at {{x}},{{y}}\"
        }}
        Rect(corner: Point(x: 0), w) {{
            return \"rect on the y axis, width {{w}}\"
        }}
        Rect(w, h) {{
            return \"rect {{w}}x{{h}}\"
        }}
        Empty {{
            return \"empty\"
        }}
    }}
}}

main {{
    for s in [Shape.Circle(center: Point(x: 0, y: 0), r: 2), Shape.Circle(center: Point(x: 1, y: 5), r: 1), Shape.Rect(corner: Point(x: 0, y: 9), w: 3, h: 4), Shape.Rect(corner: Point(x: 2, y: 2), w: 3, h: 4), Shape.Empty] {{
        echo(at_origin(&s))
    }}
}}
"
    );
    assert_run(
        &src,
        "circle of 2 at the origin\ncircle at 1,5\nrect on the y axis, width 3\nrect 3x4\nempty\n",
    );
}

#[test]
fn results_inside_options_and_guards() {
    assert_run(
        "\
check(x: Option[Result[int, string]]) -> string {
    return match x {
        Some(value: Ok(value: n)) if n > 100 { \"big {n}\" }
        Some(value: Ok(value: n)) { \"ok {n}\" }
        Some(value: Err(error: e)) { \"error: {e}\" }
        None { \"nothing\" }
    }
}

main {
    echo(check(Option.Some(value: parse_int(\"500\"))))
    echo(check(Option.Some(value: parse_int(\"5\"))))
    echo(check(Option.Some(value: parse_int(\"x\"))))
    echo(check(Option.None))
}
",
        "big 500\nok 5\nerror: `x` is not an integer\nnothing\n",
    );
}

#[test]
fn nested_bindings_are_copies_the_body_may_move() {
    assert_run(
        "\
take(s: string) -> int {
    return len(s)
}

main {
    o := Option.Some(value: Option.Some(value: \"word\"))
    match o {
        Some(value: Some(value: w)) {
            echo(take(w))
        }
        else {
            echo(0)
        }
    }
    echo(o)
}
",
        "4\nOption.Some(value: Option.Some(value: \"word\"))\n",
    );
}

// ---------------------------------------------------------------- exhaustiveness

#[test]
fn nested_arms_that_cover_every_case_need_no_else() {
    assert_run(
        "\
flag(r: Result[bool, string]) -> int {
    return match r {
        Ok(value: true) { 1 }
        Ok(value: false) { 0 }
        Err(error) { -1 }
    }
}

main {
    echo(flag(Result.Ok(value: true)))
    echo(flag(Result.Ok(value: false)))
    echo(flag(Result.Err(error: \"x\")))
}
",
        "1\n0\n-1\n",
    );
}

#[test]
fn a_missing_nested_case_is_sfr_e0044() {
    assert_static(
        "\
main {
    o: Option[Option[int]] := Option.None
    match o {
        Some(value: Some(value: n)) {
            echo(n)
        }
        None {
            echo(0)
        }
    }
}
",
        "SFR-E0044",
    );
    assert_static(
        "\
main {
    r: Result[int, string] := Result.Ok(value: 1)
    match r {
        Ok(value: 0) {
            echo(0)
        }
        Err(error) {
            echo(error)
        }
    }
}
",
        "SFR-E0044",
    );
}

#[test]
fn an_arm_after_one_that_matches_everything_for_its_variant_never_runs() {
    assert_static(
        "\
main {
    o := Option.Some(value: 1)
    match o {
        Some(value) {
            echo(value)
        }
        Some(value: 1) {
            echo(1)
        }
        None {
            echo(0)
        }
    }
}
",
        "SFR-E0043",
    );
}

// ---------------------------------------------------------------- errors

#[test]
fn a_nested_pattern_must_fit_the_fields_type() {
    assert_static(
        "\
main {
    o := Option.Some(value: 1)
    match o {
        Some(value: Ok(value: n)) {
            echo(n)
        }
        else {
            echo(0)
        }
    }
}
",
        "SFR-E0043",
    );
    assert_static(
        "\
main {
    o := Option.Some(value: 1)
    match o {
        Some(value: \"one\") {
            echo(1)
        }
        else {
            echo(0)
        }
    }
}
",
        "SFR-E0008",
    );
    assert_static(
        "\
main {
    o := Option.Some(value: Option.Some(value: 1))
    match o {
        Some(value: Nope) {
            echo(1)
        }
        else {
            echo(0)
        }
    }
    echo(Nope)
}
",
        "SFR-E0006",
    );
    assert_static(
        "\
main {
    o := Option.Some(value: Option.Some(value: 1))
    match o {
        Some(value: Maybe(value: n)) {
            echo(n)
        }
        else {
            echo(0)
        }
    }
}
",
        "SFR-E0043",
    );
}

#[test]
fn a_name_may_be_bound_only_once_per_arm() {
    assert_static(
        &format!(
            "{SHAPES}
main {{
    s := Shape.Empty
    match s {{
        Rect(corner: Point(x, y), w: x) {{
            echo(x)
        }}
        else {{
            echo(0)
        }}
    }}
}}
"
        ),
        "SFR-E0007",
    );
}

#[test]
fn a_float_field_takes_no_literal() {
    assert_static(
        "\
main {
    o := Option.Some(value: 1.5)
    match o {
        Some(value: 1.5) {
            echo(1)
        }
        else {
            echo(0)
        }
    }
}
",
        "SFR-E0043",
    );
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_prints_nested_patterns() {
    let src = "\
main {
    o := Option.Some(value: Option.Some(value: 0))
    x := match o {
        Some(value:Some(value:0)) { \"zero\" }
        Some(value: Some(value: n)) if n>0 { \"positive\" }
        Some(value: None) { \"none inside\" }
        else { \"other\" }
    }
    echo(x)
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
main {
    o := Option.Some(value: Option.Some(value: 0))
    x := match o {
        Some(value: Some(value: 0)) { \"zero\" }
        Some(value: Some(value: n)) if n > 0 { \"positive\" }
        Some(value: None) { \"none inside\" }
        else { \"other\" }
    }
    echo(x)
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert_run(&formatted, "zero\n");
}
