//! v0.34: more string built-ins: `lines`, `words`, `pad_start`, `pad_end`,
//! `repeated`, `last_find`, `strip_prefix`, `strip_suffix`, `char_code`,
//! `from_char_code`, `is_digit`, `is_alpha`, and `is_space`.

use sarfarc::{check_source, render_human, run_source};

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

/// Runs, prints `before`, then stops with `id`. Returns the message.
fn assert_runtime(src: &str, before: &str, id: &str) -> String {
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

// ---------------------------------------------------------------- splitting

#[test]
fn lines_splits_on_newlines_and_drops_carriage_returns() {
    assert_run(
        &main_of(
            "\
echo(lines(\"a\\nb\\nc\"))
echo(lines(\"a\\r\\nb\\r\\n\"))
echo(lines(\"one\\n\\ntwo\\n\"))
echo(lines(\"\"))
echo(lines(\"\\n\"))
echo(len(lines(\"x\")))",
        ),
        "[\"a\", \"b\", \"c\"]\n[\"a\", \"b\"]\n[\"one\", \"\", \"two\"]\n[]\n[\"\"]\n1\n",
    );
}

#[test]
fn words_splits_on_runs_of_whitespace() {
    assert_run(
        &main_of(
            "\
echo(words(\"  the quick\\tbrown\\n fox  \"))
echo(words(\"\"))
echo(words(\"   \"))
echo(words(\"single\"))",
        ),
        "[\"the\", \"quick\", \"brown\", \"fox\"]\n[]\n[]\n[\"single\"]\n",
    );
}

// ---------------------------------------------------------------- padding and repeating

#[test]
fn pad_start_and_pad_end_fill_up_to_a_width_in_scalars() {
    assert_run(
        &main_of(
            "\
echo(pad_start(\"7\", 3, \"0\"))
echo(pad_end(\"ab\", 5, \".\") + \"|\")
echo(pad_start(\"long text\", 4, \" \"))
echo(pad_start(\"é\", 3, \"·\"))
echo(pad_end(\"\", 2, \"-\"))
echo(pad_start(\"x\", -1, \" \"))",
        ),
        "007\nab...|\nlong text\n··é\n--\nx\n",
    );
}

#[test]
fn repeated_joins_copies_of_a_string() {
    assert_run(
        &main_of(
            "\
echo(repeated(\"ab\", 3))
echo(repeated(\"x\", 0) + \"|\")
echo(len(repeated(\"é\", 4)))",
        ),
        "ababab\n|\n4\n",
    );
}

// ---------------------------------------------------------------- searching

#[test]
fn last_find_gives_the_scalar_index_of_the_last_match() {
    assert_run(
        &main_of(
            "\
echo(last_find(\"a.b.c\", \".\"))
echo(last_find(\"héllo héllo\", \"é\"))
echo(last_find(\"abc\", \"z\"))
echo(find(\"a.b.c\", \".\"))",
        ),
        "Option.Some(value: 3)\nOption.Some(value: 7)\nOption.None\nOption.Some(value: 1)\n",
    );
}

#[test]
fn strip_prefix_and_strip_suffix_give_the_rest_when_they_match() {
    assert_run(
        &main_of(
            "\
echo(strip_prefix(\"v1.2\", \"v\"))
echo(strip_prefix(\"v1.2\", \"x\"))
echo(strip_suffix(\"report.txt\", \".txt\"))
echo(strip_suffix(\"report.txt\", \".md\"))
echo(strip_prefix(\"same\", \"same\"))
name := strip_suffix(\"photo.png\", \".png\").unwrap_or(\"?\")
echo(name)",
        ),
        "Option.Some(value: \"1.2\")\nOption.None\nOption.Some(value: \"report\")\nOption.None\nOption.Some(value: \"\")\nphoto\n",
    );
}

// ---------------------------------------------------------------- characters

#[test]
fn char_code_and_from_char_code_convert_one_scalar() {
    assert_run(
        &main_of(
            "\
echo(char_code(\"A\"))
echo(char_code(\"é\"))
echo(from_char_code(97))
echo(from_char_code(233))
mut shifted := \"\"
for c in chars(\"HAL\") {
    shifted = shifted + from_char_code(char_code(c) + 1)
}
echo(shifted)",
        ),
        "65\n233\na\né\nIBM\n",
    );
}

#[test]
fn is_digit_is_alpha_and_is_space_test_every_scalar() {
    assert_run(
        &main_of(
            "\
echo(is_digit(\"2024\"))
echo(is_digit(\"20a4\"))
echo(is_digit(\"\"))
echo(is_digit(\"-1\"))
echo(is_alpha(\"Hello\"))
echo(is_alpha(\"héllo\"))
echo(is_alpha(\"a1\"))
echo(is_space(\" \\t\\n\"))
echo(is_space(\" x \"))
echo(is_space(\"\"))",
        ),
        "true\nfalse\nfalse\nfalse\ntrue\nfalse\nfalse\ntrue\nfalse\nfalse\n",
    );
}

// ---------------------------------------------------------------- errors

#[test]
fn a_fill_must_be_one_scalar() {
    let message = assert_runtime(
        &main_of("echo(1)\necho(pad_start(\"x\", 3, \"ab\"))"),
        "1\n",
        "SFR-E0047",
    );
    assert!(message.contains("pad_start"), "{message}");
    assert_runtime(&main_of("echo(pad_end(\"x\", 3, \"\"))"), "", "SFR-E0047");
    assert_runtime(
        &main_of("echo(pad_start(\"x\", 2000000, \" \"))"),
        "",
        "SFR-E0047",
    );
}

#[test]
fn repeated_needs_a_count_of_zero_or_more_and_a_modest_result() {
    assert_runtime(&main_of("echo(repeated(\"a\", -1))"), "", "SFR-E0047");
    let message = assert_runtime(
        &main_of("echo(len(repeated(\"ab\", 600000)))"),
        "",
        "SFR-E0047",
    );
    assert!(message.contains("1000000"), "{message}");
    assert_run(&main_of("echo(len(repeated(\"a\", 1000000)))"), "1000000\n");
}

#[test]
fn char_code_needs_exactly_one_scalar() {
    assert_runtime(&main_of("echo(char_code(\"ab\"))"), "", "SFR-E0047");
    assert_runtime(&main_of("echo(char_code(\"\"))"), "", "SFR-E0047");
}

#[test]
fn from_char_code_needs_a_unicode_scalar_value() {
    assert_runtime(&main_of("echo(from_char_code(-1))"), "", "SFR-E0047");
    assert_runtime(&main_of("echo(from_char_code(55296))"), "", "SFR-E0047");
    assert_runtime(&main_of("echo(from_char_code(1114112))"), "", "SFR-E0047");
    assert_run(
        &main_of("echo(char_code(from_char_code(1114111)))"),
        "1114111\n",
    );
}

#[test]
fn the_new_built_ins_are_type_checked() {
    assert_static(&main_of("echo(lines(1))"), "SFR-E0008");
    assert_static(
        &main_of("echo(pad_start(\"x\", \"3\", \" \"))"),
        "SFR-E0008",
    );
    assert_static(&main_of("echo(repeated(\"x\"))"), "SFR-E0009");
    assert_static(
        &main_of("n: int := strip_prefix(\"ab\", \"a\")\necho(n)"),
        "SFR-E0008",
    );
    assert_static(&main_of("echo(from_char_code(\"a\"))"), "SFR-E0008");
    assert_static(
        &main_of("b: string := is_digit(\"1\")\necho(b)"),
        "SFR-E0008",
    );
}

#[test]
fn a_function_with_a_new_built_in_name_is_refused() {
    // Until v0.73 a function of the program took a built-in's name. Since
    // v0.74 those names are reserved for the built-ins (SFR-E0007), so that a
    // contract clause that calls one means the built-in whatever the program
    // declares; the fix names the built-in and a free name.
    for (source, names) in [
        (
            "words(n: int) -> int {\n    return n + 1\n}\n\nlines(n: int) -> int {\n    return n + 2\n}\n\nmain {\n    echo(words(1))\n    echo(lines(1))\n}\n",
            &[("words", "a built-in function"), ("lines", "a built-in function")][..],
        ),
    ] {
        let diags = sarfarc::check_source("test.sfr", source).diagnostics;
        let found: Vec<(&str, String)> = diags
            .iter()
            .map(|d| (d.id.as_str(), d.message.clone()))
            .collect();
        let wanted: Vec<(&str, String)> = names
            .iter()
            .map(|(name, what)| {
                (
                    "SFR-E0007",
                    format!("`{name}` is {what}, and a program cannot declare a function of that name"),
                )
            })
            .collect();
        assert_eq!(found, wanted, "{source}");
        for (d, (name, _)) in diags.iter().zip(names) {
            let fix = d.suggested_fix.as_deref().unwrap_or_default();
            assert!(fix.contains(&format!("`{name}_of`")), "{fix}");
        }
        let ran = sarfarc::run_source("test.sfr", source);
        assert!(!ran.ok);
        assert_eq!(ran.stdout, "");
    }
}
