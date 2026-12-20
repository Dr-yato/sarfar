//! v0.27: `match` on `int`, `string`, and `bool` values with literal arms,
//! arms that bind the value, and `if` guards on any arm.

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

// ---------------------------------------------------------------- literal arms

#[test]
fn a_match_on_an_int_picks_the_arm_with_that_value() {
    assert_run(
        "\
describe(n: int) -> string {
    return match n {
        0 { \"zero\" }
        1 { \"one\" }
        -1 { \"minus one\" }
        else { \"many\" }
    }
}

main {
    for n in [0, 1, -1, 7] {
        echo(describe(n))
    }
}
",
        "zero\none\nminus one\nmany\n",
    );
}

#[test]
fn a_match_on_a_string_works_as_a_statement() {
    assert_run(
        "\
main {
    mut total := 0
    for command in [\"add\", \"add\", \"double\", \"what\", \"add\"] {
        match command {
            \"add\" {
                total = total + 1
            }
            \"double\" {
                total = total * 2
            }
            else {
                echo(\"unknown command: {command}\")
            }
        }
    }
    echo(total)
}
",
        "unknown command: what\n5\n",
    );
}

#[test]
fn a_match_on_a_bool_with_both_arms_needs_no_else() {
    assert_run(
        "\
label(on: bool) -> string {
    match on {
        true {
            return \"on\"
        }
        false {
            return \"off\"
        }
    }
}

main {
    echo(label(true))
    echo(label(1 > 2))
}
",
        "on\noff\n",
    );
}

