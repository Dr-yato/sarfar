//! Calling a function (v0.78): `@entry` marks a top-level function
//! a host may call with its arguments as one JSON object, and the call
//! gives back the result as JSON (`docs/calling.md`).
//!
//! The rules every test here is about: only a function marked `@entry` in
//! the file named can be called; the arguments are data, decoded strictly
//! into the declared parameter types before any code of the function
//! runs; a `requires` the arguments break is the caller's fault
//! (`SFR-E0122`), an `ensures` the result breaks the program's
//! (`SFR-E0105`); a secret argument is never shown, and a secret is never
//! returned; the call gets no access the run does not grant.

#[path = "support/canary.rs"]
mod canary;

use sarfarc::entry::{CallReport, CallStatus};
use sarfarc::{
    call_source_with, check_source, entries_source_with, format_source, load_service, render_human,
    run_source_with, Access, Diagnostic, Input, RunOptions,
};

fn call(src: &str, function: &str, arguments: &str) -> CallReport {
    call_source_with(
        "test.sfr",
        src,
        function,
        arguments,
        &RunOptions::default(),
        false,
    )
}

/// A call that must return `expected`, as JSON text.
fn returns(src: &str, function: &str, arguments: &str, expected: &str) {
    let report = call(src, function, arguments);
    assert!(
        report.ok,
        "expected a result, got {:?}\n{}\n{src}",
        report.status,
        render_human(&report.diagnostics)
    );
    assert_eq!(report.status, CallStatus::Returned, "{src}");
    assert_eq!(report.result.as_deref(), Some(expected), "{src}");
    assert_eq!(report.exit_code(), 0);
}

/// A call refused for what the caller passed: its one diagnostic.
fn refused(src: &str, function: &str, arguments: &str, id: &str) -> Diagnostic {
    let report = call(src, function, arguments);
    assert_eq!(report.status, CallStatus::Refused, "{report:?}");
    assert_eq!(report.exit_code(), 5);
    assert!(!report.ok);
    assert_eq!(report.result, None);
    assert_eq!(report.diagnostics.len(), 1, "{report:?}");
    let diag = report.diagnostics[0].clone();
    assert_eq!(diag.id, id, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "", "nothing of the function ran");
    diag
}

/// The diagnostics of a program that must not check.
fn statics(src: &str) -> Vec<Diagnostic> {
    let diags = check_source("test.sfr", src).diagnostics;
    assert!(!diags.is_empty(), "expected a compile error:\n{src}");
    diags
}

const VAT: &str = r#"struct Line {
    description: string,
    net: money[EUR],
    vat_rate: decimal
    invariant sign(net) >= 0
}

@entry
vat(lines: [Line]) -> money[EUR]
    requires len(lines) > 0
    ensures sign(result) >= 0
{
    mut total := money(0d, "EUR")
    for line in &lines {
        total = total + mul(line.net, line.vat_rate, Rounding.HalfUp)
    }
    return total
}

@entry
checked(n: int) -> Result[int, string] {
    if n < 0 {
        return Result.Err(error: "negative: {n}")
    }
    return Result.Ok(value: n * 2)
}

@entry
greet(name: string, title: Option[string]) -> string {
    return title.map(fn(t: string) -> string { "{t} {name}" }).unwrap_or(name)
}

@entry
note(text: string) {
    echo("noted: {text}")
}

helper(x: int) -> int {
    return x
}

main {
    echo("main ran")
}
"#;

const ONE_LINE: &str = r#"{"lines": [{"description": "a", "net": {"amount": "100.00", "currency": "EUR"}, "vat_rate": "0.19"}]}"#;

#[test]
fn an_entry_is_called_with_json_and_answers_with_json() {
    returns(
        VAT,
        "vat",
        ONE_LINE,
        r#"{"amount":"19.00","currency":"EUR"}"#,
    );
    // Arguments in any order, whitespace anywhere, decimals as numbers.
    returns(
        VAT,
        "vat",
        r#" { "lines" : [ { "vat_rate": "0.07", "net": {"currency": "EUR", "amount": "10"}, "description": "b" } ] } "#,
        r#"{"amount":"0.70","currency":"EUR"}"#,
    );
    // `main` is not run by a call, and a file needs none.
    let report = call(VAT, "vat", ONE_LINE);
    assert!(!report.stdout.contains("main ran"));
    let library = VAT.split("main {").next().unwrap();
    returns(
        library,
        "vat",
        ONE_LINE,
        r#"{"amount":"19.00","currency":"EUR"}"#,
    );
}

