//! v0.76: secret values. A `secret[T]` holds a `T` that no display, text
//! built-in, operator other than `==` and `!=`, or write can read; it
//! leaves only through `reveal(s)`, which its file declares with
//! `@allow(reveal)`, or partly through `mask(s, keep)`.
//!
//! The one rule every test here is about: a program that does not call
//! `reveal` never puts a byte of a secret into anything a person or a tool
//! reads: its output, a file, a diagnostic, a test report.

#[path = "support/canary.rs"]
mod canary;

use sarfarc::builtins::Builtin;
use sarfarc::{
    check_source, completions_at, format_source, render_human, run_source, run_source_with,
    signature_help_at, test_source_opts, type_at, Diagnostic,
};
use sarfarc::{EnvAccess, RunOptions, TestOptions};

fn assert_run(src: &str, expected: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        report.ok,
        "expected success, got\n{}\n{src}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected, "{src}");
}

fn assert_checks(src: &str) {
    let report = check_source("test.sfr", src);
    assert!(
        report.ok,
        "expected the program to check:\n{src}\n{}",
        render_human(&report.diagnostics)
    );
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

/// The first diagnostic of a program that must not check, which has `id`.
fn first_static(src: &str, id: &str) -> Diagnostic {
    let diags = statics(src);
    assert_eq!(diags[0].id, id, "{src}\n{}", render_human(&diags));
    diags[0].clone()
}

/// A program that checks and then stops with `id`; also what it printed
/// before it stopped.
fn stops(src: &str, id: &str) -> (Diagnostic, String) {
    assert_checks(src);
    let report = run_source("test.sfr", src);
    assert!(!report.ok, "expected a stop, got {}\n{src}", report.stdout);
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

/// The text between the first two backticks of `text` after `after`.
fn code_after<'a>(text: &'a str, after: &str) -> Option<&'a str> {
    let rest = &text[text.find(after)? + after.len()..];
    let start = rest.find('`')? + 1;
    let end = start + rest[start..].find('`')?;
    Some(&rest[start..end])
}

/// `src` with the first `SFR-E0117`, `SFR-E0118`, `SFR-E0048`, or
/// `SFR-E0008` fix that names a replacement applied, as a person or a
/// model pastes it; `None` when the fix names none.
fn apply_fix(src: &str, d: &Diagnostic) -> Option<String> {
    let fix = fix_of(d);
    if fix.starts_with("Add the line `@allow(reveal)`") {
        return Some(format!("@allow(reveal)\n\n{src}"));
    }
    let mut lines: Vec<String> = src.lines().map(str::to_string).collect();
    let line = &mut lines[d.span.start.line as usize - 1];
    if let Some(with) = code_after(fix, "Compare two secrets of one type: ") {
        // The whole comparison, as the span covers it.
        let (from, to) = (
            d.span.start.column as usize - 1,
            d.span.end.column as usize - 1,
        );
        assert_eq!(d.span.start.line, d.span.end.line);
        line.replace_range(from..to, with);
    } else {
        let write = fix
            .find("Write `")
            .or_else(|| fix.find("write `"))
            .or_else(|| fix.find("Wrap the value: write `"))?;
        let rest = &fix[write..];
        let with = code_after(rest, "")?;
        let place = code_after(rest, " in place of ")?;
        // Where the diagnostic points, when that is the text to replace;
        // else the first place it is written on the line.
        let (from, to) = (
            d.span.start.column as usize - 1,
            d.span.end.column as usize - 1,
        );
        let at = if d.span.start.line == d.span.end.line && line.get(from..to) == Some(place) {
            from
        } else {
            line.find(place)?
        };
        line.replace_range(at..at + place.len(), with);
    }
    let mut out = lines.join("\n") + "\n";
    if out.contains("reveal(") && !out.contains("@allow(reveal)") {
        out = format!("@allow(reveal)\n\n{out}");
    }
    Some(out)
}

/// Apply the fixes of `src` one after the other, as a model in the
/// feedback loop would, until it checks; panics if a fix names no
/// replacement or the result does not check after a few rounds.
fn fixed(src: &str) -> String {
    let mut current = src.to_string();
    for _ in 0..4 {
        let report = check_source("test.sfr", &current);
        if report.ok {
            return current;
        }
        let d = &report.diagnostics[0];
        current = apply_fix(&current, d).unwrap_or_else(|| {
            panic!(
                "the fix names no replacement:\n{current}\n{}",
                render_human(&report.diagnostics)
            )
        });
    }
    let report = check_source("test.sfr", &current);
    assert!(
        report.ok,
        "the fixes do not lead to a program that checks:\n{current}\n{}",
        render_human(&report.diagnostics)
    );
    current
}

// ---------------------------------------------------------------- basics

const CARD: &str = "\
struct Card {
    holder: string,
    number: secret[string]
}
";