#[test]
fn a_match_on_a_borrowed_value_reads_it() {
    assert_run(
        "\
main {
    nums := [3, 0, 5]
    for n in &nums {
        word := match n {
            0 { \"none\" }
            else { \"some\" }
        }
        echo(word)
    }
    name := \"ada\"
    match name {
        \"ada\" {
            echo(\"hi ada\")
        }
        else {
            echo(\"who?\")
        }
    }
    echo(name)
}
",
        "some\nnone\nsome\nhi ada\nada\n",
    );
}

// ---------------------------------------------------------------- binding arms and guards

#[test]
fn a_name_arm_binds_the_value_and_a_guard_filters_it() {
    assert_run(
        "\
grade(score: int) -> string {
    return match score {
        100 { \"perfect\" }
        s if s >= 90 { \"A\" }
        s if s >= 80 { \"B\" }
        other { \"C ({other})\" }
    }
}

main {
    for s in [100, 95, 85, 42] {
        echo(grade(s))
    }
}
",
        "perfect\nA\nB\nC (42)\n",
    );
}

#[test]
fn guards_refine_enum_arms() {
    assert_run(
        "\
size(o: Option[int]) -> string {
    return match o {
        Some(value) if value > 10 { \"big {value}\" }
        Some(value) if value < 0 { \"negative\" }
        Some(value) { \"small {value}\" }
        None { \"nothing\" }
    }
}

main {
    echo(size(Option.Some(value: 50)))
    echo(size(Option.Some(value: -3)))
    echo(size(Option.Some(value: 4)))
    echo(size(Option.None))
}
",
        "big 50\nnegative\nsmall 4\nnothing\n",
    );
}

#[test]
fn a_guard_may_use_outer_values_and_literal_arms_may_have_guards() {
    assert_run(
        "\
main {
    limit := 3
    for n in [1, 2, 3, 4] {
        match n {
            2 if limit > 1 {
                echo(\"two, under the limit\")
            }
            x if x > limit {
                echo(\"{x} is over\")
            }
            else {
                echo(\"{n} is fine\")
            }
        }
    }
}
",
        "1 is fine\ntwo, under the limit\n3 is fine\n4 is over\n",
    );
}

#[test]
fn guards_run_in_order_and_only_when_their_pattern_matches() {
    assert_run(
        "\
noisy(tag: string, ok: bool) -> bool {
    echo(\"checking {tag}\")
    return ok
}

main {
    o := Option.Some(value: 1)
    match o {
        None if noisy(\"none\", true) {
            echo(\"none arm\")
        }
        Some(value) if noisy(\"first\", false) {
            echo(\"first arm\")
        }
        Some(value) if noisy(\"second\", true) {
            echo(\"second arm\")
        }
        else {
            echo(\"else arm\")
        }
    }
}
",
        "checking first\nchecking second\nsecond arm\n",
    );
}

#[test]
fn a_bound_string_is_a_copy_of_the_subject() {
    assert_run(
        "\
take(s: string) -> int {
    return len(s)
}

main {
    word := \"hello\"
    match word {
        w if len(w) > 3 {
            echo(take(w))
        }
        else {
            echo(0)
        }
    }
    echo(word)
}
",
        "5\nhello\n",
    );
}

// ---------------------------------------------------------------- exhaustiveness and arm rules

#[test]
fn a_match_on_an_int_or_string_needs_else_or_a_name_arm() {
    assert_static(
        "main {\n    n := 1\n    match n {\n        0 {\n            echo(0)\n        }\n    }\n}\n",
        "SFR-E0044",
    );
    assert_static(
        "main {\n    s := \"a\"\n    x := match s {\n        \"a\" { 1 }\n    }\n    echo(x)\n}\n",
        "SFR-E0044",
    );
    assert_run(
        "main {\n    n := 7\n    match n {\n        0 {\n            echo(0)\n        }\n        rest {\n            echo(rest)\n        }\n    }\n}\n",
        "7\n",
    );
}

#[test]
fn the_fix_for_a_variant_with_only_guarded_arms_says_so() {
    let report = check_source(
        "test.sfr",
        "main {\n    o := Option.Some(value: 1)\n    match o {\n        Some(value) if value > 0 {\n            echo(value)\n        }\n        None {\n            echo(0)\n        }\n    }\n}\n",
    );
    let fix = report.diagnostics[0].suggested_fix.as_deref().unwrap_or("");
    assert!(fix.contains("`Some` only has arms with guards"), "{fix}");
}

#[test]
fn a_bool_match_without_both_values_needs_else() {
    assert_static(
        "main {\n    b := true\n    match b {\n        true {\n            echo(1)\n        }\n    }\n}\n",
        "SFR-E0044",
    );
}

#[test]
fn a_guarded_arm_does_not_cover_its_variant() {
    assert_static(
        "\
main {
    o := Option.Some(value: 1)
    match o {
        Some(value) if value > 0 {
            echo(value)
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
        "main {\n    b := true\n    match b {\n        true if 1 > 0 {\n            echo(1)\n        }\n        false {\n            echo(0)\n        }\n    }\n}\n",
        "SFR-E0044",
    );
}

#[test]
fn a_value_listed_twice_is_sfr_e0043_unless_the_first_has_a_guard() {
    assert_static(
        "main {\n    n := 1\n    match n {\n        1 {\n            echo(1)\n        }\n        1 {\n            echo(2)\n        }\n        else {\n            echo(3)\n        }\n    }\n}\n",
        "SFR-E0043",
    );
    assert_run(
        "main {\n    n := 1\n    match n {\n        1 if n > 5 {\n            echo(1)\n        }\n        1 {\n            echo(2)\n        }\n        else {\n            echo(3)\n        }\n    }\n}\n",
        "2\n",
    );
}

#[test]
fn an_arm_after_a_name_arm_without_a_guard_never_runs() {
    assert_static(
        "main {\n    n := 1\n    match n {\n        x {\n            echo(x)\n        }\n        2 {\n            echo(2)\n        }\n    }\n}\n",
        "SFR-E0043",
    );
    assert_static(
        "main {\n    n := 1\n    match n {\n        x {\n            echo(x)\n        }\n        else {\n            echo(2)\n        }\n    }\n}\n",
        "SFR-E0043",
    );
}

#[test]
fn a_literal_must_have_the_subjects_type() {
    assert_static(
        "main {\n    n := 1\n    match n {\n        \"one\" {\n            echo(1)\n        }\n        else {\n            echo(0)\n        }\n    }\n}\n",
        "SFR-E0008",
    );
}

#[test]
fn an_enum_match_takes_variants_not_literals() {
    assert_static(
        "main {\n    o := Option.Some(value: 1)\n    match o {\n        1 {\n            echo(1)\n        }\n        else {\n            echo(0)\n        }\n    }\n}\n",
        "SFR-E0043",
    );
}

#[test]
fn floats_arrays_and_structs_cannot_be_matched() {
    assert_static(
        "main {\n    x := 1.5\n    match x {\n        else {\n            echo(1)\n        }\n    }\n}\n",
        "SFR-E0043",
    );
    assert_static(
        "main {\n    xs := [1]\n    match xs {\n        else {\n            echo(1)\n        }\n    }\n}\n",
        "SFR-E0043",
    );
}

#[test]
fn a_guard_must_be_a_bool() {
    assert_static(
        "main {\n    n := 1\n    match n {\n        x if x {\n            echo(x)\n        }\n        else {\n            echo(0)\n        }\n    }\n}\n",
        "SFR-E0026",
    );
}

#[test]
fn a_guard_only_reads() {
    assert_static(
        "\
take(s: [string]) -> bool {
    return len(s) > 0
}

main {
    o := Option.Some(value: [\"x\"])
    match o {
        Some(value) if take(value) {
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

#[test]
fn bindings_of_one_arm_are_not_seen_by_the_next() {
    assert_static(
        "main {\n    n := 1\n    match n {\n        x if x > 5 {\n            echo(x)\n        }\n        else {\n            echo(x)\n        }\n    }\n}\n",
        "SFR-E0006",
    );
}

#[test]
fn every_arm_returning_makes_the_match_return() {
    assert_run(
        "\
sign(n: int) -> int {
    match n {
        0 {
            return 0
        }
        x if x > 0 {
            return 1
        }
        else {
            return -1
        }
    }
}

main {
    echo(sign(-4))
    echo(sign(0))
    echo(sign(9))
}
",
        "-1\n0\n1\n",
    );
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_prints_literal_arms_and_guards() {
    let src = "\
main {
    n := 3
    match n {
        -1 {
            echo(\"neg\")
        }
        x   if x>2 {
            echo(x)
        }
        else {
            echo(0)
        }
    }
    word := match \"b\" {
        \"a\" { 1 }
        w if len(w)==1 { 2 }
        else { 3 }
    }
    echo(word)
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
main {
    n := 3
    match n {
        -1 {
            echo(\"neg\")
        }
        x if x > 2 {
            echo(x)
        }
        else {
            echo(0)
        }
    }
    word := match \"b\" {
        \"a\" { 1 }
        w if len(w) == 1 { 2 }
        else { 3 }
    }
    echo(word)
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert_run(&formatted, "3\n2\n");
}

#[test]
fn a_pattern_is_a_single_value() {
    let report = check_source(
        "test.sfr",
        "main {\n    n := 2\n    match n {\n        1 + 1 {\n            echo(1)\n        }\n        else {\n            echo(2)\n        }\n    }\n}\n",
    );
    assert_eq!(
        report.diagnostics.len(),
        1,
        "{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.diagnostics[0].id, "SFR-E0043");
    assert_static(
        "main {\n    n := \"a\"\n    match n {\n        \"{n}\" {\n            echo(1)\n        }\n        else {\n            echo(2)\n        }\n    }\n}\n",
        "SFR-E0043",
    );
}
