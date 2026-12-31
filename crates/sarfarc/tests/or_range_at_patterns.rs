//! v0.42: or-patterns (`1 | 2`, `None | Some(value: 0)`), range patterns on
//! ints (`1..=9`, `0..10`, `..0`, `..=0`, `10..`), and `name @ pattern`
//! bindings, at the top of an arm, inside fields, and inside the tuple
//! patterns of v0.37.

use sarfarc::{check_source, format_source, render_human, run_source, Diagnostic};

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

fn assert_clean(src: &str) {
    let report = check_source("test.sfr", src);
    assert!(
        report.ok,
        "expected no diagnostics, got\n{}",
        render_human(&report.diagnostics)
    );
}

/// A `main` around an `int` match on `n` with the given arms.
fn int_match(arms: &str) -> String {
    format!(
        "\
main {{
    n := 5
    match n {{
{arms}
    }}
}}
"
    )
}

const SHAPES: &str = "\
enum Shape {
    Circle(r: int),
    Square(side: int),
    Label(text: string),
    Empty
}
";

// ---------------------------------------------------------------- or-patterns

#[test]
fn or_patterns_of_ints_strings_and_bools() {
    assert_run(
        "\
kind(n: int) -> string {
    return match n {
        0 { \"zero\" }
        1 | 2 | 3 { \"small\" }
        -1 | -2 { \"minus\" }
        else { \"other\" }
    }
}

answer(word: string) -> string {
    return match word {
        \"y\" | \"yes\" | \"ok\" { \"agreed\" }
        \"n\" | \"no\" { \"refused\" }
        else { \"unclear\" }
    }
}

main {
    for n in [0, 2, 3, -2, 7] {
        echo(kind(n))
    }
    echo(answer(\"ok\"))
    echo(answer(\"no\"))
    echo(answer(\"maybe\"))
    flag := true
    match flag {
        true | false {
            echo(\"a bool\")
        }
    }
}
",
        "zero\nsmall\nsmall\nminus\nother\nagreed\nrefused\nunclear\na bool\n",
    );
}

#[test]
fn or_patterns_of_variants_share_an_arm() {
    let src = format!(
        "{SHAPES}
name(s: &Shape) -> string {{
    return match s {{
        Circle | Square {{ \"round or square\" }}
        Label(text: \"\") | Empty {{ \"blank\" }}
        Label(text) {{ \"label {{text}}\" }}
    }}
}}

main {{
    for s in [Shape.Circle(r: 1), Shape.Square(side: 2), Shape.Label(text: \"\"), Shape.Label(text: \"hi\"), Shape.Empty] {{
        echo(name(&s))
    }}
}}
"
    );
    assert_run(
        &src,
        "round or square\nround or square\nblank\nlabel hi\nblank\n",
    );
}

#[test]
fn alternatives_bind_the_same_names() {
    let src = format!(
        "{SHAPES}
size(s: Shape) -> int {{
    return match s {{
        Circle(r: n) | Square(side: n) {{ n }}
        Label(text) {{ len(text) }}
        Empty {{ 0 }}
    }}
}}

main {{
    echo(size(Shape.Circle(r: 4)))
    echo(size(Shape.Square(side: 6)))
    echo(size(Shape.Label(text: \"abc\")))
}}
"
    );
    assert_run(&src, "4\n6\n3\n");
}

#[test]
fn the_first_alternative_that_matches_binds() {
    assert_run(
        "\
enum Two {
    Of(a: int, b: int)
}

main {
    for p in [Two.Of(a: 0, b: 5), Two.Of(a: 7, b: 0), Two.Of(a: 0, b: 0), Two.Of(a: 1, b: 2), Two.Of(a: 3, b: 1), Two.Of(a: 4, b: 6)] {
        match p {
            Of(a: x, b: 0) | Of(a: 0, b: x) {
                echo(\"one side is zero, the other is {x}\")
            }
            Of(a: 1, b: y) | Of(b: 1, a: y) {
                echo(\"one side is one, the other is {y}\")
            }
            Of(a: x, b: y) {
                echo(\"{x} and {y}\")
            }
        }
    }
}
",
        "one side is zero, the other is 5\none side is zero, the other is 7\none side is zero, the other is 0\none side is one, the other is 2\none side is one, the other is 3\n4 and 6\n",
    );
}

#[test]
fn or_patterns_nest_inside_fields() {
    let src = format!(
        "{SHAPES}
describe(o: Option[Shape]) -> string {{
    return match o {{
        Some(value: Circle(r: 0) | Square(side: 0)) {{ \"a point\" }}
        Some(value: Circle(r: n) | Square(side: n)) {{ \"size {{n}}\" }}
        Some(value: Label(text)) {{ \"label {{text}}\" }}
        Some(value: Empty) | None {{ \"nothing to measure\" }}
    }}
}}

code(o: Option[Option[int]]) -> int {{
    return match o {{
        None | Some(value: None) {{ 0 }}
        Some(value: Some(value: 1 | 2 | 3)) {{ 1 }}
        Some(value: Some(value: n)) {{ n }}
    }}
}}

main {{
    echo(describe(Option.Some(value: Shape.Square(side: 0))))
    echo(describe(Option.Some(value: Shape.Circle(r: 3))))
    echo(describe(Option.Some(value: Shape.Label(text: \"x\"))))
    echo(describe(Option.Some(value: Shape.Empty)))
    echo(describe(Option.None))
    echo(code(Option.None))
    echo(code(Option.Some(value: Option.None)))
    echo(code(Option.Some(value: Option.Some(value: 2))))
    echo(code(Option.Some(value: Option.Some(value: 9))))
}}
"
    );
    assert_run(
        &src,
        "a point\nsize 3\nlabel x\nnothing to measure\nnothing to measure\n0\n0\n1\n9\n",
    );
}

#[test]
fn a_guard_applies_to_the_whole_or_pattern_and_sees_its_bindings() {
    let src = format!(
        "{SHAPES}
grade(s: &Shape) -> string {{
    return match s {{
        Circle(r: n) | Square(side: n) if n > 10 {{ \"big {{n}}\" }}
        Circle(r: n) | Square(side: n) {{ \"small {{n}}\" }}
        else {{ \"other\" }}
    }}
}}

main {{
    for s in [Shape.Circle(r: 20), Shape.Square(side: 3), Shape.Square(side: 11), Shape.Empty] {{
        echo(grade(&s))
    }}
    n := 4
    match n {{
        1 | 2 | 3 if false {{
            echo(\"never\")
        }}
        4 | 5 if n % 2 == 0 {{
            echo(\"four\")
        }}
        else {{
            echo(\"else\")
        }}
    }}
}}
"
    );
    assert_run(&src, "big 20\nsmall 3\nbig 11\nother\nfour\n");
}

// ---------------------------------------------------------------- ranges

#[test]
fn range_patterns_match_ints() {
    assert_run(
        "\
bucket(n: int) -> string {
    return match n {
        ..0 { \"negative\" }
        0 { \"zero\" }
        1..=9 { \"digit\" }
        10..100 { \"two digits\" }
        100.. { \"large\" }
        // Ranges never make a `match` on an `int` exhaustive.
        else { \"unreachable\" }
    }
}

main {
    for n in [-5, 0, 1, 9, 10, 99, 100, 12345] {
        echo(bucket(n))
    }
}
",
        "negative\nzero\ndigit\ndigit\ntwo digits\ntwo digits\nlarge\nlarge\n",
    );
}

#[test]
fn an_inclusive_open_start_and_an_exclusive_end() {
    assert_run(
        "\
sgnf(n: int) -> string {
    return match n {
        ..=-1 { \"minus\" }
        0..1 { \"zero\" }
        else { \"plus\" }
    }
}

main {
    echo(sgnf(-1))
    echo(sgnf(0))
    echo(sgnf(1))
}
",
        "minus\nzero\nplus\n",
    );
}

#[test]
fn range_patterns_reach_the_ends_of_int() {
    assert_run(
        "\
edge(n: int) -> string {
    return match n {
        ..=-9223372036854775808 { \"min\" }
        9223372036854775807.. { \"max\" }
        -9223372036854775807..=-1 { \"negative\" }
        0..9223372036854775807 { \"not negative\" }
        else { \"unreachable\" }
    }
}

main {
    echo(edge(-9223372036854775807 - 1))
    echo(edge(9223372036854775807))
    echo(edge(-3))
    echo(edge(3))
}
",
        "min\nmax\nnegative\nnot negative\n",
    );
}

#[test]
fn ranges_and_or_patterns_mix() {
    assert_run(
        "\
kind(n: int) -> string {
    return match n {
        ..0 | 100.. { \"out of range\" }
        7 | 70..80 { \"lucky\" }
        else { \"plain\" }
    }
}

main {
    for n in [-1, 100, 7, 75, 8] {
        echo(kind(n))
    }
}
",
        "out of range\nout of range\nlucky\nlucky\nplain\n",
    );
}

#[test]
fn range_patterns_inside_fields() {
    assert_run(
        "\
struct Reading {
    celsius: int,
    place: string
}

describe(r: &Option[Reading]) -> string {
    return match r {
        Some(value: Reading(celsius: ..0, place)) { \"{place} freezes\" }
        Some(value: Reading(celsius: 0..=25, place: \"home\")) { \"home is mild\" }
        Some(value: Reading(celsius: 26.., place)) { \"{place} is hot\" }
        Some(value: Reading(place)) { \"{place} is mild\" }
        None { \"no reading\" }
    }
}

main {
    for r in [Reading(celsius: -4, place: \"Oslo\"), Reading(celsius: 20, place: \"home\"), Reading(celsius: 31, place: \"Rome\"), Reading(celsius: 12, place: \"Paris\")] {
        reading := Option.Some(value: r)
        echo(describe(&reading))
    }
    nothing: Option[Reading] := Option.None
    echo(describe(&nothing))
    o := Option.Some(value: 42)
    match o {
        Some(value: 1..=9) {
            echo(\"one digit\")
        }
        Some(value: 10..=99) {
            echo(\"two digits\")
        }
        Some(value) {
            echo(\"many digits\")
        }
        None {
            echo(\"none\")
        }
    }
}
",
        "Oslo freezes\nhome is mild\nRome is hot\nParis is mild\nno reading\ntwo digits\n",
    );
}

#[test]
fn an_open_range_may_start_an_arm_block_inside_parentheses() {
    assert_run(
        "\
main {
    n := 50
    echo(match n {
        10.. {
            big := \"big\"
            big
        }
        else {
            \"small\"
        }
    })
}
",
        "big\n",
    );
}

// ---------------------------------------------------------------- @ bindings

#[test]
fn at_binds_the_whole_value() {
    assert_run(
        "\
describe(n: int) -> string {
    return match n {
        d @ 0..=9 { \"digit {d}\" }
        m @ 10 | 20 | 30 { \"round {m}\" }
        neg @ ..0 if neg % 2 == 0 { \"even negative {neg}\" }
        other @ x { \"{other} and {x}\" }
    }
}

main {
    for n in [3, 20, -4, -3, 55] {
        echo(describe(n))
    }
}
",
        "digit 3\nround 20\neven negative -4\n-3 and -3\n55 and 55\n",
    );
}

#[test]
fn at_binds_a_whole_variant_and_its_fields() {
    let src = format!(
        "{SHAPES}
main {{
    shapes := [Shape.Circle(r: 2), Shape.Label(text: \"x\"), Shape.Empty]
    for s in &shapes {{
        match s {{
            whole @ Circle(r) {{
                echo(\"{{whole}} has radius {{r}}\")
            }}
            whole @ Label | Empty {{
                echo(\"no size: {{whole}}\")
            }}
            else {{
                echo(\"other\")
            }}
        }}
    }}
    o := Option.Some(value: 5)
    match o {{
        whole @ Some(value: x) {{
            echo(whole)
            echo(x)
        }}
        None {{
            echo(\"none\")
        }}
    }}
}}
"
    );
    assert_run(
        &src,
        "Shape.Circle(r: 2) has radius 2\nno size: Shape.Label(text: \"x\")\nno size: Shape.Empty\nOption.Some(value: 5)\n5\n",
    );
}

#[test]
fn at_inside_a_field() {
    assert_run(
        "\
main {
    values := [Option.Some(value: Option.Some(value: 0)), Option.Some(value: Option.Some(value: 7)), Option.Some(value: Option.None), Option.None]
    for o in values {
        match o {
            Some(value: inner @ Some(value: 0)) {
                echo(\"zero inside {inner}\")
            }
            Some(value: Some(value: n @ 1..=9)) {
                echo(\"digit {n}\")
            }
            Some(value: inner @ None) {
                echo(\"empty inside: {inner}\")
            }
            None {
                echo(\"none\")
            }
            else {
                echo(\"other\")
            }
        }
    }
}
",
        "zero inside Option.Some(value: 0)\ndigit 7\nempty inside: Option.None\nnone\n",
    );
}

#[test]
fn match_values_take_the_new_patterns() {
    assert_run(
        "\
main {
    n := 15
    word := match n {
        1 | 2 { \"few\" }
        x @ 3..=20 if x % 5 == 0 { \"a multiple of five up to 20\" }
        else { \"many\" }
    }
    echo(word)
}
",
        "a multiple of five up to 20\n",
    );
}

// ---------------------------------------------------------------- ownership

#[test]
fn whole_and_part_bindings_are_separate_copies() {
    assert_run(
        "\
take(s: string) -> int {
    return len(s)
}

take_all(o: Option[string]) -> int {
    return match o {
        Some(value) { len(value) + 100 }
        None { 0 }
    }
}

main {
    o := Option.Some(value: \"word\")
    match o {
        whole @ Some(value: s) {
            echo(take_all(whole))
            echo(take(s))
        }
        None {
            echo(0)
        }
    }
    echo(o)
}
",
        "104\n4\nOption.Some(value: \"word\")\n",
    );
}

#[test]
fn an_at_binding_on_a_borrowed_subject_is_an_owned_copy() {
    let src = format!(
        "{SHAPES}
keep(s: Shape) -> Shape {{
    return s
}}

main {{
    shapes := [Shape.Label(text: \"a\"), Shape.Empty]
    for s in &shapes {{
        match s {{
            whole @ Label(text) {{
                kept := keep(whole)
                echo(kept)
                echo(text)
            }}
            else {{
                echo(\"other\")
            }}
        }}
    }}
    echo(len(shapes))
}}
"
    );
    assert_run(&src, "Shape.Label(text: \"a\")\na\nother\n2\n");
}

#[test]
fn moving_an_at_binding_twice_is_sfr_e0028() {
    assert_static(
        "\
take(o: Option[string]) -> int {
    return len([o])
}

main {
    o := Option.Some(value: \"word\")
    match o {
        whole @ Some(value: s) {
            echo(take(whole))
            echo(take(whole))
        }
        None {
            echo(0)
        }
    }
}
",
        "SFR-E0028",
    );
}

#[test]
fn an_or_pattern_binding_moves_like_any_binding() {
    assert_static(
        "\
enum Msg {
    Info(text: [string]),
    Warn(text: [string])
}

take(s: [string]) -> int {
    return len([s][0])
}

main {
    m := Msg.Info(text: [\"hi\"])
    match m {
        Info(text) | Warn(text) {
            echo(take(text))
            echo(text)
        }
    }
}
",
        "SFR-E0028",
    );
}

#[test]
fn moving_an_at_binding_in_a_guard_is_sfr_e0034() {
    assert_static(
        "\
take(o: Option[string]) -> bool {
    return true
}

main {
    o := Option.Some(value: \"word\")
    match o {
        whole @ Some(value) if take(whole) {
            echo(value)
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

// ---------------------------------------------------------------- binding rules

#[test]
fn alternatives_that_bind_different_names_are_sfr_e0065() {
    let d = assert_static(
        "\
main {
    o := Option.Some(value: 1)
    match o {
        Some(value: x) | None {
            echo(x)
        }
    }
}
",
        "SFR-E0065",
    );
    assert!(d.message.contains("`x`"), "{}", d.message);
    assert_eq!(d.span.start.line, 4);
    assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0065");
    assert_static(
        &int_match("        1 | n {\n            echo(n)\n        }"),
        "SFR-E0065",
    );
    assert_static(
        &int_match("        a | b {\n            echo(1)\n        }"),
        "SFR-E0065",
    );
    // Nested, too.
    assert_static(
        "\
main {
    o := Option.Some(value: Option.Some(value: 1))
    match o {
        Some(value: Some(value: n) | None) {
            echo(1)
        }
        None {
            echo(0)
        }
    }
}
",
        "SFR-E0065",
    );
}

#[test]
fn alternatives_that_bind_a_name_at_different_types_are_sfr_e0065() {
    let src = format!(
        "{SHAPES}
main {{
    s := Shape.Circle(r: 1)
    match s {{
        Circle(r: x) | Label(text: x) {{
            echo(x)
        }}
        else {{
            echo(0)
        }}
    }}
}}
"
    );
    let d = assert_static(&src, "SFR-E0065");
    assert_eq!(d.expected_type.as_deref(), Some("int"));
    assert_eq!(d.actual_type.as_deref(), Some("string"));
}

#[test]
fn a_name_bound_twice_in_one_alternative_is_sfr_e0007() {
    assert_static(
        "\
main {
    o := Option.Some(value: 1)
    match o {
        x @ Some(value: x) {
            echo(x)
        }
        None {
            echo(0)
        }
    }
}
",
        "SFR-E0007",
    );
    assert_static(
        "\
enum Two {
    Of(a: int, b: int)
}

main {
    p := Two.Of(a: 1, b: 2)
    match p {
        Of(a: 0, b: y) | Of(a: y, b: y) {
            echo(y)
        }
        else {
            echo(0)
        }
    }
}
",
        "SFR-E0007",
    );
}

#[test]
fn a_literal_alternative_of_another_type_is_sfr_e0008() {
    assert_static(
        &int_match("        1 | \"two\" {\n            echo(1)\n        }\n        else {\n            echo(0)\n        }"),
        "SFR-E0008",
    );
}

#[test]
fn values_in_an_or_pattern_on_an_enum_are_sfr_e0043() {
    assert_static(
        "\
main {
    o := Option.Some(value: 1)
    match o {
        None | 0 {
            echo(0)
        }
        else {
            echo(1)
        }
    }
}
",
        "SFR-E0043",
    );
}

// ---------------------------------------------------------------- range rules

#[test]
fn an_empty_range_is_sfr_e0043() {
    for range in ["5..=1", "5..5", "3..1", "..-9223372036854775808"] {
        let d = assert_static(
            &int_match(&format!(
                "        {range} {{\n            echo(1)\n        }}\n        else {{\n            echo(0)\n        }}"
            )),
            "SFR-E0043",
        );
        assert!(d.message.contains("matches no value"), "{}", d.message);
    }
    // One value is not empty.
    assert_run(
        &int_match("        5..=5 {\n            echo(\"five\")\n        }\n        else {\n            echo(0)\n        }"),
        "five\n",
    );
}

#[test]
fn ranges_match_only_ints() {
    // On a `string` or `bool` subject.
    assert_static(
        "\
main {
    w := \"m\"
    match w {
        \"a\"..=\"z\" {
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
    assert_static(
        "\
main {
    b := true
    match b {
        0..=1 {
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
    // A bound that is not an `int`.
    assert_static(
        &int_match("        1..=\"z\" {\n            echo(1)\n        }\n        else {\n            echo(0)\n        }"),
        "SFR-E0043",
    );
    assert_static(
        &int_match("        1.5..=2.5 {\n            echo(1)\n        }\n        else {\n            echo(0)\n        }"),
        "SFR-E0043",
    );
    // A field that is not an `int`.
    assert_static(
        "\
main {
    o := Option.Some(value: \"x\")
    match o {
        Some(value: 1..=3) {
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
    // On an enum.
    assert_static(
        "\
main {
    o := Option.Some(value: 1)
    match o {
        1..=3 {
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

// ---------------------------------------------------------------- syntax

#[test]
fn a_range_bound_is_an_int_literal_not_a_constant() {
    let src = |range: &str| {
        format!(
            "const LIMIT := 9\n\n{}",
            int_match(&format!(
                "        {range} {{\n            echo(1)\n        }}\n        else {{\n            echo(0)\n        }}"
            ))
        )
    };
    assert_static(&src("LIMIT..=9"), "SFR-E0005");
    assert_static(&src("1..=LIMIT"), "SFR-E0005");
    assert_static(&src("1..LIMIT"), "SFR-E0043");
    assert_static(&src("1..=1 + 1"), "SFR-E0043");
}

#[test]
fn a_double_bar_between_alternatives_is_a_syntax_error() {
    let d = assert_static(
        &int_match("        1 || 2 {\n            echo(1)\n        }\n        else {\n            echo(0)\n        }"),
        "SFR-E0005",
    );
    assert!(
        d.suggested_fix.as_deref().unwrap_or("").contains("`|`"),
        "{:?}",
        d.suggested_fix
    );
}

#[test]
fn at_takes_one_name_before_it() {
    assert_static(
        &int_match("        1 @ 2 {\n            echo(1)\n        }\n        else {\n            echo(0)\n        }"),
        "SFR-E0005",
    );
    assert_static(
        &int_match("        a @ b @ 1 {\n            echo(1)\n        }\n        else {\n            echo(0)\n        }"),
        "SFR-E0005",
    );
    assert_static(
        &int_match("        1 | a @ 2 {\n            echo(1)\n        }\n        else {\n            echo(0)\n        }"),
        "SFR-E0005",
    );
}

#[test]
fn bar_and_at_are_not_operators() {
    assert_static("main {\n    echo(1 | 2)\n}\n", "SFR-E0005");
    assert_static("main {\n    x := 1\n    y := x @ 2\n}\n", "SFR-E0005");
}

// ---------------------------------------------------------------- exhaustiveness

#[test]
fn or_patterns_count_every_alternative_toward_exhaustiveness() {
    assert_clean(
        "\
main {
    o := Option.Some(value: 1)
    match o {
        None | Some(value: 0) {
            echo(0)
        }
        Some(value: n) {
            echo(n)
        }
    }
    r: Option[bool] := Option.Some(value: true)
    match r {
        Some(value: true | false) | None {
            echo(1)
        }
    }
    b := false
    match b {
        true | false {
            echo(2)
        }
    }
}
",
    );
    let src = format!(
        "{SHAPES}
main {{
    s := Shape.Empty
    match s {{
        Circle | Square {{
            echo(1)
        }}
        Label | Empty {{
            echo(2)
        }}
    }}
}}
"
    );
    assert_clean(&src);
}

#[test]
fn an_or_pattern_that_misses_a_variant_is_sfr_e0044() {
    let src = format!(
        "{SHAPES}
main {{
    s := Shape.Empty
    match s {{
        Circle | Square | Label {{
            echo(1)
        }}
    }}
}}
"
    );
    let d = assert_static(&src, "SFR-E0044");
    assert_eq!(d.actual_type.as_deref(), Some("Empty"));
}

#[test]
fn a_guarded_or_pattern_covers_nothing() {
    assert_static(
        "\
main {
    b := false
    match b {
        true | false if b {
            echo(1)
        }
    }
}
",
        "SFR-E0044",
    );
}

#[test]
fn ranges_never_make_an_int_match_exhaustive() {
    // Together these span every `int`, but only `else` or a name arm without
    // a guard makes a `match` on an `int` exhaustive.
    let d = assert_static(
        &int_match("        ..0 | 0 | 1.. {\n            echo(1)\n        }"),
        "SFR-E0044",
    );
    assert!(d.message.contains("`int`"), "{}", d.message);
    assert_clean(&int_match(
        "        ..0 | 0 {\n            echo(1)\n        }\n        else {\n            echo(2)\n        }",
    ));
    assert_clean(&int_match(
        "        ..0 | 0 {\n            echo(1)\n        }\n        n @ 1.. {\n            echo(n)\n        }\n        m {\n            echo(m)\n        }",
    ));
}

#[test]
fn a_value_an_earlier_pattern_matches_is_sfr_e0043() {
    let cases = [
        // The same literal twice in one or-pattern.
        "        1 | 1 {\n            echo(1)\n        }",
        // A literal inside an earlier range.
        "        1..=9 {\n            echo(1)\n        }\n        5 {\n            echo(5)\n        }",
        // A range inside an earlier range.
        "        1..=5 {\n            echo(1)\n        }\n        3..=4 {\n            echo(3)\n        }",
        // A range inside earlier ranges and literals together.
        "        1..=5 | 6 {\n            echo(1)\n        }\n        7..=9 {\n            echo(7)\n        }\n        2..=8 {\n            echo(2)\n        }",
        // A range inside two earlier ranges of one or-pattern.
        "        1..=5 | 6..=9 {\n            echo(1)\n        }\n        2..=8 {\n            echo(2)\n        }",
        // An open range inside an earlier open range.
        "        ..0 {\n            echo(1)\n        }\n        ..=-5 {\n            echo(2)\n        }",
    ];
    for arms in cases {
        let src = int_match(&format!(
            "{arms}\n        else {{\n            echo(0)\n        }}"
        ));
        assert_static(&src, "SFR-E0043");
    }
    assert_static(
        "\
main {
    w := \"a\"
    match w {
        \"a\" | \"b\" | \"a\" {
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

#[test]
fn overlapping_and_guarded_ranges_are_fine() {
    // Overlap without full cover, and a range after a guarded one.
    assert_run(
        &int_match(
            "        1..=5 if n > 4 {\n            echo(\"guarded\")\n        }\n        1..=5 {\n            echo(\"first\")\n        }\n        3..=9 {\n            echo(\"second\")\n        }\n        else {\n            echo(\"else\")\n        }",
        ),
        "guarded\n",
    );
    // For a value two ranges share, the earlier arm wins.
    let src = int_match(
        "        1..=5 if n > 9 {\n            echo(\"guarded\")\n        }\n        1..=5 {\n            echo(\"first\")\n        }\n        3..=9 {\n            echo(\"second\")\n        }\n        else {\n            echo(\"else\")\n        }",
    );
    assert_run(&src, "first\n");
    assert_run(&src.replace("n := 5", "n := 7"), "second\n");
}

#[test]
fn a_variant_already_matched_in_full_is_sfr_e0043() {
    let src = format!(
        "{SHAPES}
main {{
    s := Shape.Empty
    match s {{
        Empty | Circle(r: 0) {{
            echo(1)
        }}
        Circle | Empty {{
            echo(2)
        }}
        else {{
            echo(3)
        }}
    }}
}}
"
    );
    assert_static(&src, "SFR-E0043");
    let twice = format!(
        "{SHAPES}
main {{
    s := Shape.Empty
    match s {{
        Circle | Circle(r: 1) {{
            echo(1)
        }}
        else {{
            echo(3)
        }}
    }}
}}
"
    );
    assert_static(&twice, "SFR-E0043");
}

#[test]
fn an_arm_after_a_catch_all_at_binding_never_runs() {
    assert_static(
        &int_match("        all @ n {\n            echo(all)\n        }\n        1 {\n            echo(1)\n        }"),
        "SFR-E0043",
    );
}

// ---------------------------------------------------------------- inside tuple patterns

#[test]
fn or_range_and_at_patterns_work_inside_tuple_patterns() {
    assert_run(
        "\
label(p: (int, string)) -> string {
    return match p {
        (n @ 1..=9, \"a\" | \"b\") { \"digit {n} with a or b\" }
        (0 | 10..=19, s) { \"zero or teen, {s}\" }
        (n, s @ \"c\") { \"{n} and {s}\" }
        _ { \"other\" }
    }
}

main {
    echo(label((5, \"a\")))
    echo(label((5, \"b\")))
    echo(label((5, \"z\")))
    echo(label((0, \"q\")))
    echo(label((15, \"r\")))
    echo(label((42, \"c\")))
}
",
        "digit 5 with a or b\ndigit 5 with a or b\nother\nzero or teen, q\nzero or teen, r\n42 and c\n",
    );
}

#[test]
fn or_patterns_of_tuples_cover_a_tuple_together() {
    let src = "\
either(p: (bool, bool)) -> string {
    return match p {
        (true, _) | (_, true) { \"some\" }
        (false, false) { \"none\" }
    }
}

main {
    echo(either((true, false)))
    echo(either((false, true)))
    echo(either((false, false)))
}
";
    assert_clean(src);
    assert_run(src, "some\nsome\nnone\n");
}

#[test]
fn an_or_pattern_of_tuples_that_misses_a_value_is_sfr_e0044() {
    let d = assert_static(
        "\
main {
    p := (true, false)
    match p {
        (true, _) | (_, true) { echo(\"some\") }
    }
}
",
        "SFR-E0044",
    );
    assert_eq!(d.actual_type.as_deref(), Some("(false, false)"));
}

#[test]
fn alternatives_inside_a_tuple_bind_the_same_names_and_the_first_match_binds() {
    assert_run(
        "\
other(p: (int, int)) -> int {
    return match p {
        (x, 0) | (0, x) { x }
        _ { -1 }
    }
}

main {
    echo(other((3, 0)))
    echo(other((0, 4)))
    echo(other((0, 0)))
    echo(other((1, 1)))
}
",
        "3\n4\n0\n-1\n",
    );
    assert_static(
        "\
main {
    p := (1, 2)
    match p {
        (x, 0) | (0, y) { echo(1) }
        _ { echo(2) }
    }
}
",
        "SFR-E0065",
    );
}

#[test]
fn ranges_inside_tuples_never_cover_every_int() {
    // The missing value is the smallest `int` from 0 up that no literal or
    // range takes, looking below 0 once every value from 0 up is taken.
    let d = assert_static(
        "\
main {
    p := (3, true)
    match p {
        (0..=9, _) { echo(\"a\") }
        (10.., _) { echo(\"b\") }
    }
}
",
        "SFR-E0044",
    );
    assert_eq!(d.actual_type.as_deref(), Some("(-1, _)"));
    let d = assert_static(
        "\
main {
    p := (3, true)
    match p {
        (..=-1 | 0..=9, true) { echo(\"a\") }
        (_, false) { echo(\"b\") }
    }
}
",
        "SFR-E0044",
    );
    assert_eq!(d.actual_type.as_deref(), Some("(10, true)"));
}

#[test]
fn or_patterns_inside_variants_inside_tuples_count_toward_exhaustiveness() {
    let arms = "\
        (_, Some(value: 1 | 2) | None) { echo(\"a\") }
        (_, Some(value: n @ 3..)) { echo(\"b {n}\") }";
    let missing = format!(
        "main {{\n    p := (3, Option.Some(value: 7))\n    match p {{\n{arms}\n    }}\n}}\n"
    );
    let d = assert_static(&missing, "SFR-E0044");
    assert_eq!(d.actual_type.as_deref(), Some("(_, Some(value: 0))"));
    // Literals and ranges never cover every `int`, even when together they
    // span all of them, so the missing value is then `_`.
    let spanned = format!(
        "main {{\n    p := (3, Option.Some(value: 7))\n    match p {{\n{arms}\n        (_, Some(value: ..=0)) {{ echo(\"c\") }}\n    }}\n}}\n"
    );
    let d = assert_static(&spanned, "SFR-E0044");
    assert_eq!(d.actual_type.as_deref(), Some("(_, Some(value: _))"));
    let complete = format!(
        "main {{\n    p := (3, Option.Some(value: 7))\n    match p {{\n{arms}\n        (_, Some(value: m)) {{ echo(\"c {{m}}\") }}\n    }}\n}}\n"
    );
    assert_clean(&complete);
    assert_run(&complete, "b 7\n");
}

#[test]
fn an_arm_after_an_or_pattern_with_a_catch_all_alternative_never_runs() {
    let d = assert_static(
        "\
main {
    p := (1, 2)
    match p {
        _ | (1, 2) { echo(\"a\") }
        (3, 4) { echo(\"b\") }
    }
}
",
        "SFR-E0043",
    );
    assert!(d.message.contains("never runs"), "{}", d.message);
    // Only a catch-all is reported on a tuple: a tuple alternative that
    // earlier arms already match is not.
    assert_clean(
        "\
main {
    p := (1, 2)
    match p {
        (1, 2) { echo(\"a\") }
        (1, 2) | (3, 4) { echo(\"b\") }
        _ { echo(\"c\") }
    }
}
",
    );
}

#[test]
fn tuples_and_single_values_do_not_mix_in_one_or_pattern() {
    let d = assert_static(
        "\
main {
    p := (1, 2)
    match p {
        (1, 2) | 3 { echo(\"a\") }
        _ { echo(\"b\") }
    }
}
",
        "SFR-E0043",
    );
    assert!(d
        .message
        .contains("takes tuple patterns, not single values"));
    let d = assert_static(
        &int_match(
            "        1 | (1, 2) {\n            echo(1)\n        }\n        else {\n        }",
        ),
        "SFR-E0043",
    );
    assert!(d.message.contains("takes values, not tuple patterns"));
}

#[test]
fn for_and_let_tuple_take_no_or_at_or_range_patterns() {
    // `for` and `:=` must match every value and own their parts, so they
    // keep to names, `_`, and tuple patterns.
    let or = assert_static(
        "\
main {
    t := (1, 2)
    (a | b, c) := t
}
",
        "SFR-E0043",
    );
    assert!(or.message.contains("no or-patterns"), "{}", or.message);
    // Even one that matches every value.
    assert_static(
        "\
main {
    for (_ | _, c) in [(1, 2)] {
        echo(c)
    }
}
",
        "SFR-E0043",
    );
    let at = assert_static(
        "\
main {
    for (x @ (y, z), w) in [((1, 2), 3)] {
        echo(w)
    }
}
",
        "SFR-E0043",
    );
    assert!(at.message.contains("no `@` bindings"), "{}", at.message);
    let range = assert_static(
        "\
main {
    t := (1, 2)
    (1..3, d) := t
}
",
        // SFR-E0043 until v0.66, which gave refutable patterns their own id.
        "SFR-E0092",
    );
    assert!(range.message.contains("must match every value"));
}

#[test]
fn parentheses_do_not_group_alternatives() {
    let report = check_source(
        "test.sfr",
        "\
main {
    p := (1, \"x\")
    match p {
        (n, t @ (\"x\" | \"y\")) { echo(n) }
        _ { echo(0) }
    }
}
",
    );
    let ids: Vec<&str> = report.diagnostics.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["SFR-E0005"]);
    assert!(report.diagnostics[0]
        .message
        .contains("a tuple pattern has at least two elements"));
}

#[test]
fn a_tuple_subject_is_read_and_its_at_bindings_are_copies() {
    assert_run(
        "\
take(s: string) -> string {
    return s
}

main {
    names := [\"ada\", \"bob\"]
    for n in &names {
        match (n, 1) {
            (who @ \"ada\" | \"bob\", k @ 0..=3) {
                echo(take(who))
                echo(k)
            }
            _ { echo(\"other\") }
        }
    }
    echo(names[0])
    name := \"cy\"
    match (name, 2) {
        whole @ (s, _) {
            echo(take(s))
            echo(whole)
        }
    }
    echo(name)
}
",
        "ada\n1\nbob\n1\nada\ncy\n(\"cy\", 2)\ncy\n",
    );
    // A string is copied (v0.68), so the binding that moves is a tuple.
    assert_static(
        "\
take(p: (string, int)) -> (string, int) {
    return p
}

main {
    name := \"ada\"
    match ((name, 1), 2) {
        (whole @ (\"ada\" | \"bob\", _), _) {
            echo(take(whole))
            echo(take(whole))
        }
        _ { echo(\"other\") }
    }
}
",
        "SFR-E0028",
    );
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_prints_or_range_and_at_patterns() {
    let src = "\
main {
    o := Option.Some(value: 7)
    x := match o {
        Some(value:1|2|3) { \"small\" }
        Some(value:n@4 ..= 9) if n>5 { \"digit {n}\" }
        whole@Some(value:10..) { \"big {whole}\" }
        Some(value:..=-1)|None { \"none or negative\" }
        Some(value:m@0..1) { \"zero {m}\" }
        else { \"other\" }
    }
    echo(x)
    k := 5
    match k {
        ..0|100.. {
            echo(\"out\")
        }
        d   @   0..10 {
            echo(d)
        }
        else {
            echo(\"in\")
        }
    }
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
main {
    o := Option.Some(value: 7)
    x := match o {
        Some(value: 1 | 2 | 3) { \"small\" }
        Some(value: n @ 4..=9) if n > 5 { \"digit {n}\" }
        whole @ Some(value: 10..) { \"big {whole}\" }
        Some(value: ..=-1) | None { \"none or negative\" }
        Some(value: m @ 0..1) { \"zero {m}\" }
        else { \"other\" }
    }
    echo(x)
    k := 5
    match k {
        ..0 | 100.. {
            echo(\"out\")
        }
        d @ 0..10 {
            echo(d)
        }
        else {
            echo(\"in\")
        }
    }
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert_run(&formatted, "digit 7\n5\n");
}

#[test]
fn the_formatter_prints_or_range_and_at_inside_tuple_patterns() {
    let src = "\
main {
    p := (5, Option.Some(value: Shape.Empty))
    match p {
        (n@1..=9,Some(value:Label()|Empty))|(n@0,None) { echo(n) }
        (_ , _) { echo(0) }
    }
}
";
    let formatted = format_source("test.sfr", &format!("{SHAPES}{src}")).unwrap();
    assert_eq!(
        formatted,
        format!(
            "{SHAPES}\
main {{
    p := (5, Option.Some(value: Shape.Empty))
    match p {{
        (n @ 1..=9, Some(value: Label() | Empty)) | (n @ 0, None) {{
            echo(n)
        }}
        (_, _) {{
            echo(0)
        }}
    }}
}}
"
        )
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert_run(&formatted, "5\n");
}

#[test]
fn a_nested_variant_with_no_fields_named_keeps_its_parentheses() {
    // Inside a field, `Label` alone would be a new binding; `Label()` is the
    // variant with any fields.
    let src = format!(
        "{SHAPES}
main {{
    o := Option.Some(value: Shape.Label(text: \"x\"))
    match o {{
        Some(value: Label() | Empty) {{
            echo(\"no size\")
        }}
        else {{
            echo(\"sized\")
        }}
    }}
}}
"
    );
    let formatted = format_source("test.sfr", &src).unwrap();
    assert_eq!(formatted, src);
    assert_run(&formatted, "no size\n");
}

#[test]
fn patterns_count_toward_the_nesting_limit() {
    let depth = 1100;
    let pattern = format!("{}0{}", "Some(value: ".repeat(depth), ")".repeat(depth));
    let src = format!(
        "main {{\n    o := Option.Some(value: 1)\n    match o {{\n        {pattern} {{\n            echo(1)\n        }}\n        else {{\n            echo(0)\n        }}\n    }}\n}}\n"
    );
    assert_static(&src, "SFR-E0046");
}

// ---------------------------------------------------------------- with v0.38 sets and v0.41 defaults

#[test]
fn or_range_and_at_patterns_take_apart_structs_built_with_defaults_and_a_base() {
    assert_run(
        "\
struct Window {
    title: string,
    size: (int, int) := (800, 600),
    count: int := 0
}

classify(w: &Window) -> string {
    return match (w.count, w.size) {
        (0, (800, _) | (_, 600)) { \"fresh default\" }
        (n @ 1..=9, whole @ (wide, _)) if wide > 1000 { \"few {n} wide {whole.0}\" }
        (..0, _) { \"negative\" }
        (n, _) { \"count {n}\" }
    }
}

main {
    w := Window(title: \"a\")
    big := Window(title: \"b\", size: (1920, 1080), count: 3, ..clone(w))
    neg := Window(count: -2, ..Window(title: \"n\"))
    many := Window(title: \"m\", count: 12)
    for x in [w, clone(big), neg, many] {
        echo(classify(&x))
    }
    match (big, 1) {
        (Window(count: 1..=5, size: s @ (1920, _)), 1) | (Window(count: 0, size: s), _) {
            echo(\"{s}\")
        }
        (_, _) { echo(\"none\") }
    }
}
",
        "fresh default\nfew 3 wide 1920\nnegative\ncount 12\n(1920, 1080)\n",
    );
}

#[test]
fn or_and_at_patterns_take_apart_tuples_that_hold_sets() {
    assert_run(
        "\
main {
    tags := {\"red\", \"blue\"}
    match (tags.len(), tags.has(\"red\")) {
        (1 | 2, true) { echo(\"small with red\") }
        (_, _) { echo(\"other\") }
    }
    pairs := [({1, 2}, 5), ({3}, 10), ({4, 5, 6}, 0)]
    for pair in pairs {
        match pair {
            all @ (set, 1..=5) | (set, 10..) { echo(\"{set.len()} of {all.1}\") }
            (set, _) { echo(\"{set} is left\") }
        }
    }
}
",
        "small with red\n2 of 5\n1 of 10\n{4, 5, 6} is left\n",
    );
    // A set literal is not a pattern, in an alternative or anywhere. The
    // parser skips it (v0.38) and reads the rest: one error.
    let src = "\
main {
    match ({1}, 1) {
        ({1}, 1) | (_, 2) { echo(1) }
        (_, _) { echo(2) }
    }
}
";
    assert_static(src, "SFR-E0005");
    assert_eq!(check_source("test.sfr", src).diagnostics.len(), 1);
}
