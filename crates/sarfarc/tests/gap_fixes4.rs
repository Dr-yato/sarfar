//! v0.92: what writing a billing service (`examples/billing`) met at the
//! first try. A statement whose value nothing uses is `SFR-E0139`, and the
//! messages for what other languages write another way name what to write
//! here. `text_lines.rs` has the texts over several lines, `databases.rs`
//! what `db_retry` and a test do with a database.

use sarfarc::{check_source, run_source, Diagnostic};

fn found(source: &str) -> Vec<Diagnostic> {
    check_source("t.sfr", source).diagnostics
}

/// The one problem of `source`: its id, its line, and its fix.
fn one(source: &str) -> (String, u32, String) {
    let all = found(source);
    let [only] = &all[..] else {
        panic!("{source}\n{}", sarfarc::render_human(&all));
    };
    (
        only.id.clone(),
        only.span.start.line,
        only.suggested_fix.clone().unwrap_or_default(),
    )
}

fn in_main(statement: &str) -> String {
    format!(
        "f(n: int) -> Result[int, string] {{\n    return Result.Ok(value: n)\n}}\n\nboth(n: int) -> (int, Result[int, string]) {{\n    return (n, f(n))\n}}\n\nmaybe(n: int) -> Option[Result[int, string]] {{\n    return Option.Some(value: f(n))\n}}\n\nmain {{\n    mut x := 1\n    mut xs := [1]\n    {statement}\n    echo(x)\n    echo(xs)\n}}\n"
    )
}

#[test]
fn a_statement_whose_value_nothing_uses_is_refused() {
    for (statement, fix) in [
        // A `Result`, however it comes.
        ("f(1)", "with `?`"),
        ("f(1).map(fn(n) { n + 1 })", "with `?`"),
        ("db_transaction(\"shop\", fn() { f(1) })", "with `?`"),
        ("if x > 0 { f(1) } else { f(2) }", ""),
        // One that is inside of what is dropped.
        ("map(&xs, fn(n) { f(n) })", "`for x in xs { save(x)? }`"),
        ("both(1)", "`ignored := ...`"),
        ("maybe(1)", "`ignored := ...`"),
        // Values that do nothing.
        ("- x", "`total := (net`"),
        ("x == 4", "`x = 4`"),
        ("x + 1", "return x + 1"),
        // A text that is cut is not one to paste.
        (
            "x + 1 + len(\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\")",
            "`return value`",
        ),
        (
            "x == 1 + len(\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\")",
            "`return value`",
        ),
        ("x", "return x"),
        ("xs[0]", "return xs[0]"),
        ("\"done\"", ""),
        ("!(x > 1)", ""),
        ("[x]", ""),
        ("(x, 1)", ""),
    ] {
        let source = format!("@allow(db_write: \"shop\")\n\n{}", in_main(statement));
        // An `if` as a statement looks into its branches.
        let all = found(&source);
        assert!(!all.is_empty(), "{statement}");
        for problem in &all {
            assert_eq!(problem.id, "SFR-E0139", "{statement}: {problem:?}");
            let given = problem.suggested_fix.as_ref().unwrap();
            assert!(given.contains(fix), "{statement}: {given}");
        }
    }
    for statement in [
        "ignored := f(1)",
        "f(1)?",
        "xs.pop()",
        "map(&xs, fn(n) { n + 1 })",
        "mut m: Map[int, Result[int, string]] := {}\n    m.insert(1, f(1))\n    m.remove(1)",
        "push(&mut xs, 2)",
        "assert(f(1).is_ok())",
        "match f(1) {\n        Ok(n) { x = n }\n        Err(why) { echo(why) }\n    }",
        "g := fn(n: int) { n + 1 }\n    x = g(x)",
        "x = if x > 0 { -x } else { x }",
    ] {
        let source = in_main(statement);
        assert!(
            found(&source).is_empty(),
            "{statement}: {:?}",
            found(&source)
        );
    }
}

