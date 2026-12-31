//! v0.24: `test "name" { ... }` blocks, `assert` and `assert_eq`, and the
//! library side of `sarfar test`.

use std::fs;
use std::path::PathBuf;

use sarfarc::{
    check_source, format_source, render_human, run_source, test_source, test_source_with,
    RunOptions, TestReport,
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

fn assert_static(src: &str, id: &str) {
    let report = check_source("test.sfr", src);
    assert!(
        report.diagnostics.iter().any(|d| d.id == id),
        "expected {id} in {}",
        render_human(&report.diagnostics)
    );
    let tested = test_source("test.sfr", src);
    assert!(!tested.ok);
    assert!(tested.tests.is_empty(), "no test runs after a static error");
    assert!(
        tested.diagnostics.iter().any(|d| d.id == id),
        "expected {id} from test_source too"
    );
}

fn tests(src: &str) -> TestReport {
    test_source("test.sfr", src)
}

/// `(name, ok)` for every test that ran, in order.
fn outcomes(report: &TestReport) -> Vec<(String, bool)> {
    report
        .tests
        .iter()
        .map(|t| (t.name.clone(), t.ok))
        .collect()
}

fn owned(pairs: &[(&str, bool)]) -> Vec<(String, bool)> {
    pairs.iter().map(|(n, ok)| (n.to_string(), *ok)).collect()
}

const LIB: &str = "\
add(a: int, b: int) -> int {
    return a + b
}

struct Counter {
    n: int
}

impl Counter {
    bump(self: &mut Counter) -> int {
        self.n = self.n + 1
        return self.n
    }
}
";

// ---------------------------------------------------------------- running tests

#[test]
fn passing_tests_report_ok_in_order() {
    let src = format!(
        "{LIB}
test \"add works\" {{
    assert(add(1, 2) == 3)
    assert_eq(add(-1, 1), 0)
}}

test \"counter counts\" {{
    mut c := Counter(n: 0)
    c.bump()
    assert_eq(c.bump(), 2)
    assert_eq(c, Counter(n: 2))
}}
"
    );
    let report = tests(&src);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert!(report.diagnostics.is_empty());
    assert_eq!(
        outcomes(&report),
        owned(&[("add works", true), ("counter counts", true)])
    );
    assert_eq!(report.passed, 2);
    assert_eq!(report.failed, 0);
    assert_eq!(report.filtered_out, 0);
}

#[test]
fn a_failing_assert_fails_only_its_own_test() {
    let src = format!(
        "{LIB}
test \"first\" {{
    assert(add(2, 2) == 4)
}}

test \"wrong\" {{
    x := add(2, 2)
    assert(x == 5)
    echo(\"not reached\")
}}

test \"last\" {{
    assert(true)
}}
"
    );
    let report = tests(&src);
    assert!(!report.ok);
    assert_eq!(
        outcomes(&report),
        owned(&[("first", true), ("wrong", false), ("last", true)])
    );
    assert_eq!(report.passed, 2);
    assert_eq!(report.failed, 1);
    let failed = &report.tests[1];
    assert_eq!(failed.diagnostics.len(), 1);
    let d = &failed.diagnostics[0];
    assert_eq!(d.id, "SFR-E0059");
    assert_eq!(d.message, "assertion failed: `x == 5`");
    assert_eq!(d.snippet, "    assert(x == 5)");
    assert_eq!(failed.stdout, "");
}

#[test]
fn assert_eq_shows_both_values() {
    let report = tests(
        "\
test \"numbers\" {
    assert_eq(1 + 1, 3)
}

test \"strings\" {
    name := \"ada\"
    assert_eq(upper(name), \"Ada\")
}

test \"arrays\" {
    assert_eq([1, 2], [1, 2, 3])
}
",
    );
    let messages: Vec<&str> = report
        .tests
        .iter()
        .map(|t| t.diagnostics[0].message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "assertion failed: `1 + 1 == 3` (left: 2, right: 3)",
            "assertion failed: `upper(name) == \"Ada\"` (left: \"ADA\", right: \"Ada\")",
            "assertion failed: `[1, 2] == [1, 2, 3]` (left: [1, 2], right: [1, 2, 3])",
        ]
    );
    assert!(report
        .tests
        .iter()
        .all(|t| t.diagnostics[0].id == "SFR-E0059"));
}

