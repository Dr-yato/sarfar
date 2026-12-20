//! v0.35: combinator methods on the prelude's `Option` and `Result`, and the
//! `panic` built-in that `expect` uses (`SFR-E0061`).

use sarfarc::{check_source, render_human, run_source, test_source};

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

// ---------------------------------------------------------------- Option

#[test]
fn option_map_and_then_and_filter() {
    assert_run(
        &main_of(
            "\
some := Option.Some(value: 4)
none: Option[int] := Option.None
echo(some.map(fn(n: int) -> string { \"n={n}\" }))
echo(none.map(fn(n: int) -> int { n * 2 }))
half := fn(n: int) -> Option[int] { if n % 2 == 0 { Option.Some(value: n / 2) } else { Option.None } }
echo(some.and_then(half))
echo(Option.Some(value: 3).and_then(half))
echo(some.filter(fn(n: int) -> bool { n > 3 }))
echo(some.filter(fn(n: int) -> bool { n > 10 }))
echo(some)",
        ),
        "Option.Some(value: \"n=4\")\nOption.None\nOption.Some(value: 2)\nOption.None\nOption.Some(value: 4)\nOption.None\nOption.Some(value: 4)\n",
    );
}

#[test]
fn option_unwrap_or_else_ok_or_and_expect() {
    assert_run(
        &main_of(
            "\
none: Option[string] := Option.None
echo(none.unwrap_or_else(fn() -> string { \"computed\" }))
echo(Option.Some(value: \"here\").unwrap_or_else(fn() -> string { \"computed\" }))
echo(find(\"abc\", \"c\").ok_or(\"missing\"))
echo(find(\"abc\", \"z\").ok_or(\"missing\"))
echo(find(\"key=value\", \"=\").expect(\"there is an equals sign\"))",
        ),
        "computed\nhere\nResult.Ok(value: 2)\nResult.Err(error: \"missing\")\n3\n",
    );
}

#[test]
fn combinators_chain() {
    assert_run(
        &main_of(
            "\
text := \"  42 \"
n := parse_int(trim(text)).ok().map(fn(n: int) -> int { n + 1 }).filter(fn(n: int) -> bool { n > 0 }).unwrap_or(0)
echo(n)",
        ),
        "43\n",
    );
}

// ---------------------------------------------------------------- Result

#[test]
fn result_map_map_err_and_then() {
    assert_run(
        &main_of(
            "\
good := parse_int(\"21\")
bad := parse_int(\"x\")
echo(good.map(fn(n: int) -> int { n * 2 }))
echo(bad.map(fn(n: int) -> int { n * 2 }))
echo(bad.map_err(fn(e: string) -> int { len(e) }))
echo(good.map_err(fn(e: string) -> int { len(e) }))
positive := fn(n: int) -> Result[int, string] { if n > 0 { Result.Ok(value: n) } else { Result.Err(error: \"not positive\") } }
echo(good.and_then(positive))
echo(parse_int(\"-3\").and_then(positive))
echo(bad.and_then(positive))",
        ),
        "Result.Ok(value: 42)\nResult.Err(error: \"`x` is not an integer\")\nResult.Err(error: 21)\nResult.Ok(value: 21)\nResult.Ok(value: 21)\nResult.Err(error: \"not positive\")\nResult.Err(error: \"`x` is not an integer\")\n",
    );
}

#[test]
fn result_unwrap_or_else_and_expect() {
    assert_run(
        &main_of(
            "\
echo(parse_int(\"x\").unwrap_or_else(fn(e: string) -> int { len(e) }))
echo(parse_int(\"7\").unwrap_or_else(fn(e: string) -> int { -1 }))
echo(parse_int(\"8\").expect(\"a number\"))",
        ),
        "21\n7\n8\n",
    );
}

// ---------------------------------------------------------------- stopping

#[test]
fn expect_on_none_stops_with_sfr_e0061_at_the_call() {
    let report = run_source(
        "test.sfr",
        &main_of(
            "\
echo(\"before\")
port := find(\"host\", \":\").expect(\"the address has a port\")
echo(port)",
        ),
    );
    assert!(!report.ok);
    assert_eq!(report.stdout, "before\n");
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0061");
    assert_eq!(d.category, sarfarc::Category::Runtime);
    assert_eq!(d.message, "stopped: the address has a port");
    // The diagnostic points at the `expect` call, not into the prelude.
    assert_eq!(d.span.start.line, 3);
    assert!(d.snippet.contains("expect"), "{}", d.snippet);
}

#[test]
fn expect_on_err_shows_the_message_and_the_error() {
    let report = run_source(
        "test.sfr",
        &main_of("n := parse_int(\"ten\").expect(\"a count\")\necho(n)"),
    );
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0061");
    assert_eq!(d.message, "stopped: a count: `ten` is not an integer");
    assert_eq!(d.span.start.line, 2);
}

#[test]
fn panic_stops_the_program_with_its_message() {
    let report = run_source(
        "test.sfr",
        &main_of("echo(1)\nif true {\n    panic(\"unreachable state\")\n}\necho(2)"),
    );
    assert!(!report.ok);
    assert_eq!(report.stdout, "1\n");
    assert_eq!(report.diagnostics[0].id, "SFR-E0061");
    assert_eq!(report.diagnostics[0].message, "stopped: unreachable state");
}

#[test]
fn panic_has_whatever_type_its_place_needs() {
    assert_run(
        "\
pick(n: int) -> string {
    return match n {
        0 { \"zero\" }
        1 { \"one\" }
        else { panic(\"only 0 or 1\") }
    }
}

main {
    echo(pick(1))
    x: int := if true { 5 } else { panic(\"never\") }
    echo(x)
}
",
        "one\n5\n",
    );
}

#[test]
fn a_function_may_end_in_panic_instead_of_return() {
    assert_run(
        "\
sgnf(n: int) -> int {
    if n > 0 {
        return 1
    }
    if n < 0 {
        return -1
    }
    panic(\"zero has no sgnf\")
}

main {
    echo(sgnf(-5))
}
",
        "-1\n",
    );
    assert_static(
        "\
f() -> int {
    panic(\"stop\")
    echo(1)
    return 1
}

main {
    echo(f())
}
",
        "SFR-E0017",
    );
}

#[test]
fn panic_needs_a_string() {
    assert_static(&main_of("panic(1)"), "SFR-E0008");
    assert_static(&main_of("panic()"), "SFR-E0009");
}

#[test]
fn a_panicking_test_fails_and_the_next_still_runs() {
    let report = test_source(
        "test.sfr",
        "\
test \"stops\" {
    o: Option[int] := Option.None
    echo(o.expect(\"needs a value\"))
}

test \"fine\" {
    assert_eq(Option.Some(value: 1).map(fn(n: int) -> int { n + 1 }), Option.Some(value: 2))
}
",
    );
    assert_eq!(report.passed, 1);
    assert_eq!(report.failed, 1);
    assert_eq!(report.tests[0].diagnostics[0].id, "SFR-E0061");
}

// ---------------------------------------------------------------- the prelude stays out of the way

#[test]
fn a_program_may_add_methods_but_not_replace_these() {
    // Until v0.73 a program's `impl Option { map(...) }` replaced the
    // prelude's method, and its own `panic` took the built-in's name.
    // Since v0.74 both are SFR-E0007: `ensures result.is_some()` and a
    // `panic` must mean what the prelude and the language say.
    let source = "\
impl Option {
    map(self: &Option[T], label: string) -> string {
        return label
    }
}

panic(code: int) -> int {
    return code * 2
}

main {
    o := Option.Some(value: 1)
    echo(o.filter(fn(n: int) -> bool { n > 0 }))
}
";
    let diags = sarfarc::check_source("test.sfr", source).diagnostics;
    let found: Vec<(&str, &str)> = diags
        .iter()
        .map(|d| (d.id.as_str(), d.message.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (
                "SFR-E0007",
                "`panic` is a built-in function, and a program cannot declare a function of that name"
            ),
            (
                "SFR-E0007",
                "`Option` already has the method `map`, from the prelude, and a program cannot replace it"
            ),
        ]
    );
    assert!(diags[1]
        .suggested_fix
        .as_deref()
        .is_some_and(|f| f.contains("`map_of`")));
    // A method the prelude does not have is still the program's to add.
    assert_run(
        "\
impl Option {
    label(self: &Option[T], text: string) -> string {
        return if self.is_some() { text } else { \"none\" }
    }
}

main {
    o := Option.Some(value: 1)
    echo(o.label(\"own method\"))
    echo(o.filter(fn(n: int) -> bool { n > 0 }))
}
",
        "own method\nOption.Some(value: 1)\n",
    );
}

#[test]
fn combinators_type_check_their_functions() {
    assert_static(
        &main_of("o := Option.Some(value: 1)\necho(o.map(fn(s: string) -> int { len(s) }))"),
        "SFR-E0008",
    );
    assert_static(
        &main_of("r := parse_int(\"1\")\necho(r.unwrap_or_else(fn() -> int { 0 }))"),
        "SFR-E0008",
    );
}
