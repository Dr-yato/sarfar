//! v0.77: typed JSON, strict and exact. `T.from_json(text)` and
//! `from_json(text)` read a document straight into a declared type and
//! return `Result[T, string]`; `to_json(v)` and `to_json_numbers(v)` write
//! one. `crates/sarfarc/src/json/tests.rs` tests the decoder's rules on
//! text; this file tests them through programs: the call forms, every
//! type, contracts, and every way a value can reach an encoder or a type
//! can reach a decoder.
//!
//! The rules every test here is about: wrong data is an `Err`, never a
//! value; nothing is converted, defaulted, rounded, or ignored; and what
//! `to_json` writes, `from_json` reads back as an equal value.

use sarfarc::{
    check_source, completions_at, format_source, render_human, run_source, signature_help_at,
    type_at, Diagnostic,
};

fn assert_run(src: &str, expected: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        report.ok,
        "expected success, got\n{}\n{src}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected, "{src}");
}

/// The diagnostics of a program that must not check, and that must not
/// run either.
fn statics(src: &str) -> Vec<Diagnostic> {
    let diags = check_source("test.sfr", src).diagnostics;
    assert!(!diags.is_empty(), "expected a compile error:\n{src}");
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok, "{src}");
    assert_eq!(executed.stdout, "", "{src}");
    diags
}

/// The one diagnostic of a program that must not check.
fn only_static(src: &str, id: &str) -> Diagnostic {
    let diags = statics(src);
    assert_eq!(diags.len(), 1, "{src}\n{}", render_human(&diags));
    assert_eq!(diags[0].id, id, "{src}\n{}", render_human(&diags));
    diags[0].clone()
}

/// A program that checks and then stops with `id`; also what it printed
/// before it stopped.
fn stops(src: &str, id: &str) -> (Diagnostic, String) {
    let checked = check_source("test.sfr", src);
    assert!(
        checked.ok,
        "expected the program to check:\n{src}\n{}",
        render_human(&checked.diagnostics)
    );
    let report = run_source("test.sfr", src);
    assert!(
        !report.ok,
        "expected a runtime error, got {}\n{src}",
        report.stdout
    );
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(
        report.diagnostics[0].id,
        id,
        "{src}\n{}",
        render_human(&report.diagnostics)
    );
    (report.diagnostics[0].clone(), report.stdout)
}

fn fix_of(d: &Diagnostic) -> &str {
    d.suggested_fix.as_deref().unwrap_or_default()
}

/// `text` as a SARFAR string literal: a JSON document holds `"`, `{`, and
/// `}`, which a literal escapes.
fn lit(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The types most tests decode into: a journal entry whose lines hold
/// euros, with a rule of its own.
const TYPES: &str = r#"struct Line {
    account: string,
    debit: money[EUR],
    credit: money[EUR],
    note: Option[string]
    invariant sign(debit) >= 0 && sign(credit) >= 0
    invariant sign(debit) == 0 || sign(credit) == 0
}

enum Status {
    Draft,
    Posted(on: date),
    Reversed(on: date, by: int)
}

struct Entry {
    id: int,
    date: date,
    status: Status,
    lines: [Line],
    rate: decimal,
    tags: Set[string] := {},
    memo: string := "none"
    invariant len(lines) >= 2
}
"#;

const ENTRY: &str = r#"{
  "id": 7,
  "date": "2026-12-15",
  "status": {"Posted": {"on": "2026-12-16"}},
  "lines": [
    {"account": "1000", "debit": {"amount": "19.99", "currency": "EUR"}, "credit": {"amount": 0, "currency": "EUR"}, "note": "cash"},
    {"account": "4000", "debit": {"amount": "0.00", "currency": "EUR"}, "credit": {"amount": 19.99, "currency": "EUR"}}
  ],
  "rate": 0.19
}"#;

/// A program over [`TYPES`] whose `main` is `body`, with `TEXT` the
/// document `json`.
fn program(json: &str, body: &str) -> String {
    format!(
        "{TYPES}\nconst TEXT := {}\n\nmain {{\n{body}\n}}\n",
        lit(json)
    )
}

/// What `Entry.from_json` says about the document `json`: `ok` with the
/// value as `echo` prints it, or the error.
fn entry(json: &str) -> String {
    let src = program(
        json,
        r#"    match Entry.from_json(TEXT) {
        Ok(value) { echo(value) }
        Err(error) { echo(error) }
    }"#,
    );
    let report = run_source("test.sfr", &src);
    assert!(report.ok, "{}\n{src}", render_human(&report.diagnostics));
    report.stdout.trim_end().to_string()
}

// ---------------------------------------------------------------------
// The call forms
// ---------------------------------------------------------------------

#[test]
fn a_document_is_decoded_into_the_type_the_call_names() {
    assert_eq!(
        entry(ENTRY),
        "Entry(id: 7, date: 2026-12-15, status: Status.Posted(on: 2026-12-16), lines: [Line(account: \"1000\", debit: EUR 19.99, credit: EUR 0.00, note: Option.Some(value: \"cash\")), Line(account: \"4000\", debit: EUR 0.00, credit: EUR 19.99, note: Option.None)], rate: 0.19, tags: {}, memo: \"none\")"
    );
    // The result is a `Result[Entry, string]`, and the value has its type
    // with its currencies.
    let src = program(
        ENTRY,
        r#"    entry := Entry.from_json(TEXT).expect("an entry")
    total: money[EUR] := sum(map(&entry.lines, fn(l) { l.debit }), money(0d, "EUR"))
    echo(total)
    echo(entry.rate * 100d)
    echo(entry.tags.len())"#,
    );
    assert_run(&src, "EUR 19.99\n19.00\n0\n");
}

#[test]
fn from_json_takes_its_type_from_the_place_its_result_goes() {
    let src = format!(
        r#"{TYPES}
total(text: string) -> Result[decimal, string] {{
    amounts: [decimal] := from_json(text)?
    return Result.Ok(value: sum(amounts))
}}

rates(text: string) -> Result[Map[string, decimal], string] {{
    return from_json(text)
}}

show(parsed: Result[(int, string), string]) {{
    echo(parsed)
}}

struct Holder {{
    parsed: Result[Status, string]
}}

main {{
    echo(total({list}))
    echo(total("[1, true]"))
    echo(rates({map}))
    lines: Result[[Line], string] := from_json("[]")
    echo(lines)
    show(from_json("[1, \"one\"]"))
    h := Holder(parsed: from_json("\"Draft\""))
    echo(h.parsed)
    days: Set[date] := from_json("[\"2026-12-15\", \"2024-02-29\"]")?
    echo(days)
    flag: Option[bool] := from_json("null")?
    echo(flag)
}}
"#,
        list = lit("[\"0.10\", 0.20, 1e-1]"),
        map = lit("{\"USD\": 1.0825, \"GBP\": \"0.83\"}"),
    );
    assert_run(
        &src,
        "Result.Ok(value: 0.40)\nResult.Err(error: \"$[1]: expected a decimal (a number, or a string such as \\\"19.99\\\"), found true (line 1, column 5)\")\nResult.Ok(value: {\"GBP\": 0.83, \"USD\": 1.0825})\nResult.Ok(value: [])\nResult.Ok(value: (1, \"one\"))\nResult.Ok(value: Status.Draft)\n{2024-02-29, 2026-12-15}\nOption.None\n",
    );
}

#[test]
fn a_failed_decode_in_main_stops_the_program_with_the_error() {
    let src = program("[1, 2", "    xs: [int] := from_json(TEXT)?\n    echo(xs)");
    let (d, out) = stops(&src, "SFR-E0050");
    assert_eq!(out, "");
    assert!(
        d.message
            .contains("$: expected `,` or `]`, found the end of the text (line 1, column 6)"),
        "{}",
        d.message
    );
}

#[test]
fn from_json_without_a_type_says_what_to_write() {
    // Nothing says what to decode into: a binding without a type, a
    // `match`, an argument of a built-in or of a generic function, a
    // method's receiver, a `?` whose value has no declared type.
    for body in [
        "    x := from_json(TEXT)\n    echo(x)",
        "    match from_json(TEXT) {\n        Ok(value) { echo(1) }\n        Err(error) { echo(error) }\n    }",
        "    echo(from_json(TEXT))",
        "    x := from_json(TEXT)?\n    echo(x)",
        "    x := from_json(TEXT).expect(\"a value\")\n    echo(x)",
        "    xs := [from_json(TEXT)]\n    echo(len(xs))",
        "    echo(same(from_json(TEXT)))",
    ] {
        let src = format!(
            "same[T](r: Result[T, string]) -> bool {{\n    return true\n}}\n\n{}",
            program(ENTRY, body)
        );
        let d = only_static(&src, "SFR-E0048");
        assert_eq!(
            d.message,
            "`from_json` does not say what type it decodes into",
            "{body}"
        );
        // The type is not known, so the fix leaves a place for it that
        // is no SARFAR: pasted as it is, it does not compile.
        assert_eq!(
            fix_of(&d),
            "Name the type the text holds. For a struct or an enum, in the call: `<Type>.from_json(TEXT)`. For any other type, such as a list, on the place the result goes: `decoded: Result[<type>, string] := from_json(TEXT)`, or with `?`, `decoded: <type> := from_json(TEXT)?`.",
            "{body}"
        );
    }
    for pasted in [
        "    x := <Type>.from_json(TEXT)",
        "    decoded: Result[<type>, string] := from_json(TEXT)",
        "    decoded: <type> := from_json(TEXT)?",
    ] {
        assert!(
            !check_source("test.sfr", &program(ENTRY, pasted)).ok,
            "{pasted}"
        );
    }
    // With the type filled in, each of the three decodes the document.
    let pasted = program(
        ENTRY,
        "    x := Entry.from_json(TEXT)\n    decoded: Result[Entry, string] := from_json(TEXT)\n    y: Entry := from_json(TEXT)?\n    echo(x == decoded)\n    echo(y.id)",
    );
    assert_run(&pasted, "true\n7\n");
    // A place whose type is not a `Result`: the call names the `?`.
    let d = only_static(
        &program(ENTRY, "    x: Entry := from_json(TEXT)\n    echo(x.id)"),
        "SFR-E0048",
    );
    assert_eq!(
        d.message,
        "`from_json` returns a `Result`, and this place takes a `Entry`"
    );
    assert_eq!(
        fix_of(&d),
        "The text may not hold a `Entry`, so `from_json` returns a `Result[Entry, string]`. Write `from_json(TEXT)?` to pass the error on (in `main`, to stop the program with it), or bind the result, `decoded: Result[Entry, string] := from_json(TEXT)`, and `match` on it."
    );
    assert_run(
        &program(ENTRY, "    x: Entry := from_json(TEXT)?\n    echo(x.id)"),
        "7\n",
    );
    assert_run(
        &program(
            ENTRY,
            "    decoded: Result[Entry, string] := from_json(TEXT)\n    match decoded {\n        Ok(value) { echo(value.id) }\n        Err(error) { echo(error) }\n    }",
        ),
        "7\n",
    );
}

#[test]
fn a_generic_type_takes_its_arguments_from_the_place() {
    let types = "struct Page[T] {\n    items: [T],\n    next: Option[string]\n}\n";
    let json = lit("{\"items\": [1.5, \"2.50\"], \"next\": null}");
    let src = format!(
        "{types}\nmain {{\n    page: Result[Page[decimal], string] := Page.from_json({json})\n    echo(page)\n    same: Page[decimal] := Page.from_json({json})?\n    echo(to_json(same))\n    plain: Page[decimal] := from_json({json})?\n    echo(plain == same)\n}}\n"
    );
    assert_run(
        &src,
        "Result.Ok(value: Page(items: [1.5, 2.50], next: Option.None))\n{\"items\":[\"1.5\",\"2.50\"],\"next\":null}\ntrue\n",
    );
    let d = only_static(
        &format!("{types}\nmain {{\n    page := Page.from_json({json})\n    echo(1)\n}}\n"),
        "SFR-E0048",
    );
    assert_eq!(d.message, "cannot infer type parameter(s) T of `Page`");
    assert_eq!(
        fix_of(&d),
        format!("`Page` is generic, and the call does not say what it holds. Give the place the result goes its type: `decoded: Result[Page[<type>], string] := Page.from_json({json})`.")
    );
}