#[test]
fn each_test_captures_its_own_output() {
    let report = tests(
        "\
test \"one\" {
    echo(\"from one\")
    print(\"no newline\")
}

test \"two\" {
    echo(\"from two\")
    assert(false)
}
",
    );
    assert_eq!(report.tests[0].stdout, "from one\nno newline");
    assert_eq!(report.tests[1].stdout, "from two\n");
    assert!(!report.tests[1].ok);
}

#[test]
fn tests_run_in_isolation_from_each_other() {
    // Locals of one test do not exist in the next; each starts afresh.
    let report = tests(
        "\
test \"a\" {
    mut xs := [1]
    push(&mut xs, 2)
    assert_eq(len(xs), 2)
}

test \"b\" {
    mut xs := [1]
    push(&mut xs, 3)
    assert_eq(xs, [1, 3])
}
",
    );
    assert!(report.ok, "{:?}", report.tests);
}

#[test]
fn a_runtime_error_fails_that_test_and_the_next_still_runs() {
    let report = tests(
        "\
quot(a: int, b: int) -> int {
    return a / b
}

test \"divides by zero\" {
    echo(quot(1, 0))
}

test \"index out of bounds\" {
    xs := [1, 2]
    echo(xs[5])
}

test \"fine\" {
    assert_eq(quot(6, 3), 2)
}
",
    );
    assert_eq!(
        outcomes(&report),
        owned(&[
            ("divides by zero", false),
            ("index out of bounds", false),
            ("fine", true)
        ])
    );
    assert_eq!(report.tests[0].diagnostics[0].id, "SFR-E0019");
    assert_eq!(report.tests[1].diagnostics[0].id, "SFR-E0021");
}

#[test]
fn question_mark_in_a_test_fails_it_like_in_main() {
    let report = tests(
        "\
test \"parses\" {
    n := parse_int(\"42\")?
    assert_eq(n, 42)
}

test \"does not parse\" {
    n := parse_int(\"forty-two\")?
    assert_eq(n, 42)
}
",
    );
    assert_eq!(
        outcomes(&report),
        owned(&[("parses", true), ("does not parse", false)])
    );
    let d = &report.tests[1].diagnostics[0];
    assert_eq!(d.id, "SFR-E0050");
    assert!(d.message.contains("forty-two"), "{}", d.message);
}

#[test]
fn a_file_with_no_tests_passes_with_zero_tests() {
    let report = tests("main {\n    echo(1)\n}\n");
    assert!(report.ok);
    assert!(report.tests.is_empty());
    assert_eq!(report.passed, 0);
}

#[test]
fn tests_do_not_need_a_main_block() {
    let src = format!("{LIB}\ntest \"t\" {{\n    assert_eq(add(1, 1), 2)\n}}\n");
    let report = tests(&src);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    // v0.47: a file with tests and no `main` is a test file, which `check`
    // accepts. `run` still needs `main`, and says how to run the tests.
    let checked = check_source("test.sfr", &src);
    assert!(checked.ok, "{}", render_human(&checked.diagnostics));
    let ran = run_source("test.sfr", &src);
    assert_eq!(
        ran.diagnostics.len(),
        1,
        "{}",
        render_human(&ran.diagnostics)
    );
    assert_eq!(ran.diagnostics[0].id, "SFR-E0013");
    let fix = ran.diagnostics[0].suggested_fix.as_deref().unwrap_or("");
    assert!(fix.contains("sarfar test test.sfr"), "{fix}");
    assert_eq!(ran.stdout, "");
}

#[test]
fn a_file_with_neither_tests_nor_main_still_needs_main() {
    for checked in [check_source("test.sfr", LIB), run_source("test.sfr", LIB)] {
        assert_eq!(checked.diagnostics.len(), 1);
        let d = &checked.diagnostics[0];
        assert_eq!(d.id, "SFR-E0013");
        assert!(!d
            .suggested_fix
            .as_deref()
            .unwrap_or("")
            .contains("sarfar test"));
    }
}

#[test]
fn a_test_file_still_has_its_tests_and_code_checked() {
    // Accepting a test file skips only the `main` rule.
    let src = "test \"t\" {\n    x: int := \"no\"\n}\n";
    let checked = check_source("test.sfr", src);
    let ids: Vec<&str> = checked.diagnostics.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["SFR-E0008"]);
}

#[test]
fn tests_in_an_imported_file_do_not_make_the_importer_a_test_file() {
    let dir = std::env::temp_dir().join(format!("sarfar-test-file-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("lib.sfr"),
        "add(a: int, b: int) -> int {\n    return a + b\n}\n\ntest \"adds\" {\n    assert_eq(add(1, 1), 2)\n}\n",
    )
    .unwrap();
    // The library is a test file itself.
    let lib = dir.join("lib.sfr");
    let lib_src = fs::read_to_string(&lib).unwrap();
    assert!(check_source(lib.to_str().unwrap(), &lib_src).ok);
    // A file that only imports it is not.
    let main = dir.join("main.sfr");
    let checked = check_source(main.to_str().unwrap(), "import \"lib.sfr\"\n");
    let ids: Vec<&str> = checked.diagnostics.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, ["SFR-E0013"]);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn main_does_not_run_under_test() {
    let report = tests(
        "\
main {
    echo(\"main ran\")
    assert(false)
}

test \"t\" {
    echo(\"test ran\")
}
",
    );
    assert!(report.ok);
    assert_eq!(report.tests[0].stdout, "test ran\n");
}

#[test]
fn run_skips_tests_but_check_and_run_still_check_them() {
    assert_run(
        "\
main {
    echo(\"main\")
}

test \"never run by run\" {
    echo(\"test\")
    assert(false)
}
",
        "main\n",
    );
    assert_static(
        "\
main {
    echo(1)
}

test \"broken\" {
    x: int := \"text\"
}
",
        "SFR-E0008",
    );
}

