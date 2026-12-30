//! v0.22: `if` / `else` and `match` as expressions. Arms are blocks whose
//! last expression is the value; every arm has the same type.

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

// ---------- running ----------

#[test]
fn if_yields_a_value_in_every_position() {
    assert_run(
        "\
sgnf(n: int) -> int {
    return if n < 0 { -1 } else if n == 0 { 0 } else { 1 }
}

main {
    word := if sgnf(5) > 0 { \"pos\" } else { \"neg\" }
    echo(word)
    echo(sgnf(-3))
    echo(sgnf(0))
    echo(1 + if true { 10 } else { 20 })
    echo(if false { \"a\" } else { \"b\" })
}
",
        "pos\n-1\n0\n11\nb\n",
    );
}

#[test]
fn if_arms_can_hold_statements_before_the_value() {
    assert_run(
        "\
main {
    n := 7
    label := if n > 5 {
        doubled := n * 2
        \"big {doubled}\"
    } else {
        \"small\"
    }
    echo(label)
}
",
        "big 14\n",
    );
}

#[test]
fn recursion_through_an_if_expression() {
    assert_run(
        "\
fib(n: int) -> int {
    return if n < 2 { n } else { fib(n - 1) + fib(n - 2) }
}

main {
    echo(fib(10))
}
",
        "55\n",
    );
}

#[test]
fn if_expression_inside_a_loop() {
    assert_run(
        "\
main {
    mut total := 0
    for n in [1, 2, 3, 4, 5, 6] {
        total = total + if n % 2 == 0 { n } else { 0 }
    }
    echo(total)
}
",
        "12\n",
    );
}

#[test]
fn match_yields_a_value_for_every_variant() {
    assert_run(
        &with_shape(
            "\
area(s: Shape) -> int {
    return match s {
        Circle(r) { 3 * r * r }
        Rect(w, h) { w * h }
        Empty { 0 }
    }
}

main {
    echo(area(Shape.Circle(r: 2)))
    echo(area(Shape.Rect(w: 3, h: 4)))
    echo(area(Shape.Empty))
}
",
        ),
        "12\n12\n0\n",
    );
}

#[test]
fn match_arms_can_hold_statements_and_an_else() {
    assert_run(
        "\
describe(o: Option[int]) -> string {
    label := match o {
        Some(value) {
            doubled := value * 2
            \"got {doubled}\"
        }
        else { \"nothing\" }
    }
    return label
}

main {
    echo(describe(Option.Some(value: 4)))
    echo(describe(Option.None))
}
",
        "got 8\nnothing\n",
    );
}

#[test]
fn an_arm_may_end_in_another_if_or_match() {
    assert_run(
        "\
main {
    o := Option.Some(value: 9)
    size := match o {
        Some(value: v) { if v > 5 { \"big\" } else { \"small\" } }
        None { \"none\" }
    }
    echo(size)
    n := Option.Some(value: 2)
    kind := if true {
        match n {
            Some(value: v) { v + 1 }
            None { 0 }
        }
    } else {
        -1
    }
    echo(kind)
}
",
        "big\n3\n",
    );
}

#[test]
fn an_arm_may_return_from_the_function() {
    assert_run(
        "\
checked(o: Option[int]) -> int {
    v := match o {
        Some(value) { value }
        None { return -1 }
    }
    return v * 2
}

main {
    echo(checked(Option.Some(value: 21)))
    echo(checked(Option.None))
}
",
        "42\n-1\n",
    );
}

#[test]
fn methods_and_generics_work_with_expression_branches() {
    assert_run(
        "\
struct Counter {
    n: int
}

impl Counter {
    bump(self: &Counter, by: int) -> int {
        v := if by > 0 { self.n + by } else { return 0 }
        return v
    }
}

pick[T](flag: bool, a: T, b: T) -> T {
    return if flag { a } else { b }
}

main {
    c := Counter(n: 5)
    echo(c.bump(2))
    echo(c.bump(0))
    echo(pick(true, \"a\", \"b\"))
    echo(pick(false, 1, 2))
    echo(if c.bump(1) > 5 { c.bump(10) } else { -1 })
}
",
        "7\n0\na\n2\n15\n",
    );
}

#[test]
fn branches_with_statements_work_inside_parentheses_and_brackets() {
    // Newlines are whitespace inside `()` and `[]`, but a block opened
    // inside them separates its statements by newlines again.
    assert_run(
        "\
add(a: int, b: int) -> int {
    return a + b
}

main {
    o := Option.Some(value: 3)
    echo(add(match o {
        Some(value: v) {
            w := v * 2
            w + 1
        }
        None { 0 }
    }, if true {
        k := 5
        k
    } else {
        0
    }))
    echo([if true {
        a := 1
        a
    } else {
        0
    }, 2])
    echo((if true {
        b := 4
        b
    } else {
        0
    }) + 1)
}
",
        "12\n[1, 2]\n5\n",
    );
}

#[test]
fn a_map_literal_may_still_wrap_inside_a_call() {
    assert_run(
        "\
size(m: Map[string, int]) -> int {
    return m.len()
}

main {
    echo(size({
        \"a\": 1,
        \"b\": 2
    }))
    echo(size({\"x\":
        1}))
}
",
        "2\n1\n",
    );
}

