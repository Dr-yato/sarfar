//! CLI tests. Every command listed as working or explicitly stubbed is covered.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use sarfarc::Report;

fn sarfar() -> Command {
    Command::new(env!("CARGO_BIN_EXE_sarfar"))
}

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "sarfar-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn run_hello_example_exact_stdout() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/hello.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Hello from SARFAR\n150\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn check_succeeds_without_running() {
    let output = sarfar()
        .arg("check")
        .arg(workspace().join("examples/hello.sfr"))
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
}

#[test]
fn check_json_of_a_broken_program() {
    let dir = temp_dir("json");
    let file = dir.join("broken.sfr");
    fs::write(&file, "main {\n    echo(nope)\n}\n").unwrap();
    let output = sarfar()
        .args(["check", "--output", "json"])
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!report.ok);
    assert_eq!(report.diagnostics[0].id, "SFR-E0006");
    assert!(report.diagnostics[0].expected_type.is_none());
    assert!(report.diagnostics[0].actual_type.is_none());
    assert!(output.stderr.is_empty());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn run_json_keeps_program_stdout_inside_the_report() {
    let dir = temp_dir("runjson");
    let file = dir.join("partial.sfr");
    fs::write(&file, "main {\n    echo(\"before\")\n    echo(1 / 0)\n}\n").unwrap();
    let output = sarfar()
        .args(["run", "--output=json"])
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.stdout, "before\n");
    assert_eq!(report.diagnostics[0].id, "SFR-E0019");
    assert!(output.stderr.is_empty());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn human_diagnostics_go_to_stderr() {
    let dir = temp_dir("human");
    let file = dir.join("broken.sfr");
    fs::write(&file, "main {\n    echo(nope)\n}\n").unwrap();
    let output = sarfar().arg("check").arg(&file).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error[SFR-E0006]"));
    assert!(stderr.contains("docs/diagnostics.md#sfr-e0006"));
    assert!(output.stdout.is_empty());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn missing_file_exits_3() {
    let output = sarfar()
        .args(["check", "--output", "json"])
        .arg("does-not-exist.sfr")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.diagnostics[0].id, "SFR-E0024");
}

#[test]
fn version_and_help() {
    let version = sarfar().arg("--version").output().unwrap();
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8_lossy(&version.stdout).trim(),
        "sarfar 0.39.0"
    );
    let help = sarfar().arg("--help").output().unwrap();
    assert!(help.status.success());
    let text = String::from_utf8_lossy(&help.stdout);
    assert!(text.contains("run <file>"));
    assert!(text.contains("not implemented"));
    let missing = sarfar().output().unwrap();
    assert_eq!(missing.status.code(), Some(2));
}

#[test]
fn build_is_an_honest_stub() {
    let output = sarfar().arg("build").output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("not implemented yet in v0.39"), "{stderr}");
}

const TESTED: &str = "\
add(a: int, b: int) -> int {
    return a + b
}

test \"adds\" {
    assert_eq(add(2, 2), 4)
}

test \"adds wrongly\" {
    echo(\"checking\")
    assert_eq(add(2, 2), 5)
}

test \"negatives\" {
    assert(add(-1, -1) < 0)
}
";