#[test]
fn the_filter_selects_tests_whose_name_contains_it() {
    let report = test_source_with(
        "test.sfr",
        "\
test \"parse ok\" {
    assert(true)
}

test \"parse fails\" {
    assert(true)
}

test \"format\" {
    assert(false)
}
",
        &RunOptions::default(),
        Some("parse"),
    );
    assert!(report.ok);
    assert_eq!(
        outcomes(&report),
        owned(&[("parse ok", true), ("parse fails", true)])
    );
    assert_eq!(report.filtered_out, 1);
}

#[test]
fn tests_in_imported_files_run_too() {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-testing-imports-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("math.sfr"),
        "\
double(n: int) -> int {
    return n * 2
}

test \"double in math\" {
    assert_eq(double(4), 8)
}
",
    )
    .unwrap();
    fs::write(
        dir.join("main.sfr"),
        "\
import \"math.sfr\"

test \"double from main\" {
    assert_eq(double(5), 11)
}
",
    )
    .unwrap();
    let main: PathBuf = dir.join("main.sfr");
    let source = fs::read_to_string(&main).unwrap();
    let report = test_source(main.to_str().unwrap(), &source);
    assert_eq!(
        outcomes(&report),
        owned(&[("double in math", true), ("double from main", false)])
    );
    let d = &report.tests[1].diagnostics[0];
    assert_eq!(d.file, main.to_str().unwrap());
    assert_eq!(d.span.start.line, 4);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn an_assert_in_an_imported_file_points_at_that_file() {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-testing-imported-assert-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    let lib = dir.join("lib.sfr");
    fs::write(
        &lib,
        "\
test \"in lib\" {
    a := 1
    assert(a > 1)
}
",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    fs::write(&main, "import \"lib.sfr\"\n").unwrap();
    let report = test_source(main.to_str().unwrap(), "import \"lib.sfr\"\n");
    let d = &report.tests[0].diagnostics[0];
    assert_eq!(d.message, "assertion failed: `a > 1`");
    assert!(d.file.ends_with("lib.sfr"), "{}", d.file);
    assert_eq!(d.span.start.line, 3);
    assert_eq!(d.snippet, "    assert(a > 1)");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn file_permissions_apply_to_tests_too() {
    let report = tests(
        "\
test \"reads\" {
    text := read_file(\"Cargo.toml\")?
    assert(len(text) > 0)
}
",
    );
    assert!(!report.ok);
    assert_eq!(report.tests[0].diagnostics[0].id, "SFR-E0050");
    assert!(report.tests[0].diagnostics[0]
        .message
        .contains("permission denied"));
}

#[test]
fn a_test_report_round_trips_through_json() {
    let report = tests(
        "\
test \"ok\" {
    echo(1)
}

test \"bad\" {
    assert_eq(1, 2)
}
",
    );
    let json = serde_json::to_string(&report).unwrap();
    let back: TestReport = serde_json::from_str(&json).unwrap();
    assert_eq!(back, report);
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["ok"], false);
    assert_eq!(value["passed"], 1);
    assert_eq!(value["failed"], 1);
    assert_eq!(value["tests"][0]["name"], "ok");
    assert_eq!(value["tests"][0]["stdout"], "1\n");
    assert_eq!(value["tests"][1]["diagnostics"][0]["id"], "SFR-E0059");
}

// ---------------------------------------------------------------- assert in programs