/// What this program printed until v0.91 was `EUR 100.00`.
#[test]
fn a_line_that_begins_with_a_minus_is_not_dropped() {
    let source = |total: &str| {
        format!("main {{\n    net := money(100d, \"EUR\")\n    discount := money(5d, \"EUR\")\n    total := {total}\n    echo(total)\n}}\n")
    };
    let (id, line, _) = one(&source("net\n        - discount"));
    assert_eq!((id.as_str(), line), ("SFR-E0139", 5));
    let report = run_source("t.sfr", &source("(net\n        - discount)"));
    assert_eq!(report.stdout, "EUR 95.00\n");
    // With any other operator it never parsed; the fix says how it does,
    // and nothing else is reported.
    for (total, line) in [
        ("net\n        + discount", 5),
        ("net\n        == discount && true", 5),
        ("net +\n        discount", 4),
    ] {
        let first = &found(&source(total))[0];
        let fix = first.suggested_fix.as_deref().unwrap();
        assert_eq!(
            (first.id.as_str(), first.span.start.line),
            ("SFR-E0005", line)
        );
        assert!(fix.contains("in `(...)`"), "{total}: {fix}");
    }
    assert_eq!(found(&source("net\n        + discount")).len(), 1);
}

#[test]
fn a_function_that_is_not_there_names_the_one_that_is() {
    let call = |call: &str| {
        format!("add_tax(n: int) -> int {{\n    return n\n}}\n\nmain {{\n    n := 5\n    xs := [1, 2]\n    echo(add_tax(n) + len(xs))\n    y := {call}\n    echo(y)\n}}\n")
    };
    for (written, wanted) in [
        ("add_taks(n)", "`add_tax`"),
        ("pad_strat(\"a\", 3, \" \")", "`pad_start`"),
        ("println(n)", "`echo(value)`"),
        ("append(&xs, 3)", "`push(&mut items, value)`"),
        // What was passed is not blamed too: a loan, a closure.
        ("find_by(&xs, fn(x) { x == n })", "`position("),
        ("today()", "no clock"),
        (
            "nothing_like_it(&xs)",
            "Declare a function `nothing_like_it`",
        ),
        // Never one that a program cannot call.
        ("db_begni(\"a\")", "Declare a function `db_begni`"),
    ] {
        let (id, _, fix) = one(&call(written));
        assert_eq!(id, "SFR-E0006", "{written}");
        assert!(fix.contains(wanted), "{written}: {fix}");
    }
}

#[test]
fn what_other_languages_write_is_answered_with_what_to_write() {
    let main = |code: &str| {
        format!("f(o: Option[int], r: Result[int, string], m: &Map[string, int], s: &Set[int], n: int) {{\n    echo({code})\n}}\n\nmain {{\n}}\n")
    };
    for (code, id, wanted) in [
        ("o.unwrap()", "SFR-E0040", "`x.ok_or(\"why\")?`"),
        ("r.unwrap()", "SFR-E0040", "`x?` passes it on"),
        ("len(m)", "SFR-E0008", "`m.len()`"),
        ("len(&s)", "SFR-E0008", "`s.len()`"),
        ("contains(m, \"a\")", "SFR-E0008", "`m.has(...)`"),
        (
            "\"{n:05}\"",
            "SFR-E0005",
            "pad_start(to_string(n), 5, \"0\")",
        ),
        ("\"{n:.2}\"", "SFR-E0005", "to_fixed(x, 2)"),
        // One problem, and the rest of the text is read as it was meant.
        (
            "\"a {join([\\\"x\\\"], \"-\")} {n}\"",
            "SFR-E0001",
            "write `\"x\"` there",
        ),
    ] {
        let (found, line, fix) = one(&main(code));
        assert_eq!((found.as_str(), line), (id, 2), "{code}");
        assert!(fix.contains(wanted), "{code}: {fix}");
    }
}