#[test]
fn test_runs_every_test_and_reports_failures() {
    let dir = temp_dir("test-cmd");
    let file = dir.join("math.sfr");
    fs::write(&file, TESTED).unwrap();
    let output = sarfar().arg("test").arg(&file).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.starts_with("running 3 tests\n"), "{stdout}");
    assert!(stdout.contains("test adds ... ok\n"), "{stdout}");
    assert!(
        stdout.contains("test adds wrongly ... FAILED\n"),
        "{stdout}"
    );
    assert!(stdout.contains("test negatives ... ok\n"), "{stdout}");
    assert!(
        stdout.contains("---- adds wrongly ----\nchecking\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("error[SFR-E0059]: assertion failed: `add(2, 2) == 5` (left: 4, right: 5)"),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("test result: FAILED. 2 passed; 1 failed; 0 filtered out\n"),
        "{stdout}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn test_exits_0_when_every_selected_test_passes() {
    let dir = temp_dir("test-filter");
    let file = dir.join("math.sfr");
    fs::write(&file, TESTED).unwrap();
    let output = sarfar()
        .arg("test")
        .arg(&file)
        .args(["--filter", "neg"])
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout,
        "running 1 test\ntest negatives ... ok\n\ntest result: ok. 1 passed; 0 failed; 2 filtered out\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn test_reports_json() {
    let dir = temp_dir("test-json");
    let file = dir.join("math.sfr");
    fs::write(&file, TESTED).unwrap();
    let output = sarfar()
        .arg("test")
        .arg(&file)
        .args(["--output", "json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: sarfarc::TestReport = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!report.ok);
    assert_eq!(report.passed, 2);
    assert_eq!(report.failed, 1);
    assert_eq!(report.tests[1].name, "adds wrongly");
    assert_eq!(report.tests[1].stdout, "checking\n");
    assert_eq!(report.tests[1].diagnostics[0].id, "SFR-E0059");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn test_with_a_static_error_runs_nothing() {
    let dir = temp_dir("test-static");
    let file = dir.join("broken.sfr");
    fs::write(&file, "test \"t\" {\n    assert(1)\n}\n").unwrap();
    let output = sarfar().arg("test").arg(&file).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error[SFR-E0008]"), "{stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn test_grants_file_access_only_when_asked() {
    let dir = temp_dir("test-perms");
    fs::write(dir.join("data.txt"), "hello").unwrap();
    let file = dir.join("reads.sfr");
    let path = dir.join("data.txt");
    fs::write(
        &file,
        format!(
            "test \"reads\" {{\n    text := read_file(\"{}\")?\n    assert_eq(text, \"hello\")\n}}\n",
            path.display()
        ),
    )
    .unwrap();
    let denied = sarfar().arg("test").arg(&file).output().unwrap();
    assert_eq!(denied.status.code(), Some(1));
    let allowed = sarfar()
        .arg("test")
        .arg(format!("--allow-read={}", dir.display()))
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(
        allowed.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&allowed.stdout)
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn test_example_passes() {
    let output = sarfar()
        .arg("test")
        .arg(workspace().join("examples/testing.sfr"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{stdout}");
    assert!(stdout.contains("test result: ok."), "{stdout}");
}

#[test]
fn run_closures_example() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/closures.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "12: working age, even\n18: adult, working age, even\n40: adult, working age, even\n71: adult\n[108, 72, 41]\n221\ntrue\n"
    );
}

#[test]
fn run_stats_example_with_floats() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/stats.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "readings: [12.5, 9.75, 14.0, 11.25, 10.5]\nmin 9.75, max 14.0\nmean: 11.60\nstd dev: 1.505\nabove the mean: [12.5, 14.0]\n40% of readings are above the mean\nResult.Ok(value: 2500.0)\n"
    );
}

#[test]
fn run_patterns_example() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/patterns.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "unknown operator `x`\nskipping `pow`\ncannot divide 3 by zero\n`+` needs two numbers\n3 is odd\n0 is zero\n-7 is negative\n8 is even\n1 is one\n5 results\n"
    );
}

#[test]
fn run_ranges_example() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/ranges.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[2, 3, 5, 7, 11, 13, 17, 19, 23, 29]\n1. ada: 88\n2. grace: 95\n3. linus: 71\n1 2 3\n2 4 6\n3 6 9\n"
    );
}

#[test]
fn run_defaults_example() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/defaults.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "+---+\n|#42|\n+---+\n+---+\n|TEA|\n+---+\n[ invoice 7: 19.50 ]\n#1 / #2 / #3\nZEBRA\n"
    );
}

#[test]
fn run_invoice_example_with_decimals() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/invoice.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "3 x coffee @ 3.40 = 10.20\n2 x croissant @ 2.15 = 4.30\n1 x juice @ 5.00 = 5.00\nsubtotal: 19.50\ntax:      1.66\ntotal:    21.16\nshares: 7.06, 7.05, 7.05\ntrue\n"
    );
}

#[test]
fn run_simplify_example_with_nested_patterns() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/simplify.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "(0 + 1 * x)  =>  x\n(2 + 3) * x  =>  5 * x\nx * (0 + 0)  =>  0\n(x + y)  =>  (x + y)\n"
    );
}

#[test]
fn run_tuples_example() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/tuples.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "range -2..15\n5 word(s) of length 2\n1 word(s) of length 3\n1 word(s) of length 5\n(3, 0)\n"
    );
}

#[test]
fn run_leaderboard_example() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/leaderboard.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "1. ada 7\n2. lin 7\n3. bob 1\n2\nOption.Some(value: 2)\n"
    );
}

#[test]
fn run_textkit_example_with_string_built_ins() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/textkit.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "name.... SARFAR\nversion.   0.34\nmotto... fast  safe   simple\n[\"fast\", \"safe\", \"simple\"]\n=-=-=-=-=-\nOption.Some(value: 3)\n83 T\n42: digit=true alpha=false space=false\nabc: digit=false alpha=true space=false\n : digit=false alpha=false space=true\nx1: digit=false alpha=false space=false\n"
    );
}