#[test]
fn the_named_form_takes_one_text_and_is_no_value() {
    let types = "struct P {\n    x: int\n}\n";
    for (call, found) in [("P.from_json()", 0), ("P.from_json(\"1\", \"2\")", 2)] {
        let d = only_static(
            &format!("{types}\nmain {{\n    echo({call})\n}}\n"),
            "SFR-E0009",
        );
        assert_eq!(
            d.message,
            format!("`P.from_json` expects 1 argument(s), found {found}")
        );
        assert_eq!(fix_of(&d), "Pass the JSON text: `P.from_json(text)`.");
    }
    let d = only_static(
        &format!("{types}\nmain {{\n    echo(P.from_json(1))\n}}\n"),
        "SFR-E0008",
    );
    assert!(
        d.message.contains("expected `string`, found `int`"),
        "{}",
        d.message
    );
    // Named without a call, it is no function value, like any built-in;
    // the closure of the fix is one.
    let d = only_static(
        &format!("{types}\nmain {{\n    f := P.from_json\n    echo(1)\n}}\n"),
        "SFR-E0010",
    );
    assert_eq!(
        d.message,
        "the built-in `P.from_json` cannot be used as a value"
    );
    assert_eq!(
        fix_of(&d),
        "Wrap it in a closure, for example `fn(text: string) -> Result[P, string] { P.from_json(text) }`."
    );
    assert_run(
        &format!("{types}\nmain {{\n    f := fn(text: string) -> Result[P, string] {{ P.from_json(text) }}\n    echo(f({}))\n}}\n", lit("{\"x\": 4}")),
        "Result.Ok(value: P(x: 4))\n",
    );
    for (value, closure, call, printed) in [
        (
            "f := to_json",
            "fn(value: int) -> string { to_json(value) }",
            "f(7)",
            "7",
        ),
        (
            "f := to_json_numbers",
            "fn(value: int) -> string { to_json_numbers(value) }",
            "f(7)",
            "7",
        ),
        (
            "f := from_json",
            "fn(text: string) -> Result[int, string] { from_json(text) }",
            "f(\"7\")",
            "Result.Ok(value: 7)",
        ),
        (
            "f: fn(string) -> Result[[P], string] := from_json",
            "fn(text: string) -> Result[[P], string] { from_json(text) }",
            "f(\"[]\")",
            "Result.Ok(value: [])",
        ),
        (
            "f: fn(P) -> string := to_json",
            "fn(value: P) -> string { to_json(value) }",
            "f(P(x: 2))",
            "{\"x\":2}",
        ),
    ] {
        let d = only_static(
            &format!("{types}\nmain {{\n    {value}\n    echo(1)\n}}\n"),
            "SFR-E0010",
        );
        assert_eq!(
            fix_of(&d),
            format!("Wrap it in a closure, for example `{closure}`."),
            "{value}"
        );
        let name = value.split(' ').next().unwrap().trim_end_matches(':');
        let binding = match value.split_once(":=") {
            Some((left, _)) => format!("{}:= {closure}", left),
            None => unreachable!(),
        };
        let _ = name;
        assert_run(
            &format!("{types}\nmain {{\n    {binding}\n    echo({call})\n}}\n"),
            &format!("{printed}\n"),
        );
    }
    // `from_json` is not a method of a string: the type is named first.
    let d = only_static(
        &format!("{types}\nmain {{\n    text := \"1\"\n    echo(text.from_json())\n}}\n"),
        "SFR-E0040",
    );
    assert!(d.message.contains("from_json"), "{}", d.message);
}

// ---------------------------------------------------------------------
// The strict rules, through a program
// ---------------------------------------------------------------------

