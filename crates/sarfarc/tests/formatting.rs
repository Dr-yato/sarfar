//! v0.61: formatting numbers and text. `to_fixed` of a `decimal`,
//! `group_digits`, `to_base` and `parse_int_base`, the prelude's `hex`,
//! `oct`, and `bin`, `pad_center`, `trim_start`, and `trim_end`.
//! Interpolation keeps its core form, `"{x}"`: there are no format specs
//! inside the braces, so a template calls these functions instead.

use sarfarc::{
    check_source, completions_at, definition_at, format_source, prepare_rename_at, references_at,
    render_human, run_source, signature_help_at,
};

fn assert_run(src: &str, expected: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        report.ok,
        "expected success, got\n{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected);
}

/// Reported before the program runs, with `id`. Returns the first such
/// diagnostic's message and fix.
fn assert_static(src: &str, id: &str) -> (String, String) {
    let report = check_source("test.sfr", src);
    let found = report
        .diagnostics
        .iter()
        .find(|d| d.id == id)
        .unwrap_or_else(|| panic!("expected {id} in {}", render_human(&report.diagnostics)));
    let out = (
        found.message.clone(),
        found.suggested_fix.clone().unwrap_or_default(),
    );
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert_eq!(executed.stdout, "");
    out
}

/// Runs, prints `before`, then stops with `id`. Returns the message.
fn assert_runtime(src: &str, before: &str, id: &str) -> String {
    let checked = check_source("test.sfr", src);
    assert!(
        checked.ok,
        "expected the program to check, got\n{}",
        render_human(&checked.diagnostics)
    );
    let report = run_source("test.sfr", src);
    assert!(
        !report.ok,
        "expected a runtime error, got {}",
        report.stdout
    );
    assert_eq!(report.stdout, before);
    assert_eq!(
        report.diagnostics[0].id,
        id,
        "{}",
        render_human(&report.diagnostics)
    );
    report.diagnostics[0].message.clone()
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

// ---------------------------------------------------------------- to_fixed

#[test]
fn to_fixed_of_a_decimal_rounds_half_away_from_zero_like_round_to() {
    assert_run(
        &main_of(
            "\
echo(to_fixed(2.345d, 2))
echo(to_fixed(-2.345d, 2))
echo(to_fixed(2.5d, 0))
echo(to_fixed(-2.5d, 0))
echo(to_fixed(1.5d, 4))
echo(to_fixed(7d, 2))
echo(to_fixed(-0.004d, 2))
echo(to_fixed(0d, 0))
echo(to_fixed(1d, 18))
echo(to_fixed(round_to(2.345d, 2), 2) == to_fixed(2.345d, 2))",
        ),
        "2.35\n-2.35\n3\n-3\n1.5000\n7.00\n0.00\n0\n1.000000000000000000\ntrue\n",
    );
}

#[test]
fn to_fixed_of_a_decimal_never_overflows() {
    // `round_to` would pad the coefficient and overflow; `to_fixed` writes
    // the zeros as text.
    let big = "99999999999999999999.999999999999999999d";
    assert_run(
        &main_of(&format!(
            "big := {big}\necho(to_fixed(big, 18))\necho(to_fixed(big, 2))\necho(to_fixed(-big, 0))"
        )),
        "99999999999999999999.999999999999999999\n100000000000000000000.00\n-100000000000000000000\n",
    );
    let whole = "99999999999999999999999999999999999999d";
    assert_run(
        &main_of(&format!("echo(to_fixed({whole}, 18))")),
        "99999999999999999999999999999999999999.000000000000000000\n",
    );
}

#[test]
fn to_fixed_of_a_float_is_unchanged_but_never_writes_minus_zero() {
    assert_run(
        &main_of(
            "\
echo(to_fixed(2.5, 0))
echo(to_fixed(3.14159, 3))
echo(to_fixed(-1.25, 1))
echo(to_fixed(-0.004, 2))
echo(to_fixed(-0.0, 1))
echo(to_fixed(1e300, 0) == to_fixed(1e300, 0))",
        ),
        "3\n3.142\n-1.3\n0.00\n0.0\ntrue\n",
    );
}

#[test]
fn to_fixed_with_places_out_of_range() {
    // A literal is reported before the program runs (SFR-E0087).
    let (message, fix) = assert_static(&main_of("echo(to_fixed(1.5, -1))"), "SFR-E0087");
    assert!(message.contains("to_fixed"), "{message}");
    assert!(fix.contains("0 to 17"), "{fix}");
    assert_static(&main_of("echo(to_fixed(1.5, 18))"), "SFR-E0087");
    let (_, fix) = assert_static(&main_of("echo(to_fixed(1.5d, 19))"), "SFR-E0087");
    assert!(fix.contains("0 to 18"), "{fix}");
    // 18 places is fine for a decimal.
    assert_run(&main_of("echo(len(to_fixed(0.5d, 18)))"), "20\n");
    // Known only when the program runs: SFR-E0047, output kept.
    let message = assert_runtime(
        &main_of("n := 0 - 2\necho(1)\necho(to_fixed(1.5d, n))"),
        "1\n",
        "SFR-E0047",
    );
    assert!(message.contains("to_fixed"), "{message}");
    assert_runtime(&main_of("n := 18\necho(to_fixed(1.5, n))"), "", "SFR-E0047");
}

#[test]
fn to_fixed_takes_a_float_or_a_decimal() {
    assert_static(&main_of("echo(to_fixed(3, 2))"), "SFR-E0008");
    assert_static(&main_of("echo(to_fixed(\"1.5\", 2))"), "SFR-E0008");
    assert_static(&main_of("echo(to_fixed(1.5d, 2.0))"), "SFR-E0008");
}

// ---------------------------------------------------------------- group_digits

#[test]
fn group_digits_of_ints() {
    assert_run(
        &main_of(
            "\
echo(group_digits(1234567, \",\"))
echo(group_digits(-1234567, \",\"))
echo(group_digits(0, \",\"))
echo(group_digits(999, \",\"))
echo(group_digits(-999, \",\"))
echo(group_digits(1000, \" \"))
echo(group_digits(1000000, \"'\"))
echo(group_digits(1234567, \"\"))
echo(group_digits(1234567, \"\u{202f}\"))
echo(group_digits(-9223372036854775807 - 1, \",\"))
echo(group_digits(9223372036854775807, \".\"))",
        ),
        "1,234,567\n-1,234,567\n0\n999\n-999\n1 000\n1'000'000\n1234567\n1\u{202f}234\u{202f}567\n-9,223,372,036,854,775,808\n9.223.372.036.854.775.807\n",
    );
}

#[test]
fn group_digits_of_decimals_keeps_the_fraction() {
    assert_run(
        &main_of(
            "\
echo(group_digits(1234567.891d, \",\"))
echo(group_digits(-1234.5d, \",\"))
echo(group_digits(-0.5d, \",\"))
echo(group_digits(123.000d, \",\"))
echo(group_digits(round_to(1234.5678d, 2), \",\"))",
        ),
        "1,234,567.891\n-1,234.5\n-0.5\n123.000\n1,234.57\n",
    );
}

#[test]
fn group_digits_of_money_keeps_its_currency_and_places() {
    assert_run(
        &main_of(
            "\
echo(group_digits(money(1234567.5d, \"USD\"), \",\"))
echo(group_digits(money(-1234d, \"JPY\"), \",\"))
echo(group_digits(money(1234.567d, \"KWD\"), \",\"))
echo(group_digits(money(12d, \"EUR\"), \".\"))",
        ),
        "USD 1,234,567.50\nJPY -1,234\nKWD 1,234.567\nEUR 12.00\n",
    );
}

#[test]
fn group_digits_takes_an_int_decimal_or_money() {
    let (message, _) = assert_static(&main_of("echo(group_digits(1.5, \",\"))"), "SFR-E0008");
    assert!(message.contains("group_digits"), "{message}");
    assert_static(&main_of("echo(group_digits(\"12\", \",\"))"), "SFR-E0008");
    assert_static(&main_of("echo(group_digits(12, 3))"), "SFR-E0008");
}

#[test]
fn group_digits_limits_the_result() {
    let message = assert_runtime(
        &main_of("sep := repeated(\"-\", 400000)\necho(group_digits(1234567890, sep))"),
        "",
        "SFR-E0047",
    );
    assert!(message.contains("group_digits"), "{message}");
}

// ---------------------------------------------------------------- bases

#[test]
fn to_base_writes_lower_case_digits_and_a_sign() {
    assert_run(
        &main_of(
            "\
echo(to_base(255, 16))
echo(to_base(-255, 16))
echo(to_base(0, 2))
echo(to_base(5, 2))
echo(to_base(35, 36))
echo(to_base(8, 8))
echo(to_base(9223372036854775807, 16))
echo(to_base(-9223372036854775807 - 1, 16))
echo(len(to_base(-9223372036854775807 - 1, 2)))
echo(to_base(1234, 10) == to_string(1234))",
        ),
        "ff\n-ff\n0\n101\nz\n10\n7fffffffffffffff\n-8000000000000000\n65\ntrue\n",
    );
}

#[test]
fn hex_oct_and_bin_are_in_the_prelude() {
    assert_run(
        &main_of(
            "\
echo(hex(255))
echo(hex(-1))
echo(oct(8))
echo(bin(5))
echo(bin(0))
nums := [10, 11, 12]
codes := map(&nums, hex)
echo(codes)",
        ),
        "ff\n-1\n10\n101\n0\n[\"a\", \"b\", \"c\"]\n",
    );
    // Until v0.73 a program's own `hex` took the name; since v0.74 the
    // names of the prelude's functions are reserved (SFR-E0007).
    let source = "hex(n: int) -> string {\n    return \"0x\" + to_base(n, 16)\n}\n\nmain {\n    echo(hex(255))\n}\n";
    let diags = sarfarc::check_source("test.sfr", source).diagnostics;
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0].id, "SFR-E0007");
    assert_eq!(
        diags[0].message,
        "`hex` is a function of the prelude, and a program cannot declare a function of that name"
    );
    assert!(diags[0].suggested_fix.as_deref().is_some_and(|f| f
        .contains("`hex(n: int) -> string` is built in")
        && f.contains("`hex_of`")));
}

#[test]
fn parse_int_base_reads_what_to_base_writes() {
    assert_run(
        &main_of(
            "\
echo(parse_int_base(\"ff\", 16))
echo(parse_int_base(\"FF\", 16))
echo(parse_int_base(\"-101\", 2))
echo(parse_int_base(\"z\", 36))
echo(parse_int_base(\"7fffffffffffffff\", 16))
echo(parse_int_base(\"-8000000000000000\", 16))
echo(parse_int_base(to_base(-12345, 7), 7))",
        ),
        "Result.Ok(value: 255)\nResult.Ok(value: 255)\nResult.Ok(value: -5)\nResult.Ok(value: 35)\nResult.Ok(value: 9223372036854775807)\nResult.Ok(value: -9223372036854775808)\nResult.Ok(value: -12345)\n",
    );
}

#[test]
fn parse_int_base_rejects_what_an_int_literal_would() {
    assert_run(
        &main_of(
            "\
echo(parse_int_base(\"12\", 2))
echo(parse_int_base(\"\", 16))
echo(parse_int_base(\"-\", 16))
echo(parse_int_base(\"+7\", 10))
echo(parse_int_base(\" 7\", 10))
echo(parse_int_base(\"0x1f\", 16))
echo(parse_int_base(\"١٢\", 10))
echo(parse_int_base(\"8000000000000000\", 16))",
        ),
        "Result.Err(error: \"`12` is not an integer in base 2\")\n\
Result.Err(error: \"`` is not an integer in base 16\")\n\
Result.Err(error: \"`-` is not an integer in base 16\")\n\
Result.Err(error: \"`+7` is not an integer in base 10\")\n\
Result.Err(error: \"` 7` is not an integer in base 10\")\n\
Result.Err(error: \"`0x1f` is not an integer in base 16\")\n\
Result.Err(error: \"`١٢` is not an integer in base 10\")\n\
Result.Err(error: \"`8000000000000000` does not fit in an int\")\n",
    );
}

#[test]
fn a_base_out_of_range() {
    let (message, fix) = assert_static(&main_of("echo(to_base(5, 1))"), "SFR-E0087");
    assert!(message.contains("to_base"), "{message}");
    assert!(fix.contains("2 to 36"), "{fix}");
    assert_static(&main_of("echo(to_base(5, 37))"), "SFR-E0087");
    assert_static(&main_of("echo(parse_int_base(\"5\", 0))"), "SFR-E0087");
    assert_static(&main_of("echo(parse_int_base(\"5\", -16))"), "SFR-E0087");
    let message = assert_runtime(
        &main_of("b := 40\necho(1)\necho(to_base(5, b))"),
        "1\n",
        "SFR-E0047",
    );
    assert!(message.contains("to_base"), "{message}");
    assert_runtime(
        &main_of("b := 1\necho(parse_int_base(\"1\", b))"),
        "",
        "SFR-E0047",
    );
}

// ---------------------------------------------------------------- text

#[test]
fn pad_center_puts_the_extra_fill_after() {
    assert_run(
        &main_of(
            "\
echo(\"[\" + pad_center(\"ab\", 6, \"*\") + \"]\")
echo(\"[\" + pad_center(\"ab\", 5, \"*\") + \"]\")
echo(\"[\" + pad_center(\"héllo\", 3, \".\") + \"]\")
echo(\"[\" + pad_center(\"\", 3, \"-\") + \"]\")
echo(\"[\" + pad_center(\"日本\", 6, \"・\") + \"]\")
echo(\"[\" + pad_center(\"x\", -4, \" \") + \"]\")",
        ),
        "[**ab**]\n[*ab**]\n[héllo]\n[---]\n[・・日本・・]\n[x]\n",
    );
}

#[test]
fn pad_center_needs_one_fill_character_and_a_modest_width() {
    let message = assert_runtime(
        &main_of("echo(1)\necho(pad_center(\"x\", 3, \"ab\"))"),
        "1\n",
        "SFR-E0047",
    );
    assert!(message.contains("pad_center"), "{message}");
    assert_runtime(
        &main_of("echo(pad_center(\"x\", 3, \"\"))"),
        "",
        "SFR-E0047",
    );
    assert_runtime(
        &main_of("echo(pad_center(\"x\", 2000000, \" \"))"),
        "",
        "SFR-E0047",
    );
}

#[test]
fn trim_start_and_trim_end_take_unicode_whitespace_from_one_side() {
    assert_run(
        &main_of(
            "\
echo(\"[\" + trim_start(\"  a b  \") + \"]\")
echo(\"[\" + trim_end(\"  a b  \") + \"]\")
echo(\"[\" + trim_start(\"\u{3000}\\t\\nx\") + \"]\")
echo(\"[\" + trim_end(\"x\u{3000}\\r\\n\") + \"]\")
echo(\"[\" + trim_start(\"\") + \"]\")
echo(\"[\" + trim_end(\"   \") + \"]\")
echo(trim_end(trim_start(\" é \")) == trim(\" é \"))",
        ),
        "[a b  ]\n[  a b]\n[x]\n[x]\n[]\n[]\ntrue\n",
    );
}

// ---------------------------------------------------------------- the rest

#[test]
fn the_new_built_ins_only_read_their_arguments() {
    // Strings and decimals stay usable after the call.
    assert_run(
        &main_of(
            "\
s := \" x \"
a := trim_start(s)
b := trim_end(s)
c := pad_center(s, 5, \".\")
d := 1234.5d
e := group_digits(d, \",\")
f := to_fixed(d, 0)
echo(\"{a}|{b}|{c}|{e}|{f}|{s}|{d}\")",
        ),
        "x | x|. x .|1,234.5|1235| x |1234.5\n",
    );
}

#[test]
fn the_new_built_ins_are_values_through_a_closure() {
    // A built-in is not a function value (SFR-E0010); the fix's closure
    // has the form the expected type asks for.
    let report = check_source(
        "test.sfr",
        &main_of("xs := [1.5d, 2d]\nshown := map(&xs, fn(d) { to_fixed(d, 2) })\necho(shown)"),
    );
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_run(
        &main_of("xs := [1.5d, 2d]\nshown := map(&xs, fn(d) { to_fixed(d, 2) })\necho(shown)"),
        "[\"1.50\", \"2.00\"]\n",
    );
    for name in [
        "group_digits",
        "to_base",
        "parse_int_base",
        "pad_center",
        "trim_start",
    ] {
        let report = check_source("test.sfr", &main_of(&format!("f := {name}")));
        let d = report
            .diagnostics
            .iter()
            .find(|d| d.id == "SFR-E0010")
            .unwrap_or_else(|| panic!("{name}: {}", render_human(&report.diagnostics)));
        let fix = d.suggested_fix.as_deref().unwrap_or_default();
        assert!(fix.contains(&format!("{name}(")), "{fix}");
    }
    let report = check_source(
        "test.sfr",
        &main_of("xs := [1d]\nshown := map(&xs, to_fixed)"),
    );
    let fix = report
        .diagnostics
        .iter()
        .find(|d| d.id == "SFR-E0010")
        .and_then(|d| d.suggested_fix.clone())
        .unwrap_or_default();
    assert!(fix.contains("to_fixed"), "{fix}");
}

#[test]
fn templates_call_the_functions_inside_interpolation() {
    let src = main_of(
        "\
price := money(1234.5d, \"USD\")
rate := 0.0825d
echo(\"{pad_end(\"total\", 8, \".\")}{pad_start(group_digits(price, \",\"), 14, \" \")}\")
echo(\"rate {to_fixed(rate * 100d, 1)}% id {hex(48879)}\")",
    );
    assert_run(&src, "total...  USD 1,234.50\nrate 8.3% id beef\n");
    // The formatter keeps the calls as written.
    assert_eq!(format_source("test.sfr", &src).expect("formats"), src);
}

#[test]
fn signature_help_and_completion_know_the_new_functions() {
    let src = "main {\n    s := to_fixed(1.5d, \n}\n";
    let help = signature_help_at("main.sfr", src, 2, 24).expect("help");
    assert_eq!(help.label, "to_fixed(d: decimal, places: int) -> string");
    assert_eq!(help.active, 1);
    let src = "main {\n    s := to_fixed(\n}\n";
    let help = signature_help_at("main.sfr", src, 2, 19).expect("help");
    assert_eq!(help.label, "to_fixed(x: float, places: int) -> string");
    let src = "main {\n    s := group_digits(money(1d, \"USD\"), \n}\n";
    let help = signature_help_at("main.sfr", src, 2, 42).expect("help");
    assert_eq!(help.label, "group_digits(m: money, sep: string) -> string");
    let src = "main {\n    s := group_digits(\n}\n";
    let help = signature_help_at("main.sfr", src, 2, 23).expect("help");
    assert_eq!(help.label, "group_digits(n: int, sep: string) -> string");
    let src = "main {\n    s := parse_int_base(\n}\n";
    let help = signature_help_at("main.sfr", src, 2, 25).expect("help");
    assert_eq!(
        help.label,
        "parse_int_base(s: string, base: int) -> Result[int, string]"
    );
    let src = "main {\n    s := pad_center(\n}\n";
    let help = signature_help_at("main.sfr", src, 2, 21).expect("help");
    assert_eq!(
        help.label,
        "pad_center(s: string, width: int, fill: string) -> string"
    );
    let src = "main {\n    s := hex(\n}\n";
    let help = signature_help_at("main.sfr", src, 2, 14).expect("help");
    assert_eq!(help.label, "hex(n: int) -> string");
    let src = "main {\n    s := 1\n    echo(s)\n}\n";
    let labels: Vec<String> = completions_at("main.sfr", src, 3, 10)
        .into_iter()
        .map(|c| c.label)
        .collect();
    for name in [
        "to_fixed",
        "group_digits",
        "to_base",
        "parse_int_base",
        "pad_center",
        "trim_start",
        "trim_end",
        "hex",
        "oct",
        "bin",
    ] {
        assert!(labels.iter().any(|l| l == name), "{name} in {labels:?}");
    }
}

#[test]
fn definition_references_and_rename_treat_them_like_other_library_names() {
    // A built-in and a prelude function have no definition in the file, as
    // for `len` and `map`, and cannot be renamed.
    let src = "main {\n    echo(group_digits(1000, \",\"))\n    echo(hex(255))\n}\n";
    assert_eq!(definition_at("main.sfr", src, 2, 10), None);
    assert_eq!(definition_at("main.sfr", src, 3, 10), None);
    assert!(prepare_rename_at("main.sfr", src, 2, 10).is_err());
    assert!(prepare_rename_at("main.sfr", src, 3, 10).is_err());
    // A program's own `hex` is SFR-E0007 since v0.74, but the editor
    // still finds it and can rename it, which is the fix.
    let src =
        "hex(n: int) -> string {\n    return to_base(n, 16)\n}\n\nmain {\n    echo(hex(255))\n}\n";
    let found = definition_at("main.sfr", src, 6, 10).expect("a definition");
    assert_eq!(found.span.start.line, 1);
    let refs = references_at("main.sfr", src, 1, 1, true, &[]);
    assert_eq!(refs.len(), 2, "{refs:?}");
    assert!(prepare_rename_at("main.sfr", src, 6, 10).is_ok());
    let edits = sarfarc::rename_at("main.sfr", src, 6, 10, "hex_of", &[]).expect("renames");
    assert_eq!(edits.len(), 2);
}

#[test]
fn the_prelude_hex_meets_import_lists() {
    // Added at integration with v0.60. A list that brings a library's
    // function in as `hex` would hide the prelude's in one file only, so
    // it is SFR-E0085, named as the prelude's. Since v0.74 no file can
    // declare a `hex` of its own (SFR-E0007), so a list reaches the name
    // only by renaming; under another name, through an alias, or by a
    // plain import, the library's function and the prelude's are both
    // there.
    let dir = std::env::temp_dir().join(format!(
        "sarfar-hex-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = sarfarc::paths::canonicalize(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "pub lib_hex(n: int) -> string {\n    return \"lib {n}\"\n}\n",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    let path = main.to_str().unwrap();
    let source = "import \"lib.sfr\" (lib_hex as hex)\n\nmain {\n    echo(hex(255))\n}\n";
    std::fs::write(&main, source).unwrap();
    let report = check_source(path, source);
    assert_eq!(report.diagnostics.len(), 1, "{:?}", report.diagnostics);
    assert_eq!(report.diagnostics[0].id, "SFR-E0085");
    assert_eq!(
        report.diagnostics[0].message,
        "`hex` is already the name of a function of the prelude"
    );
    for (source, out) in [
        (
            "import \"lib.sfr\" (lib_hex)\n\nmain {\n    echo(lib_hex(255))\n    echo(hex(255))\n}\n",
            "lib 255\nff\n",
        ),
        (
            "import \"lib.sfr\" as lib\n\nmain {\n    echo(lib.lib_hex(255))\n    echo(hex(255))\n}\n",
            "lib 255\nff\n",
        ),
        (
            "import \"lib.sfr\"\n\nmain {\n    echo(lib_hex(255))\n    echo(hex(255))\n}\n",
            "lib 255\nff\n",
        ),
    ] {
        std::fs::write(&main, source).unwrap();
        let report = run_source(path, source);
        assert!(report.ok, "{source}: {:?}", report.diagnostics);
        assert_eq!(report.stdout, out, "{source}");
    }
    let _ = std::fs::remove_dir_all(dir);
}