#[test]
fn run_combinators_example() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/combinators.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "example.org:8080\nretries: `many` is not an integer, using 3\n3\ntimeout: none\nsecure: false\nResult.Ok(value: 24)\n"
    );
}

#[test]
fn run_constants_example() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/constants.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "shop v3\nsize S\nsize M\nsize L\n26.59\n86.40\n(0, 0)\n3\n"
    );
}

#[test]
fn a_constant_example_with_a_call_reports_sfr_e0062() {
    let output = sarfar()
        .arg("check")
        .arg(workspace().join("examples/errors/not-constant.sfr"))
        .args(["--output", "json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!report.ok);
    assert_eq!(report.diagnostics.len(), 1);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0062");
    assert_eq!(d.category, sarfarc::Category::Structure);
    assert_eq!((d.span.start.line, d.span.start.column), (2, 16));
    assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0062");
    let human = sarfar()
        .arg("check")
        .arg(workspace().join("examples/errors/not-constant.sfr"))
        .output()
        .unwrap();
    assert_eq!(human.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&human.stderr).contains("error[SFR-E0062]"));
}

#[test]
fn run_tuple_patterns_example() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/tuple_patterns.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "1 2 Fizz 4 Buzz Fizz 7 8 Fizz Buzz 11 Fizz 13 14 FizzBuzz\n1. apples: 3 at 50c\n2. pears: 0 at 75c\n3. plums: 12 at 25c\nworth 450c\nmost: 12 plums\nout of pears\ngo\nwait for the walkers\nstop\n"
    );
}

#[test]
fn check_json_names_a_missing_tuple_case() {
    let dir = temp_dir("tuplecase");
    let file = dir.join("lights.sfr");
    fs::write(
        &file,
        "main {\n    p := (true, false)\n    match p {\n        (true, _) {\n            echo(1)\n        }\n        (_, true) {\n            echo(2)\n        }\n    }\n}\n",
    )
    .unwrap();
    let output = sarfar()
        .args(["check", "--output", "json"])
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.diagnostics.len(), 1);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0044");
    assert_eq!(d.actual_type.as_deref(), Some("(false, false)"));
    assert_eq!(d.span.start.line, 3);
    assert!(output.stderr.is_empty());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn run_sets_example() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/sets.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "editor + admin: {\"comment\", \"delete\", \"invite\", \"read\", \"write\"}\nshared: {\"write\"}\nonly the editor: {\"comment\", \"read\"}\nviewer adds read\neditor adds comment\neditor adds write\nfalse\n2 actions: {\"read\", \"write\"}\n"
    );
}