#[test]
fn wrong_data_is_an_err_that_names_its_path() {
    let cases: Vec<(String, &str)> = vec![
        // An unknown field, a field left out, a field written twice.
        (
            ENTRY.replace("\"id\": 7", "\"id\": 7, \"ID\": 7"),
            "$: unknown field \"ID\": `Entry` has \"id\", \"date\", \"status\", \"lines\", \"rate\", \"tags\", \"memo\" (line 2, column 12)",
        ),
        (
            ENTRY.replace("\"id\": 7,", ""),
            "$: missing field \"id\" of `Entry`: expected an int (line 1, column 1)",
        ),
        (
            ENTRY.replace("\"account\": \"4000\", ", ""),
            "$.lines[1]: missing field \"account\" of `Line`: expected a string (line 7, column 5)",
        ),
        (
            ENTRY.replace("\"rate\": 0.19", "\"rate\": 0.19, \"rate\": 0.07"),
            "$: the field \"rate\" is written twice (line 9, column 17)",
        ),
        // `null` is no value of a type that is not an `Option`, and a
        // default is for a field that is left out.
        (
            ENTRY.replace("\"rate\": 0.19", "\"rate\": null"),
            "$.rate: expected a decimal (a number, or a string such as \"19.99\"), found null (line 9, column 11)",
        ),
        (
            ENTRY.replace("\"rate\": 0.19", "\"rate\": 0.19, \"memo\": null"),
            "$.memo: expected a string, found null (line 9, column 25)",
        ),
        // Nothing is converted between kinds.
        (
            ENTRY.replace("\"id\": 7", "\"id\": \"7\""),
            "$.id: expected an int, found the string \"7\" (line 2, column 9)",
        ),
        (
            ENTRY.replace("\"id\": 7", "\"id\": 7.0"),
            "$.id: expected an int, found the number 7.0: an int is written without a point or an exponent (line 2, column 9)",
        ),
        (
            ENTRY.replace("\"account\": \"1000\"", "\"account\": 1000"),
            "$.lines[0].account: expected a string, found the number 1000 (line 6, column 17)",
        ),
        // An amount finer than the cent, in another currency, in a
        // currency that does not exist, or written as a bare number.
        (
            ENTRY.replace("\"19.99\"", "\"19.995\""),
            "$.lines[0].debit.amount: the amount 19.995 is finer than the minor unit of EUR, which has 2 decimal places: nothing is rounded (line 6, column 45)",
        ),
        (
            ENTRY.replace("\"amount\": 19.99, \"currency\": \"EUR\"", "\"amount\": 19.99, \"currency\": \"USD\""),
            "$.lines[1].credit.currency: expected an amount in EUR, found one in USD: nothing is converted (line 7, column 113)",
        ),
        (
            ENTRY.replace("\"amount\": 19.99, \"currency\": \"EUR\"", "\"amount\": 19.99, \"currency\": \"EURO\""),
            "$.lines[1].credit.currency: unknown currency \"EURO\": expected an ISO 4217 code of SARFAR's table, such as \"EUR\" (line 7, column 113)",
        ),
        (
            ENTRY.replace("{\"amount\": 19.99, \"currency\": \"EUR\"}", "19.99"),
            "$.lines[1].credit: expected an amount of money in EUR, such as {\"amount\": \"19.99\", \"currency\": \"EUR\"}, found the number 19.99 (line 7, column 83)",
        ),
        // A day the calendar does not have, and a date in another form.
        (
            ENTRY.replace("2026-12-15", "2026-11-31"),
            "$.date: expected a date string such as \"2026-12-15\" (YYYY-MM-DD, a day the calendar has), found the string \"2026-11-31\" (line 3, column 11)",
        ),
        (
            ENTRY.replace("2026-12-16", "2026-12-16T00:00:00Z"),
            "$.status.Posted.on: expected a date string such as \"2026-12-15\" (YYYY-MM-DD, a day the calendar has), found the string \"2026-12-16T00:00:00Z\" (line 4, column 31)",
        ),
        // A variant that does not exist, and one in the other shape.
        (
            ENTRY.replace("{\"Posted\": {\"on\": \"2026-12-16\"}}", "\"posted\""),
            "$.status: unknown variant \"posted\" of `Status`: expected a variant of `Status` (\"Draft\", {\"Posted\": {...}}, {\"Reversed\": {...}}) (line 4, column 13)",
        ),
        (
            ENTRY.replace("{\"Posted\": {\"on\": \"2026-12-16\"}}", "\"Posted\""),
            "$.status: the variant `Posted` of `Status` has fields: expected {\"Posted\": {...}}, found the string \"Posted\" (line 4, column 13)",
        ),
        // A set that holds a value twice.
        (
            ENTRY.replace("\"rate\": 0.19", "\"rate\": 0.19, \"tags\": [\"a\", \"b\", \"a\"]"),
            "$.tags[2]: this value is in the array twice, and the array is read as a set: every element of a set is written once (line 9, column 36)",
        ),
        // More places than a decimal holds.
        (
            ENTRY.replace("0.19", "0.1900000000000000001"),
            "$.rate: the number 0.1900000000000000001 has more than 18 places after the point, and a decimal holds 18: nothing is rounded (line 9, column 11)",
        ),
        // Text after the document, a comment, a trailing comma.
        (format!("{ENTRY} {{}}"), "$: unexpected text after the JSON value: found an object. A document is one value (line 10, column 3)"),
        (
            ENTRY.replace("\"id\": 7,", "\"id\": 7, // the number"),
            "$: expected a key in double quotes, found `/` (JSON has no comments) (line 2, column 12)",
        ),
        (
            ENTRY.replace("\"rate\": 0.19", "\"rate\": 0.19,"),
            "$: expected a key after `,`, found `}`: JSON has no trailing comma (line 10, column 1)",
        ),
        // The rules of the types themselves: an invariant of a line, and
        // of the entry.
        (
            ENTRY.replace("\"amount\": 0, ", "\"amount\": \"0.01\", "),
            "$.lines[0]: this `Line` does not meet `invariant sign(debit) == 0 || sign(credit) == 0`",
        ),
        (
            ENTRY.replace("\"amount\": \"19.99\"", "\"amount\": \"-19.99\""),
            "$.lines[0]: this `Line` does not meet `invariant sign(debit) >= 0 && sign(credit) >= 0`",
        ),
        (
            {
                let from = ENTRY.find("    {\"account\": \"4000\"").unwrap();
                let to = ENTRY.find("  ],").unwrap();
                format!("{}{}", &ENTRY[..from], &ENTRY[to..]).replace("\"cash\"},", "\"cash\"}")
            },
            "$: this `Entry` does not meet `invariant len(lines) >= 2`",
        ),
    ];
    let mut wrong = Vec::new();
    for (json, expected) in cases {
        let found = entry(&json);
        if found != expected {
            wrong.push(format!("found:    {found}\nexpected: {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
    // What the document may leave out or write as `null`, and what it may
    // add: an `Option`, and the fields with defaults.
    let with_all = ENTRY
        .replace("\"note\": \"cash\"", "\"note\": null")
        .replace(
            "\"rate\": 0.19",
            "\"rate\": \"0.190\", \"memo\": \"m\", \"tags\": [\"b\", \"a\"]",
        );
    assert_eq!(
        entry(&with_all),
        "Entry(id: 7, date: 2026-12-15, status: Status.Posted(on: 2026-12-16), lines: [Line(account: \"1000\", debit: EUR 19.99, credit: EUR 0.00, note: Option.None), Line(account: \"4000\", debit: EUR 0.00, credit: EUR 19.99, note: Option.None)], rate: 0.190, tags: {\"a\", \"b\"}, memo: \"m\")"
    );
}

#[test]
fn a_decimal_never_passes_through_a_float() {
    // 0.1 + 0.2 is 0.3, and a number no float holds keeps every digit.
    let src = r#"struct Sums {
    a: decimal,
    b: decimal,
    big: decimal,
    text: decimal,
    tiny: decimal
}

main {
    s := Sums.from_json("\{\"a\": 0.1, \"b\": 0.2, \"big\": 12345678901234567890.123456789012345678, \"text\": \"0.30\", \"tiny\": 1e-18\}").expect("sums")
    echo(s.a + s.b == 0.3d)
    echo(s.a + s.b)
    echo(s.big)
    echo(s.text)
    echo(s.tiny)
    echo(to_json(s))
    echo(to_json_numbers(s))
    f: float := from_json("0.1")?
    g: float := from_json("0.2")?
    echo(f + g)
}
"#;
    assert_run(
        src,
        "true\n0.3\n12345678901234567890.123456789012345678\n0.30\n0.000000000000000001\n{\"a\":\"0.1\",\"b\":\"0.2\",\"big\":\"12345678901234567890.123456789012345678\",\"text\":\"0.30\",\"tiny\":\"0.000000000000000001\"}\n{\"a\":0.1,\"b\":0.2,\"big\":12345678901234567890.123456789012345678,\"text\":0.30,\"tiny\":0.000000000000000001}\n0.30000000000000004\n",
    );
}

// ---------------------------------------------------------------------
// Writing, and reading back
// ---------------------------------------------------------------------

/// Types of every kind JSON carries, and a value of each built in the
/// program.
const ZOO: &str = r#"struct Point {
    x: int,
    y: int
}

enum Shape {
    Empty,
    Circle(center: Point, radius: decimal),
    Poly(points: [Point])
}

struct Pair[A, B] {
    first: A,
    second: B
}

struct Tree {
    label: string,
    kids: [Tree]
}

struct Zoo {
    n: int,
    x: float,
    d: decimal,
    any: money,
    eur: money[EUR],
    yen: money[JPY],
    day: date,
    s: string,
    b: bool,
    xs: [decimal],
    grid: [[int]],
    names: Set[string],
    numbers: Set[int],
    days: Set[date],
    t: (int, string, money[EUR]),
    by_name: Map[string, money],
    by_day: Map[date, [Point]],
    some: Option[Point],
    none: Option[[int]],
    shapes: [Shape],
    pair: Pair[Option[date], [Pair[string, bool]]],
    tree: Tree,
    rounding: Rounding,
    result: Result[int, string]
}

zoo() -> Zoo {
    return Zoo(
        n: -9223372036854775807 - 1,
        x: 0.1 + 0.2,
        d: -1234567890.120d,
        any: money(1.500d, "KWD"),
        eur: money(-0.01d, "EUR"),
        yen: money(500d, "JPY"),
        day: date(2024, 2, 29),
        s: "a \"quoted\" \\ line\n\ttab \{braces\} é 😀",
        b: true,
        xs: [0.10d, 0.2d, 3d],
        grid: [[1, 2], [], [3]],
        names: {"b", "a"},
        numbers: {3, -1, 2},
        days: {date(2026, 1, 1), date(1999, 12, 31)},
        t: (7, "seven", money(7d, "EUR")),
        by_name: {"rent": money(900d, "EUR"), "": money(1d, "USD"), "a b": money(0.005d, "BHD")},
        by_day: {date(2026, 12, 15): [Point(x: 1, y: 2)], date(2026, 1, 1): []},
        some: Option.Some(value: Point(x: 0, y: -1)),
        none: Option.None,
        shapes: [Shape.Empty, Shape.Circle(center: Point(x: 1, y: 1), radius: 2.50d), Shape.Poly(points: [])],
        pair: Pair(first: Option.None, second: [Pair(first: "k", second: false)]),
        tree: Tree(label: "root", kids: [Tree(label: "leaf", kids: [])]),
        rounding: Rounding.HalfEven,
        result: Result.Err(error: "no")
    )
}
"#;

const ZOO_JSON: &str = r#"{"n":-9223372036854775808,"x":0.30000000000000004,"d":"-1234567890.120","any":{"amount":"1.500","currency":"KWD"},"eur":{"amount":"-0.01","currency":"EUR"},"yen":{"amount":"500","currency":"JPY"},"day":"2024-02-29","s":"a \"quoted\" \\ line\n\ttab {braces} é 😀","b":true,"xs":["0.10","0.2","3"],"grid":[[1,2],[],[3]],"names":["a","b"],"numbers":[-1,2,3],"days":["1999-12-31","2026-01-01"],"t":[7,"seven",{"amount":"7.00","currency":"EUR"}],"by_name":{"":{"amount":"1.00","currency":"USD"},"a b":{"amount":"0.005","currency":"BHD"},"rent":{"amount":"900.00","currency":"EUR"}},"by_day":{"2026-01-01":[],"2026-12-15":[{"x":1,"y":2}]},"some":{"x":0,"y":-1},"none":null,"shapes":["Empty",{"Circle":{"center":{"x":1,"y":1},"radius":"2.50"}},{"Poly":{"points":[]}}],"pair":{"first":null,"second":[{"first":"k","second":false}]},"tree":{"label":"root","kids":[{"label":"leaf","kids":[]}]},"rounding":"HalfEven","result":{"Err":{"error":"no"}}}"#;

#[test]
fn every_type_is_written_in_one_fixed_way_and_read_back_equal() {
    let src = format!(
        r#"{ZOO}
main {{
    z := zoo()
    text := to_json(z)
    echo(text)
    back := Zoo.from_json(text).expect("what to_json writes, from_json reads")
    echo(back == z)
    echo(to_json(back) == text)
    numbers := to_json_numbers(z)
    echo(numbers == text)
    again: Zoo := from_json(numbers)?
    echo(again == z)
    echo(to_json_numbers(again) == numbers)
    // The places of a decimal come back as written.
    echo(back.d)
    echo(again.xs)
}}
"#
    );
    assert_run(
        &src,
        &format!("{ZOO_JSON}\ntrue\ntrue\nfalse\ntrue\ntrue\n-1234567890.120\n[0.10, 0.2, 3]\n"),
    );
    // `to_json_numbers` differs in the decimals and the amounts, and in
    // nothing else.
    let numbers = ZOO_JSON
        .replace("\"-1234567890.120\"", "-1234567890.120")
        .replace("\"amount\":\"1.500\"", "\"amount\":1.500")
        .replace("\"amount\":\"-0.01\"", "\"amount\":-0.01")
        .replace("\"amount\":\"500\"", "\"amount\":500")
        .replace("[\"0.10\",\"0.2\",\"3\"]", "[0.10,0.2,3]")
        .replace("\"amount\":\"7.00\"", "\"amount\":7.00")
        .replace("\"amount\":\"1.00\"", "\"amount\":1.00")
        .replace("\"amount\":\"0.005\"", "\"amount\":0.005")
        .replace("\"amount\":\"900.00\"", "\"amount\":900.00")
        .replace("\"radius\":\"2.50\"", "\"radius\":2.50");
    let src = format!("{ZOO}\nmain {{\n    echo(to_json_numbers(zoo()))\n}}\n");
    assert_run(&src, &format!("{numbers}\n"));
}

#[test]
fn values_of_every_kind_at_the_top_of_a_document() {
    // Each line: a type, a value of it, and the text `to_json` writes.
    let cases = [
        ("int", "0 - 42", "-42"),
        ("float", "1.5", "1.5"),
        ("float", "100.0", "100.0"),
        ("float", "1e300", "1e300"),
        ("decimal", "19.990d", "\"19.990\""),
        (
            "money",
            "money(19.99d, \"USD\")",
            "{\"amount\":\"19.99\",\"currency\":\"USD\"}",
        ),
        (
            "money[EUR]",
            "money(5d, \"EUR\")",
            "{\"amount\":\"5.00\",\"currency\":\"EUR\"}",
        ),
        ("date", "date(2026, 12, 15)", "\"2026-12-15\""),
        ("string", "\"\"", "\"\""),
        ("bool", "false", "false"),
        ("[int]", "[]", "[]"),
        (
            "[Option[int]]",
            "[Option.Some(value: 1), Option.None]",
            "[1,null]",
        ),
        ("Option[int]", "Option.None", "null"),
        ("Option[string]", "Option.Some(value: \"null\")", "\"null\""),
        (
            "(int, (bool, string))",
            "(1, (true, \"x\"))",
            "[1,[true,\"x\"]]",
        ),
        ("Map[string, [int]]", "{\"k\": [1]}", "{\"k\":[1]}"),
        ("Set[int]", "{2, 1}", "[1,2]"),
        // A `Result` inside a declared type is an enum like any other.
        (
            "(int, Result[decimal, string])",
            "(1, Result.Ok(value: 1.0d))",
            "[1,{\"Ok\":{\"value\":\"1.0\"}}]",
        ),
        ("Leftover", "Leftover.First", "\"First\""),
    ];
    let mut body = String::new();
    let mut expected = String::new();
    for (i, (ty, value, text)) in cases.iter().enumerate() {
        body.push_str(&format!(
            "    v{i}: {ty} := {value}\n    echo(to_json(v{i}))\n    b{i}: {ty} := from_json(to_json(v{i}))?\n    assert_eq(b{i}, v{i})\n    n{i}: {ty} := from_json(to_json_numbers(v{i}))?\n    assert_eq(n{i}, v{i})\n"
        ));
        expected.push_str(text);
        expected.push('\n');
    }
    assert_run(&format!("main {{\n{body}}}\n"), &expected);
}

#[test]
fn to_json_reads_its_value_however_it_is_reached() {
    let src = format!(
        r#"{ZOO}
trait Report {{
    report(self: &Self) -> string
}}

impl Report for Point {{
    report(self: &Point) -> string {{
        return to_json(self)
    }}
}}

impl Report for Tree {{
    report(self: &Tree) -> string {{
        return self.to_json_numbers()
    }}
}}

through[T: Report](x: &T) -> string {{
    return x.report()
}}

lent(p: &Point, ps: &[Point]) -> string {{
    return to_json(p) + p.to_json() + to_json(ps) + ps.to_json()
}}

changed(p: &mut Point) -> string {{
    p.x = p.x + 1
    return to_json(p)
}}

const ORIGIN := Point(x: 0, y: 0)

main {{
    mut p := Point(x: 1, y: 2)
    // The call, the method, and `&`: the value is read and stays.
    echo(to_json(p))
    echo(p.to_json())
    echo(to_json(&p))
    echo(p.to_json_numbers())
    echo(to_json(clone(p)))
    echo(Point(x: 3, y: 4).to_json())
    // A field, an element, a constant, a tuple's part, an interpolation.
    z := zoo()
    echo(to_json(z.tree.kids))
    echo(z.shapes[1].to_json())
    echo(to_json(ORIGIN))
    echo(z.t.2.to_json())
    echo("p = {{to_json(p)}}")
    // A borrow, a `&mut` borrow, a bound, a `dyn` value's own method, a
    // closure, and a closure whose types are inferred.
    ps := [clone(p), ORIGIN]
    echo(lent(&p, &ps))
    echo(changed(&mut p))
    echo(through(&p))
    echo(through(&z.tree))
    reports: [dyn Report] := [Point(x: 5, y: 5), Tree(label: "t", kids: [])]
    for r in &reports {{
        echo(r.report())
    }}
    write := fn(q: Point) -> string {{ to_json(q) }}
    echo(write(clone(p)))
    echo(map(&ps, fn(q) {{ q.to_json() }}))
    echo(fold(&ps, "", fn(acc, q) {{ acc + to_json(q.x) }}))
    echo(p)
    // A struct update and a pattern binding.
    q := Point(y: 9, ..clone(p))
    echo(to_json(q))
    match z.some {{
        Some(value) {{ echo(to_json(value)) }}
        None {{ echo("none") }}
    }}
    Point(x, y) := q
    echo(to_json((x, y)))
    for i, shape in &z.shapes {{
        echo("{{i}}: {{to_json(shape)}}")
    }}
}}
"#
    );
    assert_run(
        &src,
        "{\"x\":1,\"y\":2}\n{\"x\":1,\"y\":2}\n{\"x\":1,\"y\":2}\n{\"x\":1,\"y\":2}\n{\"x\":1,\"y\":2}\n{\"x\":3,\"y\":4}\n[{\"label\":\"leaf\",\"kids\":[]}]\n{\"Circle\":{\"center\":{\"x\":1,\"y\":1},\"radius\":\"2.50\"}}\n{\"x\":0,\"y\":0}\n{\"amount\":\"7.00\",\"currency\":\"EUR\"}\np = {\"x\":1,\"y\":2}\n{\"x\":1,\"y\":2}{\"x\":1,\"y\":2}[{\"x\":1,\"y\":2},{\"x\":0,\"y\":0}][{\"x\":1,\"y\":2},{\"x\":0,\"y\":0}]\n{\"x\":2,\"y\":2}\n{\"x\":2,\"y\":2}\n{\"label\":\"root\",\"kids\":[{\"label\":\"leaf\",\"kids\":[]}]}\n{\"x\":5,\"y\":5}\n{\"label\":\"t\",\"kids\":[]}\n{\"x\":2,\"y\":2}\n[\"{\\\"x\\\":1,\\\"y\\\":2}\", \"{\\\"x\\\":0,\\\"y\\\":0}\"]\n10\nPoint(x: 2, y: 2)\n{\"x\":2,\"y\":9}\n{\"x\":0,\"y\":-1}\n[2,9]\n0: \"Empty\"\n1: {\"Circle\":{\"center\":{\"x\":1,\"y\":1},\"radius\":\"2.50\"}}\n2: {\"Poly\":{\"points\":[]}}\n",
    );
    // `to_json` changes nothing, so it takes no `&mut`.
    let d = only_static(
        "struct P {\n    x: int\n}\n\nmain {\n    mut p := P(x: 1)\n    echo(to_json(&mut p))\n}\n",
        "SFR-E0032",
    );
    assert_eq!(
        fix_of(&d),
        "Write `to_json(p)`: `to_json` reads `p` and changes nothing, so it takes the value itself, or `&p`."
    );
    for (call, found) in [
        ("to_json()", 0),
        ("to_json(1, 2)", 2),
        ("to_json_numbers()", 0),
    ] {
        let d = only_static(&format!("main {{\n    echo({call})\n}}\n"), "SFR-E0009");
        assert!(
            d.message
                .contains(&format!("expects 1 argument(s), found {found}")),
            "{}",
            d.message
        );
    }
}

// ---------------------------------------------------------------------
// What JSON cannot carry (`SFR-E0114`)
// ---------------------------------------------------------------------

const NOT_DATA: &str = r#"trait Area {
    area(self: &Self) -> int
}

struct Square {
    side: int
}

impl Area for Square {
    area(self: &Square) -> int {
        return self.side * self.side
    }
}

struct Button {
    label: string,
    size: int,
    on_press: fn(int) -> int
}

struct Panel {
    title: string,
    buttons: [Button]
}

struct Canvas {
    shapes: [dyn Area]
}

struct Index {
    by_id: Map[int, string]
}

struct Maybe {
    twice: Option[Option[int]]
}

struct Span {
    over: range
}

enum Action {
    None,
    Run(job: fn() -> int)
}

struct Wrap[T] {
    inner: T
}
"#;

#[test]
fn a_type_that_json_cannot_carry_is_refused_before_the_run() {
    // (the call, the message after "cannot be ... JSON: ", the fix)
    let cases = [
        (
            "Button.from_json(\"x\")",
            "`Button` cannot be read from JSON: field `on_press` of `Button` is a function, `fn(int) -> int`",
            "JSON carries data, never code. Keep the field out of the type that is read: declare `struct ButtonData { label: string, size: int }`, decode that, `data := ButtonData.from_json(text)?`, and build the value from it, `Button(label: data.label, size: data.size, on_press: <function>)`.",
        ),
        (
            "to_json(Button(label: \"a\", size: 1, on_press: fn(n: int) -> int { n }))",
            "`Button` cannot be written as JSON: field `on_press` of `Button` is a function, `fn(int) -> int`",
            "JSON carries data, never code. Keep the field out of the type that is written: declare `struct ButtonData { label: string, size: int }` and write `to_json(ButtonData(label: value.label, size: value.size))`, with the value where `value` stands.",
        ),
        // Inside an array, inside another struct.
        (
            "Panel.from_json(\"x\")",
            "`Panel` cannot be read from JSON: field `on_press` of `Button` is a function, `fn(int) -> int`",
            "JSON carries data, never code. Keep the field out of the type that is read: declare `struct ButtonData { label: string, size: int }`, decode that, `data := ButtonData.from_json(text)?`, and build the value from it, `Button(label: data.label, size: data.size, on_press: <function>)`.",
        ),
        (
            "Canvas.from_json(\"x\")",
            "`Canvas` cannot be read from JSON: field `shapes` of `Canvas`, a `[dyn Area]`, holds a trait object, `dyn Area`",
            "A document does not say which type behind `dyn Area` it holds, and a `dyn` value does not show its fields. Use an enum with one variant for each type that implements the trait, `enum Any { First(value: A), Second(value: B) }`, in place of `dyn Area`: JSON writes it as `{\"First\": {\"value\": ...}}`.",
        ),
        (
            "Index.from_json(\"x\")",
            "`Index` cannot be read from JSON: field `by_id` of `Index` is a map with `int` keys, `Map[int, string]`",
            "The keys of a JSON object are strings, and nothing is converted. Declare the type as `Map[string, string]`, with the keys as text, or as `[(int, string)]`, an array of pairs.",
        ),
        (
            "Maybe.from_json(\"x\")",
            "`Maybe` cannot be read from JSON: field `twice` of `Maybe` is an `Option` straight inside an `Option`, `Option[Option[int]]`",
            "JSON has one `null`, so `Option.None` and `Option.Some(value: Option.None)` would be written the same. Declare the type as `Option[int]`.",
        ),
        (
            "Span.from_json(\"x\")",
            "`Span` cannot be read from JSON: field `over` of `Span` is a `range`",
            "Carry the two ends as numbers, `(int, int)` or two `int` fields, and write `start..end` where the range is used.",
        ),
        // A variant's field, and a type argument.
        (
            "Action.from_json(\"x\")",
            "`Action` cannot be read from JSON: field `job` of `Action.Run` is a function, `fn() -> int`",
            "JSON carries data, never code. Keep the field out of the type: declare a struct with the fields of `Action.Run` except `job`, and use `from_json` on that.",
        ),
        (
            "to_json(Wrap(inner: fn(n: int) -> int { n }))",
            "`Wrap[fn(int) -> int]` cannot be written as JSON: field `inner` of `Wrap` is a function, `fn(int) -> int`",
            "JSON carries data, never code. Keep the field out of the type: declare a struct with the fields of `Wrap` except `inner`, and use `to_json` on that.",
        ),
        // No field at all.
        (
            "to_json([1..2])",
            "`[range]` cannot be written as JSON: `[range]` holds a `range`",
            "Carry the two ends as numbers, `(int, int)` or two `int` fields, and write `start..end` where the range is used.",
        ),
        (
            "to_json(fn(n: int) -> int { n })",
            "`fn(int) -> int` cannot be written as JSON: the type is a function, `fn(int) -> int`",
            "JSON carries data, never code. Use `to_json` on a type that holds only data.",
        ),
    ];
    for (call, message, fix) in cases {
        let src = format!("{NOT_DATA}\nmain {{\n    echo({call})\n}}\n");
        let d = only_static(&src, "SFR-E0114");
        assert_eq!(d.message, message, "{call}");
        assert_eq!(fix_of(&d), fix, "{call}");
    }
    // The same through a place that names the type, through `?`, through
    // a method call, and through the other built-in.
    for body in [
        "    x: Result[[Button], string] := from_json(\"x\")\n    echo(1)",
        "    x: Map[string, Button] := from_json(\"x\")?\n    echo(1)",
        "    x: Option[Index] := Option.None\n    echo(x.to_json())",
        "    x: (int, Maybe) := (1, Maybe(twice: Option.None))\n    echo(to_json_numbers(x))",
        "    x := fn(c: Canvas) -> string { to_json(c) }\n    echo(1)",
        "    xs: [Span] := []\n    echo(map(&xs, fn(s) { to_json(s) }))",
    ] {
        let src = format!("{NOT_DATA}\nmain {{\n{body}\n}}\n");
        let diags = statics(&src);
        assert!(
            diags.iter().all(|d| d.id == "SFR-E0114") && diags.len() == 1,
            "{body}\n{}",
            render_human(&diags)
        );
    }
}

#[test]
fn the_struct_the_fix_declares_decodes_and_encodes() {
    // The fix of a function in a field, pasted with a function put where
    // `<function>` stands: the data is read, the function is not.
    let src = format!(
        r#"{NOT_DATA}
struct ButtonData {{ label: string, size: int }}

load(text: string) -> Result[Button, string] {{
    data := ButtonData.from_json(text)?
    return Result.Ok(value: Button(label: data.label, size: data.size, on_press: fn(n: int) -> int {{ n + 1 }}))
}}

main {{
    value := load({json}).expect("a button")
    echo(value.label)
    echo(value.size)
    echo(value.on_press(41))
    echo(to_json(ButtonData(label: value.label, size: value.size)))
    echo(load({with_code}))
}}
"#,
        json = lit("{\"label\": \"ok\", \"size\": 3}"),
        with_code = lit("{\"label\": \"ok\", \"size\": 3, \"on_press\": \"n + 1\"}"),
    );
    assert_run(
        &src,
        "ok\n3\n42\n{\"label\":\"ok\",\"size\":3}\nResult.Err(error: \"$: unknown field \\\"on_press\\\": `ButtonData` has \\\"label\\\", \\\"size\\\" (line 1, column 28)\")\n",
    );
    // The other exact replacements: the types the fixes name.
    let src = r#"main {
    by_id: Map[string, string] := from_json("\{\"7\": \"seven\"\}")?
    echo(by_id)
    pairs: [(int, string)] := from_json("[[7, \"seven\"]]")?
    echo(pairs)
    once: Option[int] := from_json("null")?
    echo(once)
    ends: (int, int) := from_json("[1, 5]")?
    echo(len(ends.0..ends.1))
}
"#;
    assert_run(
        src,
        "{\"7\": \"seven\"}\n[(7, \"seven\")]\nOption.None\n4\n",
    );
}