#[test]
fn a_secret_moves_copies_and_is_stored_passed_returned_and_compared() {
    let src = format!(
        "{CARD}
same(a: secret[string], b: &secret[string]) -> bool {{
    return a == *b
}}

wrap[T](x: T) -> secret[T] {{
    return secret(x)
}}

main {{
    s := secret(\"DE89370400440532013000\")
    t := s
    c := Card(holder: \"ACME\", number: s)
    cards := [c, Card(holder: \"Bolt\", number: secret(\"FR7630006000011234567890189\"))]
    by_holder: Map[string, secret[string]] := {{\"ACME\": t}}
    o: Option[secret[string]] := Option.Some(value: s)
    pair := (1, s)
    echo(s == t)
    echo(s != cards[1].number)
    echo(by_holder.get(\"ACME\").unwrap_or(secret(\"\")) == s)
    echo(o.is_some() && pair.0 == 1)
    echo(contains([s, t], cards[0].number))
    echo(wrap(5) == secret(5))
    echo(same(s, &t))
    echo(len(cards))
}}
"
    );
    // `*b` is not SARFAR: a borrow reads as its value.
    let src = src.replace("a == *b", "a == b");
    assert_run(&src, "true\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\n2\n");
}

#[test]
fn mask_shows_four_stars_and_at_most_half_of_the_end() {
    assert_run(
        "main {\n    s := secret(\"DE89370400440532013000\")\n    echo(mask(s, 4))\n    echo(mask(s, 0))\n    echo(mask(s, 11))\n    echo(s.mask(2))\n    echo(mask(secret(1234567890), 3))\n    echo(mask(secret(\"ab\"), 1))\n}\n",
        "****3000\n****\n****40532013000\n****00\n****890\n****b\n",
    );
    // A negative `secret[int]` is masked by its digits: the sign is not
    // shown and not counted, so at most half of the digits show.
    assert_run(
        "main {\n    echo(mask(secret(-1234567), 3))\n    echo(mask(secret(-12), 1))\n    echo(mask(secret(-9223372036854775807 - 1), 9))\n    echo(mask(secret(-5), 0))\n}\n",
        "****567\n****2\n****854775808\n****\n",
    );
    for (n, keep) in [
        ("-5", 1),
        ("-123", 2),
        ("-1234567", 4),
        ("-9223372036854775807 - 1", 10),
    ] {
        stops(
            &format!("main {{\n    echo(mask(secret({n}), {keep}))\n}}\n"),
            "SFR-E0119",
        );
    }
    // More than half, at run time, says nothing of the value, and its fix
    // is `redact` of the value as written, never a smaller `keep`.
    let src = "main {\n    acct := secret(\"DE89370400440532013000\")\n    echo(\"a\")\n    echo(mask(acct, 12))\n}\n";
    let (d, out) = stops(src, "SFR-E0119");
    assert_eq!(out, "a\n");
    assert!(!d.message.contains("DE89"), "{}", d.message);
    assert!(!d.message.contains("22"), "{}", d.message);
    assert!(
        fix_of(&d).starts_with("Write `redact(acct)` in place of this call"),
        "{}",
        fix_of(&d)
    );
    assert!(!fix_of(&d).contains("mask("), "{}", fix_of(&d));
    assert_run(
        &src.replace("mask(acct, 12)", "redact(acct)"),
        "a\n<secret>\n",
    );
    // A PIN: the fix that runs shows nothing of it.
    let src = "main {\n    pin := secret(\"4711\")\n    k := 0 - 1\n    echo(mask(pin, k))\n}\n";
    let (d, _) = stops(src, "SFR-E0119");
    assert!(
        fix_of(&d).starts_with("Write `redact(pin)`"),
        "{}",
        fix_of(&d)
    );
    // A negative literal is refused before the run: `redact` first, then
    // `mask(.., 4)` for long values.
    let d = first_static(
        "main {\n    echo(mask(secret(\"abcdefgh\"), -1))\n}\n",
        "SFR-E0119",
    );
    assert!(fix_of(&d).starts_with("Write `redact(secret(\"abcdefgh\"))` in place of this call"));
    assert!(fix_of(&d).contains("`mask(secret(\"abcdefgh\"), 4)`"));
    // Only a secret string or int is masked; anything else is redacted.
    let d = first_static("main {\n    echo(mask(secret(1.5d), 1))\n}\n", "SFR-E0008");
    assert!(
        fix_of(&d).contains("`redact(secret(1.5d))`"),
        "{}",
        fix_of(&d)
    );
    let d = first_static("main {\n    echo(mask(\"plain\", 1))\n}\n", "SFR-E0008");
    assert!(fix_of(&d).contains("is not secret"), "{}", fix_of(&d));
}

#[test]
fn redact_shows_every_secret_as_a_fixed_mark() {
    assert_run(
        &format!(
            "{CARD}
main {{
    c := Card(holder: \"ACME\", number: secret(\"DE89370400440532013000\"))
    echo(redact(c))
    echo(redact([c.number, secret(\"x\")]))
    echo(redact(secret(money(10d, \"EUR\"))))
    echo(redact(5))
    m: Map[string, secret[int]] := {{\"a\": secret(1)}}
    echo(redact(m))
}}
"
        ),
        "Card(holder: \"ACME\", number: <secret>)\n[<secret>, <secret>]\n<secret>\n5\n{\"a\": <secret>}\n",
    );
}

#[test]
fn reveal_takes_the_value_out_in_a_file_that_declares_it() {
    assert_run(
        "@allow(reveal)\n\nmain {\n    s := secret(\"DE89370400440532013000\")\n    echo(len(reveal(s)))\n    n := reveal(secret(41)) + 1\n    echo(n)\n}\n",
        "22\n42\n",
    );
    let d = first_static(
        "main {\n    s := secret(\"x\")\n    echo(reveal(s))\n}\n",
        "SFR-E0118",
    );
    assert!(fix_of(&d).starts_with("Add the line `@allow(reveal)` at the top of this file"));
    // Pasted back, it checks and shows the value.
    let pasted = apply_fix(
        "main {\n    s := secret(\"x\")\n    echo(reveal(s))\n}\n",
        &d,
    )
    .unwrap();
    assert_run(&pasted, "x\n");
    // `reveal` of something that is not secret names the value alone.
    let d = first_static(
        "@allow(reveal)\n\nmain {\n    echo(reveal(\"x\"))\n}\n",
        "SFR-E0008",
    );
    assert!(fix_of(&d).contains("write `\"x\"` in place of `reveal(\"x\")`"));
}

#[test]
fn the_reveal_declaration_is_always_checked_and_never_widens_anything() {
    // Unused.
    let d = first_static("@allow(reveal)\n\nmain {\n    echo(1)\n}\n", "SFR-E0118");
    assert!(d.message.contains("not used"), "{}", d.message);
    // Twice.
    let d = first_static(
        "@allow(reveal)\n@allow(reveal)\n\nmain {\n    echo(reveal(secret(1)))\n}\n",
        "SFR-E0118",
    );
    assert!(d.message.contains("declared twice"), "{}", d.message);
    // With an argument: a syntax error.
    first_static(
        "@allow(reveal: \"x\")\n\nmain {\n    echo(1)\n}\n",
        "SFR-E0005",
    );
    // In a closure, a method, a default trait method, a test, a contract.
    for body in [
        "f := fn(s: secret[int]) -> int { reveal(s) }\n    echo(f(secret(1)))",
        "echo(Box(v: secret(1)).open())",
        "echo(Box(v: secret(2)).peek())",
    ] {
        let src = format!(
            "struct Box {{\n    v: secret[int]\n}}\n\ntrait Peek {{\n    peek(self: &Self) -> int {{\n        return reveal(self.v())\n    }}\n    v(self: &Self) -> secret[int]\n}}\n\nimpl Peek for Box {{\n    v(self: &Box) -> secret[int] {{\n        return self.v\n    }}\n}}\n\nimpl Box {{\n    open(self: &Box) -> int {{\n        return reveal(self.v)\n    }}\n}}\n\nmain {{\n    {body}\n}}\n"
        );
        let d = first_static(&src, "SFR-E0118");
        assert!(d.message.contains("without declaring"), "{src}");
        assert_checks(&format!("@allow(reveal)\n\n{src}"));
    }
    // `@allow(reveal)` alone turns on no other declaration (v0.52 stays
    // opt-in for files and the environment).
    let report = run_source(
        "test.sfr",
        "@allow(reveal)\n\nmain {\n    echo(reveal(secret(1)))\n    echo(read_file(\"nope.txt\").is_err())\n}\n",
    );
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "1\ntrue\n");
}

#[test]
fn a_library_declares_its_own_reveal_and_the_file_you_run_covers_it() {
    let dir = std::env::temp_dir().join(format!("sarfar-secrets-lib-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let lib = "pub open(s: secret[int]) -> int {\n    return reveal(s)\n}\n";
    let with = |decl: &str| format!("{decl}{lib}");
    let check = |lib_source: &str, main: &str| {
        std::fs::write(dir.join("lib.sfr"), lib_source).unwrap();
        let path = dir.join("main.sfr");
        std::fs::write(&path, main).unwrap();
        check_source(path.to_str().unwrap(), main)
    };
    for import in [
        "import \"lib.sfr\"\n",
        "import \"lib.sfr\" as lib\n",
        "import \"lib.sfr\" (open)\n",
    ] {
        let call = if import.contains(" as ") {
            "lib.open"
        } else {
            "open"
        };
        let main = format!("{import}\nmain {{\n    echo({call}(secret(1)))\n}}\n");
        // The library without its declaration.
        let report = check(lib, &format!("@allow(reveal)\n{main}"));
        assert!(
            report.diagnostics.iter().any(|d| d.id == "SFR-E0118"
                && d.file.ends_with("lib.sfr")
                && d.message.contains("without declaring")),
            "{}",
            render_human(&report.diagnostics)
        );
        // The library declares it; the file you run, which imports it,
        // does not: the error is at that `import`.
        let report = check(&with("@allow(reveal)\n\n"), &main);
        let d = &report.diagnostics[0];
        assert_eq!(d.id, "SFR-E0118", "{}", render_human(&report.diagnostics));
        assert!(
            d.message
                .contains("imports `lib.sfr`, which may show secret values"),
            "{}",
            d.message
        );
        assert_eq!(d.span.start.line, 1);
        assert!(
            fix_of(d).starts_with("Add the line `@allow(reveal)`"),
            "{}",
            fix_of(d)
        );
        // Both: it checks, and the main file's declaration is used.
        let report = check(
            &with("@allow(reveal)\n\n"),
            &format!("@allow(reveal)\n{main}"),
        );
        assert!(report.ok, "{}", render_human(&report.diagnostics));
    }
    // A re-export is an import: the file that re-exports a revealing
    // function declares it too.
    std::fs::write(dir.join("inner.sfr"), with("@allow(reveal)\n\n")).unwrap();
    let main =
        "@allow(reveal)\nimport \"lib.sfr\" (open)\n\nmain {\n    echo(open(secret(1)))\n}\n";
    let report = check("pub import \"inner.sfr\" (open)\n", main);
    assert_eq!(report.diagnostics[0].id, "SFR-E0118");
    assert!(report.diagnostics[0].file.ends_with("lib.sfr"));
    let report = check("@allow(reveal)\npub import \"inner.sfr\" (open)\n", main);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reveal_is_found_in_tests_contracts_and_under_a_local_of_its_name() {
    // A test block and a contract clause call it like any code.
    let in_test = "test \"opens\" {\n    assert_eq(reveal(secret(1)), 1)\n}\n";
    first_static(in_test, "SFR-E0118");
    let report = sarfarc::test_source("t.sfr", &format!("@allow(reveal)\n\n{in_test}"));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let clause = "pay(account: secret[string]) -> int\n    requires len(reveal(account)) > 4\n{\n    return 1\n}\n\nmain {\n    echo(pay(secret(\"DE89370400\")))\n}\n";
    first_static(clause, "SFR-E0118");
    assert_run(&format!("@allow(reveal)\n\n{clause}"), "1\n");
    // A local named `reveal` is a closure, as for every built-in; it needs
    // no declaration, and it discloses nothing, since its body cannot take
    // a secret out without calling the built-in, which is counted (inside
    // its own body the local is not bound yet).
    let local = "main {\n    reveal := fn(s: secret[string]) -> string { mask(s, 1) }\n    echo(reveal(secret(\"abcd\")))\n}\n";
    assert_run(local, "****d\n");
    first_static(
        "main {\n    reveal := fn(s: secret[string]) -> string { reveal(s) }\n    echo(1)\n}\n",
        "SFR-E0118",
    );
}

#[test]
fn no_import_brings_in_a_function_under_a_secret_built_ins_name() {
    let dir = std::env::temp_dir().join(format!("sarfar-secrets-names-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "pub unmask(s: secret[string]) -> string {\n    return mask(s, 1)\n}\n",
    )
    .unwrap();
    let path = dir.join("main.sfr");
    for name in ["reveal", "secret", "mask", "redact", "env_secret"] {
        let main = format!("import \"lib.sfr\" (unmask as {name})\n\nmain {{\n    echo(1)\n}}\n");
        std::fs::write(&path, &main).unwrap();
        let report = check_source(path.to_str().unwrap(), &main);
        assert_eq!(
            report.diagnostics[0].id,
            "SFR-E0085",
            "{name}: {}",
            render_human(&report.diagnostics)
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_checks_the_same_alone_and_imported() {
    // lib declares and calls `reveal`; mid imports lib and calls nothing
    // itself; main imports mid. Every file that discloses declares it, so
    // mid gives the same answer checked alone and imported by main.
    let dir = std::env::temp_dir().join(format!("sarfar-secrets-chain-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "@allow(reveal)\npub show_whole(s: secret[string]) -> string {\n    return reveal(s)\n}\n",
    )
    .unwrap();
    let check = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        check_source(path.to_str().unwrap(), text)
    };
    let mid_body = "import \"lib.sfr\" as inner\npub pass(s: secret[string]) -> string {\n    return inner.show_whole(s)\n}\n";
    let main_body =
        "import \"mid.sfr\" as mid\nmain {\n    echo(mid.pass(secret(\"abcdefgh\")))\n}\n";
    for (mid_decl, main_decl) in [
        ("", ""),
        ("@allow(reveal)\n", ""),
        ("", "@allow(reveal)\n"),
        ("@allow(reveal)\n", "@allow(reveal)\n"),
    ] {
        let mid = format!("{mid_decl}{mid_body}");
        let alone = check("mid.sfr", &mid);
        let mid_ok = alone.ok;
        assert_eq!(
            mid_ok,
            !mid_decl.is_empty(),
            "{}",
            render_human(&alone.diagnostics)
        );
        let main = format!("{main_decl}{main_body}");
        let report = check("main.sfr", &main);
        // mid's own diagnostics are the same imported as alone.
        let mid_errors: Vec<&Diagnostic> = report
            .diagnostics
            .iter()
            .filter(|d| d.file.ends_with("mid.sfr"))
            .collect();
        assert_eq!(
            mid_errors.is_empty(),
            mid_ok,
            "{}",
            render_human(&report.diagnostics)
        );
        assert_eq!(
            report.ok,
            mid_ok && !main_decl.is_empty(),
            "{}",
            render_human(&report.diagnostics)
        );
        if report.ok {
            let run = sarfarc::run_source(dir.join("main.sfr").to_str().unwrap(), &main);
            assert_eq!(run.stdout, "abcdefgh\n");
        }
    }
    // Every file that declares it is listed, with its own path and line.
    let report = check("main.sfr", &format!("@allow(reveal)\n{main_body}"));
    let listed: Vec<(String, u32)> = report
        .capabilities
        .iter()
        .map(|c| {
            let file = std::path::Path::new(&c.file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            (format!("{}:{}", c.kind, file), c.span.start.line)
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("reveal:main.sfr".to_string(), 1),
            ("reveal:mid.sfr".to_string(), 1),
            ("reveal:lib.sfr".to_string(), 1)
        ]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn types_and_constants_cannot_take_a_secret_built_ins_name() {
    for name in ["reveal", "mask", "redact", "env_secret"] {
        for decl in [
            format!("struct {name} {{\n    x: int\n}}\n"),
            format!("enum {name} {{\n    A\n}}\n"),
            format!("trait {name} {{\n    f(self: &Self) -> int\n}}\n"),
            format!("const {name} := 1\n"),
        ] {
            let d = first_static(&format!("{decl}\nmain {{\n    echo(1)\n}}\n"), "SFR-E0007");
            assert!(d.message.contains(name), "{}", d.message);
        }
    }
}

// ------------------------------------------- no line of a program is the prelude's

/// A file whose `reveal` call sits on line `lines + 3`, after a constant
/// whose parentheses hold `lines` line breaks (which make no tokens).
fn padded(lines: u32) -> String {
    format!(
        "const PAD := (\n{}1)\n\nmain {{\n    echo(reveal(secret(PAD)))\n}}\n",
        "\n".repeat(lines as usize)
    )
}

#[test]
fn a_source_file_past_the_line_limit_is_refused_wherever_it_enters() {
    use sarfarc::sources::{file_index, MAX_LINES};
    // Every line of every file stays below the prelude's numbers: the
    // last line of the last file a program may load is still a file's.
    assert!(!sarfarc::prelude::in_prelude(998 * 1_000_000 + MAX_LINES));
    assert_eq!(file_index(MAX_LINES), Some(0));
    // A file of just over the limit: refused before anything else, by
    // every way source enters, and its `reveal` never runs.
    let over = padded(MAX_LINES);
    for report in [check_source("big.sfr", &over), run_source("big.sfr", &over)] {
        assert_eq!(
            report.diagnostics.len(),
            1,
            "{}",
            render_human(&report.diagnostics)
        );
        let d = &report.diagnostics[0];
        assert_eq!(d.id, "SFR-E0046");
        assert_eq!(
            d.message,
            format!("a source file may have at most {MAX_LINES} lines")
        );
        assert_eq!(report.stdout, "");
    }
    let err = format_source("big.sfr", &over).unwrap_err();
    assert_eq!(err.diagnostics[0].id, "SFR-E0046");
    let tests = sarfarc::test_source("big.sfr", &over);
    assert_eq!(tests.diagnostics[0].id, "SFR-E0046");
    // At the limit it is a program like any other: its `reveal` needs the
    // declaration, which it does not have.
    let at = padded(MAX_LINES - 6);
    assert_eq!(at.lines().count() as u32, MAX_LINES);
    let report = check_source("big.sfr", &at);
    assert_eq!(
        report.diagnostics[0].id,
        "SFR-E0118",
        "{}",
        render_human(&report.diagnostics)
    );
    assert_run(&format!("@allow(reveal)\n{}", padded(MAX_LINES - 7)), "1\n");
}

// ------------------------------------------------- the table of built-ins

/// The program each row of [`ROWS`] runs in.
fn table_program(code: &str) -> String {
    format!(
        "{CARD}
plain(t: string) -> string {{
    return t
}}

main {{
    s := secret(\"DE89370400440532013000\")
    n := secret(1234567890)
    d := secret(12.5d)
    m := secret(money(10d, \"EUR\"))
    dt := secret(date(2026, 12, 15))
    b := secret(true)
    f := secret(1.5)
    r := secret(0..3)
    c := secret(Card(holder: \"ACME\", number: s))
    a := secret([1, 2])
    mut xs := [s, s]
    ns := [n, n]
    mut ss: Set[string] := {{\"x\"}}
    mut by: Map[string, secret[string]] := {{\"a\": s}}
    {code}
}}
"
    )
}

/// One row per built-in, operator, and other place a value can be read:
/// the code, and `ok` or the id of the diagnostic. `docs/secrets.md` has
/// the same table.
const ROWS: &[(&str, &str, &str)] = &[
    ("len", "x := len(s)", "SFR-E0117"),
    ("len", "x := len(xs)", "ok"),
    ("push", "push(&mut xs, s)", "ok"),
    ("pop", "x := pop(&mut xs)", "ok"),
    ("contains", "x := contains(s, \"DE\")", "SFR-E0117"),
    ("contains", "x := contains(xs, s)", "ok"),
    ("slice", "x := slice(s, 0, 2)", "SFR-E0117"),
    ("slice", "x := slice(xs, 0, 1)", "ok"),
    ("to_string", "x := to_string(s)", "SFR-E0117"),
    ("split", "x := split(s, \"0\")", "SFR-E0117"),
    ("join", "x := join(xs, \",\")", "SFR-E0117"),
    ("trim", "x := trim(s)", "SFR-E0117"),
    ("chars", "x := chars(s)", "SFR-E0117"),
    ("upper", "x := upper(s)", "SFR-E0117"),
    ("lower", "x := lower(s)", "SFR-E0117"),
    ("starts_with", "x := starts_with(s, \"DE\")", "SFR-E0117"),
    ("ends_with", "x := ends_with(s, \"00\")", "SFR-E0117"),
    ("replace", "x := replace(s, \"DE\", \"FR\")", "SFR-E0117"),
    ("abs", "x := abs(n)", "SFR-E0117"),
    ("min", "x := min(n, n)", "SFR-E0117"),
    ("max", "x := max(d, d)", "SFR-E0117"),
    ("pow", "x := pow(n, 2)", "SFR-E0117"),
    // No order of secrets exists, so no call is the replacement: the fix
    // says to sort by a plain key (`*`: not pasted back).
    ("sort", "sort(&mut xs)", "SFR-E0117*"),
    ("reverse", "reverse(&mut xs)", "ok"),
    ("parse_int", "x := parse_int(s)", "SFR-E0117"),
    ("find", "x := find(s, \"0\")", "SFR-E0117"),
    ("args", "x := len(args())", "ok"),
    ("read_line", "x := read_line()", "ok"),
    // This version: all of standard input; it takes no secret.
    ("read_input", "x := read_input()", "ok"),
    ("print", "x := print(s)", "SFR-E0117"),
    ("read_file", "x := read_file(s)", "SFR-E0117"),
    ("write_file", "x := write_file(\"out.txt\", s)", "SFR-E0117"),
    ("write_file", "x := write_file(s, \"text\")", "SFR-E0117"),
    ("env", "x := env(s)", "SFR-E0117"),
    ("to_float", "x := to_float(n)", "SFR-E0117"),
    ("to_int", "x := to_int(d, Rounding.Down)", "SFR-E0117"),
    ("floor", "x := floor(f)", "SFR-E0117"),
    ("ceil", "x := ceil(f)", "SFR-E0117"),
    ("round", "x := round(f)", "SFR-E0117"),
    ("sqrt", "x := sqrt(f)", "SFR-E0117"),
    ("parse_float", "x := parse_float(s)", "SFR-E0117"),
    ("to_fixed", "x := to_fixed(d, 2)", "SFR-E0117"),
    ("to_decimal", "x := to_decimal(n)", "SFR-E0117"),
    ("round_to", "x := round_to(d, 0)", "SFR-E0117"),
    ("parse_decimal", "x := parse_decimal(s)", "SFR-E0117"),
    ("money", "x := money(d, \"EUR\")", "SFR-E0117"),
    ("parse_money", "x := parse_money(s)", "SFR-E0117"),
    ("amount", "x := amount(m)", "SFR-E0117"),
    ("currency", "x := currency(m)", "SFR-E0117"),
    ("allocate", "x := allocate(m, [1, 1])", "SFR-E0117"),
    (
        "convert",
        "x := convert(m, \"USD\", 1.1d, Rounding.HalfUp)",
        "SFR-E0117",
    ),
    (
        "convert_div",
        "x := convert_div(m, \"USD\", 1.1d, Rounding.HalfUp)",
        "SFR-E0117",
    ),
    ("mul", "x := mul(m, 2, Rounding.HalfUp)", "SFR-E0117"),
    ("div", "x := div(m, 2, Rounding.HalfUp)", "SFR-E0117"),
    (
        "prorate",
        "x := prorate(m, 1, 2, Rounding.HalfUp)",
        "SFR-E0117",
    ),
    ("ratio", "x := ratio(m, m, 2, Rounding.HalfUp)", "SFR-E0117"),
    ("sign", "x := sign(n)", "SFR-E0117"),
    ("date", "x := date(n, 1, 1)", "SFR-E0117"),
    ("parse_date", "x := parse_date(s)", "SFR-E0117"),
    ("year", "x := year(dt)", "SFR-E0117"),
    ("month", "x := month(dt)", "SFR-E0117"),
    ("day", "x := day(dt)", "SFR-E0117"),
    ("weekday", "x := weekday(dt)", "SFR-E0117"),
    ("day_of_year", "x := day_of_year(dt)", "SFR-E0117"),
    ("days_in_month", "x := days_in_month(dt)", "SFR-E0117"),
    ("is_leap_year", "x := is_leap_year(n)", "SFR-E0117"),
    ("start_of_month", "x := start_of_month(dt)", "SFR-E0117"),
    ("end_of_month", "x := end_of_month(dt)", "SFR-E0117"),
    ("days_between", "x := days_between(dt, dt)", "SFR-E0117"),
    ("add_days", "x := add_days(dt, 1)", "SFR-E0117"),
    (
        "add_months",
        "x := add_months(dt, 1, MonthEnd.Clamp)",
        "SFR-E0117",
    ),
    (
        "add_years",
        "x := add_years(dt, 1, MonthEnd.Clamp)",
        "SFR-E0117",
    ),
    (
        "months_between",
        "x := months_between(dt, dt, MonthEnd.Clamp)",
        "SFR-E0117",
    ),
    (
        "day_count",
        "x := day_count(dt, dt, DayCount.Actual)",
        "SFR-E0117",
    ),
    ("sum", "x := sum(ns)", "SFR-E0117"),
    ("lines", "x := lines(s)", "SFR-E0117"),
    ("words", "x := words(s)", "SFR-E0117"),
    ("pad_start", "x := pad_start(s, 30, \" \")", "SFR-E0117"),
    ("pad_end", "x := pad_end(s, 30, \" \")", "SFR-E0117"),
    ("repeated", "x := repeated(s, 2)", "SFR-E0117"),
    ("last_find", "x := last_find(s, \"0\")", "SFR-E0117"),
    ("strip_prefix", "x := strip_prefix(s, \"DE\")", "SFR-E0117"),
    ("strip_suffix", "x := strip_suffix(s, \"00\")", "SFR-E0117"),
    ("char_code", "x := char_code(s)", "SFR-E0117"),
    ("from_char_code", "x := from_char_code(n)", "SFR-E0117"),
    ("is_digit", "x := is_digit(s)", "SFR-E0117"),
    ("is_alpha", "x := is_alpha(s)", "SFR-E0117"),
    ("is_space", "x := is_space(s)", "SFR-E0117"),
    ("pad_center", "x := pad_center(s, 30, \" \")", "SFR-E0117"),
    ("trim_start", "x := trim_start(s)", "SFR-E0117"),
    ("trim_end", "x := trim_end(s)", "SFR-E0117"),
    ("group_digits", "x := group_digits(n, \",\")", "SFR-E0117"),
    ("to_base", "x := to_base(n, 16)", "SFR-E0117"),
    ("parse_int_base", "x := parse_int_base(s, 16)", "SFR-E0117"),
    ("panic", "panic(s)", "SFR-E0117"),
    ("assert", "x := assert(b)", "SFR-E0117"),
    ("assert_eq", "x := assert_eq(s, s)", "ok"),
    ("step", "x := step(r, 2)", "SFR-E0117"),
    ("to_array", "x := to_array(r)", "SFR-E0117"),
    ("secret", "x := secret(s)", "SFR-E0048"),
    ("reveal", "x := reveal(s)", "SFR-E0118"),
    ("mask", "x := mask(s, 4)", "ok"),
    ("redact", "x := redact(c)", "ok"),
    ("env_secret", "x := env_secret(s)", "SFR-E0117"),
    (
        "db_query",
        "x: [int] := db_query(\"shop\", \"select $1\", n)?",
        "SFR-E0117",
    ),
    (
        "db_query_one",
        "x: int := db_query_one(\"shop\", \"select $1\", n)?",
        "SFR-E0117",
    ),
    (
        "db_query_optional",
        "x: Option[int] := db_query_optional(\"shop\", \"select $1\", n)?",
        "SFR-E0117",
    ),
    (
        "db_execute",
        "x := db_execute(\"shop\", \"delete from t where a = $1\", s)",
        "SFR-E0117",
    ),
    // What a person is asked is shown and written down (v0.87).
    (
        "require_approval",
        "require_approval(\"Go?\", s)",
        "SFR-E0117*",
    ),
    ("expect_approved", "expect_approved(s)", "SFR-E0117*"),
    ("expect_denied", "expect_denied(s)", "SFR-E0117*"),
    // Typed JSON (v0.77): a secret is never written into a document, and
    // a text that is one is not read; a document is decoded into a
    // secret, which is how one arrives.
    ("to_json", "x := to_json(s)", "SFR-E0117"),
    ("to_json", "x := to_json(xs)", "SFR-E0117*"),
    ("to_json_numbers", "x := to_json_numbers(d)", "SFR-E0117"),
    (
        "from_json",
        "x: Result[int, string] := from_json(s)",
        "SFR-E0117",
    ),
    (
        "from_json",
        "x: Result[[secret[string]], string] := from_json(\"[]\")",
        "ok",
    ),
    ("Map.insert", "by.insert(\"b\", s)", "ok"),
    ("Map.remove", "x := by.remove(\"a\")", "ok"),
    ("Map.get", "x := by.get(\"a\")", "ok"),
    ("Map.has", "x := by.has(\"a\")", "ok"),
    ("Map.len", "x := by.len()", "ok"),
    ("Map.keys", "x := by.keys()", "ok"),
    ("Map.values", "x := by.values()", "ok"),
    // No key or set value can be a secret: the fix keys by a plain id.
    ("Map key", "k: Map[secret[string], int] := {}", "SFR-E0117*"),
    ("Set.insert", "ss.insert(s)", "SFR-E0117"),
    ("Set.remove", "x := ss.remove(s)", "SFR-E0117"),
    ("Set.has", "x := ss.has(s)", "SFR-E0117"),
    ("Set.len", "x := ss.len()", "ok"),
    ("Set.values", "x := ss.values()", "ok"),
    ("Set.union", "x := ss.union(&ss)", "ok"),
    ("Set.intersection", "x := ss.intersection(&ss)", "ok"),
    ("Set.difference", "x := ss.difference(&ss)", "ok"),
    ("Set value", "k: Set[secret[string]] := {}", "SFR-E0117*"),
    // Operators.
    ("+", "x := s + s", "SFR-E0117"),
    ("+ text", "x := \"IBAN \" + s", "SFR-E0117"),
    ("+ number", "x := 1 + n", "SFR-E0117"),
    ("-", "x := n - n", "SFR-E0117"),
    ("*", "x := n * 2", "SFR-E0117"),
    ("/", "x := n / 2", "SFR-E0117"),
    ("%", "x := n % 2", "SFR-E0117"),
    ("unary -", "x := -n", "SFR-E0117"),
    ("!", "x := !b", "SFR-E0117"),
    ("&&", "x := b && true", "SFR-E0117"),
    ("||", "x := false || b", "SFR-E0117"),
    ("<", "x := s < s", "SFR-E0117"),
    ("<=", "x := n <= n", "SFR-E0117"),
    (">", "x := dt > dt", "SFR-E0117"),
    (">=", "x := m >= m", "SFR-E0117"),
    ("==", "x := s == s", "ok"),
    ("!=", "x := c != c", "ok"),
    ("== plain", "x := s == \"DE\"", "SFR-E0117"),
    ("!= plain", "x := 5 != n", "SFR-E0117"),
    ("..", "x := n..10", "SFR-E0117"),
    // Showing.
    ("echo", "echo(s)", "SFR-E0117"),
    ("echo struct", "echo(c)", "SFR-E0117"),
    ("echo array", "echo(xs)", "SFR-E0117"),
    ("interpolation", "x := \"IBAN {s}\"", "SFR-E0117"),
    ("interpolation map", "x := \"{by}\"", "SFR-E0117"),
    // Reading the inside.
    ("index", "x := a[0]", "SFR-E0117"),
    ("field", "x := c.holder", "SFR-E0117"),
    ("method form", "x := s.len()", "SFR-E0117"),
    ("plain place", "x: string := s", "SFR-E0117"),
    ("argument", "x := plain(s)", "SFR-E0117"),
    ("if", "if b {\n        echo(1)\n    }", "SFR-E0117"),
    ("while", "while b {\n        echo(1)\n    }", "SFR-E0117"),
    ("for", "for i in a {\n        echo(i)\n    }", "SFR-E0117"),
];

#[test]
fn every_built_in_and_operator_on_a_secret_is_accepted_or_refused_as_the_table_says() {
    // Every built-in has a row.
    for builtin in Builtin::all() {
        assert!(
            ROWS.iter().any(|(name, _, _)| *name == builtin.name()),
            "no row for `{}`",
            builtin.name()
        );
    }
    for (name, code, expected) in ROWS {
        let mut src = table_program(code);
        // A database is declared whatever else the program declares.
        if name.starts_with("db_") {
            src = format!("@allow(db_write: \"shop\")\n{src}");
        }
        let report = check_source("test.sfr", &src);
        if *expected == "ok" {
            assert!(
                report.ok,
                "`{name}`: expected `{code}` to check\n{}",
                render_human(&report.diagnostics)
            );
            continue;
        }
        assert!(!report.ok, "`{name}`: expected `{code}` to be refused");
        let d = &report.diagnostics[0];
        let (expected, pasted) = match expected.strip_suffix('*') {
            Some(id) => (id, false),
            None => (*expected, true),
        };
        assert_eq!(
            d.id,
            expected,
            "`{name}`: `{code}`\n{}",
            render_human(&report.diagnostics)
        );
        // The message never holds the content of a secret it quotes the
        // expression of, only the expression.
        assert!(!d.message.contains("DE89"), "{}", d.message);
        // The fix names the replacement; pasted back, the program checks.
        if pasted {
            let after = fixed(&src);
            assert!(after != src, "`{name}`");
        } else {
            assert!(
                fix_of(d).contains("sort_by")
                    || fix_of(d).contains("a plain id")
                    || fix_of(d).contains("a type that holds no secret")
                    || fix_of(d).contains("under a name of its own")
                    // Its place is a test, which this program is not.
                    || name.starts_with("expect_"),
                "{}",
                fix_of(d)
            );
        }
    }
}

/// The built-ins with no method form for any value (`grammar.md`).
const NO_METHOD_FORM: &[&str] = &[
    "print",
    "panic",
    "assert",
    "assert_eq",
    "args",
    "read_line",
    "read_input",
    "read_file",
    "write_file",
    "env",
    "secret",
    "reveal",
    "redact",
    "env_secret",
    "db_query",
    "db_query_one",
    "db_query_optional",
    "db_execute",
    "require_approval",
    "expect_approved",
    "expect_denied",
    "date",
    "from_json",
];

#[test]
fn the_function_form_and_the_method_form_agree_on_every_row() {
    // Review of v0.76: `len(m)` and `m.len()` disagreed. Every row whose
    // code is a call of a built-in that has method forms is run in both.
    let mut compared = 0;
    for (name, code, _) in ROWS {
        let Some(open) = code.find(&format!("{name}(")) else {
            continue;
        };
        if Builtin::from_name(name).is_none()
            || NO_METHOD_FORM.contains(name)
            || !code.ends_with(')')
        {
            continue;
        }
        let inner = &code[open + name.len() + 1..code.len() - 1];
        let mut parts = inner.splitn(2, ", ");
        let first = parts.next().unwrap().trim_start_matches("&mut ");
        let rest = parts.next().unwrap_or("");
        if first.is_empty() || first.contains('(') {
            continue;
        }
        let method = format!("{}{first}.{name}({rest})", &code[..open]);
        let id = |src: &str| {
            let report = check_source("test.sfr", src);
            report
                .diagnostics
                .first()
                .map_or("ok".to_string(), |d| d.id.clone())
        };
        let (as_call, as_method) = (id(&table_program(code)), id(&table_program(&method)));
        assert_eq!(as_call, as_method, "`{code}` and `{method}`");
        compared += 1;
    }
    assert!(compared > 70, "{compared}");
    // A map of secrets: `len(m)` is no call of a map, with secrets or not;
    // `m.len()` is.
    let maps = "main {\n    m := {\"a\": secret(1)}\n    echo(m.len())\n    p := {\"a\": 1}\n    echo(p.len())\n}\n";
    assert_run(maps, "1\n1\n");
    for value in ["secret(1)", "1"] {
        let src = format!("main {{\n    m := {{\"a\": {value}}}\n    echo(len(m))\n}}\n");
        first_static(&src, "SFR-E0008");
    }
}

#[test]
fn a_fix_takes_every_secret_operand_out_in_one_paste() {
    for (code, out) in [
        ("echo(n < secret(3))", "false\n"),
        ("echo(min(n, secret(2)))", "2\n"),
        ("echo(n + n)", "2469135780\n"),
        ("echo(max(d, secret(1d)))", "12.5\n"),
    ] {
        let src = table_program(code);
        let d = first_static(&src, "SFR-E0117");
        let after = apply_fix(&src, &d).unwrap();
        let report = check_source("test.sfr", &after);
        assert!(
            report.ok,
            "one paste: {code}\n{}\n{after}",
            render_human(&report.diagnostics)
        );
        assert_run(&after, out);
    }
    // A string's characters, by index or in a loop.
    for (code, out) in [
        ("echo(s[0])", "D\n"),
        (
            "for c in s {\n        print(c)\n    }",
            "DE89370400440532013000",
        ),
    ] {
        let src = table_program(code);
        let d = first_static(&src, "SFR-E0117");
        assert!(
            fix_of(&d).starts_with("Write `chars(reveal(s))` in place of `s`"),
            "{}",
            fix_of(&d)
        );
        assert_run(&apply_fix(&src, &d).unwrap(), out);
    }
}

#[test]
fn mask_counts_unicode_scalar_values() {
    // Documented: `mask` keeps the last `keep` Unicode scalar values, so it
    // can cut a flag (two scalars) or a letter and its combining mark.
    assert_run(
        "main {\n    echo(mask(secret(\"\u{1F1E9}\u{1F1EA}\u{1F1E9}\u{1F1EA}\u{1F1E9}\u{1F1EA}\u{1F1E9}\u{1F1EA}\"), 3))\n    echo(mask(secret(\"cafe\u{301}\"), 2))\n}\n",
        "****\u{1F1EA}\u{1F1E9}\u{1F1EA}\n****e\u{301}\n",
    );
}

#[test]
fn a_method_named_reveal_and_a_wrapped_container_of_secrets_are_allowed() {
    assert_run(
        "struct C {\n    x: int\n}\n\nimpl C {\n    reveal(self: &C) -> int {\n        return self.x\n    }\n}\n\nmain {\n    w: secret[[secret[string]]] := secret([secret(\"a\")])\n    echo(w == w)\n    echo(C(x: 1).reveal())\n}\n",
        "true\n1\n",
    );
}

#[test]
fn env_secret_names_itself_when_the_name_is_not_one() {
    let report = run_source(
        "test.sfr",
        "main {\n    echo(env_secret(\"bad=name\").is_none())\n}\n",
    );
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0047");
    assert!(
        d.message.starts_with("`env_secret` cannot read"),
        "{}",
        d.message
    );
    assert!(
        fix_of(d).contains("`env_secret(\"HOME\")`"),
        "{}",
        fix_of(d)
    );
}

#[test]
fn the_table_in_the_docs_names_every_built_in() {
    let docs = include_str!("../../../docs/secrets.md");
    let table = &docs[docs.find("## What cannot be done: the table").unwrap()..];
    for builtin in Builtin::all().filter(|b| !b.is_map() && !b.is_set()) {
        assert!(
            table.contains(&format!("`{}", builtin.name())),
            "docs/secrets.md does not list `{}`",
            builtin.name()
        );
    }
}

/// Every "Write `A` in place of `B`" of a fix, in order.
fn replacements(fix: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = fix;
    while let Some(at) = rest.find("`") {
        let after = &rest[at + 1..];
        let Some(end) = after.find('`') else { break };
        let code = &after[..end];
        let tail = &after[end + 1..];
        if let Some(more) = tail.strip_prefix(" in place of `") {
            if let Some(close) = more.find('`') {
                out.push((code.to_string(), more[..close].to_string()));
                rest = &more[close + 1..];
                continue;
            }
        }
        rest = tail;
    }
    out
}

/// `src` with `from` replaced by `with` on the line of `d`, and the
/// declaration that `reveal` needs.
fn pasted(src: &str, d: &Diagnostic, with: &str, from: &str) -> String {
    let mut lines: Vec<String> = src.lines().map(str::to_string).collect();
    let line = &mut lines[d.span.start.line as usize - 1];
    let (a, b) = (
        d.span.start.column as usize - 1,
        d.span.end.column as usize - 1,
    );
    let at = if line.get(a..b) == Some(from) {
        a
    } else {
        line.find(from).unwrap()
    };
    line.replace_range(at..at + from.len(), with);
    let out = lines.join("\n") + "\n";
    if with.contains("reveal(") {
        format!("@allow(reveal)\n\n{out}")
    } else {
        out
    }
}

#[test]
fn the_display_fixes_name_redact_first_and_each_computes_what_it_says() {
    // `echo(s)`: three fixes, `redact` first (it always runs), then
    // `mask(s, 4)` for long values, then `reveal`; each pasted back.
    let src = table_program("echo(s)");
    let d = &check_source("test.sfr", &src).diagnostics[0];
    let fixes = replacements(fix_of(d));
    let names: Vec<&str> = fixes.iter().map(|(w, _)| w.as_str()).collect();
    assert_eq!(
        names,
        ["redact(s)", "mask(s, 4)", "reveal(s)"],
        "{}",
        fix_of(d)
    );
    for ((with, from), out) in
        fixes
            .iter()
            .zip(["<secret>\n", "****3000\n", "DE89370400440532013000\n"])
    {
        assert_run(&pasted(&src, d, with, from), out);
    }
    // A PIN: the first fix runs; `mask(pin, 4)` would stop, as it says.
    let pin = "main {\n    pin := secret(\"4711\")\n    echo(pin)\n}\n";
    let d = &check_source("test.sfr", pin).diagnostics[0];
    let fixes = replacements(fix_of(d));
    assert_run(&pasted(pin, d, &fixes[0].0, &fixes[0].1), "<secret>\n");
    stops(&pasted(pin, d, &fixes[1].0, &fixes[1].1), "SFR-E0119");
    assert!(
        fix_of(d).contains("and stops the program for a shorter one"),
        "{}",
        fix_of(d)
    );
    // A struct: `redact(c)`, then the advice for one secret in it.
    let after = fixed(&table_program("echo(c)"));
    assert!(after.contains("echo(redact(c))"), "{after}");
    assert_run(&after, "<secret>\n");
    let after = fixed(&table_program(
        "card := Card(holder: \"ACME\", number: s)\n    echo(card)",
    ));
    assert_run(&after, "Card(holder: \"ACME\", number: <secret>)\n");
    // Interpolation: the replacement goes inside the braces.
    let after = fixed(&table_program("echo(\"IBAN {s}\")"));
    assert!(after.contains("\"IBAN {redact(s)}\""), "{after}");
    assert_run(&after, "IBAN <secret>\n");
    let src = table_program("echo(\"IBAN {s}\")");
    let d = &check_source("test.sfr", &src).diagnostics[0];
    let fixes = replacements(fix_of(d));
    assert_run(
        &pasted(&src, d, &fixes[1].0, &fixes[1].1),
        "IBAN ****3000\n",
    );
    // `+` with a string.
    let after = fixed(&table_program("echo(\"IBAN \" + s)"));
    assert_run(&after, "IBAN <secret>\n");
    // A comparison with a plain value wraps the plain side.
    let after = fixed(&table_program("echo(s == \"DE89370400440532013000\")"));
    assert!(
        after.contains("s == secret(\"DE89370400440532013000\")"),
        "{after}"
    );
    assert_run(&after, "true\n");
    // The secret on the right is named as the secret.
    let d = first_static(&table_program("echo(\"abc\" + \"def\" == s)"), "SFR-E0117");
    assert!(
        d.message
            .contains("compares the secret `s` of type `secret[string]` with `\"abc\" + \"def\"`"),
        "{}",
        d.message
    );
    assert_run(
        &fixed(&table_program("echo(\"abc\" + \"def\" == s)")),
        "false\n",
    );
    // A read: `reveal`, with its declaration.
    let after = fixed(&table_program("echo(len(s))"));
    assert!(after.starts_with("@allow(reveal)\n"), "{after}");
    assert_run(&after, "22\n");
    // A plain value where a secret is wanted is wrapped.
    let src = "take(s: secret[string]) -> bool {\n    return s == s\n}\n\nmain {\n    echo(take(\"x\"))\n}\n";
    let d = first_static(src, "SFR-E0008");
    assert!(fix_of(&d).contains("`secret(\"x\")`"), "{}", fix_of(&d));
    assert_run(&fixed(src), "true\n");
}

#[test]
fn secrets_that_differ_in_a_currency_get_the_call_to_write() {
    // A `secret[money]` where a `secret[money[EUR]]` is wanted: taken out
    // and wrapped again, the amount is checked as it enters.
    let src = "@allow(reveal)\n\npick(code: string) -> money {\n    return money(5d, code)\n}\n\nwrap(code: string) -> secret[money[EUR]] {\n    s := secret(pick(code))\n    return s\n}\n\nmain {\n    echo(reveal(wrap(\"EUR\")))\n    echo(reveal(wrap(\"USD\")))\n}\n";
    let d = first_static(src, "SFR-E0008");
    assert!(
        fix_of(&d).starts_with("Write `secret(reveal(s))` in place of `s`"),
        "{}",
        fix_of(&d)
    );
    let after = src.replace("    return s\n", "    return secret(reveal(s))\n");
    let (_, out) = stops(&after, "SFR-E0108");
    assert_eq!(out, "EUR 5.00\n");
    // `==` between them: both taken out, compared with their currencies.
    let src = "@allow(reveal)\n\npick(code: string) -> money {\n    return money(5d, code)\n}\n\nmain {\n    a: secret[money[EUR]] := secret(money(5d, \"EUR\"))\n    b := secret(pick(\"EUR\"))\n    echo(a == b)\n}\n";
    let d = first_static(src, "SFR-E0008");
    assert!(
        fix_of(&d).starts_with("Write `reveal(a) == reveal(b)`"),
        "{}",
        fix_of(&d)
    );
    assert_run(
        &src.replace("echo(a == b)", "echo(reveal(a) == reveal(b))"),
        "true\n",
    );
}

#[test]
fn the_sort_fix_names_the_real_type_and_its_call_checks() {
    let src = "main {\n    mut xs := [secret(\"b\"), secret(\"a\")]\n    sort(&mut xs)\n}\n";
    let d = first_static(src, "SFR-E0117");
    let fix = fix_of(&d);
    assert!(fix.starts_with("There is no order on secrets"), "{fix}");
    let call = code_after(fix, "sort by it: ").unwrap();
    assert!(call.contains("(string, secret[string])"), "{call}");
    let pasted = format!(
        "main {{\n    mut pairs := [(\"2\", secret(\"b\")), (\"1\", secret(\"a\"))]\n    {call}\n    echo(pairs[0].0)\n}}\n"
    );
    assert_run(&pasted, "1\n");
}

#[test]
fn secret_types_are_written_checked_and_formatted() {
    // Nested, two arguments, a borrow inside.
    first_static(
        "main {\n    x: secret[secret[int]] := secret(secret(1))\n}\n",
        "SFR-E0048",
    );
    first_static(
        "main {\n    x: secret[int, int] := secret(1)\n}\n",
        "SFR-E0048",
    );
    first_static(
        "f(x: secret[&int]) -> int {\n    return 1\n}\n\nmain {\n    echo(1)\n}\n",
        "SFR-E0031",
    );
    // The name is a built-in type: no struct, enum, trait, or type
    // parameter may have it, nor a function the names of the new built-ins.
    for decl in [
        "struct secret {\n    x: int\n}\n",
        "enum secret {\n    A\n}\n",
        "f[secret](x: secret) -> int {\n    return 1\n}\n",
        "reveal(x: int) -> int {\n    return x\n}\n",
        "secret(x: int) -> int {\n    return x\n}\n",
        "mask(x: int) -> int {\n    return x\n}\n",
        "redact(x: int) -> int {\n    return x\n}\n",
        "env_secret(x: int) -> int {\n    return x\n}\n",
    ] {
        let src = format!("{decl}\nmain {{\n    echo(1)\n}}\n");
        first_static(&src, "SFR-E0007");
    }
    // The formatter writes the types and the declaration as they are.
    let src = "@allow(reveal)\n\nstruct Card {\n    number: secret[string],\n    tags: [secret[int]]\n}\n\nopen(c: &Card) -> string {\n    return reveal(c.number)\n}\n\nmain {\n    m: Map[string, secret[Option[int]]] := {}\n    echo(m.len())\n}\n";
    let formatted = format_source("f.sfr", src).unwrap();
    assert_eq!(formatted, src);
    assert_eq!(format_source("f.sfr", &formatted).unwrap(), formatted);
}

#[test]
fn a_secret_of_a_copied_type_is_copied_and_of_another_is_moved() {
    assert_run(
        "main {\n    s := secret(\"x\")\n    t := s\n    echo(s == t)\n}\n",
        "true\n",
    );
    let d = first_static(
        "main {\n    s := secret([1])\n    t := s\n    echo(s == t)\n}\n",
        "SFR-E0028",
    );
    assert!(d.message.contains('s'), "{}", d.message);
    // `reveal` takes its argument like a call: a moved secret is gone.
    first_static(
        "@allow(reveal)\n\nmain {\n    s := secret([1])\n    xs := reveal(s)\n    echo(s == secret(xs))\n}\n",
        "SFR-E0028",
    );
    // `secret(v)` takes `v`.
    first_static(
        "main {\n    xs := [1]\n    s := secret(xs)\n    echo(len(xs))\n}\n",
        "SFR-E0028",
    );
    // A `money[EUR]` keeps its currency inside, exactly.
    assert_run(
        "@allow(reveal)\n\nmain {\n    s: secret[money[EUR]] := secret(money(1d, \"EUR\"))\n    echo(reveal(s) + money(1d, \"EUR\"))\n}\n",
        "EUR 2.00\n",
    );
    // Plain money wrapped where `secret[money[EUR]]` is wanted is checked
    // as it enters, as any place in euros is (v0.75).
    let (d, _) = stops(
        "main {\n    plain: money := money(1d, \"USD\")\n    s: secret[money[EUR]] := secret(plain)\n    echo(s == s)\n}\n",
        "SFR-E0108",
    );
    assert!(!d.message.contains("1.00"), "{}", d.message);
    // A secret's type is compared exactly: no currency gives way inside.
    first_static(
        "main {\n    x: secret[money] := secret(money(1d, \"EUR\"))\n    y: secret[money[EUR]] := x\n    echo(y == y)\n}\n",
        "SFR-E0008",
    );
}

// ------------------------------------------- the ways around, each closed

#[test]
fn no_way_around_the_rule_compiles() {
    let cases: &[(&str, &str)] = &[
        // `clone` keeps the type.
        ("echo(clone(s))", "SFR-E0117"),
        // A generic identity function keeps the type.
        ("echo(id(s))", "SFR-E0117"),
        // A closure that captures it returns it as it is.
        ("g := fn() -> secret[string] { s }\n    echo(g())", "SFR-E0117"),
        // Struct update keeps the field.
        ("c2 := Card(holder: \"B\", ..card)\n    echo(c2.number)", "SFR-E0117"),
        // A match binds the secret, not its content.
        ("match card {\n        Card(number) {\n            echo(number)\n        }\n    }", "SFR-E0117"),
        ("match o {\n        Some(value) {\n            echo(value)\n        }\n        None {\n            echo(0)\n        }\n    }", "SFR-E0117"),
        ("match card {\n        whole @ Card(number: k) {\n            echo(\"{k}\")\n        }\n    }", "SFR-E0117"),
        ("Card(holder, number) := card\n    echo(number)", "SFR-E0117"),
        ("(one, two) := (s, 1)\n    echo(one)", "SFR-E0117"),
        // No pattern looks inside a secret.
        ("match s {\n        \"DE\" {\n            echo(1)\n        }\n        else {\n            echo(2)\n        }\n    }", "SFR-E0117"),
        // A method form of `reveal` does not exist.
        ("echo(s.reveal())", "SFR-E0040"),
        // Nor a field of the secret's content.
        ("w := secret(card)\n    echo(w.holder)", "SFR-E0117"),
    ];
    for (code, id) in cases {
        let src = format!(
            "{CARD}
id[T](x: T) -> T {{
    return x
}}

main {{
    s := secret(\"DE89370400440532013000\")
    card := Card(holder: \"ACME\", number: s)
    o := Option.Some(value: s)
    {code}
}}
"
        );
        let diags = statics(&src);
        assert!(
            diags.iter().any(|d| d.id == *id),
            "`{code}`: expected {id}\n{}",
            render_human(&diags)
        );
    }
}

#[test]
fn no_method_impl_or_trait_impl_on_a_secret_type() {
    for src in [
        "impl secret {\n    show(self: &secret) -> string {\n        return \"\"\n    }\n}\n\nmain {\n    echo(1)\n}\n",
        "trait Show {\n    show(self: &Self) -> string\n}\n\nimpl Show for secret {\n    show(self: &secret) -> string {\n        return \"\"\n    }\n}\n\nmain {\n    echo(1)\n}\n",
    ] {
        statics(src);
    }
}

#[test]
fn what_hides_the_type_is_stopped_while_the_program_runs() {
    // A type parameter, an `Option` of one, a `dyn`, a default trait
    // method, a closure: each stops before a byte is written.
    for (code, what) in [
        ("show(s)", "`echo`"),
        ("show(Option.Some(value: s))", "`echo`"),
        ("show([card])", "`echo`"),
        ("echo(text(s))", "interpolation"),
        ("echo(str(card))", "`to_string`"),
        ("d: dyn Named := card\n    echo(d)", "`echo`"),
        ("echo(card.describe())", "`to_string`"),
        (
            "f := fn() -> string { text(s) }\n    echo(f())",
            "interpolation",
        ),
    ] {
        let src = format!(
            "{CARD}
trait Named {{
    describe(self: &Self) -> string {{
        return to_string(self)
    }}
}}

impl Named for Card {{
}}

show[T](x: T) {{
    echo(x)
}}

text[T](x: T) -> string {{
    return \"<{{x}}>\"
}}

str[T](x: T) -> string {{
    return to_string(x)
}}

main {{
    s := secret(\"DE89370400440532013000\")
    card := Card(holder: \"ACME\", number: s)
    echo(\"before\")
    {code}
}}
"
        );
        let (d, out) = stops(&src, "SFR-E0117");
        assert_eq!(out, "before\n", "{code}");
        assert!(d.message.starts_with(what), "{code}: {}", d.message);
        assert!(!d.message.contains("DE89"));
    }
}

#[test]
fn comparison_based_search_is_outside_the_claim_and_compiles() {
    // `==` answers a plain `bool`: a program can learn a secret by
    // comparing it with guesses. The feature stops accidental disclosure
    // through display and writing; it is not information-flow control
    // (`docs/secrets.md`).
    assert_run(
        "main {\n    pin := secret(\"42\")\n    for guess in 0..100 {\n        if pin == secret(to_string(guess)) {\n            echo(\"found {guess}\")\n        }\n    }\n}\n",
        "found 42\n",
    );
}

// ------------------------------------------------------------ the environment

#[test]
fn env_secret_reads_like_env_and_its_value_is_secret() {
    std::env::set_var("SARFAR_SECRETS_TEST_KEY", "sk-live-0123456789");
    let src = "@allow(env: \"SARFAR_SECRETS_TEST_KEY\")\n\nmain {\n    k := env_secret(\"SARFAR_SECRETS_TEST_KEY\").expect(\"set\")\n    echo(mask(k, 4))\n    echo(env_secret(\"SARFAR_SECRETS_TEST_UNSET\").is_none())\n}\n";
    // Declared, but the run grants nothing: it does not start.
    let report = run_source("test.sfr", src);
    assert!(!report.ok);
    assert_eq!(report.diagnostics[0].id, "SFR-E0076");
    let options = RunOptions {
        env: EnvAccess::Names(vec![
            "SARFAR_SECRETS_TEST_KEY".into(),
            "SARFAR_SECRETS_TEST_UNSET".into(),
        ]),
        ..RunOptions::default()
    };
    // The declaration of an unset variable is part of the program too.
    let src = src.replace(
        "@allow(env: \"SARFAR_SECRETS_TEST_KEY\")\n",
        "@allow(env: \"SARFAR_SECRETS_TEST_KEY\")\n@allow(env: \"SARFAR_SECRETS_TEST_UNSET\")\n",
    );
    let report = run_source_with("test.sfr", &src, &options);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "****6789\ntrue\n");
    // Without a declaration of `env`, its call needs one like `env`'s.
    let d = first_static(
        "@allow(read)\n\nmain {\n    echo(env_secret(\"X\").is_none())\n    echo(read_file(\"x\").is_err())\n}\n",
        "SFR-E0075",
    );
    assert!(d.message.contains("`env_secret`"), "{}", d.message);
    // Not granted while it runs: refused, not `None`.
    let report = run_source(
        "test.sfr",
        "main {\n    echo(env_secret(\"SARFAR_SECRETS_TEST_KEY\").is_none())\n}\n",
    );
    assert_eq!(report.diagnostics[0].id, "SFR-E0094");
    // A contract cannot read it.
    let d = first_static(
        "f(x: int) -> int\n    requires env_secret(\"X\").is_none()\n{\n    return x\n}\n\nmain {\n    echo(f(1))\n}\n",
        "SFR-E0106",
    );
    assert!(d.message.contains("env_secret"), "{}", d.message);
}

// ------------------------------------------------------------------ editors

#[test]
fn hover_completion_and_signature_help_know_secrets_and_show_no_content() {
    let src = "main {\n    s := secret(\"CANARY-IN-SOURCE\")\n    echo(mask(s, 4))\n}\n";
    let (_, ty) = type_at("t.sfr", src, 3, 15).expect("a type at `s`");
    assert_eq!(ty, "secret[string]");
    for (prefix, name) in [
        ("se", "secret"),
        ("rev", "reveal"),
        ("ma", "mask"),
        ("red", "redact"),
        ("env_", "env_secret"),
    ] {
        let typed = format!("main {{\n    s := secret(\"x\")\n    x := {prefix}\n}}\n");
        let column = 10 + prefix.chars().count() as u32;
        let labels: Vec<String> = completions_at("t.sfr", &typed, 3, column)
            .into_iter()
            .map(|c| c.label)
            .collect();
        assert!(labels.iter().any(|l| l == name), "{name}: {labels:?}");
    }
    let help = signature_help_at("t.sfr", src, 3, 16).expect("help in `mask(`");
    assert!(
        help.label
            .contains("mask(s: secret[string], keep: int) -> string"),
        "{}",
        help.label
    );
    // `s.` offers `mask`, and nothing that reads the content.
    let src = "main {\n    s := secret(\"x\")\n    s.\n}\n";
    let labels: Vec<String> = completions_at("t.sfr", src, 3, 7)
        .into_iter()
        .map(|c| c.label)
        .collect();
    assert!(labels.contains(&"mask".to_string()), "{labels:?}");
    assert!(!labels.contains(&"len".to_string()), "{labels:?}");
}

// --------------------------------------------------------------- the canary

fn canary_options() -> RunOptions {
    std::env::set_var(canary::VAR, canary::CANARY);
    RunOptions {
        env: EnvAccess::Names(vec![canary::VAR.into()]),
        ..RunOptions::default()
    }
}

#[test]
fn no_route_of_the_library_shows_the_canary_unless_the_program_reveals_it() {
    let options = canary_options();
    for program in canary::corpus() {
        let path = program.path.to_str().unwrap();
        let checked = check_source(path, &program.source);
        assert!(
            checked.ok,
            "{}: {}",
            program.name,
            render_human(&checked.diagnostics)
        );
        let mut seen = serde_json::to_string(&checked).unwrap();
        if program.tests {
            let tests = TestOptions {
                run: options.clone(),
                ..TestOptions::default()
            };
            let report = test_source_opts(path, &program.source, &tests);
            seen.push_str(&serde_json::to_string(&report).unwrap());
        } else {
            let report = run_source_with(path, &program.source, &options);
            seen.push_str(&serde_json::to_string(&report).unwrap());
            seen.push_str(&render_human(&report.diagnostics));
            seen.push_str(&report.stdout);
        }
        if program.reveals {
            canary::assert_present(&seen, &program.name);
        } else {
            canary::assert_absent(&seen, &program.name);
        }
    }
}