#[test]
fn test_usage_errors_exit_2() {
    let missing = sarfar().arg("test").output().unwrap();
    assert_eq!(missing.status.code(), Some(2));
    let bad = sarfar()
        .args(["test", "x.sfr", "--filter"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
}

#[test]
fn new_scaffolds_a_program_that_runs() {
    let dir = temp_dir("new");
    let created = sarfar()
        .current_dir(&dir)
        .args(["new", "demo"])
        .output()
        .unwrap();
    assert!(
        created.status.success(),
        "{}",
        String::from_utf8_lossy(&created.stderr)
    );
    let source = fs::read_to_string(dir.join("demo/main.sfr")).unwrap();
    assert!(source.contains("main {"));
    let ran = sarfar()
        .arg("run")
        .arg(dir.join("demo/main.sfr"))
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "Hello from demo\n");
    let formatted = sarfar()
        .args(["fmt", "--check"])
        .arg(dir.join("demo/main.sfr"))
        .output()
        .unwrap();
    assert!(
        formatted.status.success(),
        "scaffold should already be canonical"
    );

    let bad = sarfar()
        .current_dir(&dir)
        .args(["new", "../nope"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));

    let again = sarfar()
        .current_dir(&dir)
        .args(["new", "demo"])
        .output()
        .unwrap();
    assert_eq!(again.status.code(), Some(3));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn fmt_check_and_write_round_trip() {
    let dir = temp_dir("fmt");
    let file = dir.join("main.sfr");
    fs::write(&file, "main {\n\necho(  1 +  2 )\n}\n").unwrap();
    let check = sarfar()
        .args(["fmt", "--check"])
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(check.status.code(), Some(1));
    let write = sarfar()
        .args(["fmt", "--write"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(write.status.success());
    let again = sarfar()
        .args(["fmt", "--check"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(again.status.success());
    let ran = sarfar().arg("run").arg(&file).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "3\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn run_borrows_example_exact_stdout() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/borrows.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "7\n[6, 4]\nHello, Ada\nHello, Linus\nAda\n[\"Ada\", \"Linus\"]\n"
    );
}

#[test]
fn borrow_error_examples_report_their_ids_as_json() {
    for (file, id) in [
        ("examples/errors/borrow-conflict.sfr", "SFR-E0035"),
        ("examples/errors/move-out-of-borrow.sfr", "SFR-E0034"),
    ] {
        let output = sarfar()
            .arg("check")
            .arg(workspace().join(file))
            .args(["--output", "json"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{file}");
        let report: Report = serde_json::from_slice(&output.stdout).unwrap();
        assert!(!report.ok, "{file}");
        assert_eq!(report.diagnostics[0].id, id, "{file}");
        assert_eq!(
            report.diagnostics[0].docs,
            format!("docs/diagnostics.md#{}", id.to_lowercase())
        );
    }
}

#[test]
fn run_expressions_example_uses_if_and_match_as_values() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/expressions.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "95 -> A\n83 -> B\n71 -> C\n40 -> F\ntotal area: 24\nsum of evens: 30\n42\ncannot use `forty-two`: `forty-two` is not an integer\n-1\ngot 7\nnothing\n"
    );
}

#[test]
fn an_if_without_else_example_reports_sfr_e0052() {
    let output = sarfar()
        .arg("check")
        .arg(workspace().join("examples/errors/if-without-else.sfr"))
        .args(["--output", "json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!report.ok);
    assert_eq!(report.diagnostics[0].id, "SFR-E0052");
    assert_eq!(report.diagnostics[0].docs, "docs/diagnostics.md#sfr-e0052");
}

#[test]
fn run_traits_example_dispatches_through_bounds() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/traits.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "square with area 9\nrect with area 10\ntile with area 4\n10\nsquare with area 9\n14\n"
    );
}

#[test]
fn trait_error_examples_report_their_ids_as_json() {
    for (file, id) in [
        ("examples/errors/missing-trait-method.sfr", "SFR-E0054"),
        ("examples/errors/unsatisfied-bound.sfr", "SFR-E0057"),
    ] {
        let output = sarfar()
            .arg("check")
            .arg(workspace().join(file))
            .args(["--output", "json"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{file}");
        let report: Report = serde_json::from_slice(&output.stdout).unwrap();
        assert!(!report.ok, "{file}");
        assert_eq!(report.diagnostics.len(), 1, "{file}");
        assert_eq!(report.diagnostics[0].id, id, "{file}");
        assert_eq!(
            report.diagnostics[0].docs,
            format!("docs/diagnostics.md#{}", id.to_lowercase())
        );
    }
}

#[test]
fn run_grid_example_writes_elements_in_place() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/grid.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[[1, 2], [4]]\n[[10, 20], [40]]\n[\"a!\", \"b!\"]\n"
    );
}

#[test]
fn run_returns_example_reads_and_passes_on_returned_borrows() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/returns.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "ada\nlinus\n[0, 0, 2]\n"
    );
}

#[test]
fn run_locals_example_keeps_loans_for_a_block() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/locals.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "31\n[[0, 2], [31, 4]]\nlead: ada\nlinus\n"
    );
}

#[test]
fn run_matrix_example_uses_len_and_nested_assignment() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/matrix.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "3\n[[1, 2, 3], [4, 50, 6], [7, 8, 90]]\n141\n5\n"
    );
}

#[test]
fn run_stack_example_uses_the_standard_library() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/stack.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "3\n[1, 2]\n[\"to\", \"be\", \"or\", \"not\"]\n[\"or\", \"not\"]\nSAR\n6\n"
    );
}

#[test]
fn run_search_example_uses_while_break_and_continue() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/search.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "4\n-1\n25\n");
}

#[test]
fn run_passes_arguments_reads_stdin_and_needs_permission_for_files() {
    use std::io::Write;
    let dir = temp_dir("io");
    let data = dir.join("data.txt");
    fs::write(&data, "from file").unwrap();
    let prog = dir.join("io.sfr");
    fs::write(
        &prog,
        format!(
            "main {{\n    echo(args())\n    echo(read_line())\n    echo(read_file(\"{}\").is_ok())\n}}\n",
            data.display()
        ),
    )
    .unwrap();
    let run = |extra: &[&str]| {
        let mut child = sarfar()
            .arg("run")
            .args(extra)
            .arg(&prog)
            .args(["--", "a", "b c"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(b"typed\n").unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(
        run(&[]),
        "[\"a\", \"b c\"]\nOption.Some(value: \"typed\")\nfalse\n"
    );
    let allow = format!("--allow-read={}", dir.display());
    assert_eq!(
        run(&[&allow]),
        "[\"a\", \"b c\"]\nOption.Some(value: \"typed\")\ntrue\n"
    );
    assert!(run(&["--allow-read"]).ends_with("true\n"));
}