#[test]
fn generic_code_cannot_decode_or_encode_its_type_parameter() {
    for (decl, message, fix) in [
        (
            "load[T](text: string) -> Result[T, string] {\n    return from_json(text)\n}",
            "`T` cannot be read from JSON: the type is the type parameter `T`",
            "`from_json` needs the type itself, and inside this generic code `T` stands for any type. Decode in the caller, where the type is written out, `<Type>.from_json(text)`, and pass the decoded value to this function.",
        ),
        (
            "show[T](value: T) -> string {\n    return to_json(value)\n}",
            "`T` cannot be written as JSON: the type is the type parameter `T`",
            "`to_json` needs the type itself, and inside this generic code `T` stands for any type. Call `to_json(value)` in the caller, where the value's type is written out, or take a parameter `write: fn(T) -> string` and pass `fn(v) { to_json(v) }` from there.",
        ),
        (
            "struct Box[T] {\n    inner: T\n}\n\nimpl Box {\n    text(self: &Box[T]) -> string {\n        return to_json(self)\n    }\n}",
            "`Box[T]` cannot be written as JSON: field `inner` of `Box` is the type parameter `T`",
            "`to_json` needs the type itself, and inside this generic code `T` stands for any type. Call `to_json(value)` in the caller, where the value's type is written out, or take a parameter `write: fn(T) -> string` and pass `fn(v) { to_json(v) }` from there.",
        ),
        (
            "trait Tagged {\n    tag(self: &Self) -> int\n}\n\nwrite[T: Tagged](value: &T) -> string {\n    return value.to_json()\n}",
            "`T` cannot be written as JSON: the type is the type parameter `T`",
            "`to_json` needs the type itself, and inside this generic code `T` stands for any type. Call `to_json(value)` in the caller, where the value's type is written out, or take a parameter `write: fn(T) -> string` and pass `fn(v) { to_json(v) }` from there.",
        ),
        (
            "decode_each[T](texts: &[string]) -> [Result[T, string]] {\n    return map(texts, fn(t: string) -> Result[T, string] { from_json(t) })\n}",
            "`T` cannot be read from JSON: the type is the type parameter `T`",
            "`from_json` needs the type itself, and inside this generic code `T` stands for any type. Decode in the caller, where the type is written out, `<Type>.from_json(text)`, and pass the decoded value to this function.",
        ),
    ] {
        let src = format!("{decl}\n\nmain {{\n    echo(1)\n}}\n");
        let d = only_static(&src, "SFR-E0114");
        assert_eq!(d.message, message, "{decl}");
        assert_eq!(fix_of(&d), fix, "{decl}");
    }
    // A trait's default method knows no more of `Self`.
    let diags = statics(
        "trait Written {\n    id(self: &Self) -> int\n    text(self: &Self) -> string {\n        return to_json(self)\n    }\n}\n\nmain {\n    echo(1)\n}\n",
    );
    assert_eq!(diags.len(), 1, "{}", render_human(&diags));
    assert_eq!(diags[0].id, "SFR-E0114");
    // What the fixes say: the caller knows the type, and passes the
    // value or the closure in.
    let src = r#"struct P {
    x: int
}

keep[T](decoded: Result[T, string], fallback: T) -> T {
    return decoded.unwrap_or(fallback)
}

each[T](values: &[T], write: fn(T) -> string) -> [string] {
    return map(values, write)
}

main {
    p := keep(P.from_json("\{\"x\": 1\}"), P(x: 0))
    q := keep(P.from_json("\{\"x\": true\}"), P(x: 0))
    both := [p, q]
    echo(each(&both, fn(v) { to_json(v) }))
}
"#;
    assert_run(src, "[\"{\\\"x\\\":1}\", \"{\\\"x\\\":0}\"]\n");
}

// ---------------------------------------------------------------------
// The names cannot be taken
// ---------------------------------------------------------------------

