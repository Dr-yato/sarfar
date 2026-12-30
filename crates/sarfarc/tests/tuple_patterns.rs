//! v0.37: tuple patterns. `for (a, b) in pairs`, `match` on a tuple with
//! arms like `(0, y)`, `(a, b)` inside variant fields, nested patterns in
//! `(a, (b, _)) := t`, and `_`, which matches anything and binds nothing.

use sarfarc::{check_source, format_source, render_human, run_source, type_at};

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

// ---------------------------------------------------------------- for loops

#[test]
fn a_for_loop_takes_each_tuple_apart() {
    assert_run(
        &main_of(
            "\
pairs := [(\"ada\", 36), (\"lin\", 3)]
for (name, age) in &pairs {
    echo(\"{name}: {age}\")
}
for i, (name, age) in &pairs {
    echo(\"{i} {name}\")
}
echo(pairs)
for (name, _) in pairs {
    echo(name)
}",
        ),
        "ada: 36\nlin: 3\n0 ada\n1 lin\n[(\"ada\", 36), (\"lin\", 3)]\nada\nlin\n",
    );
}

#[test]
fn names_from_a_borrowed_loop_are_copies_the_body_may_move() {
    assert_run(
        "\
take(s: string) -> int {
    return len(s)
}

main {
    pairs := [(\"abc\", [1])]
    for (word, nums) in &pairs {
        echo(take(word))
        echo(nums)
    }
    echo(pairs)
}
",
        "3\n[1]\n[(\"abc\", [1])]\n",
    );
}

#[test]
fn for_patterns_nest_and_work_over_maps() {
    assert_run(
        &main_of(
            "\
for (a, (b, c)) in [(1, (2, 3)), (4, (5, 6))] {
    echo(a + b + c)
}
spans: Map[string, (int, int)] := {\"day\": (9, 17), \"night\": (22, 6)}
for name, (start, end) in &spans {
    echo(\"{name} {start}-{end}\")
}",
        ),
        "6\n15\nday 9-17\nnight 22-6\n",
    );
}

#[test]
fn a_for_pattern_must_fit_every_element() {
    assert_static(
        &main_of("mut ps := [(1, 2)]\nfor (a, b) in &mut ps {\n    echo(a)\n}"),
        "SFR-E0043",
    );
    assert_static(
        &main_of("for (a, b) in [1, 2] {\n    echo(a)\n}"),
        "SFR-E0008",
    );
    assert_static(
        &main_of("for (a, b) in [(1, 2, 3)] {\n    echo(a)\n}"),
        "SFR-E0008",
    );
    assert_static(
        &main_of("for (a, 0) in [(1, 0)] {\n    echo(a)\n}"),
        // SFR-E0043 until v0.66, which gave refutable patterns their own id.
        "SFR-E0092",
    );
    assert_static(
        &main_of("for (a, a) in [(1, 2)] {\n    echo(a)\n}"),
        "SFR-E0007",
    );
    assert_static(
        &main_of("for (a, b) in 0..3 {\n    echo(a)\n}"),
        "SFR-E0008",
    );
    assert_static(
        &main_of("for (a, b) in [(1, 2)] {\n    a = 3\n}"),
        "SFR-E0012",
    );
}

// ---------------------------------------------------------------- match on tuples

#[test]
fn a_match_on_a_tuple_tests_each_position() {
    assert_run(
        "\
classify(p: (int, int)) -> string {
    return match p {
        (0, 0) { \"origin\" }
        (0, y) { \"on the y axis at {y}\" }
        (x, 0) { \"on the x axis at {x}\" }
        (x, y) if x == y { \"diagonal\" }
        (x, y) { \"at {x},{y}\" }
    }
}

main {
    for p in [(0, 0), (0, 4), (3, 0), (2, 2), (1, 5)] {
        echo(classify(p))
    }
}
",
        "origin\non the y axis at 4\non the x axis at 3\ndiagonal\nat 1,5\n",
    );
}

#[test]
fn tuple_arms_that_cover_every_case_need_no_else() {
    assert_run(
        "\
both(a: bool, b: bool) -> string {
    return match (a, b) {
        (true, true) { \"both\" }
        (true, false) { \"first\" }
        (false, _) { \"not first\" }
    }
}

pick(o: (Option[int], string)) -> string {
    return match o {
        (Some(value: n), label) { \"{label} {n}\" }
        (None, _) { \"none\" }
    }
}

main {
    echo(both(true, true))
    echo(both(true, false))
    echo(both(false, true))
    echo(pick((Option.Some(value: 7), \"got\")))
    echo(pick((Option.None, \"got\")))
}
",
        "both\nfirst\nnot first\ngot 7\nnone\n",
    );
}

#[test]
fn a_name_arm_binds_the_whole_tuple() {
    assert_run(
        &main_of(
            "\
t := (1, \"x\")
match t {
    (2, _) {
        echo(\"two\")
    }
    other {
        echo(other)
    }
}",
        ),
        "(1, \"x\")\n",
    );
}

#[test]
fn a_tuple_match_that_misses_a_case_is_sfr_e0044() {
    assert_static(
        &main_of(
            "\
p := (1, 2)
match p {
    (0, y) {
        echo(y)
    }
    (x, 0) {
        echo(x)
    }
}",
        ),
        "SFR-E0044",
    );
    assert_static(
        &main_of(
            "\
p := (true, true)
match p {
    (true, _) {
        echo(1)
    }
    (_, true) {
        echo(2)
    }
}",
        ),
        "SFR-E0044",
    );
}

#[test]
fn tuple_arms_must_fit_the_subject() {
    assert_static(
        &main_of("p := (1, 2)\nmatch p {\n    (a, b, c) {\n        echo(a)\n    }\n    else {\n        echo(0)\n    }\n}"),
        "SFR-E0008",
    );
    assert_static(
        &main_of("p := (1, 2)\nmatch p {\n    (\"a\", b) {\n        echo(b)\n    }\n    else {\n        echo(0)\n    }\n}"),
        "SFR-E0008",
    );
    assert_static(
        &main_of("o := Option.Some(value: 1)\nmatch o {\n    (a, b) {\n        echo(a)\n    }\n    else {\n        echo(0)\n    }\n}"),
        "SFR-E0043",
    );
    assert_static(
        &main_of("p := (1, 2)\nmatch p {\n    Some(value) {\n        echo(value)\n    }\n    else {\n        echo(0)\n    }\n}"),
        "SFR-E0043",
    );
}

#[test]
fn an_arm_after_one_that_matches_every_tuple_never_runs() {
    assert_static(
        &main_of(
            "\
p := (1, 2)
match p {
    (a, _) {
        echo(a)
    }
    (0, 0) {
        echo(0)
    }
}",
        ),
        "SFR-E0043",
    );
}

// ---------------------------------------------------------------- inside variants

#[test]
fn tuple_patterns_inside_variant_fields() {
    assert_run(
        "\
enum Shape {
    Line(from: (int, int), to: (int, int)),
    Dot(at: (int, int))
}

describe(s: Shape) -> string {
    return match s {
        Line(from: (0, 0), to) { \"from the origin to {to}\" }
        Line(from: (x, _), to: (_, y)) { \"line {x} to {y}\" }
        Dot(at: _) { \"a dot\" }
    }
}

main {
    echo(describe(Shape.Line(from: (0, 0), to: (3, 4))))
    echo(describe(Shape.Line(from: (1, 2), to: (3, 4))))
    echo(describe(Shape.Dot(at: (5, 5))))
    m := {\"k\": 1}
    for key in &m {
        match m.get(clone(key)) {
            Some(value: _) {
                echo(\"found {key}\")
            }
            None {
                echo(\"missing\")
            }
        }
    }
}
",
        "from the origin to (3, 4)\nline 1 to 4\na dot\nfound k\n",
    );
}

#[test]
fn an_option_of_a_tuple_matches_inside() {
    assert_run(
        &main_of(
            "\
found := Option.Some(value: (\"key\", 2))
match found {
    Some(value: (k, 2)) {
        echo(\"two at {k}\")
    }
    Some(value: (k, v)) {
        echo(\"{k}={v}\")
    }
    None {
        echo(\"nothing\")
    }
}",
        ),
        "two at key\n",
    );
}

#[test]
fn underscores_bind_nothing_so_they_may_repeat() {
    assert_run(
        &main_of(
            "\
for (_, _, c) in [(1, 2, 3)] {
    echo(c)
}",
        ),
        "3\n",
    );
    assert_static(
        &main_of("for (a, _) in [(1, 2)] {\n    echo(_)\n}"),
        "SFR-E0006",
    );
}

#[test]
fn a_for_pattern_follows_the_move_and_borrow_rules() {
    let take = "take(s: [string]) -> int {\n    return len([s][0])\n}\n\n";
    assert_static(
        &main_of("pairs := [(\"a\", 1)]\nfor (s, n) in pairs {\n    echo(s)\n}\necho(pairs)"),
        "SFR-E0028",
    );
    assert_static(
        &main_of(
            "mut pairs := [(\"a\", 1)]\nfor (s, n) in &pairs {\n    push(&mut pairs, (s, n))\n}",
        ),
        "SFR-E0035",
    );
    assert_static(
        &format!(
            "{take}{}",
            main_of("pairs := [([\"a\"], 1)]\nfor (s, _) in &pairs {\n    echo(take(s))\n    echo(take(s))\n}")
        ),
        "SFR-E0028",
    );
    assert_static(
        &format!(
            "{take}{}",
            main_of("word := [\"w\"]\nfor (s, n) in [(\"a\", 1)] {\n    echo(take(word))\n}")
        ),
        "SFR-E0030",
    );
}

#[test]
fn for_pattern_names_have_the_element_types() {
    assert_static(
        &main_of("for (a, b) in [(1, \"x\")] {\n    echo(a + b)\n}"),
        "SFR-E0008",
    );
    assert_static(
        &main_of("for i, (a, b) in [(1, 2)] {\n    s: string := i\n    echo(s)\n}"),
        "SFR-E0008",
    );
    assert_static(
        &main_of("for (Some(value: a), b) in [(Option.Some(value: 1), 2)] {\n    echo(a)\n}"),
        // SFR-E0043 until v0.66: `Option` has another variant.
        "SFR-E0092",
    );
    assert_static(
        &main_of("for i, (i, b) in [(1, 2)] {\n    echo(i)\n}"),
        "SFR-E0007",
    );
}

#[test]
fn a_for_pattern_over_a_map_points_to_key_value_loops() {
    let src = main_of("m := {\"a\": 1}\nfor (k, v) in &m {\n    echo(k)\n}");
    assert_static(&src, "SFR-E0008");
    let report = check_source("test.sfr", &src);
    let fix = report.diagnostics[0].suggested_fix.clone().unwrap();
    assert!(fix.contains("for key, value in &m"), "{fix}");
}

#[test]
fn hovering_a_pattern_name_shows_its_type() {
    let src = "\
main {
    pairs := [(\"ada\", 36)]
    for i, (name, age) in &pairs {
        echo(\"{i} {name} {age}\")
    }
    (q, (r, _)) := (1.5, (true, 2))
    match (q, \"x\") {
        (n, s) {
            echo(\"{n} {s} {r}\")
        }
    }
}
";
    let ty = |line: u32, column: u32| type_at("test.sfr", src, line, column).map(|(_, ty)| ty);
    assert_eq!(ty(3, 13).as_deref(), Some("string"));
    assert_eq!(ty(3, 19).as_deref(), Some("int"));
    assert_eq!(ty(3, 12).as_deref(), Some("&(string, int)"));
    assert_eq!(ty(6, 6).as_deref(), Some("float"));
    assert_eq!(ty(6, 10).as_deref(), Some("bool"));
    assert_eq!(ty(8, 10).as_deref(), Some("float"));
    assert_eq!(ty(8, 13).as_deref(), Some("string"));
}

// ---------------------------------------------------------------- `:=`

#[test]
fn colon_eq_takes_nested_tuples_apart_and_skips_underscores() {
    assert_run(
        &main_of(
            "\
(a, (b, c)) := (1, (\"two\", 3.5))
echo(\"{a} {b} {c}\")
(q, _) := (17 / 5, 17 % 5)
echo(q)
mut (lo, _, hi) := (1, 2, 3)
lo = lo + hi
echo(lo)
(_, _) := (\"x\", \"y\")
mut ((x, _), y) := ((4, 5), 6)
x = x * y
echo(x)",
        ),
        "1 two 3.5\n3\n4\n24\n",
    );
}

#[test]
fn colon_eq_patterns_match_every_value() {
    // SFR-E0043 until v0.66, which gave refutable patterns their own id.
    assert_static(&main_of("(a, 0) := (1, 0)\necho(a)"), "SFR-E0092");
    assert_static(&main_of("(a, (b, c)) := (1, 2)\necho(a)"), "SFR-E0008");
    assert_static(&main_of("(a, _) := (1, 2)\necho(_)"), "SFR-E0006");
    assert_static(&main_of("(a, (b, a)) := (1, (2, 3))\necho(a)"), "SFR-E0007");
    assert_static(&main_of("(a, (b, c)) := (1, (2, 3))\nb = 4"), "SFR-E0012");
}

#[test]
fn colon_eq_moves_the_tuple_and_each_name_owns_its_part() {
    assert_run(
        "\
take(s: string) -> int {
    return len(s)
}

main {
    t := (\"ab\", (\"cde\", [1]))
    (x, (y, _)) := t
    echo(take(x) + take(y))
}
",
        "5\n",
    );
    assert_static(
        &main_of("t := (\"a\", (\"b\", 1))\n(x, (y, n)) := t\necho(t)"),
        "SFR-E0028",
    );
}

// ---------------------------------------------------------------- match: more rules

#[test]
fn a_match_reads_its_tuple_and_binds_copies() {
    assert_run(
        "\
take(s: string) -> int {
    return len(s)
}

size(p: &(string, int)) -> int {
    return match p {
        (s, 0) { 0 }
        (s, n) { len(s) * n }
    }
}

main {
    t := (\"abc\", 2)
    match t {
        (s, 2) {
            echo(take(s))
        }
        (s, n) {
            echo(n)
        }
    }
    echo(t)
    echo(size(&t))
}
",
        "3\n(\"abc\", 2)\n6\n",
    );
    assert_static(
        "\
take(s: [string]) -> int {
    return len(s)
}

main {
    t := ([\"abc\"], 2)
    match t {
        (s, n) if take(s) > n {
            echo(n)
        }
        else {
            echo(0)
        }
    }
}
",
        "SFR-E0034",
    );
}

#[test]
fn tuple_arm_bindings_have_the_element_types() {
    assert_static(
        &main_of("p := (1, \"x\")\nmatch p {\n    (n, s) {\n        t: int := s\n        echo(t)\n    }\n}"),
        "SFR-E0008",
    );
    assert_static(
        &main_of("o := Option.Some(value: 1)\nmatch o {\n    Some(value: (a, b)) {\n        echo(a)\n    }\n    None {\n        echo(0)\n    }\n}"),
        "SFR-E0008",
    );
    assert_static(
        &main_of("p := (1, 2)\nmatch p {\n    (x, x) {\n        echo(x)\n    }\n}"),
        "SFR-E0007",
    );
}

#[test]
fn arms_of_the_wrong_kind_are_sfr_e0043() {
    assert_static(
        &main_of("n := 5\nmatch n {\n    (a, b) {\n        echo(a)\n    }\n    else {\n        echo(0)\n    }\n}"),
        "SFR-E0043",
    );
    assert_static(
        &main_of("p := (1, 2)\nmatch p {\n    0 {\n        echo(0)\n    }\n    else {\n        echo(1)\n    }\n}"),
        "SFR-E0043",
    );
    assert_static(
        &main_of("p := (1, 2)\nmatch p {\n    (a, b) {\n        echo(a)\n    }\n    else {\n        echo(0)\n    }\n}"),
        "SFR-E0043",
    );
    assert_static(
        &main_of("p := (1, 2)\nmatch p {\n    other {\n        echo(other)\n    }\n    (1, 2) {\n        echo(0)\n    }\n}"),
        "SFR-E0043",
    );
}

#[test]
fn an_underscore_arm_matches_everything_and_binds_nothing() {
    assert_run(
        &main_of("p := (1, 2)\nmatch p {\n    (0, _) {\n        echo(0)\n    }\n    _ {\n        echo(\"rest\")\n    }\n}"),
        "rest\n",
    );
    assert_static(
        &main_of("n := 5\nmatch n {\n    _ {\n        echo(_)\n    }\n}"),
        "SFR-E0006",
    );
    // On an enum, `else` matches the variants without an arm.
    let src = main_of("o := Option.Some(value: 1)\nmatch o {\n    _ {\n        echo(1)\n    }\n}");
    assert_static(&src, "SFR-E0043");
    let report = check_source("test.sfr", &src);
    assert!(report.diagnostics[0]
        .suggested_fix
        .as_deref()
        .unwrap()
        .contains("else"));
}

#[test]
fn arms_that_cover_a_variant_together_through_two_fields_need_no_else() {
    assert_run(
        "\
enum Gate {
    Pair(a: bool, b: bool),
    Off
}

name(g: Gate) -> string {
    return match g {
        Pair(a: true, b) { \"a\" }
        Pair(a: false, b: true) { \"b\" }
        Pair(a: false, b: false) { \"neither\" }
        Off { \"off\" }
    }
}

main {
    echo(name(Gate.Pair(a: true, b: false)))
    echo(name(Gate.Pair(a: false, b: true)))
    echo(name(Gate.Pair(a: false, b: false)))
    echo(name(Gate.Off))
}
",
        "a\nb\nneither\noff\n",
    );
    assert_static(
        "\
enum Gate {
    Pair(a: bool, b: bool)
}

main {
    g := Gate.Pair(a: true, b: true)
    match g {
        Pair(a: true, b: true) {
            echo(1)
        }
        Pair(a: false, b) {
            echo(2)
        }
    }
}
",
        "SFR-E0044",
    );
}

#[test]
fn sfr_e0044_on_a_tuple_names_a_missing_case() {
    let missing = |body: &str| {
        let report = check_source("test.sfr", &main_of(body));
        let d = report
            .diagnostics
            .iter()
            .find(|d| d.id == "SFR-E0044")
            .cloned()
            .expect("SFR-E0044");
        let json = serde_json::to_value(&d).unwrap();
        assert_eq!(json["actual_type"], d.actual_type.clone().unwrap());
        assert!(json["message"]
            .as_str()
            .unwrap()
            .contains(d.actual_type.as_deref().unwrap()));
        assert!(render_human(std::slice::from_ref(&d)).contains("`match` on `("));
        d.actual_type.unwrap()
    };
    assert_eq!(
        missing("p := (true, 1)\nmatch p {\n    (true, n) {\n        echo(n)\n    }\n}"),
        "(false, _)"
    );
    assert_eq!(
        missing("p := (Option.Some(value: 1), \"a\")\nmatch p {\n    (Some(value: n), s) {\n        echo(n)\n    }\n}"),
        "(None, _)"
    );
    assert_eq!(
        missing("p := (1, (true, 2))\nmatch p {\n    (0, _) {\n        echo(0)\n    }\n    (n, (false, _)) {\n        echo(n)\n    }\n}"),
        "(1, (true, _))"
    );
    assert_eq!(
        missing("p := (\"b\", 0)\nmatch p {\n    (\"\", n) {\n        echo(n)\n    }\n    (\"a\", n) {\n        echo(n)\n    }\n}"),
        "(\"b\", _)"
    );
    assert_eq!(
        missing("p := (1, 2)\nmatch p {\n    (0, y) {\n        echo(y)\n    }\n    (x, 0) {\n        echo(x)\n    }\n}"),
        "(1, 1)"
    );
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_prints_tuple_patterns() {
    let src = "\
main {
    for  ( a,(b , _) ) in [(1, (2, 3))] {
        echo(a + b)
    }
    for i,(x,y) in [(4, 5)] {
        echo(i + x + y)
    }
    p := (0, 1)
    r := match p {
        (0,y) if y>0 { \"up\" }
        ( x , _ ) { \"other {x}\" }
    }
    echo(r)
    o := Option.Some(value: (1, 2))
    match o {
        Some(value:(a,_)) {
            echo(a)
        }
        else {
            echo(0)
        }
    }
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
main {
    for (a, (b, _)) in [(1, (2, 3))] {
        echo(a + b)
    }
    for i, (x, y) in [(4, 5)] {
        echo(i + x + y)
    }
    p := (0, 1)
    r := match p {
        (0, y) if y > 0 { \"up\" }
        (x, _) { \"other {x}\" }
    }
    echo(r)
    o := Option.Some(value: (1, 2))
    match o {
        Some(value: (a, _)) {
            echo(a)
        }
        else {
            echo(0)
        }
    }
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert_run(&formatted, "3\n9\nup\n1\n");
}

#[test]
fn the_formatter_prints_colon_eq_and_field_patterns() {
    let src = "\
enum Shape {
    Dot(at: (int, int)),
    None
}

main {
    mut ( a,( b,_ ) ) := (1, (2, 3))
    a = a + b
    echo(a)
    s := Shape.Dot(at: (1, 2))
    match s {
        Dot(at:_) {
            echo(1)
        }
        None {
            echo(0)
        }
    }
    match (a, b) {
        (3,_) {
            echo(3)
        }
        _ {
            echo(0)
        }
    }
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
enum Shape {
    Dot(at: (int, int)),
    None
}

main {
    mut (a, (b, _)) := (1, (2, 3))
    a = a + b
    echo(a)
    s := Shape.Dot(at: (1, 2))
    match s {
        Dot(at: _) {
            echo(1)
        }
        None {
            echo(0)
        }
    }
    match (a, b) {
        (3, _) {
            echo(3)
        }
        _ {
            echo(0)
        }
    }
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert_run(&formatted, "3\n1\n3\n");
}

// ---------------------------------------------------------------- constants

#[test]
fn tuple_patterns_take_apart_constants_which_stay_whole() {
    assert_run(
        "\
const ORIGIN := (0, 0)
const STOCK := [(\"apples\", (3, 50)), (\"pears\", (0, 75))]

place(p: (int, int)) -> string {
    return match p {
        (0, 0) { \"origin\" }
        (x, _) { \"x {x}\" }
    }
}

main {
    match ORIGIN {
        (0, y) {
            echo(\"y {y}\")
        }
        _ {
            echo(\"elsewhere\")
        }
    }
    echo(place(ORIGIN))
    for (fruit, (count, _)) in STOCK {
        echo(\"{count} {fruit}\")
    }
    for i, (fruit, _) in &STOCK {
        echo(\"{i} {fruit}\")
    }
    (x, y) := ORIGIN
    echo(x + y)
    (name, (_, cents)) := STOCK[1]
    echo(\"{name} {cents}\")
    match STOCK[0] {
        (\"apples\", (n, _)) {
            echo(\"apples {n}\")
        }
        _ {
            echo(\"no apples\")
        }
    }
    echo(STOCK)
}
",
        "y 0\norigin\n3 apples\n0 pears\n0 apples\n1 pears\n0\npears 75\napples 3\n[(\"apples\", (3, 50)), (\"pears\", (0, 75))]\n",
    );
}

#[test]
fn a_name_in_a_pattern_binds_even_when_a_constant_has_that_name() {
    // Patterns compare only against literals; a constant's name there is a
    // new binding that shadows the constant inside the arm or loop.
    assert_run(
        "\
const LIMIT := 3

main {
    match (5, 1) {
        (LIMIT, n) {
            echo(LIMIT + n)
        }
    }
    for (LIMIT, _) in [(7, 0)] {
        echo(LIMIT)
    }
    echo(LIMIT)
}
",
        "6\n7\n3\n",
    );
    assert_static(
        "const LIMIT := 3\n\nmain {\n    (LIMIT, n) := (1, 2)\n    LIMIT = 4\n    echo(n)\n}\n",
        "SFR-E0012",
    );
}

// ---------------------------------------------------------------- reading the subject

#[test]
fn a_tuple_written_as_the_subject_reads_its_parts() {
    // `match` reads its subject, so `match (s, xs)` leaves `s` and `xs`
    // usable, and a loop borrow may be one of the parts.
    assert_run(
        "\
take(s: string) -> int {
    return len(s)
}

main {
    s := \"abc\"
    xs := [1, 2]
    match (s, xs) {
        (t, _) if len(t) > 5 {
            echo(\"long\")
        }
        (t, ys) {
            echo(take(t))
            echo(ys)
        }
    }
    echo(s)
    echo(xs)
    words := [\"go\", \"stop\"]
    for w in &words {
        label := match (w, len(w)) {
            (\"go\", _) { \"green\" }
            (other, n) { \"{other}/{n}\" }
        }
        echo(label)
    }
    echo(words)
    n := match ((s, 1), true) {
        ((\"abc\", k), true) { k }
        _ { 0 }
    }
    echo(n)
    echo(s)
}
",
        "3\n[1, 2]\nabc\n[1, 2]\ngreen\nstop/4\n[\"go\", \"stop\"]\n1\nabc\n",
    );
    // Only a tuple written in place is read part by part: a call in it
    // still moves its arguments, and binding the tuple first moves `s`.
    assert_static(
        &main_of(
            "s := [\"a\"]\nt := (s, 1)\nmatch t {\n    (x, _) {\n        echo(x)\n    }\n}\necho(s)",
        ),
        "SFR-E0028",
    );
    assert_static(
        "\
take(s: [string]) -> [string] {
    return s
}

main {
    s := [\"a\"]
    match (take(s), 1) {
        (x, _) {
            echo(x)
        }
    }
    echo(s)
}
",
        "SFR-E0028",
    );
}

// ---------------------------------------------------------------- borrowed sources

#[test]
fn taking_apart_a_borrow_moves_out_of_it() {
    // As for `x := p`: copy with `clone`. A `for` loop over a borrow
    // borrows it since v0.72, with or without `&`, and binds copies.
    assert_static(
        "pair(p: &(int, string)) -> int {\n    (n, _) := p\n    return n\n}\n\nmain {\n    t := (1, \"a\")\n    echo(pair(&t))\n}\n",
        "SFR-E0034",
    );
    assert_run(
        "add(ps: &[(int, int)]) -> int {\n    mut total := 0\n    for (a, b) in ps {\n        total = total + a + b\n    }\n    return total\n}\n\nmain {\n    ps := [(1, 2)]\n    echo(add(&ps))\n    echo(ps)\n}\n",
        "3\n[(1, 2)]\n",
    );
    // An owned array of tuples is still moved by its loop.
    assert_static(
        "main {\n    ps := [(1, 2)]\n    for (a, b) in ps {\n        echo(a + b)\n    }\n    echo(ps)\n}\n",
        "SFR-E0028",
    );
    assert_run(
        "\
pair(p: &(int, string)) -> int {
    (n, _) := clone(p)
    return n
}

add(ps: &[(int, int)]) -> int {
    mut total := 0
    for (a, b) in &ps {
        total = total + a + b
    }
    return total
}

main {
    t := (1, \"a\")
    ps := [(1, 2), (3, 4)]
    echo(pair(&t) + add(&ps))
}
",
        "11\n",
    );
}

// ---------------------------------------------------------------- `_` outside patterns

#[test]
fn an_underscore_outside_a_pattern_is_an_ordinary_name() {
    assert_run(
        &main_of("_ := 5\necho(_)\nfor _ in 0..2 {\n    echo(_)\n}"),
        "5\n0\n1\n",
    );
}

// ---------------------------------------------------------------- parse errors

#[test]
fn a_bad_element_in_a_tuple_pattern_is_one_syntax_error() {
    let one = |src: &str| {
        let report = check_source("test.sfr", src);
        let ids: Vec<&str> = report.diagnostics.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, ["SFR-E0005"], "{}", render_human(&report.diagnostics));
        let executed = run_source("test.sfr", src);
        assert!(!executed.ok);
    };
    one(&main_of(
        "p := (1, [2])\nmatch p {\n    (n, [2]) {\n        echo(n)\n    }\n    else {\n        echo(0)\n    }\n}",
    ));
    one(&main_of("for (a, [b]) in [(1, [2])] {\n    echo(a)\n}"));
    one(&main_of("(a, b c) := (1, 2)\necho(a)"));
    one(&main_of("for (a) in [1] {\n    echo(a)\n}"));
}

// ---------------------------------------------------------------- nesting limit

#[test]
fn deep_patterns_are_rejected_not_crashed() {
    use sarfarc::MAX_NESTING;
    let too_deep = |src: &str| {
        let report = check_source("deep.sfr", src);
        assert!(
            report.diagnostics.iter().any(|d| d.id == "SFR-E0046"),
            "expected SFR-E0046, got {}",
            render_human(&report.diagnostics)
        );
        assert!(!run_source("deep.sfr", src).ok);
    };
    let n = 100_000;
    let tuple = format!("{}a{}", "(a, ".repeat(n), ")".repeat(n));
    too_deep(&main_of(&format!("{tuple} := 1")));
    too_deep(&main_of(&format!("for {tuple} in [1] {{\n}}")));
    too_deep(&main_of(&format!("match 1 {{\n    {tuple} {{\n    }}\n}}")));
    let fields = format!("{}a{}", "Some(value: ".repeat(n), ")".repeat(n));
    too_deep(&main_of(&format!(
        "match 1 {{\n    {fields} {{\n    }}\n}}"
    )));

    // Under the limit, a deep pattern takes apart a value as deep.
    let n = MAX_NESTING as usize / 2;
    let pattern = format!("{}x{}", "(_, ".repeat(n), ")".repeat(n));
    let value = format!("{}7{}", "(0, ".repeat(n), ")".repeat(n));
    assert_run(
        &main_of(&format!(
            "{pattern} := {value}\necho(x)\nmatch {value} {{\n    {pattern} if x > 9 {{\n        echo(0)\n    }}\n    {pattern} {{\n        echo(x + 1)\n    }}\n}}"
        )),
        "7\n8\n",
    );
}