#[test]
fn a_failing_assert_in_main_stops_the_program() {
    let report = run_source(
        "test.sfr",
        "\
main {
    echo(\"before\")
    total := 2 + 2
    assert(total == 5)
    echo(\"after\")
}
",
    );
    assert!(!report.ok);
    assert_eq!(report.stdout, "before\n");
    assert_eq!(report.diagnostics[0].id, "SFR-E0059");
    assert_eq!(report.diagnostics[0].category, sarfarc::Category::Runtime);
    assert_eq!(
        report.diagnostics[0].message,
        "assertion failed: `total == 5`"
    );
}

#[test]
fn assert_returns_true_when_it_holds() {
    assert_run(
        "\
main {
    echo(assert(1 < 2))
    echo(assert_eq(\"a\", \"a\"))
}
",
        "true\ntrue\n",
    );
}

#[test]
fn assert_eq_reads_its_arguments_without_moving_them() {
    assert_run(
        "\
main {
    xs := [1, 2]
    name := \"ada\"
    assert_eq(xs, [1, 2])
    assert_eq(name, \"ada\")
    m: Map[string, int] := {\"a\": 1}
    assert_eq(m, {\"a\": 1})
    echo(xs)
    echo(name)
    echo(m)
}
",
        "[1, 2]\nada\n{\"a\": 1}\n",
    );
}

#[test]
fn assert_eq_compares_enums_and_options() {
    assert_run(
        "\
main {
    assert_eq(find(\"abc\", \"c\"), Option.Some(value: 2))
    assert_eq(find(\"abc\", \"z\"), Option.None)
    assert_eq(parse_int(\"x\").is_err(), true)
    empty: [int] := []
    assert_eq(empty, [])
    echo(\"ok\")
}
",
        "ok\n",
    );
}

#[test]
fn a_function_named_assert_is_refused() {
    // Until v0.73 a function of the program took a built-in's name. Since
    // v0.74 those names are reserved for the built-ins (SFR-E0007), so that a
    // contract clause that calls one means the built-in whatever the program
    // declares; the fix names the built-in and a free name.
    for (source, names) in [(
        "assert(x: int) -> int {\n    return x * 10\n}\n\nmain {\n    echo(assert(4))\n}\n",
        &[("assert", "a built-in function")][..],
    )] {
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
                    format!(
                        "`{name}` is {what}, and a program cannot declare a function of that name"
                    ),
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

// ---------------------------------------------------------------- static rules

#[test]
fn assert_needs_a_bool() {
    assert_static("main {\n    assert(1)\n}\n", "SFR-E0008");
}

#[test]
fn assert_eq_needs_two_values_of_one_type() {
    assert_static("main {\n    assert_eq(1, \"one\")\n}\n", "SFR-E0008");
}

#[test]
fn assert_takes_exactly_its_arguments() {
    assert_static("main {\n    assert(true, \"why\")\n}\n", "SFR-E0009");
    assert_static("main {\n    assert_eq(1)\n}\n", "SFR-E0009");
}

#[test]
fn two_tests_cannot_share_a_name() {
    assert_static(
        "\
test \"same\" {
    assert(true)
}

test \"same\" {
    assert(true)
}
",
        "SFR-E0007",
    );
}

#[test]
fn return_in_a_test_is_sfr_e0016() {
    assert_static(
        "\
main {
    echo(1)
}

test \"returns\" {
    return 1
}
",
        "SFR-E0016",
    );
}

#[test]
fn the_move_checker_covers_test_bodies() {
    assert_static(
        "\
take(s: [string]) -> int {
    return len([s][0])
}

main {
    echo(1)
}

test \"moves\" {
    s := [\"x\"]
    take(s)
    echo(s)
}
",
        "SFR-E0028",
    );
}

#[test]
fn a_test_name_is_a_plain_non_empty_string() {
    assert_static(
        "main {\n    echo(1)\n}\n\ntest \"\" {\n    assert(true)\n}\n",
        "SFR-E0005",
    );
    assert_static(
        "main {\n    x := 1\n}\n\ntest \"value {x}\" {\n    assert(true)\n}\n",
        "SFR-E0005",
    );
}

#[test]
fn a_test_is_not_a_function() {
    assert_static(
        "\
test \"helper\" {
    assert(true)
}

main {
    helper()
}
",
        "SFR-E0006",
    );
}

#[test]
fn test_is_still_an_ordinary_name() {
    // `test` is only special at the top level, before a string.
    assert_run(
        "\
test(n: int) -> int {
    return n + 1
}

main {
    test := test(1)
    echo(test)
}
",
        "2\n",
    );
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_prints_test_blocks_canonically() {
    let src = "\
// helpers
add(a: int, b: int) -> int {
    return a + b
}


test   \"adds\"   {
    // the sum
    assert_eq(add(1,2),3) // trailing
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
// helpers
add(a: int, b: int) -> int {
    return a + b
}

test \"adds\" {
    // the sum
    assert_eq(add(1, 2), 3) // trailing
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert!(tests(&formatted).ok);
}

#[test]
fn the_formatter_escapes_test_names() {
    let src = "test \"say \\\"hi\\\"\" {\n    assert(true)\n}\n";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(formatted, src);
    let report = tests(src);
    assert_eq!(report.tests[0].name, "say \"hi\"");
}