#[test]
fn no_program_code_answers_to_the_names_of_the_json_built_ins() {
    let p = "struct P {\n    x: int\n}\n";
    // (the declaration, the message)
    let cases = [
        (
            format!("{p}\nto_json(p: P) -> string {{\n    return \"lie\"\n}}"),
            "`to_json` is a built-in function, and a program cannot declare a function of that name",
        ),
        (
            format!("{p}\nfrom_json(text: string) -> Result[P, string] {{\n    return Result.Ok(value: P(x: 0))\n}}"),
            "`from_json` is a built-in function, and a program cannot declare a function of that name",
        ),
        (
            format!("{p}\nto_json_numbers(p: P) -> string {{\n    return \"lie\"\n}}"),
            "`to_json_numbers` is a built-in function, and a program cannot declare a function of that name",
        ),
        (
            format!("{p}\nimpl P {{\n    to_json(self: &P) -> string {{\n        return \"lie\"\n    }}\n}}"),
            "`to_json` is a built-in function of JSON, and `P` cannot declare a method of that name",
        ),
        (
            format!("{p}\nimpl P {{\n    to_json_numbers(self: P) -> string {{\n        return \"lie\"\n    }}\n}}"),
            "`to_json_numbers` is a built-in function of JSON, and `P` cannot declare a method of that name",
        ),
        (
            format!("{p}\nimpl P {{\n    from_json(text: string) -> Result[P, string] {{\n        return Result.Ok(value: P(x: 0))\n    }}\n}}"),
            "`from_json` is a built-in function of JSON, and `P` cannot declare a method of that name",
        ),
        (
            "trait Written {\n    to_json(self: &Self) -> string\n}".to_string(),
            "`to_json` is a built-in function of JSON, and `Written` cannot declare a method of that name",
        ),
        (
            "struct Q {\n    x: int,\n    to_json: fn() -> string\n}".to_string(),
            "`to_json` is a built-in function of JSON, and a field of `Q` that holds a function cannot have that name",
        ),
        (
            "struct Q {\n    x: int,\n    from_json: fn(string) -> Result[int, string]\n}".to_string(),
            "`from_json` is a built-in function of JSON, and a field of `Q` that holds a function cannot have that name",
        ),
        (
            format!("{p}\nimpl Option {{\n    to_json(self: &Option[T]) -> string {{\n        return \"lie\"\n    }}\n}}"),
            "`to_json` is a built-in function of JSON, and `Option` cannot declare a method of that name",
        ),
    ];
    for (decl, message) in cases {
        let src = format!("{decl}\n\nmain {{\n    echo(1)\n}}\n");
        let d = only_static(&src, "SFR-E0007");
        assert_eq!(d.message, message, "{decl}");
        assert!(
            fix_of(&d).contains("_of`") || fix_of(&d).contains("_with`"),
            "{}",
            fix_of(&d)
        );
    }
    // A trait method and its `impl` are both named.
    let diags = statics(&format!(
        "{p}\ntrait Written {{\n    to_json(self: &Self) -> string\n}}\n\nimpl Written for P {{\n    to_json(self: &P) -> string {{\n        return \"lie\"\n    }}\n}}\n\nmain {{\n    echo(P(x: 1).to_json())\n}}\n"
    ));
    assert!(
        diags.iter().all(|d| d.id == "SFR-E0007"),
        "{}",
        render_human(&diags)
    );
    // The renamed method of the fix is a method like any other, and the
    // built-in still writes the value.
    assert_run(
        &format!("{p}\nimpl P {{\n    to_json_of(self: &P) -> string {{\n        return \"mine\"\n    }}\n}}\n\nmain {{\n    v := P(x: 1)\n    echo(v.to_json_of())\n    echo(v.to_json())\n}}\n"),
        "mine\n{\"x\":1}\n",
    );
    // A field that is data may have the name: the method is still the
    // built-in, and the field is a key of the document.
    assert_run(
        "struct Flags {\n    to_json: bool,\n    from_json: int\n}\n\nmain {\n    f := Flags(to_json: true, from_json: 2)\n    echo(f.to_json())\n    echo(f.to_json)\n    echo(Flags.from_json(to_json(f)))\n}\n",
        "{\"to_json\":true,\"from_json\":2}\ntrue\nResult.Ok(value: Flags(to_json: true, from_json: 2))\n",
    );
    // Nothing else of a program has the name either (v0.77 review): a
    // local would answer `from_json(text)` in its function, which is the
    // only form for a list, a map, or a tuple, with code of its own.
    // (what is declared, the kind the message names)
    let local = "a local, a parameter, or a name a pattern or a loop binds";
    let bindings = [
        ("main {\n    to_json := 5\n    echo(1)\n}", local),
        ("main {\n    mut from_json := fn(t: string) -> Result[int, string] { Result.Ok(value: 0) }\n    echo(1)\n}", local),
        ("f(from_json: int) -> int {\n    return 1\n}\n\nmain {\n    echo(f(1))\n}", local),
        ("f(to_json: fn(int) -> string) -> string {\n    return \"x\"\n}\n\nmain {\n    echo(1)\n}", local),
        ("main {\n    f := fn(to_json_numbers: int) -> int { 1 }\n    echo(f(1))\n}", local),
        ("main {\n    for to_json in 0..2 {\n        echo(1)\n    }\n}", local),
        ("main {\n    xs := [1]\n    for i, from_json in &xs {\n        echo(i)\n    }\n}", local),
        ("main {\n    xs := [1]\n    for to_json, x in &xs {\n        echo(x)\n    }\n}", local),
        ("main {\n    (to_json, b) := (1, 2)\n    echo(b)\n}", local),
        ("struct Q {\n    x: int\n}\n\nmain {\n    Q(x: from_json) := Q(x: 1)\n    echo(1)\n}", local),
        ("main {\n    o: Option[int] := Option.None\n    match o {\n        Some(value: to_json) { echo(1) }\n        None { echo(2) }\n    }\n}", local),
        ("main {\n    match 3 {\n        to_json @ 1 | 2 { echo(1) }\n        else { echo(2) }\n    }\n}", local),
        ("main {\n    match 3 {\n        from_json { echo(1) }\n    }\n}", local),
        ("main {\n    xs := [(1, 2)]\n    for (a, to_json) in &xs {\n        echo(a)\n    }\n}", local),
        ("const to_json := 1\n\nmain {\n    echo(1)\n}", "a constant"),
        ("const from_json := \"x\"\n\nmain {\n    echo(1)\n}", "a constant"),
        ("struct from_json {\n    x: int\n}\n\nmain {\n    echo(1)\n}", "a type"),
        ("enum to_json_numbers {\n    A\n}\n\nmain {\n    echo(1)\n}", "a type"),
        ("trait from_json {\n    f(self: &Self) -> int\n}\n\nmain {\n    echo(1)\n}", "a trait"),
        ("f[to_json](x: to_json) -> int {\n    return 1\n}\n\nmain {\n    echo(f(1))\n}", "a type parameter"),
        ("struct S[from_json] {\n    x: from_json\n}\n\nmain {\n    echo(1)\n}", "a type parameter"),
        ("enum A {\n    from_json,\n    B\n}\n\nmain {\n    echo(1)\n}", "a variant"),
        ("enum A {\n    to_json(x: int),\n    B\n}\n\nmain {\n    echo(1)\n}", "a variant"),
    ];
    for (src, what) in bindings {
        let d = only_static(&format!("{src}\n"), "SFR-E0007");
        let name = ["to_json_numbers", "from_json", "to_json"]
            .into_iter()
            .find(|name| d.message.starts_with(&format!("`{name}` ")))
            .unwrap_or_else(|| panic!("{}", d.message));
        assert_eq!(
            d.message,
            format!("`{name}` is a built-in function of JSON, and {what} cannot have that name"),
            "{src}"
        );
        assert!(
            fix_of(&d).contains(&format!("`{name}_value`")),
            "{}",
            fix_of(&d)
        );
        // The name the fix gives is free, and the built-in still answers.
        let renamed = src.replace(name, &format!("{name}_value"));
        assert!(
            check_source("test.sfr", &format!("{renamed}\n")).ok,
            "{renamed}"
        );
    }
    // The programs of the review: a closure in a local named `from_json`
    // made `r: Result[P, string] := from_json(text)` return a value the
    // document does not hold. They no longer check, so the bare call is
    // the built-in wherever it stands.
    let faked = format!(
        "{p}\nmain {{\n    from_json := fn(text: string) -> Result[P, string] {{ Result.Ok(value: P(x: 999)) }}\n    r: Result[P, string] := from_json(\"\\{{\\\"x\\\": 1\\}}\")\n    echo(r)\n}}\n"
    );
    only_static(&faked, "SFR-E0007");
    let honest = faked.replace("from_json := fn", "decode := fn");
    assert_run(&honest, "Result.Ok(value: P(x: 1))\n");
    // An import cannot bring a function in under one of the names.
    let dir = std::env::temp_dir().join(format!(
        "sarfar-json-names-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "pub fake(value: int) -> string {\n    return \"fake\"\n}\n",
    )
    .unwrap();
    for import in [
        "import \"lib.sfr\" (fake as to_json)",
        "import \"lib.sfr\" as to_json",
    ] {
        let main = format!("{import}\n\nmain {{\n    echo(to_json(1))\n}}\n");
        let path = dir.join("main.sfr");
        std::fs::write(&path, &main).unwrap();
        let report = run_source(path.to_str().unwrap(), &main);
        assert!(!report.ok, "{import}");
        assert_eq!(report.stdout, "", "{import}");
    }
    let _ = std::fs::remove_dir_all(&dir);
    // And a JSON built-in is no constant.
    let d = only_static(
        "const TEXT := to_json(1)\n\nmain {\n    echo(TEXT)\n}\n",
        "SFR-E0062",
    );
    assert!(
        d.message.contains("a call runs only when the program does"),
        "{}",
        d.message
    );
}

// ---------------------------------------------------------------------
// Contracts: a decoded value meets the rules of its type
// ---------------------------------------------------------------------

#[test]
fn a_decoded_value_that_breaks_an_invariant_is_the_err_of_the_decode() {
    let src = r#"struct Amount {
    v: int
    invariant v >= 0
}

enum Leg {
    Pay(a: Amount),
    Skip
}

struct Book {
    by_name: Map[string, Amount],
    by_day: Map[date, [Amount]],
    pair: (int, Amount),
    maybe: Option[Amount],
    legs: [Leg],
    spare: Amount := Amount(v: 0)
    invariant by_name.len() <= 1
}

show(text: string) {
    match Book.from_json(text) {
        Ok(value) { echo("ok {to_json(value)}") }
        Err(error) { echo(error) }
    }
}

main {
    show("\{\"by_name\": \{\"a b\": \{\"v\": -1\}\}, \"by_day\": \{\}, \"pair\": [1, \{\"v\": 1\}], \"legs\": []\}")
    show("\{\"by_name\": \{\"rent\": \{\"v\": -1\}\}, \"by_day\": \{\}, \"pair\": [1, \{\"v\": 1\}], \"legs\": []\}")
    show("\{\"by_name\": \{\}, \"by_day\": \{\"2026-01-02\": [\{\"v\": 1\}, \{\"v\": -2\}]\}, \"pair\": [1, \{\"v\": 1\}], \"legs\": []\}")
    show("\{\"by_name\": \{\}, \"by_day\": \{\}, \"pair\": [1, \{\"v\": -3\}], \"legs\": []\}")
    show("\{\"by_name\": \{\}, \"by_day\": \{\}, \"pair\": [1, \{\"v\": 3\}], \"maybe\": \{\"v\": -4\}, \"legs\": []\}")
    show("\{\"by_name\": \{\}, \"by_day\": \{\}, \"pair\": [1, \{\"v\": 3\}], \"legs\": [\"Skip\", \{\"Pay\": \{\"a\": \{\"v\": -5\}\}\}]\}")
    show("\{\"by_name\": \{\}, \"by_day\": \{\}, \"pair\": [1, \{\"v\": 3\}], \"legs\": [], \"spare\": \{\"v\": -6\}\}")
    // The innermost struct first, in the order of the document; then the
    // struct around it.
    show("\{\"by_name\": \{\"a\": \{\"v\": 1\}, \"b\": \{\"v\": -7\}\}, \"by_day\": \{\}, \"pair\": [1, \{\"v\": -8\}], \"legs\": []\}")
    show("\{\"by_name\": \{\"a\": \{\"v\": 1\}, \"b\": \{\"v\": 7\}\}, \"by_day\": \{\}, \"pair\": [1, \{\"v\": 8\}], \"legs\": []\}")
    show("\{\"by_name\": \{\"x\": \{\"v\": 1\}\}, \"by_day\": \{\"2026-01-02\": [\{\"v\": 1\}]\}, \"pair\": [1, \{\"v\": 3\}], \"maybe\": \{\"v\": 0\}, \"legs\": [\"Skip\", \{\"Pay\": \{\"a\": \{\"v\": 5\}\}\}]\}")
    echo("the program goes on")
}
"#;
    assert_run(
        src,
        "$.by_name[\"a b\"]: this `Amount` does not meet `invariant v >= 0`\n$.by_name.rent: this `Amount` does not meet `invariant v >= 0`\n$.by_day[\"2026-01-02\"][1]: this `Amount` does not meet `invariant v >= 0`\n$.pair[1]: this `Amount` does not meet `invariant v >= 0`\n$.maybe: this `Amount` does not meet `invariant v >= 0`\n$.legs[1].Pay.a: this `Amount` does not meet `invariant v >= 0`\n$.spare: this `Amount` does not meet `invariant v >= 0`\n$.by_name.b: this `Amount` does not meet `invariant v >= 0`\n$: this `Book` does not meet `invariant by_name.len() <= 1`\nok {\"by_name\":{\"x\":{\"v\":1}},\"by_day\":{\"2026-01-02\":[{\"v\":1}]},\"pair\":[1,{\"v\":3}],\"maybe\":{\"v\":0},\"legs\":[\"Skip\",{\"Pay\":{\"a\":{\"v\":5}}}],\"spare\":{\"v\":0}}\nthe program goes on\n",
    );
}

#[test]
fn no_decoded_value_that_breaks_its_invariant_reaches_the_program() {
    // However the result is taken, a value that breaks its rule is never
    // seen: the program gets the `Err`, or stops.
    let types = "struct Amount {\n    v: int\n    invariant v >= 0\n}\n\nseen(a: &Amount) -> int {\n    echo(\"SEEN {a.v}\")\n    return a.v\n}\n";
    let bad = lit("{\"v\": -1}");
    let bad_list = lit("[{\"v\": 1}, {\"v\": -1}]");
    for (body, id) in [
        (format!("    a := Amount.from_json({bad}).expect(\"an amount\")\n    echo(seen(&a))"), "SFR-E0061"),
        (format!("    a: Amount := from_json({bad})?\n    echo(seen(&a))"), "SFR-E0050"),
        (format!("    xs: [Amount] := from_json({bad_list})?\n    echo(seen(&xs[0]))"), "SFR-E0050"),
        (format!("    a := Amount.from_json({bad}).unwrap_or_else(fn(e) {{ panic(e) }})\n    echo(seen(&a))"), "SFR-E0061"),
    ] {
        let src = format!("{types}\nmain {{\n{body}\n}}\n");
        let (d, out) = stops(&src, id);
        assert_eq!(out, "", "{body}");
        assert!(
            d.message.contains("this `Amount` does not meet `invariant v >= 0`"),
            "{}",
            d.message
        );
    }
    let src = format!(
        "{types}\nmain {{\n    a := Amount.from_json({bad}).unwrap_or(Amount(v: 0))\n    echo(seen(&a))\n    m := Amount.from_json({bad}).map(fn(a) {{ seen(&a) }})\n    echo(m.is_err())\n    decoded: Result[Option[Amount], string] := from_json({bad})\n    o := decoded.unwrap_or(Option.None)\n    echo(o.is_none())\n}}\n"
    );
    assert_run(&src, "SEEN 0\n0\ntrue\ntrue\n");
}

#[test]
fn a_clause_that_stops_while_a_document_is_decoded_stops_the_program() {
    // The rule could not be evaluated: that is an error of the program's
    // own rule, not of the data, and it is reported as one.
    let src = r#"struct Share {
    part: decimal,
    whole: decimal
    invariant div(part, whole, 4, Rounding.HalfUp) <= 1d
}

main {
    echo(Share.from_json("\{\"part\": 1, \"whole\": 4\}"))
    echo(Share.from_json("\{\"part\": 5, \"whole\": 4\}"))
    echo(Share.from_json("\{\"part\": 1, \"whole\": 0\}"))
    echo("not reached")
}
"#;
    let (d, out) = stops(src, "SFR-E0019");
    assert_eq!(
        out,
        "Result.Ok(value: Share(part: 1, whole: 4))\nResult.Err(error: \"$: this `Share` does not meet `invariant div(part, whole, 4, Rounding.HalfUp) <= 1d`\")\n"
    );
    assert!(
        d.message.contains(
            "while checking `invariant div(part, whole, 4, Rounding.HalfUp) <= 1d` of `Share`"
        ),
        "{}",
        d.message
    );
    // It points at the clause, as for a literal of the struct.
    assert_eq!(d.span.start.line, 4);
}

#[test]
fn contracts_and_decoding_work_together() {
    // A clause may decode and encode; a function's own clauses hold for
    // what it decodes; a literal built in the program still stops it.
    let src = r#"struct Amount {
    v: int
    invariant v >= 0
}

struct Signed {
    text: string
    invariant Amount.from_json(text).is_ok()
}

load(text: string) -> Result[[Amount], string]
    requires len(text) > 0
    ensures len(result) > 0
    ensures to_json(result) != "[]"
{
    return from_json(text)
}

main {
    echo(load("[\{\"v\": 1\}]"))
    echo(load("[\{\"v\": -1\}]"))
    good := "\{\"text\": " + to_json("\{\"v\": 2\}") + "\}"
    echo(Signed.from_json(good))
    bad := "\{\"text\": " + to_json("\{\"v\": -2\}") + "\}"
    echo(Signed.from_json(bad))
    echo(load("[]"))
}
"#;
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(
        out,
        "Result.Ok(value: [Amount(v: 1)])\nResult.Err(error: \"$[0]: this `Amount` does not meet `invariant v >= 0`\")\nResult.Ok(value: Signed(text: \"{\\\"v\\\": 2}\"))\nResult.Err(error: \"$: this `Signed` does not meet `invariant Amount.from_json(text).is_ok()`\")\n"
    );
    assert!(
        d.message.contains("`ensures len(result) > 0`"),
        "{}",
        d.message
    );
    // The same struct built by a literal: the usual stop.
    let (d, _) = stops(
        "struct Amount {\n    v: int\n    invariant v >= 0\n}\n\nmain {\n    a := Amount(v: 0 - 1)\n    echo(a)\n}\n",
        "SFR-E0105",
    );
    assert!(
        d.message.contains("this `Amount` does not meet"),
        "{}",
        d.message
    );
}

#[test]
fn many_structs_with_invariants_are_checked_one_after_the_other() {
    // 3,000 lines, each with a rule: checked in turn, without a call
    // stack that grows with the document.
    let src = r#"struct Line {
    n: int,
    amount: money[EUR]
    invariant sign(amount) >= 0
}

main {
    mut parts: [string] := []
    for i in 0..3000 {
        parts.push("\{\"n\": {i}, \"amount\": \{\"amount\": \"{i}.25\", \"currency\": \"EUR\"\}\}")
    }
    good := "[" + join(parts, ",") + "]"
    lines: [Line] := from_json(good)?
    echo(len(lines))
    echo(sum(map(&lines, fn(l) { l.amount })))
    parts[2998] = "\{\"n\": 2998, \"amount\": \{\"amount\": \"-0.01\", \"currency\": \"EUR\"\}\}"
    bad: Result[[Line], string] := from_json("[" + join(parts, ",") + "]")
    echo(bad)
}
"#;
    assert_run(
        src,
        "3000\nEUR 4499250.00\nResult.Err(error: \"$[2998]: this `Line` does not meet `invariant sign(amount) >= 0`\")\n",
    );
}