#[test]
fn question_mark_works_inside_an_arm() {
    assert_run(
        "\
twice(s: string) -> Result[int, string] {
    n := if len(s) > 0 { parse_int(s)? } else { 0 }
    return Result.Ok(value: n * 2)
}

main {
    echo(twice(\"21\"))
    echo(twice(\"\"))
    echo(twice(\"x\"))
}
",
        "Result.Ok(value: 42)\nResult.Ok(value: 0)\nResult.Err(error: \"`x` is not an integer\")\n",
    );
}

#[test]
fn values_move_out_of_the_chosen_arm() {
    assert_run(
        "\
main {
    a := \"left\"
    b := \"right\"
    pick := if len(a) > 3 { a } else { b }
    echo(pick)
    words := match Option.Some(value: [\"x\", \"y\"]) {
        Some(value: list) { list }
        None { [\"none\"] }
    }
    echo(words)
}
",
        "left\n[\"x\", \"y\"]\n",
    );
}

#[test]
fn reading_an_arm_value_in_place_keeps_the_owner() {
    // `echo` and `len` only read, so the arm's value is a copy and `a`
    // stays usable.
    assert_run(
        "\
main {
    a := \"left\"
    echo(if true { a } else { \"x\" })
    echo(a)
}
",
        "left\nleft\n",
    );
}

#[test]
fn a_nested_match_picks_the_right_arm_at_run_time() {
    assert_run(
        &with_shape(
            "\
main {
    shapes := [Shape.Circle(r: 1), Shape.Empty, Shape.Rect(w: 2, h: 5)]
    mut out: [string] := []
    for s in shapes {
        text := match s {
            Circle(r) { \"circle {r}\" }
            Rect(w: width) { \"rect {width}\" }
            else { \"other\" }
        }
        push(&mut out, text)
    }
    echo(out)
}
",
        ),
        "[\"circle 1\", \"other\", \"rect 2\"]\n",
    );
}

// ---------- type errors ----------

#[test]
fn arms_must_have_the_same_type() {
    assert_static(
        "main {\n    x := if true { 1 } else { \"no\" }\n    echo(x)\n}\n",
        "SFR-E0008",
    );
    assert_static(
        "main {\n    x := match Option.Some(value: 1) {\n        Some(value: v) { v }\n        None { \"none\" }\n    }\n    echo(x)\n}\n",
        "SFR-E0008",
    );
}

#[test]
fn the_annotation_decides_the_arm_type() {
    assert_static(
        "main {\n    x: string := if true { 1 } else { 2 }\n    echo(x)\n}\n",
        "SFR-E0008",
    );
}

#[test]
fn an_if_expression_needs_a_bool_condition() {
    assert_static(
        "main {\n    x := if 1 { 1 } else { 2 }\n    echo(x)\n}\n",
        "SFR-E0026",
    );
}

#[test]
fn an_if_expression_needs_an_else() {
    let src = "main {\n    x := if true { 1 }\n    echo(x)\n}\n";
    assert_static(src, "SFR-E0052");
    let report = check_source("test.sfr", src);
    assert!(
        report.diagnostics[0].message.contains("else"),
        "{}",
        render_human(&report.diagnostics)
    );
}

#[test]
fn an_arm_without_a_value_is_an_error() {
    assert_static(
        "main {\n    x := if true { echo(1) } else { 2 }\n    echo(x)\n}\n",
        "SFR-E0052",
    );
    assert_static(
        "main {\n    x := if true { } else { 2 }\n    echo(x)\n}\n",
        "SFR-E0052",
    );
}

#[test]
fn a_match_expression_must_cover_every_variant() {
    assert_static(
        &with_shape(
            "main {\n    s := Shape.Empty\n    x := match s {\n        Circle(r) { r }\n        Empty { 0 }\n    }\n    echo(x)\n}\n",
        ),
        "SFR-E0044",
    );
}

#[test]
fn a_match_expression_checks_its_arms_like_the_statement() {
    assert_static(
        &with_shape(
            "main {\n    s := Shape.Empty\n    x := match s {\n        Hexagon { 1 }\n        else { 0 }\n    }\n    echo(x)\n}\n",
        ),
        "SFR-E0043",
    );
    assert_static(
        // `match 5` is fine since v0.27; a float subject is not.
        "main {\n    x := match 5.0 {\n        else { 0 }\n    }\n    echo(x)\n}\n",
        "SFR-E0043",
    );
    assert_static(
        &with_shape(
            "main {\n    s := Shape.Empty\n    x := match s {\n        Rect(width) { 1 }\n        else { 0 }\n    }\n    echo(x)\n}\n",
        ),
        "SFR-E0043",
    );
}

#[test]
fn arms_that_all_leave_the_function_have_no_value() {
    assert_static(
        "f() -> int {\n    x := if true { return 1 } else { return 2 }\n    return x\n}\nmain {\n    echo(f())\n}\n",
        "SFR-E0052",
    );
}

#[test]
fn break_and_continue_cannot_leave_an_expression() {
    assert_static(
        "main {\n    while true {\n        x := if true { break } else { 1 }\n        echo(x)\n    }\n}\n",
        "SFR-E0038",
    );
    // A loop of its own inside the arm is fine.
    assert_run(
        "main {\n    x := if true {\n        mut i := 0\n        while true {\n            i = i + 1\n            if i > 2 { break }\n        }\n        i\n    } else {\n        0\n    }\n    echo(x)\n}\n",
        "3\n",
    );
}

#[test]
fn borrows_cannot_hide_in_an_arm() {
    assert_static(
        "f(xs: &[int]) -> int {\n    return len(xs)\n}\nmain {\n    xs := [1]\n    n := if true { &xs } else { &xs }\n}\n",
        "SFR-E0032",
    );
}

// ---------- ownership ----------

#[test]
fn a_value_moved_into_an_arm_is_gone_afterwards() {
    assert_static(
        "main {\n    s := [\"x\"]\n    y := if true { s } else { [\"z\"] }\n    echo(y)\n    echo(s)\n}\n",
        "SFR-E0028",
    );
    assert_static(
        "main {\n    s := [\"x\"]\n    y := match Option.Some(value: 1) {\n        Some(value: v) { s }\n        None { [\"z\"] }\n    }\n    echo(y)\n    echo(s)\n}\n",
        "SFR-E0028",
    );
}

#[test]
fn a_move_in_the_else_arm_counts_too() {
    assert_static(
        "main {\n    s := [\"x\"]\n    y := if false { [\"z\"] } else { s }\n    echo(y)\n    echo(s)\n}\n",
        "SFR-E0028",
    );
}

#[test]
fn a_move_inside_an_arm_statement_counts() {
    assert_static(
        "take(s: [string]) -> int {\n    return len([s][0])\n}\nmain {\n    s := [\"x\"]\n    n := if true {\n        k := take(s)\n        k\n    } else {\n        0\n    }\n    echo(n)\n    echo(s)\n}\n",
        "SFR-E0028",
    );
}

#[test]
fn moving_an_outer_value_from_an_arm_inside_a_loop_is_rejected() {
    assert_static(
        "main {\n    s := [\"x\"]\n    repeat 2 {\n        y := if true { s } else { [\"z\"] }\n        echo(y)\n    }\n}\n",
        "SFR-E0030",
    );
}

#[test]
fn arm_locals_end_with_the_arm() {
    assert_static(
        "main {\n    x := if true {\n        inner := 1\n        inner\n    } else {\n        2\n    }\n    echo(inner)\n}\n",
        "SFR-E0006",
    );
}

#[test]
fn an_arm_cannot_touch_a_value_a_loop_has_lent_out() {
    assert_static(
        "main {\n    mut xs := [1, 2]\n    for v in &mut xs {\n        n := if true { len(xs) } else { 0 }\n        echo(n)\n    }\n}\n",
        "SFR-E0035",
    );
}

#[test]
fn a_call_cannot_borrow_what_one_of_its_arms_changes() {
    // What an `if` argument does to a name counts against the other
    // arguments. A second `&mut` loan in an arm is a conflict; a read is
    // fine since v0.72, when the `&mut` loan is the first argument.
    assert_static(
        "main {\n    mut xs := [1]\n    push(&mut xs, if true { pop(&mut xs) } else { 0 })\n}\n",
        "SFR-E0035",
    );
    assert_static(
        "size(xs: [int]) -> int {\n    return len(xs)\n}\n\nmain {\n    mut xs := [1]\n    push(&mut xs, if true { size(xs) } else { 0 })\n}\n",
        "SFR-E0035",
    );
    assert_run(
        "main {\n    mut xs := [1]\n    push(&mut xs, if true { len(xs) } else { 0 })\n    echo(xs)\n}\n",
        "[1, 1]\n",
    );
}

#[test]
fn a_borrow_local_used_in_the_arm_keeps_its_loan() {
    // `r` borrows `xs`; the arm uses `r` last, so `push(&mut xs, ...)` in
    // the same arm, before that use, is a conflict.
    assert_static(
        "main {\n    mut xs := [1]\n    r := &xs\n    n := if true {\n        push(&mut xs, 2)\n        len(r)\n    } else {\n        0\n    }\n    echo(n)\n}\n",
        "SFR-E0035",
    );
}

#[test]
fn a_returned_borrow_cannot_be_moved_out_by_an_arm() {
    assert_static(
        "first(xs: &[[string]]) -> &[string] {\n    return &xs[0]\n}\nmain {\n    xs := [[\"a\"]]\n    s := if true { first(&xs) } else { [\"z\"] }\n    echo(s)\n}\n",
        "SFR-E0034",
    );
}

// ---------- formatter ----------

#[test]
fn the_formatter_prints_short_arms_on_one_line() {
    let src = "\
main {
    x := if   1<2 {   10 } else {  20 }
    y := match Option.Some(value: 1) {
        Some(value: v) { v }
        None { 0 }
    }
    echo(x + y)
}
";
    let expected = "\
main {
    x := if 1 < 2 { 10 } else { 20 }
    y := match Option.Some(value: 1) {
        Some(value: v) { v }
        None { 0 }
    }
    echo(x + y)
}
";
    let once = format_source("test.sfr", src).expect("formats");
    assert_eq!(once, expected);
    assert_eq!(format_source("test.sfr", &once).expect("formats"), once);
}

#[test]
fn the_formatter_expands_arms_with_statements_and_chains() {
    let src = "\
f(n: int, o: Option[int]) -> string {
    label := if n > 5 {
        doubled := n*2
        \"big {doubled}\"
    } else if n > 1 { \"mid\" } else { \"small\" }
    return match o {
        Some(value: v) {
            w := v+1
            \"{label} {w}\"
        }
        else { label }
    }
}

main {
    echo(f(7, Option.None))
}
";
    let expected = "\
f(n: int, o: Option[int]) -> string {
    label := if n > 5 {
        doubled := n * 2
        \"big {doubled}\"
    } else if n > 1 {
        \"mid\"
    } else {
        \"small\"
    }
    return match o {
        Some(value: v) {
            w := v + 1
            \"{label} {w}\"
        }
        else { label }
    }
}

main {
    echo(f(7, Option.None))
}
";
    let once = format_source("test.sfr", src).expect("formats");
    assert_eq!(once, expected);
    assert_eq!(format_source("test.sfr", &once).expect("formats"), once);
    // The formatted program still means the same thing.
    assert_run(&once, "big 14\n");
}

#[test]
fn the_formatter_keeps_comments_around_expressions() {
    let src = "\
main {
    x := if true { 1 } else { 2 } // pick one
    // then print
    echo(x)
}
";
    let once = format_source("test.sfr", src).expect("formats");
    assert_eq!(once, src);
}

#[test]
fn a_trailing_comment_on_the_first_line_of_a_multi_line_expression_stays_there() {
    let src = "\
main {
    x := match Option.Some(value: 1) { // pick
        Some(value: v) {
            w := v + 1
            w
        }
        None { 0 }
    }
    echo(x)
}
";
    let once = format_source("test.sfr", src).expect("formats");
    assert_eq!(once, src);
    assert_eq!(format_source("test.sfr", &once).expect("formats"), once);
}

#[test]
fn comments_inside_a_multi_line_expression_move_above_it_and_stay_stable() {
    let src = "\
main {
    x := if true {
        // the answer
        42
    } else {
        0
    }
    echo(x)
}
";
    let once = format_source("test.sfr", src).expect("formats");
    assert!(once.contains("// the answer"), "{once}");
    assert_eq!(format_source("test.sfr", &once).expect("formats"), once);
}

// ---------- editors ----------

#[test]
fn hover_reports_the_type_of_an_expression_if_and_match() {
    let src = "\
main {
    x := if true { 1 } else { 2 }
    y := match Option.Some(value: \"s\") {
        Some(value: v) { v }
        None { \"n\" }
    }
    echo(x)
    echo(y)
}
";
    // Column of the `if` keyword on line 2.
    let (_, ty) = type_at("test.sfr", src, 2, 10).expect("a type at `if`");
    assert_eq!(ty, "int");
    // Column of the `match` keyword on line 3.
    let (_, ty) = type_at("test.sfr", src, 3, 10).expect("a type at `match`");
    assert_eq!(ty, "string");
}

// ---------- syntax ----------

#[test]
fn a_statement_if_without_else_is_still_a_statement() {
    assert_run(
        "main {\n    if true { echo(1) }\n    if false { echo(2) } else if true { echo(3) }\n}\n",
        "1\n3\n",
    );
}

#[test]
fn a_misplaced_else_in_a_match_expression_is_reported() {
    assert_static(
        "main {\n    x := match Option.Some(value: 1) {\n        else { 0 }\n        Some(value: v) { v }\n    }\n    echo(x)\n}\n",
        "SFR-E0043",
    );
}

// ---------- nesting ----------

/// Deep nesting is a diagnostic, never a crash or a hang, in every pass
/// including the formatter.
mod nesting {
    use sarfarc::{check_source, format_source, render_human, run_source};

    fn nested_if(n: usize) -> String {
        let body = format!("{}1{}", "if true { ".repeat(n), " } else { 0 }".repeat(n));
        format!("main {{\n    x := {body}\n    echo(x)\n}}\n")
    }

    fn nested_match(n: usize) -> String {
        let body = format!(
            "{}1{}",
            "match Option.Some(value: 1) {\n Some(value: v) { ".repeat(n),
            " }\n None { 0 }\n}".repeat(n)
        );
        format!("main {{\n    x := {body}\n    echo(x)\n}}\n")
    }

    fn else_if_chain(n: usize) -> String {
        let chain = format!(
            "if false {{ 0 }}{} else {{ 7 }}",
            " else if false { 0 }".repeat(n)
        );
        format!("main {{\n    x := {chain}\n    echo(x)\n}}\n")
    }

    fn runs(src: &str, expected: &str) {
        let report = run_source("deep.sfr", src);
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        assert_eq!(report.stdout, expected);
    }

    fn too_deep(src: &str) {
        let report = check_source("deep.sfr", src);
        assert!(
            report.diagnostics.iter().any(|d| d.id == "SFR-E0046"),
            "expected SFR-E0046"
        );
        assert!(!run_source("deep.sfr", src).ok);
    }

    #[test]
    fn deep_but_legal_expressions_run() {
        runs(&nested_if(400), "1\n");
        runs(&nested_match(900), "1\n");
        runs(&else_if_chain(900), "7\n");
    }

    #[test]
    fn deep_expressions_are_rejected_not_crashed() {
        too_deep(&nested_if(100_000));
        too_deep(&nested_match(100_000));
        too_deep(&else_if_chain(100_000));
    }

    #[test]
    fn the_formatter_handles_deep_expressions_in_linear_time() {
        // Each level has a statement before its value, so every level is
        // printed on several lines and the text of the inner levels is
        // reused, not rebuilt.
        let mut body = "1".to_string();
        for _ in 0..300 {
            body = format!("if true {{\n k := 1\n {body}\n}} else {{\n 0\n}}");
        }
        let src = format!("main {{\n    x := {body}\n    echo(x)\n}}\n");
        let once = format_source("deep.sfr", &src).expect("formats");
        assert_eq!(format_source("deep.sfr", &once).expect("formats"), once);
        runs(&once, "1\n");
    }
}