#[test]
fn numbers_writes_decimals_and_amounts_as_json_numbers() {
    let report = call_source_with(
        "test.sfr",
        VAT,
        "vat",
        ONE_LINE,
        &RunOptions::default(),
        true,
    );
    assert_eq!(
        report.result.as_deref(),
        Some(r#"{"amount":19.00,"currency":"EUR"}"#)
    );
}

/// A call with `--numbers`: the host speaks JSON numbers.
fn call_numbers(src: &str, function: &str, arguments: &str) -> CallReport {
    let options = RunOptions::default();
    call_source_with("test.sfr", src, function, arguments, &options, true)
}

/// Every place a decimal or an amount can stand in: the type, and a value of
/// it with `N` where the number is.
const DECIMAL_PLACES: [(&str, &str, &str); 13] = [
    ("decimal", "N", "$.x"),
    ("money", r#"{"amount": N, "currency": "EUR"}"#, "$.x.amount"),
    (
        "money[EUR]",
        r#"{"amount": N, "currency": "EUR"}"#,
        "$.x.amount",
    ),
    ("Rate", r#"{"of": N, "net": null}"#, "$.x.of"),
    (
        "Rate",
        r#"{"of": "1", "net": {"amount": N, "currency": "EUR"}}"#,
        "$.x.net.amount",
    ),
    ("[decimal]", r#"["1", N]"#, "$.x[1]"),
    ("(int, decimal)", "[1, N]", "$.x[1]"),
    ("Map[string, decimal]", r#"{"USD": N}"#, "$.x.USD"),
    ("Option[decimal]", "N", "$.x"),
    ("Kind", r#"{"Percent": {"of": N}}"#, "$.x.Percent.of"),
    (
        "Result[money[EUR], string]",
        r#"{"Ok": {"value": {"amount": N, "currency": "EUR"}}}"#,
        "$.x.Ok.value.amount",
    ),
    ("&decimal", "N", "$.x"),
    (
        "[Option[Rate]]",
        r#"[null, {"of": N, "net": null}]"#,
        "$.x[1].of",
    ),
];

const DECIMAL_TYPES: &str = "struct Rate {\n    of: decimal,\n    net: Option[money[EUR]]\n}\n\nenum Kind {\n    Free,\n    Percent(of: decimal)\n}\n\n";

#[test]
fn a_number_is_refused_wherever_a_decimal_or_an_amount_is_expected() {
    for (ty, value, path) in DECIMAL_PLACES {
        let src = format!("{DECIMAL_TYPES}@entry\nf(x: {ty}) -> string {{\n    echo(\"ran\")\n    return \"read\"\n}}\n");
        let with = |number: &str| format!("{{\"x\": {}}}", value.replace('N', number));
        returns_after_echo(&src, &with("\"12.50\""));
        for number in ["12.50", "0", "-3", "1e2"] {
            let d = refused(&src, "f", &with(number), "SFR-E0122");
            let or_null = if ty.starts_with("Option") {
                " or null"
            } else {
                ""
            };
            let expected = format!("{path}: expected a decimal as a string, such as \"19.99\"{or_null}, found the number {number}: a JSON number may have lost digits in a float before it got here (line 1, column ");
            assert!(d.message.contains(&expected), "{ty}: {}", d.message);
            let fix = d.suggested_fix.unwrap();
            assert!(fix.contains("`\"19.99\"`"), "{fix}");
            assert!(fix.contains("`--numbers`"), "{fix}");
            assert!(fix.contains("Nothing of `f` ran."), "{fix}");
            // The host that speaks numbers is taken at its word.
            let report = call_numbers(&src, "f", &with(number));
            assert_eq!(report.status, CallStatus::Returned, "{ty}: {report:?}");
        }
        // It may write strings too.
        let report = call_numbers(&src, "f", &with("\"12.50\""));
        assert_eq!(report.status, CallStatus::Returned, "{ty}: {report:?}");
    }
}

fn returns_after_echo(src: &str, arguments: &str) {
    let report = call(src, "f", arguments);
    assert_eq!(report.result.as_deref(), Some("\"read\""), "{report:?}");
    assert_eq!(report.stdout, "ran\n");
}

/// What a sender's binary float made of 90071992547409.93 and of 0.1 + 0.2:
/// every digit is read, and no reader could tell that they are not the ones
/// that were meant.
#[test]
fn a_number_that_a_float_damaged_is_refused_and_not_taken_for_money() {
    let src = "@entry\npay(due: money[EUR]) -> money[EUR] {\n    return due\n}\n\n@entry\nrate(r: decimal) -> decimal {\n    return r\n}\n";
    assert_eq!(90071992547409.93_f64.to_string(), "90071992547409.94");
    let due = r#"{"due": {"amount": 90071992547409.94, "currency": "EUR"}}"#;
    let d = refused(src, "pay", due, "SFR-E0122");
    assert!(
        d.message
            .contains("$.due.amount: expected a decimal as a string"),
        "{}",
        d.message
    );
    assert!(
        d.message.contains("found the number 90071992547409.94"),
        "{}",
        d.message
    );
    assert_eq!(d.expected_type.as_deref(), Some("money[EUR]"));
    assert_eq!((0.1_f64 + 0.2).to_string(), "0.30000000000000004");
    let r = r#"{"r": 0.30000000000000004}"#;
    let d = refused(src, "rate", r, "SFR-E0122");
    assert!(
        d.message.contains("$.r: expected a decimal"),
        "{}",
        d.message
    );
    // As strings, the digits that were meant.
    returns(
        src,
        "pay",
        r#"{"due": {"amount": "90071992547409.93", "currency": "EUR"}}"#,
        r#"{"amount":"90071992547409.93","currency":"EUR"}"#,
    );
    returns(src, "rate", r#"{"r": "0.3"}"#, "\"0.3\"");
    // With `--numbers` the damage goes unnoticed: the host answers for it.
    assert_eq!(
        call_numbers(src, "pay", due).result.as_deref(),
        Some(r#"{"amount":90071992547409.94,"currency":"EUR"}"#)
    );
    assert_eq!(
        call_numbers(src, "rate", r).result.as_deref(),
        Some("0.30000000000000004")
    );
}

/// 2^53 + 1 is sent as 2^53 by a program that keeps numbers as floats: from
/// there on, a whole number may be another one than was meant.
#[test]
fn a_whole_number_that_a_float_may_have_changed_is_refused() {
    assert_eq!(9007199254740993_i64 as f64 as i64, 9007199254740992);
    let src = "struct Order {\n    id: int,\n    parts: [int]\n}\n\n@entry\nf(id: int) -> int {\n    return id\n}\n\n@entry\ng(order: Option[Order], by_name: Option[Map[string, int]]) -> string {\n    return \"read\"\n}\n\n@entry\nlarge() -> int {\n    return 9007199254740993\n}\n\n@entry\ndocument(text: string) -> Result[int, string] {\n    return from_json(text)\n}\n";
    for safe in ["9007199254740991", "-9007199254740991", "0", "-0"] {
        let back = if safe == "-0" { "0" } else { safe };
        returns(src, "f", &format!("{{\"id\": {safe}}}"), back);
    }
    for unsafe_one in [
        "9007199254740992",
        "-9007199254740992",
        "9007199254740993",
        "9223372036854775807",
        "-9223372036854775808",
    ] {
        let arguments = format!("{{\"id\": {unsafe_one}}}");
        let d = refused(src, "f", &arguments, "SFR-E0122");
        let says = format!("$.id: expected an int from -9007199254740991 to 9007199254740991, found the number {unsafe_one}: a JSON number may have lost digits");
        assert!(d.message.contains(&says), "{}", d.message);
        let fix = d.suggested_fix.unwrap();
        assert!(
            fix.contains("declare a `string`") && fix.contains("`--numbers`"),
            "{fix}"
        );
        // A host that keeps every digit says so.
        assert_eq!(
            call_numbers(src, "f", &arguments).result.as_deref(),
            Some(unsafe_one)
        );
    }
    // At any depth.
    for (arguments, path) in [
        (
            r#"{"order": {"id": 9007199254740993, "parts": []}}"#,
            "$.order.id",
        ),
        (
            r#"{"order": {"id": 1, "parts": [1, 9007199254740993]}}"#,
            "$.order.parts[1]",
        ),
        (r#"{"by_name": {"a": 9007199254740993}}"#, "$.by_name"),
    ] {
        let d = refused(src, "g", arguments, "SFR-E0122");
        assert!(d.message.contains(path), "{}", d.message);
        assert!(d.message.contains("expected an int from"), "{}", d.message);
    }
    // What is no number of 64 bits is refused as before, in both.
    let past = r#"{"id": 9223372036854775808}"#;
    let d = refused(src, "f", past, "SFR-E0122");
    assert!(
        d.message.contains("outside the 64-bit range"),
        "{}",
        d.message
    );
    assert_eq!(call_numbers(src, "f", past).status, CallStatus::Refused);
    // A result, and a document that the program reads itself, are as before.
    returns(src, "large", "{}", "9007199254740993");
    let report = call(src, "document", r#"{"text": "9007199254740993"}"#);
    assert_eq!(report.status, CallStatus::Returned, "{report:?}");
    // A secret, and what stands beside one, do not show what it was: the
    // range is told, and not the number.
    let src = "@entry\nf(id: Option[secret[int]], open: Option[int]) -> int {\n    return 1\n}\n";
    for arguments in [
        r#"{"id": 9007199254777777}"#,
        r#"{"open": 9007199254777777}"#,
    ] {
        let shown = format!("{:?}", refused(src, "f", arguments, "SFR-E0122"));
        assert!(!shown.contains("77777"), "{shown}");
    }
}

#[test]
fn a_schema_gives_an_int_of_the_arguments_the_range_that_is_taken() {
    let src = "@entry\nf(x: int) -> int {\n    return x\n}\n";
    let options = RunOptions::default();
    let ranges = |numbers| {
        let entry = &load_service("test.sfr", src, &options, numbers)
            .unwrap()
            .entries[0];
        let entry = serde_json::to_value(entry).unwrap();
        let of =
            |schema: &serde_json::Value| (schema["minimum"].as_i64(), schema["maximum"].as_i64());
        (
            of(&entry["parameters"][0]["schema"]),
            of(&entry["result"]["schema"]),
        )
    };
    let safe = (Some(-9007199254740991), Some(9007199254740991));
    let whole = (Some(i64::MIN), Some(i64::MAX));
    assert_eq!(ranges(false), (safe, whole));
    assert_eq!(ranges(true), (whole, whole));
}

#[test]
fn a_refused_number_that_is_a_secret_is_not_shown() {
    let src = "struct Pay {\n    who: string,\n    salary: secret[money[EUR]]\n}\n\n@entry\nf(p: Option[Pay], r: Option[secret[decimal]], open: Option[decimal]) -> int {\n    return 1\n}\n";
    for (arguments, path) in [
        (r#"{"r": 7731.25}"#, "$.r"),
        (
            r#"{"p": {"who": "Ada", "salary": {"amount": 7731.25, "currency": "EUR"}}}"#,
            "$.p.salary",
        ),
        // Not a secret itself, in arguments that hold one.
        (r#"{"open": 7731.25}"#, "$.open"),
    ] {
        let d = refused(src, "f", arguments, "SFR-E0122");
        let shown = format!("{d:?}");
        assert!(!shown.contains("7731"), "{shown}");
        assert!(d.message.contains(&format!("{path}: expected ")), "{shown}");
        let fix = d.suggested_fix.unwrap();
        assert!(fix.contains("as a JSON string"), "{fix}");
        assert_eq!(
            call_numbers(src, "f", arguments).status,
            CallStatus::Returned
        );
    }
    // The advice is only for a decimal, and only without `--numbers`.
    let d = refused(src, "f", r#"{"p": 1}"#, "SFR-E0122");
    assert!(!d.suggested_fix.unwrap().contains("--numbers"));
    let report = call_numbers(src, "f", r#"{"r": true}"#);
    let fix = report.diagnostics[0].suggested_fix.clone().unwrap();
    assert!(!fix.contains("--numbers"), "{fix}");
}

/// Text that a program parses itself is the program's: `from_json` reads
/// both forms, in an entry too.
#[test]
fn from_json_of_an_entrys_own_code_reads_numbers_as_before() {
    let src = "struct Rate {\n    of: decimal\n}\n\n@entry\nf(text: string, rate: Rate) -> decimal {\n    inner: Result[decimal, string] := from_json(text)\n    back: Result[decimal, string] := from_json(to_json_numbers(inner.expect(\"read\")))\n    return back.expect(\"round trip\") + rate.of\n}\n";
    returns(
        src,
        "f",
        r#"{"text": "19.99", "rate": {"of": "1"}}"#,
        "\"20.99\"",
    );
    refused(
        src,
        "f",
        r#"{"text": "19.99", "rate": {"of": 1}}"#,
        "SFR-E0122",
    );
}

#[test]
fn a_result_is_its_ok_or_its_err_and_nothing_is_null() {
    returns(VAT, "checked", r#"{"n": 4}"#, r#"{"Ok":{"value":8}}"#);
    let err = call(VAT, "checked", r#"{"n": -1}"#);
    assert!(err.ok, "an Err is an answer, not a diagnostic");
    assert_eq!(err.status, CallStatus::ReturnedErr);
    assert_eq!(err.exit_code(), 4);
    assert_eq!(
        err.result.as_deref(),
        Some(r#"{"Err":{"error":"negative: -1"}}"#)
    );
    assert!(err.diagnostics.is_empty());
    // A function that returns nothing gives `null`; what it echoes is the
    // program's output, kept apart from the result.
    let note = call(VAT, "note", r#"{"text": "hi"}"#);
    assert_eq!(note.result.as_deref(), Some("null"));
    assert_eq!(note.stdout, "noted: hi\n");
}

#[test]
fn an_option_parameter_may_be_left_out_or_null() {
    returns(VAT, "greet", r#"{"name": "Ada"}"#, r#""Ada""#);
    returns(
        VAT,
        "greet",
        r#"{"name": "Ada", "title": null}"#,
        r#""Ada""#,
    );
    returns(
        VAT,
        "greet",
        r#"{"name": "Ada", "title": "Dr."}"#,
        r#""Dr. Ada""#,
    );
}

#[test]
fn the_arguments_are_one_object_of_the_parameters_and_nothing_else() {
    // Unknown, missing, and repeated keys; not an object; extra text.
    let d = refused(VAT, "vat", r#"{"lines": [], "extra": 1}"#, "SFR-E0122");
    assert!(
        d.message
            .contains(r#"$: unknown argument "extra": `vat` takes "lines""#),
        "{}",
        d.message
    );
    let d = refused(VAT, "greet", r#"{"title": "Dr."}"#, "SFR-E0122");
    assert!(
        d.message.contains(r#"missing argument "name" of `greet`"#),
        "{}",
        d.message
    );
    let d = refused(VAT, "checked", r#"{"n": 1, "n": 2}"#, "SFR-E0122");
    assert!(
        d.message.contains(r#"the argument "n" is written twice"#),
        "{}",
        d.message
    );
    let d = refused(VAT, "checked", r#"{"\u006e": 1, "n": 2}"#, "SFR-E0122");
    assert!(d.message.contains("written twice"), "{}", d.message);
    let d = refused(VAT, "checked", "[1]", "SFR-E0122");
    assert!(
        d.message
            .contains("expected an object of the arguments of `checked`"),
        "{}",
        d.message
    );
    refused(VAT, "checked", r#"{"n": 1} {"#, "SFR-E0122");
    refused(VAT, "checked", "", "SFR-E0122");
    let d = refused(VAT, "note", "{}", "SFR-E0122");
    assert!(d.message.contains("missing argument"), "{}", d.message);
    // The fix writes out the object to pass, and points at the parameter.
    let d = refused(VAT, "greet", r#"{"name": 5}"#, "SFR-E0122");
    let fix = d.suggested_fix.clone().unwrap();
    assert!(
        fix.contains(r#"`{"name": <string>, "title": <Option[string]>}`"#),
        "{fix}"
    );
    assert!(fix.contains("`title` may be left out"), "{fix}");
    assert_eq!(d.span.start.line, 29, "{d:?}");
    assert_eq!(d.expected_type.as_deref(), Some("string"));
    assert!(
        d.message.contains("$.name: expected a string"),
        "{}",
        d.message
    );
}

#[test]
fn every_rule_of_json_holds_for_an_argument() {
    let wrong = |net: &str| {
        format!(r#"{{"lines": [{{"description": "a", "net": {net}, "vat_rate": "0.19"}}]}}"#)
    };
    // Another currency, never converted.
    let d = refused(
        VAT,
        "vat",
        &wrong(r#"{"amount": "100.00", "currency": "USD"}"#),
        "SFR-E0122",
    );
    assert!(
        d.message
            .contains("$.lines[0].net.currency: expected an amount in EUR, found one in USD"),
        "{}",
        d.message
    );
    assert_eq!(d.expected_type.as_deref(), Some("[Line]"));
    // Half a cent, never rounded.
    let d = refused(
        VAT,
        "vat",
        &wrong(r#"{"amount": "100.005", "currency": "EUR"}"#),
        "SFR-E0122",
    );
    assert!(
        d.message.contains("finer than the minor unit"),
        "{}",
        d.message
    );
    // An invariant of a struct in an argument.
    let d = refused(
        VAT,
        "vat",
        &wrong(r#"{"amount": "-1.00", "currency": "EUR"}"#),
        "SFR-E0122",
    );
    assert!(
        d.message
            .contains("$.lines[0]: this `Line` does not meet `invariant sign(net) >= 0`"),
        "{}",
        d.message
    );
    // A bare number for an amount, a string for an int, a float for an int.
    refused(VAT, "vat", &wrong("100"), "SFR-E0122");
    refused(VAT, "checked", r#"{"n": "4"}"#, "SFR-E0122");
    refused(VAT, "checked", r#"{"n": 4.0}"#, "SFR-E0122");
    refused(VAT, "checked", r#"{"n": 1e2}"#, "SFR-E0122");
    // Nesting is bounded as for `from_json`, and reported, not a crash.
    let deep = format!(r#"{{"name": {}"x"{}}}"#, "[".repeat(2000), "]".repeat(2000));
    refused(VAT, "greet", &deep, "SFR-E0122");
}

#[test]
fn a_requires_the_arguments_break_is_the_callers_and_an_ensures_the_programs() {
    let d = refused(VAT, "vat", r#"{"lines": []}"#, "SFR-E0122");
    assert_eq!(d.category, sarfarc::Category::Call);
    assert!(
        d.message.contains(
            "the arguments of `vat` do not meet `requires len(lines) > 0` (line 10): lines = []"
        ),
        "{}",
        d.message
    );
    // It points at the rule, in the file.
    assert_eq!(d.span.start.line, 10);
    assert!(d.snippet.contains("requires len(lines) > 0"));
    assert!(d.suggested_fix.unwrap().contains("`len(lines) > 0` holds"));
    // An `ensures` the result breaks is the program's: SFR-E0105, failed.
    let src = "@entry\nhalf(n: int) -> int\n    ensures result * 2 == n\n{\n    return n / 2\n}\n";
    returns(src, "half", r#"{"n": 4}"#, "2");
    let report = call(src, "half", r#"{"n": 5}"#);
    assert_eq!(report.status, CallStatus::Failed);
    assert_eq!(report.exit_code(), 1);
    assert_eq!(report.diagnostics[0].id, "SFR-E0105");
    // So is a `requires` of a function the entry calls: the entry called
    // it wrongly.
    let src = "inner(n: int) -> int\n    requires n > 0\n{\n    return n\n}\n\n@entry\nouter(n: int) -> int {\n    return inner(n - 10)\n}\n";
    let report = call(src, "outer", r#"{"n": 5}"#);
    assert_eq!(report.status, CallStatus::Failed);
    assert_eq!(report.diagnostics[0].id, "SFR-E0105");
    // A run-time error in the body is the program's too.
    let src = "@entry\ndivide(a: int, b: int) -> int {\n    return a / b\n}\n";
    let report = call(src, "divide", r#"{"a": 1, "b": 0}"#);
    assert_eq!(report.status, CallStatus::Failed);
    assert_eq!(report.diagnostics[0].id, "SFR-E0019");
}

#[test]
fn only_an_entry_of_the_file_named_can_be_called() {
    // A function without the mark, one that does not exist, `main`, a
    // built-in, a prelude function, a method: all SFR-E0121, listing the
    // entries.
    for name in [
        "helper",
        "nope",
        "main",
        "len",
        "map",
        "Line.new",
        "<entry input>",
    ] {
        let d = refused(VAT, name, "{}", "SFR-E0121");
        let fix = d.suggested_fix.unwrap();
        assert!(
            fix.contains("`vat(lines: [Line]) -> money[EUR]`"),
            "{name}: {fix}"
        );
        assert!(fix.contains("`note(text: string)`"), "{fix}");
        assert!(!fix.contains("`helper("), "{fix}");
    }
    let d = refused(VAT, "helper", "{}", "SFR-E0121");
    assert!(
        d.message
            .contains("`helper` is not marked `@entry`, so a host cannot call it"),
        "{}",
        d.message
    );
    assert_eq!(d.span.start.line, 38);
    let none = refused(
        "helper(x: int) -> int {\n    return x\n}\n",
        "helper",
        "{}",
        "SFR-E0121",
    );
    assert!(none
        .suggested_fix
        .unwrap()
        .contains("This file has no entry"));
}

#[test]
fn an_entry_of_an_imported_file_is_called_in_its_own_file_only() {
    let dir = std::env::temp_dir().join(format!("sarfar-entry-imports-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "@entry\npub twice(n: int) -> int {\n    return n * 2\n}\n\n@entry\npub same(n: int) -> int {\n    return n + 1000\n}\n",
    )
    .unwrap();
    let main =
        "import \"lib.sfr\" as lib\n\n@entry\nsame(n: int) -> int {\n    return lib.twice(n)\n}\n";
    let path = dir.join("main.sfr");
    std::fs::write(&path, main).unwrap();
    let path = path.to_str().unwrap();
    let options = RunOptions::default();
    let call =
        |function: &str| call_source_with(path, main, function, r#"{"n": 3}"#, &options, false);
    // The file's own `same`, not the library's of the same name.
    assert_eq!(call("same").result.as_deref(), Some("6"));
    for name in ["twice", "lib.twice", "lib.same"] {
        let report = call(name);
        assert_eq!(report.status, CallStatus::Refused, "{name}");
        assert_eq!(report.diagnostics[0].id, "SFR-E0121", "{name}");
    }
    assert!(call("twice").diagnostics[0]
        .message
        .contains("an entry of a file this file imports"));
    // In its own file it is an entry like any other.
    let lib = std::fs::read_to_string(dir.join("lib.sfr")).unwrap();
    let lib_path = dir.join("lib.sfr");
    let report = call_source_with(
        lib_path.to_str().unwrap(),
        &lib,
        "twice",
        r#"{"n": 3}"#,
        &options,
        false,
    );
    assert_eq!(report.result.as_deref(), Some("6"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_arguments_never_become_code() {
    // Text that would be code if it were spliced into source comes back
    // as the same text.
    let src = "@entry\necho_back(text: string) -> string {\n    return text\n}\n";
    for text in [
        r#"\"); echo(\"pwned"#,
        "{panic(\\\"x\\\")}",
        "\\u0022) }\\nmain { echo(1) }",
        "<entry input>",
    ] {
        let arguments = format!(r#"{{"text": "{text}"}}"#);
        let report = call(src, "echo_back", &arguments);
        assert!(report.ok, "{report:?}");
        assert_eq!(report.stdout, "");
        let decoded: serde_json::Value = serde_json::from_str(&arguments).unwrap();
        let back: serde_json::Value =
            serde_json::from_str(report.result.as_deref().unwrap()).unwrap();
        assert_eq!(back, decoded["text"], "{text}");
    }
    // A program cannot name the built-ins a call uses: `<` starts no name.
    let d = statics("main {\n    x := <entry input>()\n}\n");
    assert!(d.iter().all(|d| d.id != "SFR-E0121"));
}

#[test]
fn the_code_written_for_a_call_cannot_be_reached_or_clashed_with() {
    // A test of the program with the name of the code written for the
    // call, parameters and a function named like its locals, a struct
    // and a function of one name: none changes what is called.
    let src = "@entry\nf(entry_arguments: int, entry_a0: int) -> int {\n    return entry_arguments * 10 + entry_a0\n}\n\ntest \"<call of f>\" {\n    assert(false)\n}\n";
    returns(src, "f", r#"{"entry_arguments": 3, "entry_a0": 4}"#, "34");
    let src = "@entry\nentry_arguments(entry_a0: int) -> int {\n    return entry_a0 + 1\n}\n";
    returns(src, "entry_arguments", r#"{"entry_a0": 5}"#, "6");
    let d = statics("struct f {\n    x: int\n}\n\n@entry\nf(x: int) -> int {\n    return x\n}\n");
    assert_eq!(d[0].id, "SFR-E0007");
}

#[test]
fn the_same_call_gives_the_same_bytes() {
    let src = r#"@entry
split_rent(total: money[EUR], weights: [int]) -> [money[EUR]] {
    return allocate(total, weights)
}
"#;
    let arguments = r#"{"total": {"amount": "1000.00", "currency": "EUR"}, "weights": [1, 1, 1]}"#;
    let first = call(src, "split_rent", arguments);
    for _ in 0..5 {
        assert_eq!(call(src, "split_rent", arguments), first);
    }
    assert_eq!(
        first.result.as_deref(),
        Some(
            r#"[{"amount":"333.34","currency":"EUR"},{"amount":"333.33","currency":"EUR"},{"amount":"333.33","currency":"EUR"}]"#
        )
    );
}

#[test]
fn a_borrowed_parameter_is_decoded_and_lent() {
    let src = "struct Box {\n    items: [int]\n}\n\n@entry\ntally(b: &Box, extra: &[int]) -> int {\n    return len(b.items) + len(extra)\n}\n";
    returns(
        src,
        "tally",
        r#"{"b": {"items": [1, 2]}, "extra": [3]}"#,
        "3",
    );
    let info = entries_source_with("test.sfr", src, &RunOptions::default());
    assert!(info.entries[0].parameters[0].lent);
    assert_eq!(info.entries[0].parameters[0].ty, "Box");
}

#[test]
fn a_secret_argument_is_a_secret_inside_and_never_quoted() {
    let src = r#"struct Payment {
    customer: string,
    account: secret[string]
}

@entry
last4(p: Payment, pin: secret[int]) -> string
    requires pin != secret(0)
{
    return mask(p.account, 4)
}
"#;
    let account = "DE89370400440532013000";
    let ok = format!(r#"{{"p": {{"customer": "ACME", "account": "{account}"}}, "pin": 1234}}"#);
    returns(src, "last4", &ok, r#""****3000""#);
    // Wrong shapes of a secret: nothing of the value in the message.
    for bad in [
        format!(r#"{{"p": {{"customer": "ACME", "account": ["{account}"]}}, "pin": 1}}"#),
        format!(r#"{{"p": {{"customer": "ACME", "account": {{"{account}": 1}}}}, "pin": 1}}"#),
        format!(r#"{{"p": {{"customer": "ACME", "account": "{account}"}}, "pin": "{account}"}}"#),
    ] {
        let d = refused(src, "last4", &bad, "SFR-E0122");
        let shown = format!("{d:?}");
        assert!(!shown.contains("DE8937"), "{shown}");
        assert!(shown.contains("<secret>"), "{shown}");
    }
    // A `requires` about a secret shows `<secret>`.
    let zero = format!(r#"{{"p": {{"customer": "ACME", "account": "{account}"}}, "pin": 0}}"#);
    let d = refused(src, "last4", &zero, "SFR-E0122");
    assert!(d.message.ends_with("pin = <secret>"), "{}", d.message);
}

#[test]
fn an_entry_returns_no_secret_and_the_fix_compiles_and_computes_the_same() {
    let card = "struct Card {\n    holder: string,\n    number: secret[string],\n    limit: money[EUR],\n    tries: int := 3\n}\n\n";
    // Every way a result's type can hold a secret.
    for ret in [
        "Card",
        "[Card]",
        "Option[Card]",
        "Result[Card, string]",
        "(int, Card)",
        "Map[string, Card]",
        "secret[string]",
        "Result[int, secret[string]]",
    ] {
        let src = format!("{card}@entry\nget(c: Card) -> {ret} {{\n    return panic(\"x\")\n}}\n");
        let d = statics(&src);
        assert!(
            d.iter()
                .any(|d| d.id == "SFR-E0117" && d.message.contains("the entry `get` would return")),
            "{ret}: {}",
            render_human(&d)
        );
    }
    // A struct with secret fields: the fix writes the struct to return
    // without them. Pasted back, it checks, and the call returns the
    // same holder and limit the struct held.
    let src = format!("{card}@entry\nget(c: Card) -> Card {{\n    return c\n}}\n");
    let d = statics(&src);
    let fix = d[0].suggested_fix.clone().unwrap();
    assert!(
        fix.contains("declare `struct CardData { holder: string, limit: money[EUR], tries: int := 3 }`, write `-> CardData` as the result type, and return `CardData(holder: value.holder, limit: value.limit, tries: value.tries)`"),
        "{fix}"
    );
    let decl = "struct CardData { holder: string, limit: money[EUR], tries: int := 3 }";
    let fixed = format!(
        "{card}{decl}\n\n@entry\nget(c: Card) -> CardData {{\n    value := c\n    return CardData(holder: value.holder, limit: value.limit, tries: value.tries)\n}}\n"
    );
    returns(
        &fixed,
        "get",
        r#"{"c": {"holder": "Ada", "number": "4111111111111111", "limit": {"amount": "12.34", "currency": "EUR"}, "tries": 5}}"#,
        r#"{"holder":"Ada","limit":{"amount":"12.34","currency":"EUR"},"tries":5}"#,
    );
    // Revealed in a file that declares it, a secret's plain value may be
    // returned: the type returned is plain.
    let revealed = format!(
        "@allow(reveal)\n\n{card}@entry\nnumber(c: Card) -> string {{\n    return reveal(c.number)\n}}\n"
    );
    returns(
        &revealed,
        "number",
        r#"{"c": {"holder": "Ada", "number": "4111", "limit": {"amount": "1.00", "currency": "EUR"}}}"#,
        r#""4111""#,
    );
}

#[test]
fn a_mark_that_cannot_be_called_is_refused_before_anything_runs() {
    // Generic: the fix, pasted back, checks and computes the same count.
    let src = "size_of[T](xs: [T]) -> int {\n    return len(xs)\n}\n\n@entry\nfirst[T](xs: [T]) -> int {\n    return size_of(xs)\n}\n";
    let d = statics(src);
    assert_eq!(d[0].id, "SFR-E0120");
    let fix = d[0].suggested_fix.clone().unwrap();
    assert!(
        fix.contains("`first_entry(xs: [<type>]) -> int { return first(xs) }`"),
        "{fix}"
    );
    let fixed = src.replace("@entry\nfirst", "first")
        + "\n@entry\nfirst_entry(xs: [string]) -> int { return first(xs) }\n";
    let fixed = format_source("test.sfr", &fixed).unwrap();
    returns(&fixed, "first_entry", r#"{"xs": ["a", "b"]}"#, "2");
    // `&mut`: the fix takes the value and returns it.
    let src = "@entry\nbump(n: &mut int) {\n    n = n + 1\n}\n";
    let d = statics(src);
    assert_eq!(d[0].id, "SFR-E0120");
    assert!(d[0]
        .suggested_fix
        .clone()
        .unwrap()
        .contains("`n: int` here, and `-> int`"));
    returns(
        "@entry\nbump(n: int) -> int {\n    return n + 1\n}\n",
        "bump",
        r#"{"n": 1}"#,
        "2",
    );
    // A call of a mark that does not check reports the checker's error,
    // and nothing runs.
    let report = call(src, "bump", r#"{"n": 1}"#);
    assert_eq!(report.status, CallStatus::DoesNotCheck);
    assert_eq!(report.diagnostics[0].id, "SFR-E0120");
    // Types JSON cannot carry, at the parameter and at the result.
    for (sig, part) in [
        (
            "f(m: Map[int, string]) -> int {\n    return 0\n}",
            "Map[int, string]",
        ),
        (
            "f(g: fn(int) -> int) -> int {\n    return 0\n}",
            "fn(int) -> int",
        ),
        ("f(r: range) -> int {\n    return 0\n}", "range"),
        (
            "f(n: int) -> fn(int) -> int {\n    return fn(x: int) -> int { x }\n}",
            "fn(int) -> int",
        ),
    ] {
        let d = statics(&format!("@entry\n{sig}\n"));
        assert!(
            d.iter()
                .any(|d| d.id == "SFR-E0114" && d.actual_type.as_deref() == Some(part)),
            "{sig}: {}",
            render_human(&d)
        );
    }
    // On anything but a top-level function.
    for (src, what) in [
        ("@entry\nstruct S {\n    x: int\n}\n", "a struct"),
        ("@entry\nconst N := 1\n", "a constant"),
        ("@entry\nmain {\n    echo(1)\n}\n", "`main`"),
        ("@entry\ntest \"t\" {\n    assert(true)\n}\n", "a test"),
        ("struct S {\n    x: int\n}\n\nimpl S {\n    @entry\n    get(self: &S) -> int {\n        return self.x\n    }\n}\n", "a method"),
        ("@entry\n@entry\nf() {\n}\n", "twice"),
    ] {
        let d = statics(src);
        assert_eq!(d[0].id, "SFR-E0120", "{src}");
        assert!(d[0].message.contains(what), "{what}: {}", d[0].message);
    }
    // `entry` is an ordinary name everywhere else.
    let src = "entry(entry: int) -> int {\n    return entry\n}\n\nmain {\n    entry := entry(1)\n    echo(entry)\n}\n";
    assert!(check_source("test.sfr", src).ok);
}

#[test]
fn the_formatter_keeps_the_mark_on_its_own_line() {
    let src = "@entry   // a host calls this\npub f(x: int) -> int\n    requires x > 0\n{\n    return x\n}\n";
    let once = format_source("test.sfr", src).unwrap();
    assert_eq!(
        once,
        "// a host calls this\n@entry\npub f(x: int) -> int\n    requires x > 0\n{\n    return x\n}\n"
    );
    assert_eq!(format_source("test.sfr", &once).unwrap(), once);
    // `pub` before the mark is the same function.
    let other = format_source(
        "test.sfr",
        "pub @entry\nf(x: int) -> int {\n    return x\n}\n",
    );
    assert_eq!(
        other.unwrap(),
        "@entry\npub f(x: int) -> int {\n    return x\n}\n"
    );
}

#[test]
fn a_call_gets_no_access_the_run_does_not_grant() {
    let dir = std::env::temp_dir().join(format!("sarfar-entry-access-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let data = dir.join("rates.json");
    std::fs::write(&data, "{\"USD\": \"1.08\"}").unwrap();
    let path = sarfarc::paths::canonicalize(&data)
        .unwrap()
        .display()
        .to_string();
    let path = path.replace('\\', "\\\\");
    let src = format!("@entry\nload() -> string {{\n    return match read_file(\"{path}\") {{\n        Ok(value) {{ value }}\n        Err(error) {{ \"refused: {{error}}\" }}\n    }}\n}}\n");
    let report = call(&src, "load", "{}");
    assert!(
        report
            .result
            .as_deref()
            .unwrap()
            .starts_with("\"refused: permission denied"),
        "{report:?}"
    );
    let granted = RunOptions {
        read: Access::Everywhere,
        ..RunOptions::default()
    };
    let report = call_source_with("test.sfr", &src, "load", "{}", &granted, false);
    assert_eq!(report.result.as_deref(), Some(r#""{\"USD\": \"1.08\"}""#));
    // `@allow` applies: a declaration the run does not grant stops the
    // call before it starts, and the mark grants nothing.
    let declared = format!("@allow(read)\n\n{src}");
    let report = call(&declared, "load", "{}");
    assert_eq!(report.status, CallStatus::DoesNotStart);
    assert_eq!(report.diagnostics[0].id, "SFR-E0076");
    assert_eq!(report.capabilities.len(), 1);
    // The environment, likewise.
    let src = "@entry\nhome() -> Option[string] {\n    return env(\"HOME\")\n}\n";
    let report = call(src, "home", "{}");
    assert_eq!(report.status, CallStatus::Failed);
    assert_eq!(report.diagnostics[0].id, "SFR-E0094");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_step_limit_applies_to_the_call() {
    let src = "@entry\nspin(n: int) -> int {\n    mut i := 0\n    while true {\n        i = i + n\n    }\n    return i\n}\n";
    let limited = RunOptions {
        max_steps: Some(10_000),
        ..RunOptions::default()
    };
    let report = call_source_with("test.sfr", src, "spin", r#"{"n": 1}"#, &limited, false);
    assert_eq!(report.status, CallStatus::Failed);
    assert_eq!(report.diagnostics[0].id, "SFR-E0064");
    // The decode itself counts: a large argument under a small limit.
    let src = "@entry\nsize(xs: [int]) -> int {\n    return len(xs)\n}\n";
    let big = format!("{{\"xs\": [{}]}}", vec!["1"; 50_000].join(","));
    let report = call_source_with("test.sfr", src, "size", &big, &limited, false);
    assert_eq!(report.status, CallStatus::Failed);
    assert_eq!(report.diagnostics[0].id, "SFR-E0064");
    // A stop in the code written for the call points at the function.
    assert_eq!(report.diagnostics[0].span.start.line, 2);
    assert_eq!(report.diagnostics[0].file, "test.sfr");
}

#[test]
fn constants_are_computed_before_the_arguments_are_decoded() {
    let src = "const RATE := 19d / 100d\n\n@entry\nvat(net: decimal) -> decimal {\n    return mul(net, RATE, 2, Rounding.HalfUp)\n}\n";
    returns(src, "vat", r#"{"net": "10.00"}"#, r#""1.90""#);
}

#[test]
fn entries_are_listed_with_their_types_schemas_and_contracts() {
    let report = entries_source_with("test.sfr", VAT, &RunOptions::default());
    assert!(report.ok);
    let names: Vec<&str> = report.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["vat", "checked", "greet", "note"]);
    let vat = &report.entries[0];
    assert_eq!(vat.signature, "vat(lines: [Line]) -> money[EUR]");
    assert_eq!(
        vat.contracts,
        ["requires len(lines) > 0", "ensures sign(result) >= 0"]
    );
    let schema = serde_json::to_value(&vat.parameters[0].schema).unwrap();
    assert_eq!(schema["type"], "array");
    assert_eq!(schema["items"]["$ref"], "#/$defs/Line");
    let line = &schema["$defs"]["Line"];
    assert_eq!(line["additionalProperties"], false);
    assert_eq!(
        line["required"],
        serde_json::json!(["description", "net", "vat_rate"])
    );
    assert_eq!(
        line["properties"]["net"]["properties"]["currency"]["const"],
        "EUR"
    );
    let result = serde_json::to_value(&vat.result).unwrap();
    assert_eq!(result["type"], "money[EUR]");
    let greet = &report.entries[2];
    assert!(greet.parameters[0].required);
    assert!(!greet.parameters[1].required);
    assert!(report.entries[1].returns_result);
    assert_eq!(report.entries[3].result, None);
    // A program that does not check lists nothing, with its diagnostics.
    let broken = entries_source_with(
        "test.sfr",
        "@entry\nf() -> int {\n}\n",
        &RunOptions::default(),
    );
    assert!(!broken.ok);
    assert!(broken.entries.is_empty());
    assert!(!broken.diagnostics.is_empty());
}

#[test]
fn check_and_run_report_the_marks_and_run_main_as_before() {
    let report = run_source_with("test.sfr", VAT, &RunOptions::default());
    assert!(report.ok);
    assert_eq!(report.stdout, "main ran\n");
    let symbols = sarfarc::file_symbols("test.sfr", VAT).unwrap();
    let vat = symbols.iter().find(|s| s.name == "vat").unwrap();
    assert_eq!(vat.signature, "@entry vat(lines: [Line]) -> money[EUR]");
    let helper = symbols.iter().find(|s| s.name == "helper").unwrap();
    assert_eq!(helper.signature, "helper(x: int) -> int");
}

#[test]
fn read_input_reads_all_of_standard_input() {
    let src = "main {\n    first := read_line()\n    rest := read_input()\n    echo(first)\n    echo(rest)\n    echo(read_input())\n}\n";
    let options = RunOptions {
        stdin: Input::Text("one\r\ntwo\n{\"a\": 1}\n".into()),
        ..RunOptions::default()
    };
    let report = run_source_with("test.sfr", src, &options);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(
        report.stdout,
        "Option.Some(value: \"one\")\nResult.Ok(value: \"two\\n{\\\"a\\\": 1}\\n\")\nResult.Ok(value: \"\")\n"
    );
    // A contract cannot read it: it is input.
    let d = statics("f(n: int) -> int\n    requires len(read_input().unwrap_or(\"\")) > n\n{\n    return n\n}\n\nmain {\n    echo(f(1))\n}\n");
    assert_eq!(d[0].id, "SFR-E0106");
}

#[test]
fn the_canary_never_comes_back_from_a_call() {
    let options = RunOptions::default();
    let mut calls = 0;
    for program in canary::corpus() {
        for (function, arguments) in canary::calls(&program) {
            let path = program.path.display().to_string();
            let report = call_source_with(
                &path,
                &program.source,
                &function,
                &arguments,
                &options,
                false,
            );
            let seen = format!(
                "{report:?}\n{}\n{}",
                render_human(&report.diagnostics),
                serde_json::to_string(&report).unwrap()
            );
            canary::assert_absent(&seen, &format!("{} {function}", program.name));
            calls += 1;
        }
    }
    assert!(calls >= 10, "the corpus has calls of entries");
}

#[test]
fn a_malformed_document_never_quotes_text_when_its_type_holds_a_secret() {
    // v0.78 review (HIGH): a syntax error near a secret's value was
    // reported at `$` with a piece of the text, before the decoder knew
    // the place was a secret's.
    let src = "struct Acct {\n    iban: secret[string],\n    owner: string\n}\n\n@entry\nsn(account: secret[int], n: int) -> int {\n    return n\n}\n\n@entry\nsa(accts: [secret[string]], o: Option[secret[string]], a: Acct) -> int {\n    return len(accts)\n}\n";
    for (args, kind) in [
        (r#"{"account":4111-1111-1111-1111,"n":1}"#, "found a number"),
        (r#"{"account":"4111111111111111" 4444,"n":1}"#, "<secret>"),
        (r#"{"account":1SECRETMARK_zq81,"n":1}"#, "found a word"),
        (r#"{"account":12,"n":6} SECRETMARK"#, "found a word"),
        (r#"{"account":"SECRETMARK"#, "<secret>"),
        (r#"{"account":12,"n":SECRETMARK}"#, "found a word"),
        (r#"{"account":12,"n":"SECRETMARK"}"#, "found a string"),
    ] {
        let d = refused(src, "sn", args, "SFR-E0122");
        let shown = format!("{d:?}");
        for leak in ["1111", "4444", "SECRETMARK"] {
            assert!(!shown.contains(leak), "{args}: {shown}");
        }
        assert!(d.message.contains(kind), "{args}: {}", d.message);
    }
    // A value of the wrong kind where the type holds a secret: `<secret>`.
    for args in [
        r#"{"accts": "SECRETMARK", "o": null, "a": {"iban": "x", "owner": "y"}}"#,
        r#"{"accts": [], "o": ["SECRETMARK"], "a": {"iban": "x", "owner": "y"}}"#,
        r#"{"accts": [], "o": null, "a": "SECRETMARK"}"#,
    ] {
        let d = refused(src, "sa", args, "SFR-E0122");
        assert!(!d.message.contains("SECRETMARK"), "{}", d.message);
        assert!(d.message.contains("<secret>"), "{}", d.message);
    }
    // The same rule for `from_json` in a program.
    let program = "struct Acct {\n    iban: secret[string],\n    owner: string\n}\n\nmain {\n    match Acct.from_json(\"\\{\\\"iban\\\": 4111-1111-1111\\}\") {\n        Ok(value) { echo(redact(value)) }\n        Err(error) { echo(error) }\n    }\n}\n";
    let report = run_source_with("test.sfr", program, &RunOptions::default());
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert!(!report.stdout.contains("1111"), "{}", report.stdout);
    assert!(report.stdout.contains("<secret>"), "{}", report.stdout);
}

// ------------------------------------------------- schema against decoder (v0.78 review)

/// The subset of JSON Schema (2020-12) `sarfar_entries` emits, checked
/// by hand: every keyword it writes is known here, and an unknown one
/// fails the test, so the check cannot pass by ignoring a rule.
fn schema_accepts(
    schema: &serde_json::Value,
    root: &serde_json::Value,
    v: &serde_json::Value,
) -> bool {
    use serde_json::Value;
    let Value::Object(keywords) = schema else {
        return schema == &Value::Bool(true);
    };
    for (key, rule) in keywords {
        let ok = match key.as_str() {
            "$ref" => {
                let name = rule.as_str().unwrap().strip_prefix("#/$defs/").unwrap();
                let name = name.replace("~1", "/").replace("~0", "~");
                let def = root["$defs"]
                    .get(&name)
                    .unwrap_or_else(|| panic!("no $defs entry {name}"));
                schema_accepts(def, root, v)
            }
            "$defs" | "description" | "format" => true,
            "type" => {
                let kinds: Vec<&str> = match rule {
                    Value::String(s) => vec![s.as_str()],
                    Value::Array(a) => a.iter().map(|k| k.as_str().unwrap()).collect(),
                    _ => panic!("type {rule}"),
                };
                kinds.iter().any(|kind| match *kind {
                    "integer" => {
                        v.is_i64() || v.is_u64() || v.as_f64().is_some_and(|x| x.fract() == 0.0)
                    }
                    "number" => v.is_number(),
                    "string" => v.is_string(),
                    "boolean" => v.is_boolean(),
                    "null" => v.is_null(),
                    "array" => v.is_array(),
                    "object" => v.is_object(),
                    other => panic!("type {other}"),
                })
            }
            "const" => v == rule,
            "enum" => rule.as_array().unwrap().contains(v),
            "minimum" | "maximum" => match v {
                Value::Number(n) => {
                    let exact = |n: &serde_json::Number| {
                        n.as_i64().map(i128::from).or(n.as_u64().map(i128::from))
                    };
                    let Value::Number(bound) = rule else { panic!() };
                    let below = match (exact(n), exact(bound)) {
                        (Some(a), Some(b)) => a < b,
                        _ => n.as_f64().unwrap() < bound.as_f64().unwrap(),
                    };
                    let above = match (exact(n), exact(bound)) {
                        (Some(a), Some(b)) => a > b,
                        _ => n.as_f64().unwrap() > bound.as_f64().unwrap(),
                    };
                    if key == "minimum" {
                        !below
                    } else {
                        !above
                    }
                }
                _ => true,
            },
            "pattern" => match v {
                Value::String(s) => match rule.as_str().unwrap() {
                    p if p == sarfarc::entry::DECIMAL_PATTERN => {
                        serde_json::from_str::<serde_json::Number>(s).is_ok()
                            && !s.starts_with('+')
                            && s.trim() == s
                    }
                    p if p == sarfarc::entry::DATE_PATTERN => {
                        let b = s.as_bytes();
                        b.len() == 10
                            && b[4] == b'-'
                            && b[7] == b'-'
                            && b.iter()
                                .enumerate()
                                .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
                    }
                    other => panic!("pattern {other}"),
                },
                _ => true,
            },
            "properties" => match v {
                Value::Object(members) => rule.as_object().unwrap().iter().all(|(name, sub)| {
                    members
                        .get(name)
                        .is_none_or(|value| schema_accepts(sub, root, value))
                }),
                _ => true,
            },
            "required" => match v {
                Value::Object(members) => rule
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|name| members.contains_key(name.as_str().unwrap())),
                _ => true,
            },
            "additionalProperties" => match v {
                Value::Object(members) => {
                    let declared = keywords.get("properties").and_then(Value::as_object);
                    members.iter().all(|(name, value)| {
                        if declared.is_some_and(|d| d.contains_key(name)) {
                            return true;
                        }
                        match rule {
                            Value::Bool(b) => *b,
                            sub => schema_accepts(sub, root, value),
                        }
                    })
                }
                _ => true,
            },
            "propertyNames" => {
                assert_eq!(rule, &serde_json::json!({"format": "date"}));
                true
            }
            "items" => match v {
                Value::Array(items) => {
                    let skip = keywords
                        .get("prefixItems")
                        .and_then(Value::as_array)
                        .map_or(0, Vec::len);
                    items.iter().skip(skip).all(|item| match rule {
                        Value::Bool(b) => *b,
                        sub => schema_accepts(sub, root, item),
                    })
                }
                _ => true,
            },
            "prefixItems" => match v {
                Value::Array(items) => rule
                    .as_array()
                    .unwrap()
                    .iter()
                    .zip(items)
                    .all(|(sub, item)| schema_accepts(sub, root, item)),
                _ => true,
            },
            "minItems" => v
                .as_array()
                .is_none_or(|a| a.len() as u64 >= rule.as_u64().unwrap()),
            "maxItems" => v
                .as_array()
                .is_none_or(|a| a.len() as u64 <= rule.as_u64().unwrap()),
            "uniqueItems" => v
                .as_array()
                .is_none_or(|a| a.iter().enumerate().all(|(i, x)| !a[..i].contains(x))),
            "anyOf" | "allOf" | "oneOf" => {
                let passed = rule
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|sub| schema_accepts(sub, root, v))
                    .count();
                let all = rule.as_array().unwrap().len();
                match key.as_str() {
                    "anyOf" => passed > 0,
                    "allOf" => passed == all,
                    _ => passed == 1,
                }
            }
            other => panic!("the validator does not know `{other}`"),
        };
        if !ok {
            return false;
        }
    }
    true
}

#[test]
fn a_schema_never_refuses_what_the_decoder_accepts() {
    let decls = "struct Gen[T] {\n    v: T\n}\n\nstruct Line {\n    net: money[EUR],\n    note: Option[string],\n    count: int := 1\n    invariant count > 0\n}\n\nenum Status {\n    Draft,\n    Posted(on: date)\n}\n\n";
    let types = [
        "int",
        "float",
        "decimal",
        "money",
        "money[EUR]",
        "date",
        "string",
        "bool",
        "[int]",
        "Set[string]",
        "(int, string)",
        "Map[string, int]",
        "Map[date, int]",
        "Option[int]",
        "secret[string]",
        "Line",
        "Status",
        "(Gen[int], Gen[string])",
        "(Result[int, string], Result[string, int])",
        "[Option[decimal]]",
        "secret[decimal]",
        "Map[string, money]",
        "Result[decimal, money[EUR]]",
    ];
    let candidates = [
        "0",
        "-1",
        "1.5",
        "1e2",
        "1.0",
        "-0",
        "9223372036854775807",
        "9223372036854775808",
        "-9223372036854775808",
        "1e308",
        "-1e308",
        "\"19.99\"",
        "\"1e-2\"",
        "\" 1\"",
        "\"+1\"",
        "19.99",
        "19.999",
        "\"abc\"",
        "true",
        "null",
        "[]",
        "[1, 2]",
        "[1, 1]",
        "[\"a\", \"b\"]",
        "[\"a\", \"a\"]",
        "[1, \"a\"]",
        "[null, \"1.5\", 2]",
        "{}",
        r#"{"amount": "1.00", "currency": "EUR"}"#,
        r#"{"amount": "1.005", "currency": "EUR"}"#,
        r#"{"amount": 1, "currency": "USD"}"#,
        r#"{"amount": "1", "currency": "XXX"}"#,
        r#"{"amount": "1", "currency": "JPY"}"#,
        r#"{"amount": "1", "currency": "EUR", "x": 1}"#,
        "\"2026-12-15\"",
        "\"2026-02-30\"",
        "\"0000-01-01\"",
        "\"9999-12-31\"",
        r#"{"a": 1}"#,
        r#"{"2026-01-01": 1}"#,
        "\"Draft\"",
        r#"{"Posted": {"on": "2026-12-15"}}"#,
        r#"{"Posted": {}}"#,
        r#"[{"v": 1}, {"v": "a"}]"#,
        r#"[{"v": "a"}, {"v": 1}]"#,
        r#"[{"Ok": {"value": 1}}, {"Err": {"error": 2}}]"#,
        r#"[{"Err": {"error": "x"}}, {"Ok": {"value": "s"}}]"#,
        r#"[{"Ok": {"value": "s"}}, {"Ok": {"value": 1}}]"#,
        r#"{"net": {"amount": "1.00", "currency": "EUR"}}"#,
        r#"{"net": {"amount": "1.00", "currency": "EUR"}, "note": null, "count": 0}"#,
        r#"{"net": {"amount": "1.00", "currency": "EUR"}, "note": "n", "count": 2}"#,
        r#"{"net": {"amount": "1.00", "currency": "USD"}}"#,
        r#"{"net": {"amount": 1.00, "currency": "EUR"}}"#,
        "[null, \"1.5\"]",
        r#"{"a": {"amount": 1.5, "currency": "EUR"}}"#,
        r#"{"a": {"amount": "1.5", "currency": "EUR"}}"#,
        r#"{"Ok": {"value": 1.5}}"#,
        r#"{"Ok": {"value": "1.5"}}"#,
        r#"{"Err": {"error": {"amount": 1, "currency": "EUR"}}}"#,
    ];
    let (mut accepted, mut both_refuse) = (0, 0);
    // Without `--numbers`, and with it the types that hold a decimal, each
    // with the schema that is published.
    let holds_decimal = |ty: &&&str| {
        ["decimal", "money", "Line"]
            .iter()
            .any(|part| ty.contains(part))
    };
    let with = types.iter().filter(holds_decimal).map(|ty| (ty, true));
    for (ty, numbers) in types.iter().map(|ty| (ty, false)).chain(with) {
        let src = format!("{decls}@entry\nf(x: {ty}) -> int {{\n    return 0\n}}\n");
        let options = RunOptions::default();
        let entries = load_service("test.sfr", &src, &options, numbers)
            .unwrap_or_else(|diagnostics| panic!("{ty}: {}", render_human(&diagnostics)))
            .entries;
        let schema = serde_json::to_value(&entries[0].parameters[0].schema).unwrap();
        for doc in candidates {
            let value: serde_json::Value = serde_json::from_str(doc).unwrap();
            let arguments = format!("{{\"x\": {doc}}}");
            let report = if numbers {
                call_numbers(&src, "f", &arguments)
            } else {
                call(&src, "f", &arguments)
            };
            let decoded = report.status == CallStatus::Returned;
            let valid = schema_accepts(&schema, &schema, &value);
            assert!(
                !decoded || valid,
                "the decoder reads {doc} as `{ty}` (numbers: {numbers}), and the schema refuses it:\n{schema:#}"
            );
            // And a schema does not promise a number that is refused.
            assert!(
                !valid || !format!("{report:?}").contains("a JSON number may have lost digits"),
                "the schema takes {doc} for `{ty}`, and the decoder refuses its number:\n{schema:#}"
            );
            if decoded {
                accepted += 1;
            } else if !valid {
                both_refuse += 1;
            }
        }
    }
    // The table exercises both sides.
    assert!(accepted >= 40, "{accepted}");
    assert!(both_refuse >= 400, "{both_refuse}");
}

/// The three forms a schema can give a decimal: a string by default, both in
/// the arguments and a number in the result with `--numbers`.
#[test]
fn a_schema_says_which_form_of_a_decimal_is_taken_and_which_is_written() {
    let src = "@entry\nf(x: decimal, m: money) -> (decimal, money[EUR]) {\n    return (x, money(1d, \"EUR\"))\n}\n";
    let forms = |entry: &sarfarc::entry::EntryInfo| {
        let entry = serde_json::to_value(entry).unwrap();
        let pattern = |schema: &serde_json::Value| {
            (schema["type"].to_string(), schema["pattern"].is_string())
        };
        let result = &entry["result"]["schema"]["prefixItems"];
        [
            pattern(&entry["parameters"][0]["schema"]),
            pattern(&entry["parameters"][1]["schema"]["properties"]["amount"]),
            pattern(&result[0]),
            pattern(&result[1]["properties"]["amount"]),
        ]
    };
    let options = RunOptions::default();
    let string = ("\"string\"".to_string(), true);
    let either = ("[\"string\",\"number\"]".to_string(), true);
    let number = ("\"number\"".to_string(), false);
    let listed = entries_source_with("test.sfr", src, &options);
    assert_eq!(forms(&listed.entries[0]), [(); 4].map(|()| string.clone()));
    let served = |numbers| load_service("test.sfr", src, &options, numbers).unwrap();
    assert_eq!(served(false).entries, listed.entries);
    assert_eq!(
        forms(&served(true).entries[0]),
        [either.clone(), either, number.clone(), number]
    );
    // What is written is what the schema says.
    let arguments = r#"{"x": "1.5", "m": {"amount": "1", "currency": "USD"}}"#;
    returns(
        src,
        "f",
        arguments,
        r#"["1.5",{"amount":"1.00","currency":"EUR"}]"#,
    );
    assert_eq!(
        call_numbers(src, "f", arguments).result.as_deref(),
        Some(r#"[1.5,{"amount":1.00,"currency":"EUR"}]"#)
    );
}

#[test]
fn schema_definitions_are_keyed_by_the_whole_type() {
    let src = "struct Gen[T] {\n    v: T\n}\n\n@entry\nf(x: (Gen[int], Gen[string]), r: (Result[int, string], Result[string, int])) -> int {\n    return 0\n}\n";
    let listed = entries_source_with("test.sfr", src, &RunOptions::default());
    let x = serde_json::to_value(&listed.entries[0].parameters[0].schema).unwrap();
    let defs: Vec<&String> = x["$defs"].as_object().unwrap().keys().collect();
    assert_eq!(defs, ["Gen[int]", "Gen[string]"]);
    let r = serde_json::to_value(&listed.entries[0].parameters[1].schema).unwrap();
    assert!(r["$defs"].get("Result[int, string]").is_some(), "{r:#}");
    assert!(r["$defs"].get("Result[string, int]").is_some(), "{r:#}");
    // Two files' `P` through two aliases.
    let dir = std::env::temp_dir().join(format!("sarfar-entry-defs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.sfr"), "pub struct P {\n    n: int\n}\n").unwrap();
    std::fs::write(dir.join("b.sfr"), "pub struct P {\n    s: string\n}\n").unwrap();
    let main = "import \"a.sfr\" as a\nimport \"b.sfr\" as b\n\n@entry\nf(x: (a.P, b.P)) -> int {\n    return 0\n}\n";
    let path = dir.join("m.sfr");
    std::fs::write(&path, main).unwrap();
    let path = path.to_str().unwrap();
    let listed = entries_source_with(path, main, &RunOptions::default());
    let x = serde_json::to_value(&listed.entries[0].parameters[0].schema).unwrap();
    assert_eq!(x["$defs"].as_object().unwrap().len(), 2, "{x:#}");
    let doc = serde_json::json!([{"n": 1}, {"s": "t"}]);
    assert!(schema_accepts(&x, &x, &doc), "{x:#}");
    let report = call_source_with(
        path,
        main,
        "f",
        &format!("{{\"x\": {doc}}}"),
        &RunOptions::default(),
        false,
    );
    assert_eq!(report.status, CallStatus::Returned);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_review_s_small_findings_hold() {
    // v0.78 review (LOW): a function name is the caller's text: bounded,
    // and nothing a terminal acts on reaches a message.
    let name = format!("\u{1b}[31mx{}", "a".repeat(5000));
    let report = call(VAT, &name, "{}");
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0121");
    assert!(
        !d.message.contains('\u{1b}') && d.message.len() < 300,
        "{}",
        d.message
    );
    assert!(!report.function.contains('\u{1b}') && report.function.chars().count() <= 65);
    // `@allow` between the mark and its function: the fix names the order.
    let d = statics("@entry\n@allow(read)\n\nf() {\n}\n");
    assert_eq!(d[0].id, "SFR-E0120");
    assert!(d[0]
        .suggested_fix
        .as_deref()
        .unwrap()
        .starts_with("Write `@allow(read)` first"));
    // Arguments too large to read: one refusal, SFR-E0122, for every route.
    let report = sarfarc::call_source_too_large(
        "test.sfr",
        VAT,
        "vat",
        sarfarc::MAX_ARGUMENT_BYTES as u64 + 1,
        &RunOptions::default(),
    );
    assert_eq!(report.status, CallStatus::Refused);
    assert_eq!(report.diagnostics[0].id, "SFR-E0122");
    assert_eq!(report.exit_code(), 5);
    let big = format!(
        "{{\"text\": \"{}\"}}",
        "x".repeat(sarfarc::MAX_ARGUMENT_BYTES)
    );
    let report = call(VAT, "note", &big);
    assert_eq!(report.diagnostics[0].id, "SFR-E0122");
    assert!(report.diagnostics[0]
        .message
        .contains("more than the 67108864 a call reads"));
}

#[test]
fn the_list_writes_types_as_the_file_names_them() {
    let dir = std::env::temp_dir().join(format!("sarfar-entry-listed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("hl.sfr"), "pub struct P {\n    n: int\n}\n").unwrap();
    let main = "import \"hl.sfr\" (P as Q)\n\n@entry\nf(q: Q) -> Q {\n    return q\n}\n";
    let path = dir.join("m.sfr");
    std::fs::write(&path, main).unwrap();
    let listed = entries_source_with(path.to_str().unwrap(), main, &RunOptions::default());
    assert_eq!(listed.entries[0].signature, "f(q: Q) -> Q");
    assert_eq!(listed.entries[0].parameters[0].ty, "Q");
    assert_eq!(listed.entries[0].result.as_ref().unwrap().ty, "Q");
    let _ = std::fs::remove_dir_all(&dir);
}