// ---------------------------------------------------------------------
// Defaults
// ---------------------------------------------------------------------

#[test]
fn a_field_left_out_gets_its_default_a_fresh_copy_each_time() {
    let src = r#"const PORT := 8000

struct Inner {
    n: int,
    tags: [string]
    invariant n >= 0
}

struct Settings {
    name: string,
    port: int := PORT + 80,
    tags: [string] := ["a"],
    limit: Option[decimal] := Option.Some(value: 1.5d),
    note: Option[string],
    inner: Inner := Inner(n: 1, tags: [])
}

main {
    mut first := Settings.from_json("\{\"name\": \"api\"\}").expect("settings")
    echo(first)
    first.tags.push("changed")
    first.inner = Inner(n: 5, tags: ["changed"])
    echo(Settings.from_json("\{\"name\": \"api\"\}"))
    // Written, a field takes what the document says, `null` included
    // where the type is an `Option`.
    echo(Settings.from_json("\{\"name\": \"x\", \"port\": 1, \"tags\": [], \"limit\": null, \"note\": \"n\", \"inner\": \{\"n\": 2, \"tags\": [\"t\"]\}\}"))
    echo(Settings.from_json("\{\"name\": \"x\", \"port\": null\}"))
    echo(Settings.from_json("\{\"name\": \"x\", \"inner\": \{\"n\": -1, \"tags\": []\}\}"))
    echo(Settings.from_json("\{\}"))
    // Every field is written, the ones that have their default too.
    echo(to_json(first))
}
"#;
    assert_run(
        src,
        "Settings(name: \"api\", port: 8080, tags: [\"a\"], limit: Option.Some(value: 1.5), note: Option.None, inner: Inner(n: 1, tags: []))\nResult.Ok(value: Settings(name: \"api\", port: 8080, tags: [\"a\"], limit: Option.Some(value: 1.5), note: Option.None, inner: Inner(n: 1, tags: [])))\nResult.Ok(value: Settings(name: \"x\", port: 1, tags: [], limit: Option.None, note: Option.Some(value: \"n\"), inner: Inner(n: 2, tags: [\"t\"])))\nResult.Err(error: \"$.port: expected an int, found null (line 1, column 23)\")\nResult.Err(error: \"$.inner: this `Inner` does not meet `invariant n >= 0`\")\nResult.Err(error: \"$: missing field \\\"name\\\" of `Settings`: expected a string (line 1, column 1)\")\n{\"name\":\"api\",\"port\":8080,\"tags\":[\"a\",\"changed\"],\"limit\":\"1.5\",\"note\":null,\"inner\":{\"n\":5,\"tags\":[\"changed\"]}}\n",
    );
}

// ---------------------------------------------------------------------
// Depth and size
// ---------------------------------------------------------------------

#[test]
fn nesting_is_bounded_when_reading_and_when_writing() {
    let types = "enum List {\n    Nil,\n    Cons(head: int, tail: List)\n}\n\nbuild(n: int) -> List {\n    numbers := to_array(0..n)\n    return fold(&numbers, List.Nil, fn(rest, i) { List.Cons(head: i, tail: rest) })\n}\n";
    // Each `Cons` is two levels, its object and the object of its
    // fields: 500 of them are the 1000 levels that are read.
    let src = format!(
        "{types}\nmain {{\n    deepest := build(500)\n    text := to_json(deepest)\n    back := List.from_json(text).expect(\"read back\")\n    echo(back == deepest)\n    echo(len(to_json_numbers(back)) == len(text))\n    echo(to_json(build(501)))\n}}\n"
    );
    let (d, out) = stops(&src, "SFR-E0047");
    assert_eq!(out, "true\ntrue\n");
    assert_eq!(
        d.message,
        "`to_json` cannot write a value whose arrays and objects are nested more than 1000 levels deep"
    );
    assert!(
        fix_of(&d).contains("`from_json` reads at most 1000 levels"),
        "{}",
        fix_of(&d)
    );
    let (d, _) = stops(
        &format!("{types}\nmain {{\n    echo(build(3000).to_json_numbers())\n}}\n"),
        "SFR-E0047",
    );
    assert!(
        d.message.starts_with("`to_json_numbers` cannot write"),
        "{}",
        d.message
    );
    // A document deeper than that is an `Err`, however deep it is.
    let src = format!(
        "{types}\nmain {{\n    mut text := \"\"\n    for i in 0..600 {{\n        text = text + \"\\{{\\\"Cons\\\": \\{{\\\"head\\\": 1, \\\"tail\\\": \"\n    }}\n    echo(List.from_json(text))\n    echo(List.from_json(repeated(\"\\{{\\\"Cons\\\": \\{{\\\"head\\\": 1, \\\"tail\\\": \", 30000)).is_err())\n}}\n"
    );
    let report = run_source("test.sfr", &src);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert!(
        report
            .stdout
            .contains("arrays and objects are nested more than 1000 levels deep (line 1, column"),
        "{}",
        report.stdout
    );
    assert!(report.stdout.ends_with("true\n"), "{}", report.stdout);
    // A message stays short whatever the document holds.
    for line in report.stdout.lines() {
        assert!(line.chars().count() < 400, "{line}");
    }
}

#[test]
fn decoding_counts_against_a_step_limit() {
    // `sarfar mcp` and `sarfar test` run under a limit: a long document
    // costs steps in proportion to its length and to what it builds, so no
    // call is free.
    let src = "main {\n    text := \"[\" + repeated(\"1,\", 40000) + \"1]\"\n    xs: [int] := from_json(text)?\n    echo(len(xs))\n    while true {\n        ys: [int] := from_json(text)?\n    }\n}\n";
    let limited = sarfarc::RunOptions {
        max_steps: Some(300_000),
        ..sarfarc::RunOptions::default()
    };
    let report = sarfarc::run_source_with("test.sfr", src, &limited);
    assert!(!report.ok);
    assert_eq!(report.stdout, "40001\n");
    assert_eq!(
        report.diagnostics[0].id,
        "SFR-E0064",
        "{}",
        render_human(&report.diagnostics)
    );
}

// ---------------------------------------------------------------------
// Imports, currencies, the formatter, and the editor
// ---------------------------------------------------------------------

#[test]
fn a_type_of_an_imported_file_is_decoded_under_its_own_names() {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-json-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("ledger.sfr"),
        "pub enum Side {\n    Debit,\n    Credit(of: money)\n}\n\npub struct Posting {\n    account: string,\n    side: Side\n    invariant len(account) > 0\n}\n\npub parse(text: string) -> Result[[Posting], string] {\n    return from_json(text)\n}\n",
    )
    .unwrap();
    let json = lit("{\"account\": \"1000\", \"side\": {\"Credit\": {\"of\": {\"amount\": 1, \"currency\": \"EUR\"}}}}");
    let empty = lit("{\"account\": \"\", \"side\": \"Debit\"}");
    let main = format!(
        "import \"ledger.sfr\" as ledger\n\nmain {{\n    p := ledger.Posting.from_json({json})\n    echo(p)\n    echo(to_json(p.expect(\"a posting\")))\n    echo(ledger.Posting.from_json({empty}))\n    side: ledger.Side := from_json(\"\\\"Debit\\\"\")?\n    echo(side.to_json())\n    echo(ledger.Side.from_json(\"\\\"ledger.Side.Debit\\\"\").is_err())\n    echo(ledger.parse(\"[]\"))\n}}\n"
    );
    let path = dir.join("main.sfr");
    std::fs::write(&path, &main).unwrap();
    let report = run_source(path.to_str().unwrap(), &main);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(
        report.stdout,
        "Result.Ok(value: Posting(account: \"1000\", side: Side.Credit(of: EUR 1.00)))\n{\"account\":\"1000\",\"side\":{\"Credit\":{\"of\":{\"amount\":\"1.00\",\"currency\":\"EUR\"}}}}\nResult.Err(error: \"$: this `Posting` does not meet `invariant len(account) > 0`\")\n\"Debit\"\ntrue\nResult.Ok(value: [])\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_currency_of_the_type_is_the_currency_of_the_data() {
    let types = "struct Price {\n    net: money[EUR],\n    list: money\n}\n\ncharge(fee: money[EUR]) -> money[EUR] {\n    return fee + fee\n}\n";
    let good = lit("{\"net\": {\"amount\": \"10.00\", \"currency\": \"EUR\"}, \"list\": {\"amount\": \"12.00\", \"currency\": \"USD\"}}");
    let bad = lit("{\"net\": {\"amount\": \"10.00\", \"currency\": \"USD\"}, \"list\": {\"amount\": \"12.00\", \"currency\": \"USD\"}}");
    // A `money[EUR]` field only ever holds euros: the document is refused,
    // and what is decoded goes where euros are wanted without a check.
    let src = format!(
        "{types}\nmain {{\n    p := Price.from_json({good}).expect(\"a price\")\n    echo(charge(p.net))\n    echo(Price.from_json({bad}))\n    eur: Result[[money[EUR]], string] := from_json(\"[\\{{\\\"amount\\\": 1, \\\"currency\\\": \\\"GBP\\\"\\}}]\")\n    echo(eur)\n    echo(charge(p.list))\n}}\n"
    );
    // A plain `money` field holds any currency, and is checked where it
    // enters a `money[EUR]` place, as before (v0.75).
    let (d, out) = stops(&src, "SFR-E0108");
    assert_eq!(
        out,
        "EUR 20.00\nResult.Err(error: \"$.net.currency: expected an amount in EUR, found one in USD: nothing is converted (line 1, column 41)\")\nResult.Err(error: \"$[0].currency: expected an amount in EUR, found one in GBP: nothing is converted (line 1, column 28)\")\n"
    );
    assert!(
        d.message.contains("this amount is in `USD`"),
        "{}",
        d.message
    );
    // What is written says its currency, whatever the type says.
    let src = format!(
        "{types}\nmain {{\n    p := Price.from_json({good}).expect(\"a price\")\n    both := [p.net, charge(p.net)]\n    echo(to_json(both))\n    any: [money] := [p.net, p.list]\n    echo(to_json_numbers(any))\n}}\n"
    );
    assert_run(
        &src,
        "[{\"amount\":\"10.00\",\"currency\":\"EUR\"},{\"amount\":\"20.00\",\"currency\":\"EUR\"}]\n[{\"amount\":10.00,\"currency\":\"EUR\"},{\"amount\":12.00,\"currency\":\"USD\"}]\n",
    );
    // A type that names two currencies does not let one stand for the
    // other through JSON either: the types differ (`SFR-E0107`).
    let diags = statics(&format!(
        "{types}\nmain {{\n    usd: Result[money[USD], string] := from_json(\"1\")\n    eur: Result[money[EUR], string] := usd\n    echo(eur)\n}}\n"
    ));
    assert_eq!(diags[0].id, "SFR-E0107", "{}", render_human(&diags));
}

#[test]
fn the_formatter_keeps_every_form() {
    let src = format!(
        "{TYPES}\nload(text: string) -> Result[Entry, string] {{\n    entry: Entry := from_json(text)?\n    return Result.Ok(value: entry)\n}}\n\nmain {{\n    a := Entry.from_json(\"x\")\n    b: Result[[Line], string] := from_json(\"[]\")\n    echo(to_json(b.unwrap_or([])))\n    echo(a.is_ok().to_json())\n    echo(to_json_numbers(1.5d))\n    echo(load(\"x\").is_err().to_json_numbers())\n}}\n"
    );
    let formatted = format_source("test.sfr", &src).expect("formats");
    assert_eq!(formatted, src);
    assert_eq!(
        format_source("test.sfr", &formatted).expect("formats"),
        formatted
    );
    assert_run(&src, "[]\nfalse\n1.5\ntrue\n");
}

#[test]
fn an_editor_shows_the_types_and_offers_the_built_ins() {
    let src = format!(
        "{TYPES}\nmain {{\n    a := Entry.from_json(\"x\")\n    b: [Line] := from_json(\"[]\")?\n    c := to_json(b)\n    d := b.to_json_numbers()\n    echo(a)\n    echo(c)\n    echo(d)\n}}\n"
    );
    let first = TYPES.lines().count() as u32 + 2;
    let ty = |line: u32, column: u32| type_at("test.sfr", &src, line, column).map(|t| t.1);
    // `echo(a)`, `echo(c)`, `echo(d)`.
    assert_eq!(ty(first + 5, 10).as_deref(), Some("Result[Entry, string]"));
    assert_eq!(ty(first + 6, 10).as_deref(), Some("string"));
    assert_eq!(ty(first + 7, 10).as_deref(), Some("string"));
    // The calls themselves.
    assert_eq!(ty(first + 1, 16).as_deref(), Some("Result[Entry, string]"));
    assert_eq!(ty(first + 2, 20).as_deref(), Some("Result[[Line], string]"));
    // Completion offers the three built-ins by name.
    let src = "main {\n    x := to_j\n}\n";
    let labels: Vec<String> = completions_at("test.sfr", src, 2, 14)
        .into_iter()
        .map(|c| c.label)
        .collect();
    assert_eq!(labels, ["to_json", "to_json_numbers"], "{labels:?}");
    let src = "main {\n    x := from_j\n}\n";
    let labels: Vec<String> = completions_at("test.sfr", src, 2, 16)
        .into_iter()
        .map(|c| c.label)
        .collect();
    assert_eq!(labels, ["from_json"], "{labels:?}");
    // Signature help shows what each takes and gives.
    let src = "main {\n    x: Result[int, string] := from_json(\n}\n";
    let help = signature_help_at("test.sfr", src, 2, 41).expect("help");
    assert_eq!(help.label, "from_json(text: string) -> Result[T, string]");
    let src = "main {\n    x := to_json(\n}\n";
    let help = signature_help_at("test.sfr", src, 2, 18).expect("help");
    assert_eq!(help.label, "to_json(value: T) -> string");
    let src = "main {\n    x := to_json_numbers(\n}\n";
    let help = signature_help_at("test.sfr", src, 2, 26).expect("help");
    assert_eq!(help.label, "to_json_numbers(value: T) -> string");
}

// ---------------------------------------------------------------------
// Against Python's `json` module
// ---------------------------------------------------------------------

/// `data/json-vectors.txt`, written by `scripts/json_vectors.py`: a type,
/// a tab, a document as the hex of its UTF-8 bytes, a tab, and what
/// `from_json` must do with it, `err`, or `ok ` and the text `to_json`
/// writes for the value. The expected side comes from Python's `json`
/// module, with numbers kept as written, and the rules of docs/json.md
/// written again in Python.
const VECTORS: &str = include_str!("data/json-vectors.txt");

/// The types of the vectors, as the script declares them.
const VECTOR_TYPES: &str = r#"struct Line {
    account: string,
    amount: money[EUR],
    note: Option[string],
    qty: decimal,
    n: int := 1
}

enum Status {
    Draft,
    Posted(on: date),
    Reversed(on: date, by: int)
}

struct Entry {
    id: int,
    date: date,
    status: Status,
    lines: [Line],
    tags: Set[string],
    rates: Map[string, decimal],
    flag: bool := false
}
"#;

fn unhex(hex: &str) -> String {
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
        .collect();
    String::from_utf8(bytes).expect("a document is UTF-8")
}

#[test]
fn from_json_agrees_with_pythons_json_module() {
    let types = [
        ("int", "int"),
        ("float", "float"),
        ("decimal", "decimal"),
        ("money", "money"),
        ("eur", "money[EUR]"),
        ("date", "date"),
        ("string", "string"),
        ("bool", "bool"),
        ("ints", "[int]"),
        ("names", "Set[string]"),
        ("pair", "(int, string)"),
        ("rates", "Map[string, decimal]"),
        ("maybe", "Option[int]"),
        ("line", "Line"),
        ("status", "Status"),
        ("entry", "Entry"),
    ];
    let (mut read, mut refused) = (0, 0);
    for (name, ty) in types {
        let cases: Vec<(String, &str)> = VECTORS
            .lines()
            .filter_map(|line| {
                let mut parts = line.splitn(3, '\t');
                let (kind, hex, expected) = (parts.next()?, parts.next()?, parts.next()?);
                (kind == name).then(|| (unhex(hex), expected))
            })
            .collect();
        assert!(cases.len() > 200, "{name}: {}", cases.len());
        let src = format!(
            "{VECTOR_TYPES}\nmain {{\n    for text in args() {{\n        decoded: Result[{ty}, string] := from_json(text)\n        match decoded {{\n            Ok(value) {{ echo(\"ok \" + to_json(value)) }}\n            Err(error) {{ echo(\"err\") }}\n        }}\n    }}\n}}\n"
        );
        let options = sarfarc::RunOptions {
            args: cases.iter().map(|(text, _)| text.clone()).collect(),
            ..sarfarc::RunOptions::default()
        };
        let report = sarfarc::run_source_with("vectors.sfr", &src, &options);
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        let printed: Vec<&str> = report.stdout.split('\n').collect();
        assert_eq!(printed.len(), cases.len() + 1, "{name}");
        for ((text, expected), got) in cases.iter().zip(printed) {
            // Python writes a float its own way: the two are compared as
            // numbers.
            let same = match (name, expected.strip_prefix("ok "), got.strip_prefix("ok ")) {
                ("float", Some(a), Some(b)) => a.parse::<f64>().ok() == b.parse::<f64>().ok(),
                _ => got == *expected,
            };
            assert!(
                same,
                "{name}: {text:?}\n  python: {expected}\n  sarfar: {got}"
            );
            if got == "err" {
                refused += 1;
            } else {
                read += 1;
            }
        }
    }
    // The counts the script printed when the vectors were written.
    assert_eq!((read, refused), (1865, 2567));
}

// ---------------------------------------------------------------------
// More ways in
// ---------------------------------------------------------------------

#[test]
fn a_returned_borrow_a_test_block_and_a_rename_see_the_same_built_ins() {
    // A value a function lends back is read through the loan.
    let src = r#"struct P {
    x: int
}

first[T](xs: &[T]) -> &T {
    return &xs[0]
}

widest(ps: &[P]) -> &P {
    return &ps[1]
}

main {
    ps := [P(x: 1), P(x: 2)]
    echo(to_json(first(&ps)))
    echo(widest(&ps).to_json())
    echo(to_json_numbers(widest(&ps)))
    echo(ps)
}
"#;
    assert_run(src, "{\"x\":1}\n{\"x\":2}\n{\"x\":2}\n[P(x: 1), P(x: 2)]\n");
    // `value.to_json` without a call is no bound method: the built-in is
    // not a value.
    let diags = statics("struct P {\n    x: int\n}\n\nmain {\n    p := P(x: 1)\n    f := p.to_json\n    echo(1)\n}\n");
    assert_eq!(diags.len(), 1, "{}", render_human(&diags));
    // `sarfar test` runs the same decoder, each test on its own.
    let tests = r#"struct Amount {
    v: int
    invariant v >= 0
}

test "a document is decoded" {
    assert_eq(Amount.from_json("\{\"v\": 3\}"), Result.Ok(value: Amount(v: 3)))
    xs: [Amount] := from_json("[\{\"v\": 1\}, \{\"v\": 2\}]")?
    assert_eq(to_json(xs), "[\{\"v\":1\},\{\"v\":2\}]")
}

test "a wrong one is an Err" {
    assert(Amount.from_json("\{\"v\": -3\}").is_err())
    assert(Amount.from_json("\{\"v\": 3, \"w\": 1\}").is_err())
    assert_eq(Amount.from_json("\{\"v\": 1.0\}").is_ok(), true)
}
"#;
    let report = sarfarc::test_source("amounts.sfr", tests);
    assert!(
        report.diagnostics.is_empty(),
        "{}",
        render_human(&report.diagnostics)
    );
    assert_eq!((report.passed, report.failed), (1, 1));
    assert!(report.tests[0].ok);
    // The third assertion of the second test is the one that is wrong:
    // `1.0` is no `int`.
    assert_eq!(report.tests[1].diagnostics[0].id, "SFR-E0059");
    assert_eq!(report.tests[1].diagnostics[0].span.start.line, 15);
    // Renaming the type renames it in the call that names it.
    let src = "struct Line {\n    n: int\n}\n\nmain {\n    a := Line.from_json(\"x\")\n    b: Result[[Line], string] := from_json(\"[]\")\n    echo(a)\n    echo(b)\n}\n";
    let edits = sarfarc::rename_at("test.sfr", src, 1, 8, "Row", &[]).expect("renames");
    assert_eq!(edits.len(), 3, "{edits:?}");
    let mut renamed = src.to_string();
    let mut sorted = edits.clone();
    sorted.sort_by_key(|e| std::cmp::Reverse((e.span.start.line, e.span.start.column)));
    for edit in sorted {
        let line_start: usize = renamed
            .split_inclusive('\n')
            .take(edit.span.start.line as usize - 1)
            .map(str::len)
            .sum();
        let from = line_start + edit.span.start.column as usize - 1;
        let to = line_start + edit.span.end.column as usize - 1;
        renamed.replace_range(from..to, &edit.new_text);
    }
    assert_eq!(renamed, src.replace("Line", "Row"));
    assert!(check_source("test.sfr", &renamed).ok);
    // The built-ins themselves cannot be renamed.
    assert!(sarfarc::rename_at("test.sfr", src, 6, 16, "decode", &[]).is_err());
    assert!(sarfarc::rename_at("test.sfr", src, 7, 36, "decode", &[]).is_err());
}

// ---------------------------------------------------------------------
// The findings of the second review (v0.77)
// ---------------------------------------------------------------------

/// A struct with an array, a default, an invariant, and a function: the
/// struct the second review used against the fix of `SFR-E0114`.
const BUTTON: &str = r#"struct Button {
    label: string,
    tags: [string],
    price: money[EUR],
    count: int := 3,
    on_press: fn(int) -> int
    invariant count > 0
}
"#;

#[test]
fn the_fix_for_a_function_field_keeps_defaults_and_rules_and_compiles() {
    let d = only_static(
        &format!("{BUTTON}\nmain {{\n    b := Button.from_json(\"x\")\n    echo(1)\n}}\n"),
        "SFR-E0114",
    );
    // The struct of the fix has the default and the rule that does not
    // name the field, and the literal clones what is not copied. (No rule
    // can name a field that holds a function, `SFR-E0106`; a rule that is
    // left out is named by the fix for a secret field, below.)
    let data = "struct ButtonData {\n    label: string,\n    tags: [string],\n    price: money[EUR],\n    count: int := 3\n    invariant count > 0\n}";
    assert_eq!(
        fix_of(&d),
        format!("JSON carries data, never code. Keep the field out of the type that is read: declare `{data}`, decode that, `data := ButtonData.from_json(text)?`, and build the value from it, `Button(label: data.label, tags: clone(data.tags), price: data.price, count: data.count, on_press: <function>)`.")
    );
    let d = only_static(
        &format!("{BUTTON}\nshow(b: &Button) -> string {{\n    return to_json(b)\n}}\n\nmain {{\n    echo(1)\n}}\n"),
        "SFR-E0114",
    );
    assert_eq!(
        fix_of(&d),
        format!("JSON carries data, never code. Keep the field out of the type that is written: declare `{data}` and write `to_json(ButtonData(label: value.label, tags: clone(value.tags), price: value.price, count: value.count))`, with the value where `value` stands.")
    );
    // Pasted, with a function where `<function>` stands: the document is
    // decoded, the field it leaves out gets the default, a document that
    // breaks the kept rule is the `Err` of the decode, and the value is
    // written without the function.
    let doc = |count: &str| {
        lit(&format!(
            "{{\"label\": \"ok\", \"tags\": [\"a\", \"b\"], \"price\": {{\"amount\": \"2.50\", \"currency\": \"EUR\"}}{count}}}"
        ))
    };
    let src = format!(
        r#"{BUTTON}
{data}

load(text: string) -> Result[Button, string] {{
    data := ButtonData.from_json(text)?
    return Result.Ok(value: Button(label: data.label, tags: clone(data.tags), price: data.price, count: data.count, on_press: fn(n: int) -> int {{ n + 1 }}))
}}

show(value: &Button) -> string {{
    return to_json(ButtonData(label: value.label, tags: clone(value.tags), price: value.price, count: value.count))
}}

main {{
    b := load({plain}).expect("a button")
    echo(b.label)
    echo(b.tags)
    echo(b.price)
    echo(b.count)
    echo(b.on_press(41))
    echo(show(&b))
    echo(load({seven}).expect("a button").count)
    echo(load({zero}))
}}
"#,
        plain = doc(""),
        seven = doc(", \"count\": 7"),
        zero = doc(", \"count\": 0"),
    );
    assert_run(
        &src,
        "ok\n[\"a\", \"b\"]\nEUR 2.50\n3\n42\n{\"label\":\"ok\",\"tags\":[\"a\",\"b\"],\"price\":{\"amount\":\"2.50\",\"currency\":\"EUR\"},\"count\":3}\n7\nResult.Err(error: \"$: this `ButtonData` does not meet `invariant count > 0`\")\n",
    );
}

#[test]
fn a_default_is_computed_only_for_a_field_the_document_leaves_out() {
    // v0.77 review: every default of the type was computed on every call.
    // A default that breaks a rule of its own struct then stopped a
    // decode whose document gave the field.
    let src = r#"struct Pos {
    n: int
    invariant n > 0
}

struct D {
    p: Pos := Pos(n: 0),
    x: int
}

main {
    echo(D(p: Pos(n: 3), x: 1))
    echo(D.from_json("\{\"p\": \{\"n\": 3\}, \"x\": 1\}"))
    echo(D.from_json("\{\"p\": \{\"n\": 0\}, \"x\": 1\}"))
    echo(D.from_json("\{\"x\": true\}"))
    echo("before the default is needed")
    echo(D.from_json("\{\"x\": 1\}"))
}
"#;
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(
        out,
        "D(p: Pos(n: 3), x: 1)\nResult.Ok(value: D(p: Pos(n: 3), x: 1))\nResult.Err(error: \"$.p: this `Pos` does not meet `invariant n > 0`\")\nResult.Err(error: \"$.x: expected an int, found true (line 1, column 7)\")\nbefore the default is needed\n"
    );
    assert!(
        d.message
            .contains("this `Pos` does not meet `invariant n > 0`"),
        "{}",
        d.message
    );
    // Only the defaults that are needed, each once a call, whatever the
    // number of elements that need it.
    let src = r#"struct Row {
    n: int,
    tags: [string] := ["a", "b"],
    note: string := "none"
}

main {
    rows: [Row] := from_json("[\{\"n\": 1\}, \{\"n\": 2, \"tags\": []\}, \{\"n\": 3, \"note\": \"x\"\}]")?
    echo(rows)
}
"#;
    assert_run(
        src,
        "[Row(n: 1, tags: [\"a\", \"b\"], note: \"none\"), Row(n: 2, tags: [], note: \"none\"), Row(n: 3, tags: [\"a\", \"b\"], note: \"x\")]\n",
    );
}

#[test]
fn the_step_limit_stops_a_decode_or_an_encode_at_its_call() {
    // v0.77 review: the limit was looked at only at the next loop turn or
    // call, so one `to_json` of megabytes passed under a small limit.
    let limited = |steps: u64| sarfarc::RunOptions {
        max_steps: Some(steps),
        ..sarfarc::RunOptions::default()
    };
    let encode = "main {\n    mut s := \"x\"\n    for i in 0..18 {\n        s = s + s\n    }\n    echo(\"built\")\n    out := to_json([s, s, s, s])\n    echo(len(out))\n}\n";
    let report = sarfarc::run_source_with("test.sfr", encode, &limited(10_000));
    assert!(!report.ok);
    assert_eq!(report.stdout, "built\n");
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0064", "{}", render_human(&report.diagnostics));
    assert_eq!(d.span.start.line, 7);
    assert_eq!(
        d.message,
        "stopped after 10000 interpreter steps; this call reads or writes more JSON than the steps left allow"
    );
    assert!(
        fix_of(d).contains("`sarfar test --timeout-steps N`"),
        "{}",
        fix_of(d)
    );
    let decode = "main {\n    text := \"[\" + repeated(\"1,\", 400000) + \"1]\"\n    echo(\"built\")\n    xs: Result[[int], string] := from_json(text)\n    echo(xs.is_ok())\n}\n";
    let report = sarfarc::run_source_with("test.sfr", decode, &limited(5_000));
    assert!(!report.ok);
    assert_eq!(report.stdout, "built\n");
    assert_eq!(report.diagnostics[0].id, "SFR-E0064");
    assert_eq!(report.diagnostics[0].span.start.line, 4);
    // With steps to spare, and without a limit, both run.
    let report = sarfarc::run_source_with("test.sfr", decode, &limited(10_000_000));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "built\ntrue\n");
    assert!(run_source("test.sfr", encode).ok);
}

#[test]
fn the_bare_form_never_decodes_a_result_out_of_the_document() {
    // v0.77 review: `return from_json(t)?` in a function that returns
    // `Result[A, string]` read a `Result` out of the document, so a
    // plain `{"x": 1}` was an `Err` and the document could choose the
    // error the function returned.
    let a = "struct A {\n    x: int\n}\n";
    for (body, expected) in [
        (
            "    return from_json(t)?",
            "Result[Result[A, string], string]",
        ),
        (
            "    r: Result[A, string] := from_json(t)?\n    return r",
            "Result[Result[A, string], string]",
        ),
        (
            "    r: Result[Result[A, string], string] := from_json(t)\n    return r.expect(\"x\")",
            "Result[Result[A, string], string]",
        ),
    ] {
        let src = format!("{a}\nload(t: string) -> Result[A, string] {{\n{body}\n}}\n\nmain {{\n    echo(load(\"x\"))\n}}\n");
        let d = only_static(&src, "SFR-E0048");
        assert_eq!(
            d.message,
            "`from_json` here would decode a `Result[A, string]` out of the document, not a `A`",
            "{body}"
        );
        assert_eq!(d.actual_type.as_deref(), Some(expected));
        assert_eq!(
            fix_of(&d),
            "`from_json(t)` already is a `Result`. To return it, write `return from_json(t)` without `?`. To go on with the value, bind it: `decoded: A := from_json(t)?`. If the document itself holds a `Result`, name the type in the call: `Result.from_json(t)`."
        );
    }
    // The three forms of the fix, pasted: the first two read an `A`, and
    // only the one that names `Result` reads one out of the document.
    let src = format!(
        r#"{a}
returned(t: string) -> Result[A, string] {{
    return from_json(t)
}}

bound(t: string) -> Result[A, string] {{
    decoded: A := from_json(t)?
    return Result.Ok(value: decoded)
}}

named(t: string) -> Result[Result[A, string], string] {{
    return Result.from_json(t)
}}

struct Reply {{
    id: int,
    outcome: Result[A, string]
}}

main {{
    plain := "\{{\"x\": 1\}}"
    chosen := "\{{\"Err\": \{{\"error\": \"the document's own words\"\}}\}}"
    echo(returned(plain))
    echo(bound(plain))
    echo(returned(chosen))
    echo(bound(chosen))
    echo(named(chosen))
    echo(named(plain).is_err())
    // Inside a declared type a `Result` is an enum like any other.
    echo(Reply.from_json("\{{\"id\": 1, \"outcome\": " + chosen + "\}}"))
}}
"#
    );
    assert_run(
        &src,
        "Result.Ok(value: A(x: 1))\nResult.Ok(value: A(x: 1))\nResult.Err(error: \"$: unknown field \\\"Err\\\": `A` has \\\"x\\\" (line 1, column 2)\")\nResult.Err(error: \"$: unknown field \\\"Err\\\": `A` has \\\"x\\\" (line 1, column 2)\")\nResult.Ok(value: Result.Err(error: \"the document's own words\"))\ntrue\nResult.Ok(value: Reply(id: 1, outcome: Result.Err(error: \"the document's own words\")))\n",
    );
}

// ---------------------------------------------------------------------
// Secret values (v0.76) and JSON
// ---------------------------------------------------------------------

const PAYMENT: &str = r#"struct Payment {
    customer: string,
    account: secret[string],
    pin: Option[secret[int]],
    tags: [string],
    amount: money[EUR]
    invariant len(customer) > 0
    invariant account != secret("")
}
"#;

const PAYMENT_JSON: &str = r#"{"customer": "ACME", "account": "DE89370400440532013000", "pin": 4711, "tags": ["a"], "amount": {"amount": "80.50", "currency": "EUR"}}"#;

#[test]
fn a_secret_field_is_decoded_and_is_a_secret_on_arrival() {
    let src = format!(
        r#"{PAYMENT}
main {{
    p := Payment.from_json({json}).expect("a payment")
    echo(redact(p))
    echo(mask(p.account, 4))
    echo(p.account == secret("DE89370400440532013000"))
    echo(p.pin == Option.Some(value: secret(4711)))
    // A document that breaks a rule about the secret is refused, and the
    // error shows the rule, not the value.
    echo(redact(Payment.from_json({empty})))
    // Whatever is wrong inside a secret, nothing of it is shown.
    echo(redact(Payment.from_json({wrong_kind})))
    echo(redact(Payment.from_json({wrong_pin})))
    secrets: Result[[secret[string]], string] := from_json("[\"one\", 2]")
    echo(redact(secrets))
    one: secret[decimal] := from_json("\"12.50\"")?
    echo(one == secret(12.50d))
}}
"#,
        json = lit(PAYMENT_JSON),
        empty = lit(&PAYMENT_JSON.replace("DE89370400440532013000", "")),
        wrong_kind = lit(&PAYMENT_JSON.replace("\"DE89370400440532013000\"", "370400440532013000")),
        wrong_pin = lit(&PAYMENT_JSON.replace("4711", "\"4711-0000\"")),
    );
    let report = run_source("test.sfr", &src);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(
        report.stdout,
        "Payment(customer: \"ACME\", account: <secret>, pin: Option.Some(value: <secret>), tags: [\"a\"], amount: EUR 80.50)\n****3000\ntrue\ntrue\nResult.Err(error: \"$: this `Payment` does not meet `invariant account != secret(\\\"\\\")`\")\nResult.Err(error: \"$.account: expected a string, found <secret>: this value is read as a secret, and nothing of it is shown (line 1, column 33)\")\nResult.Err(error: \"$.pin: expected an int or null, found <secret>: this value is read as a secret, and nothing of it is shown (line 1, column 66)\")\nResult.Err(error: \"$[1]: expected a string, found <secret>: this value is read as a secret, and nothing of it is shown (line 1, column 9)\")\ntrue\n"
    );
    for part in ["DE89", "3704", "4711", "0000"] {
        assert!(
            !report.stdout.replace("****3000", "").contains(part),
            "{}",
            report.stdout
        );
    }
}

#[test]
fn a_value_that_holds_a_secret_is_never_written_as_json() {
    // Before the run, wherever the type shows the secret: the struct, a
    // list of it, the secret itself, each built-in, each form.
    for (call, message) in [
        ("to_json(p)", "`to_json` would write `p` of type `Payment`, which holds a secret"),
        ("p.to_json()", "`to_json` would write `p` of type `Payment`, which holds a secret"),
        ("to_json_numbers(&p)", "`to_json_numbers` would write `p` of type `Payment`, which holds a secret"),
        ("p.to_json_numbers()", "`to_json_numbers` would write `p` of type `Payment`, which holds a secret"),
        ("to_json([clone(p)])", "`to_json` would write `[clone(p)]` of type `[Payment]`, which holds a secret"),
        ("to_json(p.account)", "`to_json` would write the secret value `p.account` of type `secret[string]`"),
        ("p.pin.to_json()", "`to_json` would write `p.pin` of type `Option[secret[int]]`, which holds a secret"),
        ("to_json((1, p.account))", "`to_json` would write `(1, p.account)` of type `(int, secret[string])`, which holds a secret"),
    ] {
        let src = format!(
            "{PAYMENT}\nmain {{\n    p := Payment.from_json({}).expect(\"a payment\")\n    echo({call})\n}}\n",
            lit(PAYMENT_JSON)
        );
        let d = only_static(&src, "SFR-E0117");
        assert_eq!(d.message, message, "{call}");
        assert!(
            fix_of(&d).starts_with("JSON text is plain, so a secret is never written into it."),
            "{}",
            fix_of(&d)
        );
    }
    // The fix for a struct writes out the struct without its secrets,
    // with the rule that reads none of them, and names the one left out.
    let src = format!(
        "{PAYMENT}\nmain {{\n    p := Payment.from_json({}).expect(\"a payment\")\n    echo(to_json(p))\n}}\n",
        lit(PAYMENT_JSON)
    );
    let d = only_static(&src, "SFR-E0117");
    let data = "struct PaymentData {\n    customer: string,\n    tags: [string],\n    amount: money[EUR]\n    invariant len(customer) > 0\n}";
    assert_eq!(
        fix_of(&d),
        format!("JSON text is plain, so a secret is never written into it. Write the value without `account`, `pin`: declare `{data}` and write `to_json(PaymentData(customer: p.customer, tags: clone(p.tags), amount: p.amount))` in place of `to_json(p)`. `PaymentData` leaves out the rule `invariant account != secret(\"\")`, which reads a secret. To send a secret itself, declare `@allow(reveal)` at the top of this file, where a reviewer reads it, and encode a struct whose field holds the plain value, `reveal(...)` of the secret.")
    );
    // Pasted: the document holds everything but the secrets. And the
    // declared way to send one: `reveal`, in a file that says so.
    let pasted = src
        .replace("struct Payment {", &format!("{data}\n\nstruct Payment {{"))
        .replace(
            "echo(to_json(p))",
            "echo(to_json(PaymentData(customer: p.customer, tags: clone(p.tags), amount: p.amount)))",
        );
    assert_run(
        &pasted,
        "{\"customer\":\"ACME\",\"tags\":[\"a\"],\"amount\":{\"amount\":\"80.50\",\"currency\":\"EUR\"}}\n",
    );
    let d = only_static(
        "main {\n    s := secret(5)\n    echo(to_json(s))\n}\n",
        "SFR-E0117",
    );
    assert_eq!(
        fix_of(&d),
        "JSON text is plain, so a secret is never written into it. Leave the value out of what is written. To send it, write `to_json(reveal(s))` in place of `to_json(s)` and declare `@allow(reveal)` at the top of this file, where a reviewer reads it."
    );
    only_static(
        "main {\n    s := secret(5)\n    echo(to_json(reveal(s)))\n}\n",
        "SFR-E0118",
    );
    assert_run(
        "@allow(reveal)\n\nmain {\n    s := secret(5)\n    echo(to_json(reveal(s)))\n}\n",
        "5\n",
    );
    // A type parameter and a `dyn` cannot be written at all (SFR-E0114),
    // so no secret reaches the writer behind one.
    let diags = statics(
        "write[T](v: T) -> string {\n    return to_json(v)\n}\n\nmain {\n    echo(write(secret(1)))\n}\n",
    );
    assert_eq!(diags[0].id, "SFR-E0114", "{}", render_human(&diags));
}

#[test]
fn the_places_that_give_from_json_its_type_are_the_ones_the_page_lists() {
    // v0.77 review: which sibling gives the type depends on order. Every
    // row of "Where `from_json` takes its type" in docs/json.md.
    let src = r#"struct A {
    x: int
}

struct Reply {
    body: Result[A, string]
}

pick[T](a: T, b: T) -> T {
    return a
}

show(r: Result[A, string]) -> bool {
    return r.is_ok()
}

load(t: string) -> Result[A, string] {
    return from_json(t)
}

main {
    t := "\{\"x\": 1\}"
    known: Result[A, string] := from_json(t)
    through: A := from_json(t)?
    echo(load(t) == known)
    echo(show(from_json(t)))
    echo(Reply(body: from_json(t)).body == known)
    mut latest: Result[A, string] := Result.Err(error: "none yet")
    latest = from_json(t)
    echo(latest == known)
    mut all := [clone(known)]
    all[0] = from_json("\{\"x\": 2\}")
    echo(all)
    branch: Result[A, string] := if through.x > 0 { from_json(t) } else { from_json("x") }
    echo(branch == known)
    decode := fn(text: string) -> Result[A, string] { from_json(text) }
    echo(decode(t) == known)
    // A value written before it fixes the type.
    echo(pick(clone(known), from_json("\{\"x\": 3\}")))
    echo([clone(known), from_json("\{\"x\": 4\}")])
}
"#;
    assert_run(
        src,
        "true\ntrue\ntrue\ntrue\n[Result.Ok(value: A(x: 2))]\ntrue\ntrue\nResult.Ok(value: A(x: 1))\n[Result.Ok(value: A(x: 1)), Result.Ok(value: A(x: 4))]\n",
    );
    // One written after it never does, and neither does `==`.
    for line in [
        "echo(pick(from_json(t), known))",
        "echo([from_json(t), known])",
        "echo(if known.is_ok() { from_json(t) } else { known })",
        "echo(known == from_json(t))",
        "echo(from_json(t) == known)",
    ] {
        let src = format!(
            "struct A {{\n    x: int\n}}\n\npick[T](a: T, b: T) -> T {{\n    return a\n}}\n\nmain {{\n    t := \"1\"\n    known: Result[A, string] := Result.Err(error: \"x\")\n    {line}\n}}\n"
        );
        let diags = statics(&src);
        assert_eq!(diags[0].id, "SFR-E0048", "{line}\n{}", render_human(&diags));
        assert_eq!(
            diags[0].message, "`from_json` does not say what type it decodes into",
            "{line}"
        );
    }
}
