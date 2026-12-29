//! CLI tests. Every command listed as working or explicitly stubbed is covered.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sarfarc::Report;

#[path = "../../sarfarc/tests/support/canary.rs"]
mod canary;

fn sarfar() -> Command {
    Command::new(env!("CARGO_BIN_EXE_sarfar"))
}

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `path` inside a SARFAR string literal: a Windows path's `\` escaped.
fn lit(path: &Path) -> String {
    path.display().to_string().replace('\\', "\\\\")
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
        "sarfar 0.91.0"
    );
    let help = sarfar().arg("--help").output().unwrap();
    assert!(help.status.success());
    let text = String::from_utf8_lossy(&help.stdout);
    assert!(text.contains("run [<file>]"));
    assert!(text.contains("not implemented"));
    let missing = sarfar().output().unwrap();
    assert_eq!(missing.status.code(), Some(2));
}

#[test]
fn build_is_an_honest_stub() {
    let output = sarfar().arg("build").output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("not implemented yet in v0.91"), "{stderr}");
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
            lit(&path)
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
fn run_dates_example_with_strings_as_plain_values() {
    // v0.68: the example passes and reads strings out of borrowed structs
    // and arrays, which needed `clone` before. Since v0.73 it uses the
    // `date` type, a copied value too, instead of a day number worked out
    // from split strings, and prints the same lines.
    let source = std::fs::read_to_string(workspace().join("examples").join("dates.sfr")).unwrap();
    assert!(source.contains("days_between(due, paid_on)"), "{source}");
    assert!(source.contains("MonthEnd.Clamp"), "{source}");
    assert!(!source.contains("split("), "{source}");
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples").join("dates.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "invoice 1: 30 days late\ninvoice 2: 2 days late\nfirst due 2026-01-31, paid 2026-03-02, in EUR\n"
    );
    // The array that holds the strings still moves (v0.68 changes strings
    // only): the error example moves a `[string]`.
    let output = sarfar()
        .arg("check")
        .arg(
            workspace()
                .join("examples")
                .join("errors")
                .join("use-after-move.sfr"),
        )
        .args(["--output", "json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.diagnostics[0].id, "SFR-E0028");
    assert_eq!(
        report.diagnostics[0].expected_type.as_deref(),
        Some("[string]")
    );
}

#[test]
fn the_date_minus_date_example_names_days_between() {
    // v0.73: `paid - due` on two dates is SFR-E0104, before the run, and
    // the fix is the call with the operands as written.
    let example = workspace()
        .join("examples")
        .join("errors")
        .join("date-minus-date.sfr");
    for command in ["check", "run"] {
        let output = sarfar()
            .args([command, "--output", "json"])
            .arg(&example)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{command}");
        let report: Report = serde_json::from_slice(&output.stdout).unwrap();
        assert!(!report.ok);
        assert_eq!(report.stdout, "");
        assert_eq!(report.diagnostics.len(), 1);
        let d = &report.diagnostics[0];
        assert_eq!(d.id, "SFR-E0104");
        assert_eq!(d.category, sarfarc::Category::Type);
        assert_eq!((d.span.start.line, d.span.start.column), (6, 10));
        assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0104");
        assert!(d
            .suggested_fix
            .as_deref()
            .is_some_and(|f| f.contains("`days_between(due, paid)`")));
    }
    let human = sarfar().arg("check").arg(&example).output().unwrap();
    assert_eq!(human.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&human.stderr);
    assert!(stderr.contains("error[SFR-E0104]"), "{stderr}");
    assert!(
        stderr.contains("suggested fix: Write `days_between(due, paid)`"),
        "{stderr}"
    );
    // A day the calendar does not have, computed at run time, stops the
    // program with SFR-E0103 after the output before it.
    let dir = std::env::temp_dir().join(format!("sarfar-dates-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("feb.sfr");
    std::fs::write(
        &file,
        "main {\n    y := 2026\n    echo(\"before\")\n    echo(date(y, 2, 29))\n}\n",
    )
    .unwrap();
    let output = sarfar()
        .args(["run", "--output", "json"])
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.stdout, "before\n");
    assert_eq!(report.diagnostics[0].id, "SFR-E0103");
    assert_eq!(report.diagnostics[0].category, sarfarc::Category::Runtime);
    let _ = std::fs::remove_dir_all(&dir);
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

const PAIR: &str = "\
test \"fast add\" {
    assert_eq(1 + 1, 2)
}

test \"slow sum\" {
    mut total := 0
    for i in 0..100 {
        total = total + i
    }
    assert_eq(total, 4950)
}
";

#[test]
fn test_runs_every_test_file_in_a_directory() {
    let dir = temp_dir("test-dir");
    fs::write(
        dir.join("a.sfr"),
        "test \"a passes\" {\n    assert(true)\n}\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(
        dir.join("sub/b.sfr"),
        "test \"b passes\" {\n    assert(true)\n}\n\ntest \"b fails\" {\n    echo(\"out\")\n    assert_eq(1, 2)\n}\n",
    )
    .unwrap();
    fs::write(dir.join("c.sfr"), "main {\n    echo(1)\n}\n").unwrap();
    fs::write(dir.join("d.sfr"), "test \"d\" {\n    x: int := \"no\"\n}\n").unwrap();
    let output = sarfar().arg("test").arg(&dir).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let a = dir.join("a.sfr").display().to_string();
    // Printed with the platform's separator (v0.55): `sub\b.sfr` on Windows.
    let b = dir.join("sub").join("b.sfr").display().to_string();
    let d = dir.join("d.sfr").display().to_string();
    assert!(
        stdout.starts_with("running 3 tests in 3 files\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("\n{a}\ntest a passes ... ok\n")),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!(
            "\n{b}\ntest b passes ... ok\ntest b fails ... FAILED\n"
        )),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("\n{d}\ndoes not check\n")),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("---- {b}: b fails ----\nout\nerror[SFR-E0059]")),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("---- {d} ----\nerror[SFR-E0008]")),
        "{stdout}"
    );
    assert!(!stdout.contains("c.sfr"), "{stdout}");
    assert!(
        stdout.ends_with(
            "test result: FAILED. 2 passed; 1 failed; 0 filtered out; 1 file did not check\n"
        ),
        "{stdout}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn test_reports_a_directory_as_json() {
    let dir = temp_dir("test-dir-json");
    fs::write(dir.join("one.sfr"), PAIR).unwrap();
    let output = sarfar()
        .arg("test")
        .arg(&dir)
        .args(["--output", "json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let suite: sarfarc::SuiteReport = serde_json::from_slice(&output.stdout).unwrap();
    assert!(suite.ok);
    assert_eq!(suite.passed, 2);
    assert_eq!(suite.files.len(), 1);
    assert_eq!(
        suite.files[0].file,
        dir.join("one.sfr").display().to_string()
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn test_list_prints_names_without_running() {
    let dir = temp_dir("test-list");
    let file = dir.join("pair.sfr");
    fs::write(&file, PAIR).unwrap();
    let output = sarfar()
        .arg("test")
        .arg(&file)
        .arg("--list")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "fast add\nslow sum\n"
    );
    let output = sarfar()
        .arg("test")
        .arg(&dir)
        .args(["--list", "--skip", "slow"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{}: fast add\n", file.display())
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn test_skip_leaves_tests_out_and_counts_them() {
    let dir = temp_dir("test-skip");
    let file = dir.join("pair.sfr");
    fs::write(&file, PAIR).unwrap();
    let output = sarfar()
        .arg("test")
        .arg(&file)
        .args(["--skip", "slow"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "running 1 test\ntest fast add ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 filtered out; 1 skipped\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn test_timeout_steps_fails_an_endless_test() {
    let dir = temp_dir("test-steps");
    let file = dir.join("spin.sfr");
    fs::write(
        &file,
        "test \"spins\" {\n    while true {\n        echo(1)\n    }\n}\n\ntest \"ok\" {\n    assert(true)\n}\n",
    )
    .unwrap();
    let output = sarfar()
        .arg("test")
        .arg(&file)
        .args(["--timeout-steps", "1000"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("test spins ... FAILED\ntest ok ... ok\n"),
        "{stdout}"
    );
    assert!(stdout.contains("error[SFR-E0064]"), "{stdout}");
    let output = sarfar()
        .arg("test")
        .arg(&file)
        .arg("--timeout-steps=1000")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    for bad in ["0", "many", "-5", "1.5", "99999999999999999999999"] {
        let output = sarfar()
            .arg("test")
            .arg(&file)
            .args(["--timeout-steps", bad])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{bad}");
    }
    let _ = fs::remove_dir_all(dir);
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
fn run_or_range_and_at_patterns_example() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/patterns2.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "ok\nclient error 404\nserver error 503\nstatus 302\nmoved for good to /new\nmoved for now to /tmp\nno reply\n\
-1: not born yet\n7: child\n15: teen\n40: a round 40\n41: adult\n80: senior\n\
fix now: crash on start\nfix soon (severity 4): typo\nbacklog: color\nreply: export?\nlong note: love the new look\ndelete\n\
true\nfalse\nretry after Reply.Status(code: 502)\n"
    );
    let fmt = sarfar()
        .arg("fmt")
        .arg("--check")
        .arg(workspace().join("examples/patterns2.sfr"))
        .output()
        .unwrap();
    assert!(
        fmt.status.success(),
        "examples/patterns2.sfr is not formatted"
    );
}

#[test]
fn run_closure_inference_example() {
    let path = workspace().join("examples/closure_inference.sfr");
    let output = sarfar().arg("run").arg(&path).output().unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[1, 3, 2]\n195\nada: large\ncy: none\nbo: small\n[108, 68, 36]\n#1 ada\n300\nbo is at 2\n24\nResult.Err(error: \"over 100\")\n"
    );
    // The formatter keeps the closures as written, without inferred types.
    let fmt = sarfar()
        .args(["fmt", "--check"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        fmt.status.success(),
        "stdout={}",
        String::from_utf8_lossy(&fmt.stdout)
    );
}

#[test]
fn run_method_values_example() {
    let path = workspace().join("examples/method_values.sfr");
    let output = sarfar().arg("run").arg(&path).output().unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Point(x: 0, y: 0)\n[25, 1, 0]\n2\n[\"(0, 0)\", \"(1, 0)\", \"(3, 4)\"]\n25\n(7, 8)\n[\"bo\", \"ada\"]\n7\none\ntrue\n[\"#1\", \"#2\", \"#3\"]\n"
    );
    // The formatter keeps `Point.norm` and `int.label` as written.
    let fmt = sarfar()
        .args(["fmt", "--check"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        fmt.status.success(),
        "stdout={}",
        String::from_utf8_lossy(&fmt.stdout)
    );
}

#[test]
fn run_shapes_dyn_example() {
    // v0.56: one array of `dyn Shape` holds circles, squares, and a group.
    let path = workspace().join("examples/shapes_dyn.sfr");
    let output = sarfar().arg("run").arg(&path).output().unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "- circle with area 3.14\n- a 2.0 by 2.0 square\n- group pair of 2 with area 1.79\n3 shapes\ntotal area: 8.93\nlargest: square\none circle: circle with area 12.57\nSquare(side: 2.0)\n"
    );
    // The formatter keeps `dyn Shape` as written.
    let fmt = sarfar()
        .args(["fmt", "--check"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        fmt.status.success(),
        "stdout={}",
        String::from_utf8_lossy(&fmt.stdout)
    );
}

#[test]
fn an_array_of_two_shapes_without_a_type_suggests_a_dyn() {
    let path = workspace().join("examples/errors/mixed-shapes.sfr");
    let output = sarfar()
        .arg("check")
        .arg(&path)
        .args(["--output", "json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.diagnostics.len(), 1);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0008");
    assert_eq!((d.span.start.line, d.span.start.column), (29, 26));
    assert_eq!(d.expected_type.as_deref(), Some("Circle"));
    assert_eq!(d.actual_type.as_deref(), Some("Square"));
    let fix = d.suggested_fix.as_deref().unwrap();
    assert!(fix.contains("`xs: [dyn Shape] := [...]`"), "{fix}");
    let human = sarfar().arg("check").arg(&path).output().unwrap();
    assert_eq!(human.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&human.stderr);
    assert!(stderr.contains("error[SFR-E0008]"), "{stderr}");
    assert!(stderr.contains("[dyn Shape]"), "{stderr}");
}

#[test]
fn an_associated_function_taken_from_a_value_reports_sfr_e0073() {
    // Before v0.65 this example took a method, `p.norm`, which is a bound
    // method now; an associated function still has nothing to bind.
    let path = workspace()
        .join("examples")
        .join("errors")
        .join("method-from-value.sfr");
    let output = sarfar()
        .arg("check")
        .arg(&path)
        .args(["--output", "json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.diagnostics.len(), 1);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0073");
    assert_eq!(d.category, sarfarc::Category::Type);
    assert_eq!((d.span.start.line, d.span.start.column), (17, 15));
    assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0073");
    assert_eq!(d.actual_type.as_deref(), Some("fn() -> Point"));
    let fix = d.suggested_fix.as_deref().unwrap();
    assert!(fix.contains("`Point.origin`"), "{fix}");
    // The human report says the same.
    let human = sarfar().arg("check").arg(&path).output().unwrap();
    assert_eq!(human.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&human.stderr);
    assert!(stderr.contains("error[SFR-E0073]"), "{stderr}");
    assert!(stderr.contains("Point.origin"), "{stderr}");
}

#[test]
fn a_bound_method_of_a_call_reports_sfr_e0091() {
    let path = workspace()
        .join("examples")
        .join("errors")
        .join("bound-receiver.sfr");
    let output = sarfar()
        .arg("check")
        .arg(&path)
        .args(["--output", "json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.diagnostics.len(), 1);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0091");
    assert_eq!(d.category, sarfarc::Category::Type);
    assert_eq!((d.span.start.line, d.span.start.column), (20, 16));
    assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0091");
    let fix = d.suggested_fix.as_deref().unwrap();
    assert!(fix.contains("`r := Point.origin()`"), "{fix}");
    assert!(fix.contains("`r.norm`"), "{fix}");
    // `run` stops before the program starts, with the same diagnostic.
    let run = sarfar().arg("run").arg(&path).output().unwrap();
    assert_eq!(run.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("error[SFR-E0091]"), "{stderr}");
}

#[test]
fn run_bound_methods_example() {
    let path = workspace().join("examples").join("bound_methods.sfr");
    let output = sarfar().arg("run").arg(&path).output().unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[7, 1, 5]\nPoint(x: 1, y: 1)\n2\n18\n[3, 7, 12]\n12\n(7, 8)\n[Shape.Circle(r: 1), Shape.Circle(r: 2)]\n6\n[Option.Some(value: 3), Option.Some(value: 4), Option.Some(value: 5)]\n"
    );
    // The formatter keeps bound methods and variant values as written.
    let fmt = sarfar()
        .args(["fmt", "--check"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        fmt.status.success(),
        "stdout={}",
        String::from_utf8_lossy(&fmt.stdout)
    );
}

#[test]
fn run_range_values_example() {
    let path = workspace().join("examples/range_values.sfr");
    let output = sarfar().arg("run").arg(&path).output().unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "0..24\n24\nearly: 6..14, 8 hours, rounds at [6, 9, 12]\nlate: 14..=22, 9 hours, rounds at [14, 17, 20]\n[8, 9]\n15:00 is in the late shift\nstep(10..=0, -2)\nfrom 10 to 0 by -2\n10 8 6 4 2 0\n[0, 6, 12, 18]\ntrue\n"
    );
    // The formatter keeps ranges and steps as written.
    let fmt = sarfar()
        .args(["fmt", "--check"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        fmt.status.success(),
        "stdout={}",
        String::from_utf8_lossy(&fmt.stdout)
    );
}

#[test]
fn run_counting_example() {
    // v0.62: closures passed straight to a call change locals around them.
    let path = workspace().join("examples").join("counting.sfr");
    let output = sarfar().arg("run").arg(&path).output().unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\"fig\": 2, \"pear\": 3, \"plum\": 1}\n6 words, 22 letters, 4 long\n[\"fig\", \"fig\", \"pear\", \"pear\", \"pear\", \"plum\"]\n10 comparisons\n2 even, total 15, visited [5, 4, 3, 2, 1]\n"
    );
    // The formatter keeps the closures as written.
    let fmt = sarfar()
        .args(["fmt", "--check"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        fmt.status.success(),
        "stdout={}",
        String::from_utf8_lossy(&fmt.stdout)
    );
}

#[test]
fn a_kept_changing_closure_reports_sfr_e0088() {
    let path = workspace()
        .join("examples")
        .join("errors")
        .join("kept-changing-closure.sfr");
    let output = sarfar()
        .arg("check")
        .arg(&path)
        .args(["--output", "json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.diagnostics.len(), 1);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0088");
    assert_eq!(d.category, sarfarc::Category::Ownership);
    assert_eq!((d.span.start.line, d.span.start.column), (8, 12));
    assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0088");
    let fix = d.suggested_fix.as_deref().unwrap();
    assert!(fix.contains("`for` loop"), "{fix}");
    assert!(fix.contains("&mut total"), "{fix}");
    // `run` stops before the program starts, with the same diagnostic.
    let run = sarfar().arg("run").arg(&path).output().unwrap();
    assert_eq!(run.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("error[SFR-E0088]"), "{stderr}");
}

#[test]
fn a_step_of_zero_reports_sfr_e0082() {
    let path = workspace().join("examples/errors/zero-step.sfr");
    let output = sarfar()
        .arg("check")
        .arg(&path)
        .args(["--output", "json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.diagnostics.len(), 1);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0082");
    assert_eq!(d.category, sarfarc::Category::Type);
    assert_eq!((d.span.start.line, d.span.start.column), (5, 26));
    assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0082");
    let fix = d.suggested_fix.as_deref().unwrap();
    assert!(fix.contains("step(10..=0, -1)"), "{fix}");
    // `run` stops before the program starts, with the same diagnostic.
    let run = sarfar().arg("run").arg(&path).output().unwrap();
    assert_eq!(run.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("error[SFR-E0082]"), "{stderr}");
}

#[test]
fn run_formatting_example() {
    let path = workspace().join("examples").join("formatting.sfr");
    let output = sarfar().arg("run").arg(&path).output().unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "\
================= Invoice beef ==================
item              qty       price           total
-------------------------------------------------
Laptop             12    1,299.99   USD 15,599.88
Monitor            30      249.50    USD 7,485.00
Cable           1,500        4.25    USD 6,375.00
-------------------------------------------------
subtotal                            USD 29,459.88
tax 8.25%                            USD 2,430.44
total                               USD 31,890.32
per unit                  19.1050
"
    );
    // The formatter keeps the calls inside interpolation as written.
    let fmt = sarfar()
        .args(["fmt", "--check"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        fmt.status.success(),
        "stdout={}",
        String::from_utf8_lossy(&fmt.stdout)
    );
}

#[test]
fn a_literal_number_of_places_out_of_range_reports_sfr_e0087() {
    let path = workspace()
        .join("examples")
        .join("errors")
        .join("bad-places.sfr");
    let output = sarfar()
        .arg("check")
        .arg(&path)
        .args(["--output", "json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.diagnostics.len(), 1);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0087");
    assert_eq!(d.category, sarfarc::Category::Type);
    assert_eq!((d.span.start.line, d.span.start.column), (5, 28));
    assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0087");
    assert_eq!(d.expected_type.as_deref(), Some("places from 0 to 17"));
    assert_eq!(d.actual_type.as_deref(), Some("20"));
    let fix = d.suggested_fix.as_deref().unwrap();
    assert!(fix.contains("from 0 to 17"), "{fix}");
    // `run` stops before the program starts, with the same diagnostic.
    let run = sarfar().arg("run").arg(&path).output().unwrap();
    assert_eq!(run.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("error[SFR-E0087]"), "{stderr}");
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
fn run_single_imports_example_with_a_re_export() {
    let dir = workspace().join("examples").join("single_imports");
    let output = sarfar()
        .arg("run")
        .arg(dir.join("main.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Shape.Round(c: Circle(r: 1.0)): 3.14\nShape.Square(side: 1.5): 2.25\nShape.Empty: 0.0\n12.56\n9.0\nthrough the kit: 0.78\n"
    );
    for file in ["main.sfr", "kit.sfr", "shapes.sfr"] {
        let fmt = sarfar()
            .args(["fmt", "--check"])
            .arg(dir.join(file))
            .output()
            .unwrap();
        assert!(
            fmt.status.success(),
            "{file}: stdout={}",
            String::from_utf8_lossy(&fmt.stdout)
        );
    }
    // A copy that imports `round`, which is not `pub`: SFR-E0077 at the
    // name in the list; and one whose list clashes with an item: SFR-E0085.
    let copy = temp_dir("single-imports");
    for file in ["kit.sfr", "shapes.sfr"] {
        fs::copy(dir.join(file), copy.join(file)).unwrap();
    }
    let main = fs::read_to_string(dir.join("main.sfr")).unwrap();
    for (from, to, id, column) in [
        (
            "(Shape, Area, area)",
            "(Shape, Area, area, two_places)",
            "SFR-E0077",
            41,
        ),
        (
            "(Shape, Area, area)",
            "(Shape, Area, area, Circle as Square)",
            "SFR-E0085",
            51,
        ),
    ] {
        fs::write(copy.join("main.sfr"), main.replace(from, to)).unwrap();
        let output = sarfar()
            .args(["check", "--output", "json"])
            .arg(copy.join("main.sfr"))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let report: Report = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report.diagnostics.len(), 1, "{:?}", report.diagnostics);
        let d = &report.diagnostics[0];
        assert_eq!(d.id, id);
        assert_eq!(d.category, sarfarc::Category::Name);
        assert!(d.file.ends_with("main.sfr"), "{}", d.file);
        assert_eq!((d.span.start.line, d.span.start.column), (6, column));
    }
    let _ = fs::remove_dir_all(copy);
}

#[test]
fn run_namespaces_example_with_two_libraries_that_both_declare_area() {
    let dir = workspace().join("examples/namespaces");
    let output = sarfar()
        .arg("run")
        .arg(dir.join("main.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Shape.Round(c: Circle(r: 2.0)): 12.56\nShape.Square(side: 1.5): 2.25\nShape.Empty: 0.0\ntotal: 14.81\npi is about 3.14\ngarden: 12 m x 8 m = 96 m2\nhouse: 102 m2\n"
    );
    for file in ["main.sfr", "land.sfr", "geo/shapes.sfr"] {
        let fmt = sarfar()
            .args(["fmt", "--check"])
            .arg(dir.join(file))
            .output()
            .unwrap();
        assert!(
            fmt.status.success(),
            "{file}: stdout={}",
            String::from_utf8_lossy(&fmt.stdout)
        );
    }
    // A copy that uses `shapes.round`, which is not `pub`: SFR-E0077, in
    // the main file, at `round`.
    let copy = temp_dir("namespaces");
    fs::create_dir_all(copy.join("geo")).unwrap();
    for file in ["land.sfr", "geo/shapes.sfr"] {
        fs::copy(dir.join(file), copy.join(file)).unwrap();
    }
    let main = fs::read_to_string(dir.join("main.sfr")).unwrap().replace(
        "    // echo(shapes.round2(1.0)) would be SFR-E0077: `round2` is not `pub`.",
        "    echo(shapes.round2(1.0))",
    );
    fs::write(copy.join("main.sfr"), &main).unwrap();
    let output = sarfar()
        .args(["check", "--output", "json"])
        .arg(copy.join("main.sfr"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.diagnostics.len(), 1, "{:?}", report.diagnostics);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0077");
    assert_eq!(d.category, sarfarc::Category::Name);
    assert!(d.file.ends_with("main.sfr"), "{}", d.file);
    let line = main
        .lines()
        .position(|l| l.contains("shapes.round"))
        .unwrap() as u32
        + 1;
    assert_eq!((d.span.start.line, d.span.start.column), (line, 17));
    assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0077");
    let _ = fs::remove_dir_all(copy);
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
fn run_struct_patterns_example() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples").join("struct_patterns.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "the origin\non the y axis at 4\non the x axis at 3\nat (1, 2)\nfarthest squared: 16\n1. rush: tea\n2. rush, bulk: cups\n3. 3 x pots\n3 pots\n21 C\nhurry: tea\nhurry: cups\n"
    );
}

#[test]
fn run_return_paths_example() {
    // v0.69: before, `sarfar check` refused this file with SFR-E0030 and
    // SFR-E0028 for values returned inside an `if` or a loop.
    let file = workspace().join("examples").join("return_paths.sfr");
    let check = sarfar().arg("check").arg(&file).output().unwrap();
    assert!(
        check.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&check.stderr)
    );
    let output = sarfar().arg("run").arg(&file).output().unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "posted [1250, 300], total 1550\nposted [5, 7], total 12\n200\n-1\n[1, 2]\n[1, 2]\n"
    );
}

#[test]
fn run_friction_example() {
    // v0.72: before, `sarfar check` refused this file six ways: SFR-E0005
    // (a function without `->`), SFR-E0008 (a place where `&T` is wanted),
    // SFR-E0017 (a final `return`), SFR-E0032 (`len(&key)`), SFR-E0034
    // (`for p in payments` over a borrow), SFR-E0035 (an argument reading
    // the map `insert` changes), and SFR-E0040 (`codes.push(...)`).
    let file = workspace().join("examples").join("friction.sfr");
    let check = sarfar().arg("check").arg(&file).output().unwrap();
    assert!(
        check.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&check.stderr)
    );
    let output = sarfar().arg("run").arg(&file).output().unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[EUR 12.08, EUR 2.93]\n{\"ada\": EUR 1200.00, \"bob\": EUR 100.00}\n4\nADA large\nBOB small\nADA small\nBOB small\n4\n11\n"
    );
    // The formatter keeps every shape as it is written.
    let fmt = sarfar()
        .arg("fmt")
        .arg("--check")
        .arg(&file)
        .output()
        .unwrap();
    assert!(fmt.status.success());
}

#[test]
fn run_helpers_example() {
    // v0.81: a helper that borrows the list it reads, `Some(d)`, a
    // `&mut` borrow passed on to `push` and `sort`, and an `Option` of a
    // copied type read through a borrow.
    let file = workspace().join("examples").join("helpers.sfr");
    let output = sarfar().arg("run").arg(&file).output().unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[EUR 18.75, EUR 31.25, EUR 50.00]\n[EUR 1.87, EUR 3.12, EUR 5.00]\nR-2: EUR 50.00 open\nR-1: EUR 20.00 open\nR-3: EUR 5.00 open\n[\"R-1\", \"R-2\"]\nEUR 10.00\n"
    );
    let fmt = sarfar()
        .arg("fmt")
        .arg("--check")
        .arg(&file)
        .output()
        .unwrap();
    assert!(fmt.status.success());
}

#[test]
fn check_names_the_declaration_that_lends_a_list() {
    let file = workspace()
        .join("examples")
        .join("errors")
        .join("moved-into-a-helper.sfr");
    let output = sarfar()
        .arg("check")
        .arg(&file)
        .args(["--output", "json"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let diagnostics = report["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["id"], "SFR-E0028");
    let fix = "`spread` only reads `weights`, so let it be borrowed: on line 1 write `spread(total: money[EUR], weights: &[decimal]) -> [money[EUR]]`. The calls stay as they are: each lends `weights`.";
    assert_eq!(diagnostics[0]["suggested_fix"], fix);
    let human = sarfar().arg("check").arg(&file).output().unwrap();
    let text = String::from_utf8_lossy(&human.stdout).to_string()
        + &String::from_utf8_lossy(&human.stderr);
    assert!(text.contains(fix), "{text}");
}

#[test]
fn check_json_reports_the_value_of_a_function_that_returns_nothing() {
    // v0.72: SFR-E0101 and SFR-E0102, in both views of one diagnostic.
    let dir = temp_dir("nothing");
    let file = dir.join("log.sfr");
    fs::write(
        &file,
        "log(n: int) {\n    echo(n)\n    return n\n}\n\nmain {\n    x := log(1)\n    echo(x)\n}\n",
    )
    .unwrap();
    let output = sarfar()
        .args(["check", "--output", "json"])
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let diags = report["diagnostics"].as_array().unwrap();
    let ids: Vec<&str> = diags.iter().map(|d| d["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["SFR-E0102", "SFR-E0101"]);
    assert_eq!(diags[0]["span"]["start"]["line"], 3);
    assert_eq!(diags[1]["span"]["start"]["line"], 7);
    assert_eq!(diags[1]["category"], "type");
    assert_eq!(diags[1]["actual_type"], "nothing");
    for d in diags {
        assert!(
            d["suggested_fix"]
                .as_str()
                .unwrap()
                .contains("`log(n: int) -> int { ... }`"),
            "{d}"
        );
    }
    let human = sarfar().arg("check").arg(&file).output().unwrap();
    let text = String::from_utf8_lossy(&human.stderr);
    assert!(text.contains("error[SFR-E0101]: `log` returns nothing, so this call has no value"));
    assert!(text.contains("docs/diagnostics.md#sfr-e0102"));
    let run = sarfar().arg("run").arg(&file).output().unwrap();
    assert_eq!(run.status.code(), Some(1));
    assert!(run.stdout.is_empty());
}

#[test]
fn check_json_reports_a_refutable_struct_pattern() {
    let dir = temp_dir("refutable");
    let file = dir.join("origin.sfr");
    fs::write(
        &file,
        "struct Point {\n    x: int,\n    y: int\n}\n\nmain {\n    Point(x: 0, y) := Point(x: 0, y: 1)\n    echo(y)\n}\n",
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
    assert_eq!(d.id, "SFR-E0092");
    assert_eq!(d.actual_type.as_deref(), Some("0"));
    assert_eq!((d.span.start.line, d.span.start.column), (7, 14));
    assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0092");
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
fn test_skip_repeats_and_applies_after_the_filter() {
    let dir = temp_dir("test-skip-more");
    let file = dir.join("three.sfr");
    fs::write(
        &file,
        "test \"fast add\" {\n    assert(true)\n}\n\ntest \"fast compare\" {\n    assert(true)\n}\n\ntest \"slow sum\" {\n    assert(true)\n}\n",
    )
    .unwrap();
    let output = sarfar()
        .arg("test")
        .arg(&file)
        .args(["--skip=compare", "--skip", "nothing", "--filter", "fast"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "running 1 test\ntest fast add ... ok\n\ntest result: ok. 1 passed; 0 failed; 1 filtered out; 1 skipped\n"
    );
    // A test the filter already left out is not counted as skipped too.
    let output = sarfar()
        .arg("test")
        .arg(&dir)
        .args(["--filter", "fast", "--skip", "s"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&output.stdout)
            .ends_with("test result: ok. 0 passed; 0 failed; 1 filtered out; 2 skipped\n"),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn test_list_prints_json_for_a_file_and_a_directory() {
    let dir = temp_dir("test-list-json");
    let file = dir.join("pair.sfr");
    fs::write(&file, PAIR).unwrap();
    // Listing does not type-check, so this file's test is listed too.
    let typed_wrong = dir.join("sub").join("wrong.sfr");
    fs::create_dir_all(typed_wrong.parent().unwrap()).unwrap();
    fs::write(
        &typed_wrong,
        "test \"typed wrong\" {\n    x: int := \"no\"\n}\n",
    )
    .unwrap();
    let output = sarfar()
        .arg("test")
        .arg(&file)
        .args(["--list", "--output", "json", "--filter", "add"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        json,
        serde_json::json!({ "tests": ["fast add"], "diagnostics": [] })
    );
    let output = sarfar()
        .arg("test")
        .arg(&dir)
        .args(["--list", "--output=json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        json,
        serde_json::json!({ "files": [
            { "file": file.display().to_string(), "tests": ["fast add", "slow sum"], "diagnostics": [] },
            { "file": typed_wrong.display().to_string(), "tests": ["typed wrong"], "diagnostics": [] },
        ] })
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn test_list_needs_each_file_to_parse() {
    let dir = temp_dir("test-list-broken");
    let good = dir.join("a.sfr");
    let broken = dir.join("b.sfr");
    fs::write(&good, "test \"good\" {\n    assert(true)\n}\n").unwrap();
    fs::write(&broken, "test \"open\" {\n    echo(\n").unwrap();
    // One file: its parse error, exit 1.
    let output = sarfar()
        .arg("test")
        .arg(&broken)
        .arg("--list")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("error[SFR-E0005]"));
    // A directory: the files that parse are still listed.
    let output = sarfar()
        .arg("test")
        .arg(&dir)
        .arg("--list")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{}: good\n", good.display())
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("error[SFR-E0005]"));
    let output = sarfar()
        .arg("test")
        .arg(&dir)
        .args(["--list", "--output", "json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["files"][0]["tests"], serde_json::json!(["good"]));
    assert_eq!(json["files"][1]["tests"], serde_json::json!([]));
    assert_eq!(json["files"][1]["diagnostics"][0]["id"], "SFR-E0005");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn test_list_and_run_a_directory_with_tuple_patterns_and_sets() {
    let dir = temp_dir("test-list-patterns");
    let crossing = dir.join("crossing.sfr");
    let tags = dir.join("sub").join("tags.sfr");
    fs::create_dir_all(tags.parent().unwrap()).unwrap();
    fs::write(
        &crossing,
        "crossing(green: bool, walkers: bool) -> string {\n    return match (green, walkers) {\n        (true, false) { \"go\" }\n        (true, true) { \"wait\" }\n        (false, _) { \"stop\" }\n    }\n}\n\ntest \"tuple arms\" {\n    assert_eq(crossing(true, false), \"go\")\n}\n",
    )
    .unwrap();
    fs::write(
        &tags,
        "test \"sets in patterns\" {\n    for (name, tags) in [(\"a\", {1, 2}), (\"b\", {3})] {\n        assert(tags.len() > 0)\n    }\n    (s, _) := ({\"x\"}, 1)\n    assert(s.has(\"x\"))\n}\n",
    )
    .unwrap();
    let output = sarfar()
        .arg("test")
        .arg(&dir)
        .arg("--list")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!(
            "{}: tuple arms\n{}: sets in patterns\n",
            crossing.display(),
            tags.display()
        )
    );
    assert!(output.stderr.is_empty());
    let output = sarfar()
        .arg("test")
        .arg(&dir)
        .args(["--list", "--output", "json", "--skip", "arms"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        json,
        serde_json::json!({ "files": [
            { "file": crossing.display().to_string(), "tests": [], "diagnostics": [] },
            { "file": tags.display().to_string(), "tests": ["sets in patterns"], "diagnostics": [] },
        ] })
    );
    let output = sarfar().arg("test").arg(&dir).output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&output.stdout)
            .ends_with("test result: ok. 2 passed; 0 failed; 0 filtered out\n"),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn test_directory_with_an_unreadable_file_exits_3() {
    let dir = temp_dir("test-dir-unreadable");
    fs::write(dir.join("a.sfr"), "test \"a\" {\n    assert(true)\n}\n").unwrap();
    fs::write(dir.join("b.sfr"), [0xff, 0xfe, 0x00]).unwrap();
    let output = sarfar().arg("test").arg(&dir).output().unwrap();
    assert_eq!(output.status.code(), Some(3));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("error[SFR-E0024]"), "{stdout}");
    assert!(
        stdout.contains(&format!(
            "{}\ncannot be read\n",
            dir.join("b.sfr").display()
        )),
        "{stdout}"
    );
    assert!(
        stdout.ends_with(
            "test result: FAILED. 1 passed; 0 failed; 0 filtered out; 1 file did not check\n"
        ),
        "{stdout}"
    );
    let _ = fs::remove_dir_all(dir);
}

/// An empty `repeat` turn is a few interpreter steps (entering and leaving
/// its block, then counting the turn), so 20,000,000 turns pass the default
/// limit of 50,000,000 steps for a test. The cheapest steps there are, so
/// this stays quick in a debug build.
const LONG_LOOP: &str = "\
main {
    repeat 20000000 {
    }
    echo(\"done\")
}

test \"repeats\" {
    repeat 20000000 {
    }
}
";

#[test]
fn test_has_a_default_step_limit_and_run_has_none() {
    let dir = temp_dir("test-default-steps");
    let file = dir.join("long.sfr");
    fs::write(&file, LONG_LOOP).unwrap();
    let output = sarfar().arg("test").arg(&file).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("error[SFR-E0064]: stopped after 50000000 interpreter steps"),
        "{stdout}"
    );
    // The same work under `sarfar run` is not limited.
    let output = sarfar().arg("run").arg(&file).output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "done\n");
    // And `run` has no option to set one.
    let output = sarfar()
        .arg("run")
        .arg(&file)
        .args(["--timeout-steps", "10"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn run_settings_example_with_defaults() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/settings.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "api:8080 (release, 3 retries, tags [])\napi:3000 (debug, 3 retries, tags [])\nworker:8080 (release, 10 retries, tags [\"batch\"])\napi:8080 (release, 1 retries, tags [])\n"
    );
}

#[test]
fn run_money_example() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/money.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "2 x pasta @ EUR 12.50 = EUR 25.00\n1 x salad @ EUR 8.90 = EUR 8.90\n3 x water @ EUR 3.20 = EUR 9.60\nsubtotal: EUR 43.50\ntax:      EUR 3.70\ntotal:    EUR 47.20\nguest 1: EUR 15.74\nguest 2: EUR 15.73\nguest 3: EUR 15.73\ntrue\n[EUR 20.23, EUR 13.49, EUR 13.48]\nUSD 17.07\n47.20\n"
    );
}

#[test]
fn mixing_currencies_reports_sfr_e0070_as_json_and_keeps_output() {
    let output = sarfar()
        .args(["run", "--output", "json"])
        .arg(workspace().join("examples/errors/mixed-currencies.sfr"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!report.ok);
    assert_eq!(report.stdout, "USD 10.00\n");
    assert_eq!(report.diagnostics.len(), 1);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0070");
    assert_eq!(d.category, sarfarc::Category::Runtime);
    assert_eq!((d.span.start.line, d.span.start.column), (6, 10));
    assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0070");
    let human = sarfar()
        .arg("run")
        .arg(workspace().join("examples/errors/mixed-currencies.sfr"))
        .output()
        .unwrap();
    assert_eq!(human.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&human.stdout), "USD 10.00\n");
    assert!(String::from_utf8_lossy(&human.stderr).contains("error[SFR-E0070]"));
}

#[test]
fn run_rounding_example() {
    // v0.70. Every figure was worked out apart from SARFAR: 249.95 * 0.19 =
    // 47.4905 and 33.50 * 0.07 = 2.345 (a tie: 2.35 half up, 2.34 half to
    // even); 333.29 * 2 / 100 = 6.6658; 1200 * 17 / 31 = 658.0645...;
    // 59.99 / 1.19 = 50.4117...; 33329 cents / 6 = 5554, 5 left over;
    // 100 * 249.95 / 283.45 = 88.1813... and 11.8186..., the cent left over
    // to the larger remainder; 49.84 / 283.45 = 17.5833... %; 333.29 *
    // 1.0842 = 361.353018, and back 361.35 / 1.0842 = 333.2872...; 250 /
    // 1.0842 = 230.5847...; 333.29 * 163.25 = 54409.5925; 37.5 * 12.345 =
    // 462.9375.
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples").join("rounding.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "desk: EUR 249.95 + EUR 47.49\nbooks: EUR 33.50 + EUR 2.35\nnet EUR 283.45, vat EUR 49.84, gross EUR 333.29\nEUR 2.34\nEUR 6.67\nEUR 658.06\nEUR 50.41\n[EUR 55.59, EUR 55.54, EUR 55.54, EUR 55.54, EUR 55.54, EUR 55.54]\n[EUR 55.54, EUR 55.54, EUR 55.54, EUR 55.54, EUR 55.54, EUR 55.59]\n[EUR 55.55, EUR 55.55, EUR 55.55, EUR 55.55, EUR 55.55, EUR 55.54]\n[EUR 88.18, EUR 11.82]\n17.58\nstill due: EUR 33.29\nUSD 361.35\nEUR 333.29\nEUR 230.58\nJPY 54409\nEUR 333.00\nEUR 462.94\n"
    );
}

#[test]
fn money_times_a_decimal_reports_sfr_e0097_and_does_not_run() {
    let example = workspace()
        .join("examples")
        .join("errors")
        .join("money-times-decimal.sfr");
    for command in ["check", "run"] {
        let output = sarfar()
            .args([command, "--output", "json"])
            .arg(&example)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{command}");
        let report: Report = serde_json::from_slice(&output.stdout).unwrap();
        assert!(!report.ok);
        assert_eq!(report.stdout, "");
        assert_eq!(report.diagnostics.len(), 1);
        let d = &report.diagnostics[0];
        assert_eq!(d.id, "SFR-E0097");
        assert_eq!(d.category, sarfarc::Category::Type);
        assert_eq!((d.span.start.line, d.span.start.column), (5, 10));
        assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0097");
        assert!(d
            .suggested_fix
            .as_deref()
            .is_some_and(|f| f.contains("`mul(net, 0.07d, Rounding.HalfUp)`")));
    }
    let human = sarfar().arg("check").arg(&example).output().unwrap();
    assert_eq!(human.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&human.stderr);
    assert!(stderr.contains("error[SFR-E0097]"), "{stderr}");
    assert!(
        stderr.contains("suggested fix: Write `mul(net, 0.07d, Rounding.HalfUp)`"),
        "{stderr}"
    );
}

#[test]
fn run_division_example() {
    // v0.71: 24301.50 * 4 / 1200 = 81.005 exactly, rounded once to USD
    // 81.01; 249.95 * 0.19 = 47.4905; 1/3 to 6 places; 4/1200 =
    // 0.003333...; 4984 / 283.45 = 17.5833...; 2.5 to the even 2; 2.345 to
    // the even 2.34.
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples").join("division.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "interest: USD 81.01\nvat rate: 0.19\nvat: EUR 47.49\na third: 0.333333\nmonthly rate: 0.00333333\npaid: 17.58%\n2\n2.34\n"
    );
}

#[test]
fn a_decimal_division_that_would_round_reports_sfr_e0099_and_does_not_run() {
    let example = workspace()
        .join("examples")
        .join("errors")
        .join("decimal-division.sfr");
    for command in ["check", "run"] {
        let output = sarfar()
            .args([command, "--output", "json"])
            .arg(&example)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{command}");
        let report: Report = serde_json::from_slice(&output.stdout).unwrap();
        assert!(!report.ok);
        assert_eq!(report.stdout, "");
        assert_eq!(report.diagnostics.len(), 1);
        let d = &report.diagnostics[0];
        assert_eq!(d.id, "SFR-E0099");
        assert_eq!(d.category, sarfarc::Category::Type);
        assert_eq!((d.span.start.line, d.span.start.column), (5, 16));
        assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0099");
        assert!(d
            .suggested_fix
            .as_deref()
            .is_some_and(|f| f.contains("`prorate(balance, rate, 1200d, Rounding.HalfUp)`")));
    }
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
    for args in [
        &["test", "x.sfr", "--skip"][..],
        &["test", "x.sfr", "--timeout-steps"],
        &["test", "x.sfr", "--timeout-steps="],
        &["test", "x.sfr", "--list=yes"],
    ] {
        let bad = sarfar().args(args).output().unwrap();
        assert_eq!(bad.status.code(), Some(2), "{args:?}");
    }
}

#[test]
fn test_rejects_a_repeated_filter_or_step_limit() {
    let dir = temp_dir("test-repeated-flags");
    let file = dir.join("pair.sfr");
    fs::write(&file, PAIR).unwrap();
    // Only one of the two would be used, so neither is: exit 2, nothing runs.
    for args in [
        &["--filter", "fast", "--filter", "slow"][..],
        &["--filter=fast", "--filter", "slow"],
        &["--timeout-steps", "10", "--timeout-steps=20"],
    ] {
        let output = sarfar().arg("test").arg(&file).args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("more than once"),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    // `--skip` adds up, and `--list` twice is still a listing.
    let output = sarfar()
        .arg("test")
        .arg(&file)
        .args(["--list", "--list", "--skip", "fast", "--skip", "nothing"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "slow sum\n");
    let _ = fs::remove_dir_all(dir);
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
    // v0.59: a package, with `main.sfr` still at its root.
    assert_eq!(
        String::from_utf8_lossy(&created.stdout),
        format!(
            "created {}\ncreated {}\n",
            Path::new("demo").join("main.sfr").display(),
            Path::new("demo").join("sarfar.toml").display()
        )
    );
    assert_eq!(
        fs::read_to_string(dir.join("demo/sarfar.toml")).unwrap(),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n"
    );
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
            lit(&data)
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

#[test]
fn imports_stay_inside_the_directory_of_a_bare_file_name() {
    // Found while adding `sarfar mcp` (v0.44): for `sarfar run main.sfr`
    // the file's directory was the empty path, which every path starts
    // with, so `../` led out of the program's directory.
    let dir = temp_dir("bare-import");
    let app = dir.join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(dir.join("secret.sfr"), "f() -> int {\n    return 7\n}\n").unwrap();
    fs::write(
        app.join("main.sfr"),
        "import \"../secret.sfr\"\nmain {\n    echo(f())\n}\n",
    )
    .unwrap();
    for command in ["run", "check"] {
        let output = sarfar()
            .args([command, "main.sfr", "--output", "json"])
            .current_dir(&app)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{command}");
        let report: Report = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report.stdout, "");
        assert_eq!(report.diagnostics[0].id, "SFR-E0051");
        assert!(report.diagnostics[0].message.contains("outside"));
    }
    // Inside is still fine.
    fs::write(app.join("lib.sfr"), "g() -> int {\n    return 1\n}\n").unwrap();
    fs::write(
        app.join("main.sfr"),
        "import \"lib.sfr\"\nmain {\n    echo(g())\n}\n",
    )
    .unwrap();
    let output = sarfar()
        .args(["run", "main.sfr"])
        .current_dir(&app)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "1\n");
    // `sarfar test` (v0.24, v0.40) loads imports the same way.
    fs::write(
        app.join("main.sfr"),
        "import \"../secret.sfr\"\n\ntest \"t\" {\n    assert(f() == 7)\n}\n",
    )
    .unwrap();
    let output = sarfar()
        .args(["test", "main.sfr", "--output", "json"])
        .current_dir(&app)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["tests"], serde_json::json!([]));
    assert_eq!(report["diagnostics"][0]["id"], "SFR-E0051");
}

/// `before`, a character that is not Unicode, then `after`, as an
/// argument: a Latin-1 `\xe9` on Unix, where arguments are bytes, and an
/// unpaired surrogate on Windows, where they are UTF-16 (v0.55). Either is
/// shown as U+FFFD.
#[cfg(unix)]
fn not_unicode(before: &str, after: &str) -> std::ffi::OsString {
    use std::os::unix::ffi::OsStringExt;
    let mut bytes = before.as_bytes().to_vec();
    bytes.push(0xe9);
    bytes.extend_from_slice(after.as_bytes());
    std::ffi::OsString::from_vec(bytes)
}

#[cfg(windows)]
fn not_unicode(before: &str, after: &str) -> std::ffi::OsString {
    use std::os::windows::ffi::OsStringExt;
    let mut wide: Vec<u16> = before.encode_utf16().collect();
    wide.push(0xd800);
    wide.extend(after.encode_utf16());
    std::ffi::OsString::from_wide(&wide)
}

/// v0.47: a path that is not valid UTF-8 is a clean `SFR-E0024`, exit 3,
/// for every command that takes one, never a panic; any other argument that
/// is not UTF-8 is a usage error, exit 2.
#[test]
fn a_non_utf8_argument_is_a_clean_error_not_a_panic() {
    use std::ffi::OsString;

    let dir = temp_dir("non-utf8");
    // `caf?.sfr` with a `?` that is not Unicode. The file is not made, so
    // this runs on macOS too, and on Windows since v0.55.
    let sep = std::path::MAIN_SEPARATOR;
    let path = not_unicode(&format!("{}{sep}caf", dir.display()), ".sfr");
    let shown = format!("{}{sep}caf\u{fffd}.sfr", dir.display());
    let hello = workspace().join("examples/hello.sfr");

    let cases: Vec<Vec<OsString>> = vec![
        vec!["check".into(), path.clone()],
        vec!["run".into(), path.clone()],
        vec!["test".into(), path.clone()],
        vec!["fmt".into(), path.clone()],
        vec!["fmt".into(), "--check".into(), path.clone()],
        vec!["test".into(), path.clone(), "--list".into()],
    ];
    for args in &cases {
        let output = sarfar().args(args).output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(3), "{args:?}: {stderr}");
        assert!(stderr.contains("error[SFR-E0024]"), "{args:?}: {stderr}");
        assert!(stderr.contains("not valid UTF-8"), "{args:?}: {stderr}");
        assert!(stderr.contains(&shown), "{args:?}: {stderr}");
        assert!(!stderr.contains("panicked"), "{args:?}: {stderr}");
    }

    // JSON output is the usual report.
    for command in ["check", "run", "test"] {
        let output = sarfar()
            .arg(command)
            .arg(&path)
            .args(["--output", "json"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(3), "{command}");
        let report: Report = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|e| panic!("{command}: {e}: {:?}", output.stdout));
        assert_eq!(report.diagnostics[0].id, "SFR-E0024", "{command}");
        assert_eq!(report.diagnostics[0].file, shown, "{command}");
    }

    // A directory to grant is a path too.
    let grant = not_unicode(&format!("--allow-read={}{sep}caf", dir.display()), ".sfr");
    let output = sarfar().arg("run").arg(grant).arg(&hello).output().unwrap();
    assert_eq!(output.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&output.stderr).contains("error[SFR-E0024]"));

    // Anything else is a usage error: a program argument (`args()` gives
    // strings), a filter, a command.
    let bad = not_unicode("caf", "");
    let usage: Vec<Vec<OsString>> = vec![
        vec!["run".into(), hello.clone().into(), "--".into(), bad.clone()],
        vec![
            "test".into(),
            hello.clone().into(),
            "--filter".into(),
            bad.clone(),
        ],
        vec![
            "test".into(),
            hello.clone().into(),
            "--skip".into(),
            bad.clone(),
        ],
        vec![bad.clone()],
        vec!["new".into(), bad.clone()],
        vec!["mcp".into(), bad.clone()],
        vec!["lsp".into(), bad.clone()],
    ];
    for args in &usage {
        let output = sarfar().args(args).output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(stderr.contains("not valid UTF-8"), "{args:?}: {stderr}");
        assert!(stderr.contains("caf\u{fffd}"), "{args:?}: {stderr}");
        assert!(!stderr.contains("panicked"), "{args:?}: {stderr}");
    }
    let _ = fs::remove_dir_all(dir);
}

/// v0.47: a file with `test` blocks and no `main` is a test file. `check`
/// accepts it, `test` runs it, and `run` says to use `sarfar test`.
#[test]
fn a_test_file_checks_and_run_points_at_sarfar_test() {
    let dir = temp_dir("test-file");
    let file = dir.join("adds.sfr");
    fs::write(
        &file,
        "add(a: int, b: int) -> int {\n    return a + b\n}\n\ntest \"adds\" {\n    assert_eq(add(1, 2), 3)\n}\n",
    )
    .unwrap();
    let output = sarfar().arg("check").arg(&file).output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let output = sarfar().arg("test").arg(&file).output().unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let output = sarfar()
        .arg("run")
        .arg(&file)
        .args(["--output", "json"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.diagnostics.len(), 1, "{report:?}");
    assert_eq!(report.diagnostics[0].id, "SFR-E0013");
    let fix = report.diagnostics[0].suggested_fix.clone().unwrap();
    assert!(
        fix.contains(&format!("`sarfar test {}`", file.display())),
        "{fix}"
    );
    // Neither tests nor `main`: `check` still wants `main`.
    let lib = dir.join("lib.sfr");
    fs::write(&lib, "add(a: int, b: int) -> int {\n    return a + b\n}\n").unwrap();
    let output = sarfar().arg("check").arg(&lib).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("error[SFR-E0013]"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn run_map_update_example() {
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples/map_update.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "raised 3 prices\ncake: 4.68\ncoffee: 3.85\ntea: 3.08\napples: 5 left, sold [3, 2]\npears: 3 left, sold [1]\n{\"cake\": 4.68, \"coffee\": 3.85, \"scone\": 2.95, \"tea\": 3.08}\n"
    );
    let check = sarfar()
        .arg("fmt")
        .arg("--check")
        .arg(workspace().join("examples/map_update.sfr"))
        .output()
        .unwrap();
    assert!(check.status.success());
}

#[test]
fn inserting_into_a_map_during_its_mut_loop_is_sfr_e0035_as_json() {
    let dir = temp_dir("mut-map-loop");
    let file = dir.join("grow.sfr");
    fs::write(
        &file,
        "main {\n    mut prices := {\"tea\": 2.80d}\n    for name, price in &mut prices {\n        prices.insert(\"cake\", price)\n    }\n}\n",
    )
    .unwrap();
    let output = sarfar()
        .args(["check", "--output", "json"])
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.diagnostics.len(), 1, "{report:?}");
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0035");
    assert_eq!((d.span.start.line, d.span.start.column), (4, 9));
    assert_eq!(d.actual_type.as_deref(), Some("mutably borrowed"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn run_allow_example_needs_its_grant_before_it_starts() {
    let run = |flags: &[&str], files: &[&str]| {
        sarfar()
            .arg("run")
            .args(flags)
            .arg("examples/allow.sfr")
            .arg("--")
            .args(files)
            .current_dir(workspace())
            .output()
            .unwrap()
    };
    // Without the flag: SFR-E0076 before anything runs, naming the flag.
    let output = run(&[], &["examples/data/notes.txt"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[SFR-E0076]: `@allow(read: \"data/\")` is not granted, so the program did not start"),
        "{stderr}"
    );
    assert!(stderr.contains("--> examples/allow.sfr:10:1"), "{stderr}");
    // The directory is the file's, as typed, joined with the platform's
    // separator (v0.55): `examples\data` on Windows.
    let data = Path::new("examples").join("data").display().to_string();
    assert!(
        stderr.contains(&format!("Run it with `--allow-read={data}`")),
        "{stderr}"
    );
    // Only the flag: the MCP argument means nothing on the command line.
    assert!(!stderr.contains("allow_read"), "{stderr}");
    // With it, the program runs.
    let output = run(
        &["--allow-read=examples/data"],
        &["examples/data/notes.txt"],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "examples/data/notes.txt: 13 words\n"
    );
    // A wider grant is narrowed to what the program declares.
    let output = run(
        &["--allow-read"],
        &["examples/data/notes.txt", "examples/hello.sfr"],
    );
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "examples/data/notes.txt: 13 words\nexamples/hello.sfr: permission denied: reading `examples/hello.sfr` is outside the directories this program declares (`@allow(read: \"data/\")`)\n"
    );
    // The same as JSON: the diagnostic and the declarations.
    let output = sarfar()
        .args(["run", "examples/allow.sfr", "--output", "json"])
        .current_dir(workspace())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.diagnostics[0].id, "SFR-E0076");
    assert_eq!(
        report.diagnostics[0].category,
        sarfarc::Category::Capability
    );
    assert_eq!(report.capabilities[0].path, Some(data));
}

#[test]
fn check_lists_what_a_program_declares() {
    let output = sarfar()
        .args(["check", "examples/allow.sfr", "--output", "json"])
        .current_dir(workspace())
        .output()
        .unwrap();
    assert!(output.status.success());
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    // `examples\data` on Windows (v0.55).
    let data = Path::new("examples").join("data").display().to_string();
    assert_eq!(
        json["capabilities"],
        serde_json::json!([{
            "kind": "read",
            "dir": "data/",
            "path": data,
            "file": "examples/allow.sfr",
            "span": {"start": {"line": 10, "column": 1}, "end": {"line": 10, "column": 22}}
        }])
    );
    // People get one line per declaration, with the flag that grants it.
    let output = sarfar()
        .args(["check", "examples/allow.sfr"])
        .current_dir(workspace())
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("examples/allow.sfr:10:1: @allow(read: \"data/\") needs --allow-read={data}\n")
    );
    // A program without declarations prints and lists nothing, as before.
    let output = sarfar()
        .args(["check", "examples/grep.sfr", "--output", "json"])
        .current_dir(workspace())
        .output()
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(json.get("capabilities").is_none(), "{json}");
}

#[test]
fn an_undeclared_write_example_reports_sfr_e0075() {
    let output = sarfar()
        .args([
            "check",
            "examples/errors/undeclared-write.sfr",
            "--output",
            "json",
        ])
        .current_dir(workspace())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.diagnostics.len(), 1);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0075");
    assert_eq!((d.span.start.line, d.span.start.column), (5, 10));
    assert!(d.message.contains("`@allow(write)`"), "{}", d.message);
    // Listed even though the check failed.
    assert_eq!(report.capabilities[0].kind, "read");
    assert_eq!(report.capabilities[0].dir, None);
    let human = sarfar()
        .args(["check", "examples/errors/undeclared-write.sfr"])
        .current_dir(workspace())
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&human.stdout),
        "examples/errors/undeclared-write.sfr:1:1: @allow(read) needs --allow-read or --allow-read=DIR\n"
    );
    assert!(String::from_utf8_lossy(&human.stderr).contains("error[SFR-E0075]"));
}

#[test]
fn test_follows_the_declarations_of_the_file() {
    let dir = temp_dir("allow-test");
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(dir.join("data/in.txt"), "inside").unwrap();
    fs::write(
        dir.join("reads.sfr"),
        "@allow(read: \"data\")\n\ntest \"reads inside\" {\n    assert(read_file(\"data/in.txt\").is_ok())\n}\n\ntest \"not outside\" {\n    assert(read_file(\"reads.sfr\").is_err())\n}\n",
    )
    .unwrap();
    let output = sarfar()
        .args(["test", "reads.sfr"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("SFR-E0076"), "{stderr}");
    assert!(stderr.contains("--allow-read=data"), "{stderr}");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("test reads"));
    let output = sarfar()
        .args(["test", "--allow-read", "reads.sfr"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(stdout.contains("2 passed; 0 failed"), "{stdout}");
    // In a directory, each file is checked against its own declarations.
    let output = sarfar()
        .args(["test", ".", "--output", "json"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let suite: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        suite["files"][0]["report"]["diagnostics"][0]["id"], "SFR-E0076",
        "{suite}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn testing_a_directory_narrows_each_declaring_file_on_its_own() {
    // v0.40's `sarfar test <dir>` with v0.52's declarations: a file that
    // declares is narrowed to what it declares, and the others get the
    // grant as given.
    let dir = sarfarc::paths::canonicalize(&temp_dir("allow-suite")).unwrap();
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(dir.join("data/in.txt"), "inside").unwrap();
    fs::write(dir.join("secret.txt"), "secret").unwrap();
    let (inside, secret) = (lit(&dir.join("data/in.txt")), lit(&dir.join("secret.txt")));
    fs::write(
        dir.join("a_plain.sfr"),
        format!("test \"reads anything\" {{\n    assert(read_file(\"{secret}\").is_ok())\n}}\n"),
    )
    .unwrap();
    fs::write(
        dir.join("b_declares.sfr"),
        format!("@allow(read: \"data\")\n\ntest \"reads data\" {{\n    assert(read_file(\"{inside}\").is_ok())\n}}\n\ntest \"not the secret\" {{\n    assert(read_file(\"{secret}\").is_err())\n}}\n"),
    )
    .unwrap();
    fs::write(
        dir.join("c_pure.sfr"),
        "test \"pure\" {\n    assert_eq(1 + 1, 2)\n}\n",
    )
    .unwrap();
    let test = |grant: Option<&PathBuf>| {
        let mut command = sarfar();
        command.arg("test");
        if let Some(grant) = grant {
            command.arg(format!("--allow-read={}", grant.display()));
        }
        command.arg(&dir).output().unwrap()
    };
    // Without a grant the declaring file does not start; the plain file's
    // read is refused as before; the pure file passes.
    let output = test(None);
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("test reads anything ... FAILED"),
        "{stdout}"
    );
    assert!(stdout.contains("test pure ... ok"), "{stdout}");
    assert!(stdout.contains("error[SFR-E0076]"), "{stdout}");
    assert!(!stdout.contains("test reads data"), "{stdout}");
    // The whole directory: the plain file reads the secret, the declaring
    // file only its `data`.
    let output = test(Some(&dir));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{stdout}");
    assert!(stdout.contains("test reads anything ... ok"), "{stdout}");
    assert!(stdout.contains("test not the secret ... ok"), "{stdout}");
    assert!(stdout.contains("4 passed; 0 failed"), "{stdout}");
    // Only `data`: enough for the declaring file, not for the plain one.
    let output = test(Some(&dir.join("data")));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{stdout}");
    assert!(stdout.contains("test reads data ... ok"), "{stdout}");
    assert!(
        stdout.contains("test reads anything ... FAILED"),
        "{stdout}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn test_directory_says_a_file_refused_its_capabilities_did_not_start() {
    // v0.54: the file checked, and did not start (SFR-E0076). Human output
    // and JSON say so, from the same report.
    let dir = temp_dir("test-dir-start");
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(
        dir.join("a.sfr"),
        "@allow(read: \"data/\")\n\ntest \"reads\" {\n    assert(read_file(\"data/none\").is_err())\n}\n",
    )
    .unwrap();
    fs::write(dir.join("b.sfr"), "test \"b\" {\n    x: int := \"no\"\n}\n").unwrap();
    fs::write(dir.join("c.sfr"), "test \"c\" {\n    assert(true)\n}\n").unwrap();
    let a = dir.join("a.sfr").display().to_string();
    let b = dir.join("b.sfr").display().to_string();
    let output = sarfar().arg("test").arg(&dir).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(&format!("\n{a}\ndoes not start\n")),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("\n{b}\ndoes not check\n")),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!(
            "files that did not check:\n\n---- {b} ----\nerror[SFR-E0008]"
        )),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!(
            "files that did not start:\n\n---- {a} ----\nerror[SFR-E0076]"
        )),
        "{stdout}"
    );
    assert!(
        stdout.ends_with(
            "test result: FAILED. 1 passed; 0 failed; 0 filtered out; 1 file did not check; 1 file did not start\n"
        ),
        "{stdout}"
    );
    let output = sarfar()
        .arg("test")
        .arg(&dir)
        .args(["--output", "json"])
        .output()
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let status: Vec<&str> = json["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["report"]["status"].as_str().unwrap())
        .collect();
    assert_eq!(
        status,
        ["does_not_start", "does_not_check", "ran"],
        "{json}"
    );
    assert_eq!(json["files_failed"], 2);
    assert_eq!(json["files_not_started"], 1);
    // Granted, it runs.
    let output = sarfar()
        .arg("test")
        .arg(&dir)
        .arg(format!("--allow-read={}", dir.join("data").display()))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(&format!("\n{a}\ntest reads ... ok\n")),
        "{stdout}"
    );
    assert!(!stdout.contains("did not start"), "{stdout}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_file_in_a_subdirectory_that_did_not_start_is_named_as_the_platform_spells_it() {
    // v0.54's "does not start" listing with v0.55's rule for printed paths:
    // the directory as typed, then what SARFAR adds joined with the
    // platform's separator (`sub\\a.sfr` on Windows). The grant the fix
    // names is spelled the same way.
    let dir = temp_dir("test-dir-sub-start");
    fs::create_dir_all(dir.join("sub").join("data")).unwrap();
    fs::write(
        dir.join("sub").join("a.sfr"),
        "@allow(read: \"data/\")\n\ntest \"reads\" {\n    assert(read_file(\"none\").is_err())\n}\n",
    )
    .unwrap();
    let a = dir.join("sub").join("a.sfr").display().to_string();
    let data = dir.join("sub").join("data").display().to_string();
    let output = sarfar().arg("test").arg(&dir).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(&format!("\n{a}\ndoes not start\n")),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!(
            "files that did not start:\n\n---- {a} ----\nerror[SFR-E0076]"
        )),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("Run it with `--allow-read={data}`.")),
        "{stdout}"
    );
    let output = sarfar()
        .arg("test")
        .arg(&dir)
        .args(["--output", "json"])
        .output()
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["files"][0]["file"], a.as_str(), "{json}");
    assert_eq!(json["files"][0]["report"]["status"], "does_not_start");
    // The grant, as the fix spells it, starts the file.
    let output = sarfar()
        .arg("test")
        .arg(&dir)
        .arg(format!("--allow-read={data}"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn assigning_a_loop_variable_example_suggests_a_mut_loop() {
    // v0.54: examples/errors/loop-assign.sfr. A loop variable cannot be
    // declared `mut`, so the fix does not say to.
    let output = sarfar()
        .arg("check")
        .arg(workspace().join("examples/errors/loop-assign.sfr"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error[SFR-E0012]"), "{stderr}");
    assert!(
        stderr.contains("loop with `for price in &mut prices`"),
        "{stderr}"
    );
    assert!(stderr.contains("`mut price2 := price`"), "{stderr}");
    assert!(!stderr.contains("Declare it with `mut`"), "{stderr}");
}

#[test]
fn run_listed_names_example_and_the_v0_64_gap_fixes() {
    let dir = workspace().join("examples").join("listed_names");
    let output = sarfar()
        .arg("run")
        .arg(dir.join("main.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "(0, 0)\n(3, -4)\non the y axis, 2 steps away\n"
    );
    for file in ["main.sfr", "points.sfr"] {
        let fmt = sarfar()
            .args(["fmt", "--check"])
            .arg(dir.join(file))
            .output()
            .unwrap();
        assert!(fmt.status.success(), "{file}: {fmt:?}");
    }
    // The library checks alone; running it still needs `main`.
    let check = sarfar()
        .arg("check")
        .arg(dir.join("points.sfr"))
        .output()
        .unwrap();
    assert_eq!(check.status.code(), Some(0), "{check:?}");
    assert!(check.stderr.is_empty(), "{check:?}");
    let run = sarfar()
        .arg("run")
        .arg(dir.join("points.sfr"))
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&run.stderr).contains("error[SFR-E0013]"));
    // A copy with mistakes: the listed type is named `P`, a missing tuple
    // case is a `missing case`, and a list name that is a built-in is
    // SFR-E0085 alone.
    let copy = temp_dir("listed-names");
    fs::copy(dir.join("points.sfr"), copy.join("points.sfr")).unwrap();
    let main = fs::read_to_string(dir.join("main.sfr")).unwrap();
    let human = |text: &str| {
        fs::write(copy.join("main.sfr"), text).unwrap();
        let output = sarfar()
            .arg("check")
            .arg(copy.join("main.sfr"))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        String::from_utf8_lossy(&output.stderr).to_string()
    };
    let out = human(&main.replace("q := P(x: 0, y: 2)", "q: P := 2"));
    assert!(
        out.contains("error[SFR-E0008]: type mismatch: expected `P`, found `int`"),
        "{out}"
    );
    assert!(!out.contains("points."), "{out}");
    let out = human(&main.replace(
        "        (false, false) {\n            return \"elsewhere\"\n        }\n",
        "",
    ));
    assert!(out.contains("does not cover: (false, false)"), "{out}");
    assert!(out.contains(" = missing case: (false, false)\n"), "{out}");
    assert!(!out.contains("actual type"), "{out}");
    let out = human(
        &main
            .replace("dist)", "dist as len)")
            .replace("dist(&q)", "len(&q)"),
    );
    assert_eq!(out.matches("error[").count(), 1, "{out}");
    assert!(out.contains("error[SFR-E0085]"), "{out}");
    // JSON keeps `actual_type` and adds `missing_case`.
    fs::write(
        copy.join("main.sfr"),
        main.replace(
            "        (false, false) {\n            return \"elsewhere\"\n        }\n",
            "",
        ),
    )
    .unwrap();
    let output = sarfar()
        .args(["check", "--output", "json"])
        .arg(copy.join("main.sfr"))
        .output()
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let d = &value["diagnostics"][0];
    assert_eq!(d["id"], "SFR-E0044");
    assert_eq!(d["missing_case"], "(false, false)");
    assert_eq!(d["actual_type"], "(false, false)");
    let _ = fs::remove_dir_all(copy);
}

// ------------------------------------------------ v0.67: the environment
//
// Each command gets the variables it reads from `Command::env`, with names
// no machine has, and `env_remove` for the ones it must not find, so no
// test depends on the environment of the machine it runs on.

#[test]
fn run_env_example_needs_its_grant_and_reads_only_its_variable() {
    let run = |flags: &[&str]| {
        sarfar()
            .arg("run")
            .args(flags)
            .arg("examples/env.sfr")
            .current_dir(workspace())
            .env("SARFAR_GREETING", "hello from the test")
            .output()
            .unwrap()
    };
    // Without the flag: SFR-E0076 before anything runs, naming the flag.
    let output = run(&[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[SFR-E0076]: `@allow(env: \"SARFAR_GREETING\")` is not granted, so the program did not start"),
        "{stderr}"
    );
    assert!(
        stderr.contains("Run it with `--allow-env=SARFAR_GREETING`."),
        "{stderr}"
    );
    assert!(!stderr.contains("hello from the test"), "{stderr}");
    // The name, all names, or a list with it: the program runs.
    for flags in [
        &["--allow-env=SARFAR_GREETING"][..],
        &["--allow-env"],
        &["--allow-env=SARFAR_V067_OTHER,SARFAR_GREETING"],
        &[
            "--allow-env=SARFAR_V067_OTHER",
            "--allow-env=SARFAR_GREETING",
        ],
    ] {
        let output = run(flags);
        assert!(
            output.status.success(),
            "{flags:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "greeting: hello from the test\n"
        );
    }
    // Another name is not enough.
    let output = run(&["--allow-env=SARFAR_V067_OTHER"]);
    assert_eq!(output.status.code(), Some(1));
    // Unset, it is `None`.
    let output = sarfar()
        .args(["run", "--allow-env", "examples/env.sfr"])
        .current_dir(workspace())
        .env_remove("SARFAR_GREETING")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "SARFAR_GREETING is not set\n"
    );
}

#[test]
fn check_lists_an_env_declaration_with_its_flag() {
    let output = sarfar()
        .args(["check", "examples/env.sfr", "--output", "json"])
        .current_dir(workspace())
        .output()
        .unwrap();
    assert!(output.status.success());
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        json["capabilities"],
        serde_json::json!([{
            "kind": "env",
            "dir": null,
            "path": null,
            "name": "SARFAR_GREETING",
            "file": "examples/env.sfr",
            "span": {"start": {"line": 10, "column": 1}, "end": {"line": 10, "column": 31}}
        }])
    );
    let output = sarfar()
        .args(["check", "examples/env.sfr"])
        .current_dir(workspace())
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "examples/env.sfr:10:1: @allow(env: \"SARFAR_GREETING\") needs --allow-env=SARFAR_GREETING\n"
    );
    let dir = temp_dir("env-bare");
    let file = dir.join("bare.sfr");
    fs::write(
        &file,
        "@allow(env)\n\nmain {\n    echo(env(\"X\").is_some())\n}\n",
    )
    .unwrap();
    let output = sarfar().arg("check").arg(&file).output().unwrap();
    assert!(
        String::from_utf8_lossy(&output.stdout)
            .ends_with(":1:1: @allow(env) needs --allow-env or --allow-env=NAME\n"),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn a_program_without_declarations_reads_the_environment_only_with_the_flag() {
    let dir = temp_dir("env-plain");
    let file = dir.join("plain.sfr");
    fs::write(
        &file,
        "main {\n    echo(\"started\")\n    echo(env(\"SARFAR_V067_CLI_SECRET\"))\n}\n",
    )
    .unwrap();
    let run = |flags: &[&str]| {
        sarfar()
            .arg("run")
            .args(flags)
            .arg(&file)
            .env("SARFAR_V067_CLI_SECRET", "s3cret")
            .output()
            .unwrap()
    };
    let output = run(&[]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "started\n");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error[SFR-E0094]"), "{stderr}");
    assert!(
        stderr.contains(
            "reading the environment variable `SARFAR_V067_CLI_SECRET` needs `--allow-env`"
        ),
        "{stderr}"
    );
    assert!(!stderr.contains("s3cret"), "{stderr}");
    let output = run(&["--allow-env=SARFAR_V067_CLI_OTHER"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr
            .contains("Grant it too: `--allow-env=SARFAR_V067_CLI_OTHER,SARFAR_V067_CLI_SECRET`."),
        "{stderr}"
    );
    let output = run(&["--allow-env=SARFAR_V067_CLI_SECRET"]);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "started\nOption.Some(value: \"s3cret\")\n"
    );
    // As JSON: the refusal is a diagnostic with its id and category.
    let output = sarfar()
        .args(["run", "--output", "json"])
        .arg(&file)
        .output()
        .unwrap();
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.diagnostics[0].id, "SFR-E0094");
    assert_eq!(
        report.diagnostics[0].category,
        sarfarc::Category::Capability
    );
    assert_eq!(report.stdout, "started\n");
}

#[test]
fn bad_allow_env_flags_are_usage_errors() {
    let dir = temp_dir("env-flags");
    let file = dir.join("p.sfr");
    fs::write(&file, "main {\n    echo(1)\n}\n").unwrap();
    for (flag, needle) in [
        ("--allow-env=", "an empty name"),
        ("--allow-env=A,,B", "an empty name"),
        ("--allow-env=A=B", "`A=B` is not one"),
        ("--allow-envx", "unknown option `--allow-envx`"),
    ] {
        for command in ["run", "test"] {
            let output = sarfar().arg(command).arg(flag).arg(&file).output().unwrap();
            assert_eq!(output.status.code(), Some(2), "{command} {flag}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(needle), "{command} {flag}: {stderr}");
        }
    }
    let output = sarfar().arg("--help").output().unwrap();
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(help.contains("--allow-env[=NAME,...]"), "{help}");
}

#[test]
fn sarfar_test_takes_the_same_env_flags() {
    let dir = temp_dir("env-test");
    let file = dir.join("env_test.sfr");
    fs::write(
        &file,
        "@allow(env: \"SARFAR_V067_IN_TEST\")\n\ntest \"reads the variable\" {\n    assert_eq(env(\"SARFAR_V067_IN_TEST\").unwrap_or(\"\"), \"from the test\")\n}\n",
    )
    .unwrap();
    let test = |flags: &[&str]| {
        sarfar()
            .arg("test")
            .args(flags)
            .arg(&file)
            .env("SARFAR_V067_IN_TEST", "from the test")
            .output()
            .unwrap()
    };
    // Not granted: the file does not start, and the flag is named.
    let output = test(&[]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Run it with `--allow-env=SARFAR_V067_IN_TEST`."),
        "{stderr}"
    );
    for flags in [&["--allow-env"][..], &["--allow-env=SARFAR_V067_IN_TEST"]] {
        let output = test(flags);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{flags:?}: {stdout}");
        assert!(stdout.contains("1 passed"), "{stdout}");
    }
}

#[test]
fn run_contracts_example() {
    // v0.74. 100.00 in three parts; 119.00 gross at 19% is 100.00 net and
    // 19.00 VAT; 1,000.00 paid down by 300.00 a month ends with 100.00.
    let output = sarfar()
        .arg("run")
        .arg(workspace().join("examples").join("contracts.sfr"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[EUR 33.34, EUR 33.33, EUR 33.33]\nreceivables: EUR 119.00 / EUR 0.00\nrevenue: EUR 0.00 / EUR 100.00\nvat payable: EUR 0.00 / EUR 19.00\nmonth 1: paid EUR 300.00, still owed EUR 700.00\nmonth 2: paid EUR 300.00, still owed EUR 400.00\nmonth 3: paid EUR 300.00, still owed EUR 100.00\nmonth 4: paid EUR 100.00, still owed EUR 0.00\nEUR 30.00\nAccount(owner: \"ada\", balance: EUR 30.00)\n"
    );
    // The same file checks, and is formatted as the formatter writes it.
    for command in [&["check"][..], &["fmt", "--check"]] {
        let output = sarfar()
            .args(command)
            .arg(workspace().join("examples").join("contracts.sfr"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{command:?}");
    }
}

#[test]
fn a_broken_contract_stops_the_run_with_sfr_e0105_and_keeps_the_output() {
    let example = workspace()
        .join("examples")
        .join("errors")
        .join("broken-contract.sfr");
    // It checks: the rule is broken by the values, when the program runs.
    let checked = sarfar().arg("check").arg(&example).output().unwrap();
    assert!(checked.status.success());
    let output = sarfar()
        .args(["run", "--output", "json"])
        .arg(&example)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!report.ok);
    assert_eq!(report.stdout, "splitting\n");
    assert_eq!(report.diagnostics.len(), 1);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0105");
    assert_eq!(d.category, sarfarc::Category::Contract);
    assert_eq!(
        d.message,
        "contract broken: `split_bill` returned a value that does not meet `ensures sum(result) == total` (line 6): result = [EUR 33.33, EUR 33.33, EUR 33.33], total = EUR 100.00"
    );
    assert_eq!((d.span.start.line, d.span.start.column), (13, 5));
    assert_eq!(d.snippet, "    return parts");
    assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0105");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["diagnostics"][0]["category"], "contract");
    let human = sarfar().arg("run").arg(&example).output().unwrap();
    assert_eq!(human.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&human.stdout), "splitting\n");
    let stderr = String::from_utf8_lossy(&human.stderr);
    assert!(
        stderr.contains("error[SFR-E0105]: contract broken"),
        "{stderr}"
    );
    assert!(
        stderr.contains(
            "suggested fix: Change the body of `split_bill` so that `sum(result) == total` holds"
        ),
        "{stderr}"
    );
}

#[test]
fn a_contract_that_changes_state_reports_sfr_e0106_and_does_not_run() {
    let example = workspace()
        .join("examples")
        .join("errors")
        .join("contract-changes-state.sfr");
    for command in ["check", "run"] {
        let output = sarfar()
            .args([command, "--output", "json"])
            .arg(&example)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{command}");
        let report: Report = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report.stdout, "");
        let found: Vec<(&str, u32, &str)> = report
            .diagnostics
            .iter()
            .map(|d| (d.id.as_str(), d.span.start.line, d.message.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                (
                    "SFR-E0106",
                    13,
                    "a contract only reads: `requires` cannot lend `ledger` as `&mut`"
                ),
                (
                    "SFR-E0106",
                    14,
                    "a contract only reads: `requires` cannot move `entries`"
                ),
                (
                    "SFR-E0106",
                    15,
                    "a contract cannot do input or output: `ensures` calls `log`, which reaches `echo`"
                ),
            ],
            "{command}"
        );
        for d in &report.diagnostics {
            assert_eq!(d.category, sarfarc::Category::Contract);
            assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0106");
        }
        assert!(report.diagnostics[1]
            .suggested_fix
            .as_deref()
            .is_some_and(|f| f.contains("`&entries`")));
    }
}

#[test]
fn the_five_benchmark_programs_run_and_their_broken_copies_stop() {
    // v0.74: examples/contracts/. The library's tests compare the figures;
    // here the command line's exit status and id.
    let dir = workspace().join("examples").join("contracts");
    for task in [
        "t02_allocate",
        "t09_instalments",
        "t15_cost_split",
        "t22_deferred_revenue",
        "t26_loan_schedule",
    ] {
        let good = sarfar()
            .arg("run")
            .arg(dir.join(format!("{task}.sfr")))
            .output()
            .unwrap();
        assert!(good.status.success(), "{task}");
        let bad = sarfar()
            .args(["run", "--output", "json"])
            .arg(dir.join(format!("{task}_broken.sfr")))
            .output()
            .unwrap();
        assert_eq!(bad.status.code(), Some(1), "{task}");
        let report: Report = serde_json::from_slice(&bad.stdout).unwrap();
        assert_eq!(report.diagnostics[0].id, "SFR-E0105", "{task}");
    }
}

#[test]
fn run_currency_types_example() {
    // v0.75. 250.00 at 12% is 30.00; USD 108.50 at 1.0850 is EUR 100.00,
    // whose fee is 12.00; 99.99 at 12% is 11.9988, 12.00 half up, which
    // leaves 87.99; 220.00 + 88.00 + 87.99 = 395.99.
    let example = workspace().join("examples").join("currency_types.sfr");
    let output = sarfar().arg("run").arg(&example).output().unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "ada: fee EUR 30.00, net EUR 220.00\ngrace: fee EUR 12.00, net EUR 88.00\nalan: fee EUR 12.00, net EUR 87.99\nrefused: no rate for GBP\nto pay out: EUR 395.99\nEUR: 10.00\nJPY: 1200\nUSD: 7.50\n"
    );
    for command in [&["check"][..], &["fmt", "--check"]] {
        let output = sarfar().args(command).arg(&example).output().unwrap();
        assert!(output.status.success(), "{command:?}");
    }
}

#[test]
fn two_currencies_in_the_types_are_sfr_e0107_before_the_run() {
    let example = workspace()
        .join("examples")
        .join("errors")
        .join("two-currencies.sfr");
    for command in ["check", "run"] {
        let output = sarfar()
            .args([command, "--output", "json"])
            .arg(&example)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{command}");
        let report: Report = serde_json::from_slice(&output.stdout).unwrap();
        assert!(!report.ok);
        assert_eq!(report.stdout, "");
        assert_eq!(report.diagnostics.len(), 1);
        let d = &report.diagnostics[0];
        assert_eq!(d.id, "SFR-E0107");
        assert_eq!(d.category, sarfarc::Category::Type);
        assert_eq!(
            d.message,
            "wrong currency: parameter `fee` of `payout` is `money[EUR]`, found `money[USD]`"
        );
        assert_eq!((d.span.start.line, d.span.start.column), (8, 37));
        assert_eq!(d.expected_type.as_deref(), Some("money[EUR]"));
        assert_eq!(d.actual_type.as_deref(), Some("money[USD]"));
        assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0107");
        let fix = d.suggested_fix.as_deref().unwrap_or_default();
        assert!(
            fix.contains("`convert(fee, \"EUR\", <EUR for 1 USD>, Rounding.HalfUp)`"),
            "{fix}"
        );
        assert!(fix.contains("declare it `fee: money`"), "{fix}");
    }
    let human = sarfar().arg("check").arg(&example).output().unwrap();
    assert!(String::from_utf8_lossy(&human.stderr).contains("error[SFR-E0107]: wrong currency"));
}

#[test]
fn a_wrong_currency_at_run_time_is_sfr_e0108_and_keeps_the_output() {
    let example = workspace()
        .join("examples")
        .join("errors")
        .join("wrong-currency.sfr");
    // It checks: the currency of the text is known only while it runs.
    let checked = sarfar().arg("check").arg(&example).output().unwrap();
    assert!(checked.status.success());
    let output = sarfar()
        .args(["run", "--output", "json"])
        .arg(&example)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!report.ok);
    assert_eq!(report.stdout, "EUR 97.50\n");
    assert_eq!(report.diagnostics.len(), 1);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0108");
    assert_eq!(d.category, sarfarc::Category::Runtime);
    assert_eq!(
        d.message,
        "wrong currency: parameter `fee` of `payout` is `money[EUR]`, and this amount is in `USD`"
    );
    assert_eq!((d.span.start.line, d.span.start.column), (9, 37));
    assert_eq!(d.snippet, "    echo(payout(money(100d, \"EUR\"), fee))");
    assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0108");
    let human = sarfar().arg("run").arg(&example).output().unwrap();
    assert_eq!(human.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&human.stdout), "EUR 97.50\n");
    let stderr = String::from_utf8_lossy(&human.stderr);
    assert!(
        stderr.contains("error[SFR-E0108]: wrong currency"),
        "{stderr}"
    );
    assert!(
        stderr.contains("`convert_div(fee, \"EUR\", <USD for 1 EUR>, Rounding.HalfUp)`"),
        "{stderr}"
    );
}

// ------------------------------------------------------ v0.76: secret values

#[test]
fn run_secrets_example() {
    // Totals per customer, each account masked; the same account found
    // with `==`; a payment shown with its account as `<secret>`.
    let example = workspace().join("examples").join("secrets.sfr");
    let output = sarfar().arg("run").arg(&example).output().unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        stdout,
        "ACME ****3000 EUR 1500.00\nBolt ****0189 EUR 80.50\ntrue\nPayment(customer: \"Bolt\", account: <secret>, amount: EUR 80.50)\n"
    );
    assert!(!stdout.contains("DE89"), "{stdout}");
    for command in [&["check"][..], &["fmt", "--check"]] {
        let output = sarfar().args(command).arg(&example).output().unwrap();
        assert!(output.status.success(), "{command:?}");
    }
}

#[test]
fn showing_a_secret_is_sfr_e0117_before_the_run_with_the_call_to_write() {
    let example = workspace()
        .join("examples")
        .join("errors")
        .join("secret-shown.sfr");
    for command in ["check", "run"] {
        let output = sarfar()
            .args([command, "--output", "json"])
            .arg(&example)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{command}");
        let report: Report = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report.stdout, "");
        let ids: Vec<&str> = report.diagnostics.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, ["SFR-E0117", "SFR-E0117"]);
        let (first, second) = (&report.diagnostics[0], &report.diagnostics[1]);
        assert_eq!(first.category, sarfarc::Category::Secret);
        assert_eq!(
            first.message,
            "interpolation would show the secret value `p.account` of type `secret[string]`"
        );
        assert!(first
            .suggested_fix
            .as_deref()
            .unwrap()
            .starts_with("Write `redact(p.account)` in place of `p.account`"));
        assert!(first
            .suggested_fix
            .as_deref()
            .unwrap()
            .contains("write `mask(p.account, 4)` in place of `p.account`"));
        assert!(second
            .suggested_fix
            .as_deref()
            .unwrap()
            .starts_with("Write `redact(p)` in place of `p`"));
        assert_eq!(first.docs, "docs/diagnostics.md#sfr-e0117");
    }
    // Pasted back, the fixes check and print no account.
    let source = fs::read_to_string(&example).unwrap();
    let fixed = source
        .replace("{p.account}", "{mask(p.account, 4)}")
        .replace("echo(p)", "echo(redact(p))");
    let dir = temp_dir("secret-shown-fixed");
    let file = dir.join("fixed.sfr");
    fs::write(&file, fixed).unwrap();
    let output = sarfar().arg("run").arg(&file).output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "paying ACME on ****3000\nPayment(customer: \"ACME\", account: <secret>)\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn check_lists_allow_reveal_as_needing_no_grant() {
    let dir = temp_dir("reveal-listed");
    let file = dir.join("open.sfr");
    fs::write(
        &file,
        "@allow(reveal)\n\nmain {\n    echo(reveal(secret(1)))\n}\n",
    )
    .unwrap();
    let output = sarfar().arg("check").arg(&file).output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!(
            "{}:1:1: @allow(reveal) needs no grant: this file may show secret values with `reveal`\n",
            file.display()
        )
    );
    let output = sarfar()
        .args(["check", "--output", "json"])
        .arg(&file)
        .output()
        .unwrap();
    let report: Report = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report.capabilities.len(), 1);
    assert_eq!(report.capabilities[0].kind, "reveal");
    assert_eq!(report.capabilities[0].dir, None);
    // Without the declaration: SFR-E0118, whose fix is the line.
    fs::write(&file, "main {\n    echo(reveal(secret(1)))\n}\n").unwrap();
    let output = sarfar().arg("run").arg(&file).output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("error[SFR-E0118]"), "{stderr}");
    assert!(stderr.contains("Add the line `@allow(reveal)`"), "{stderr}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn no_command_of_the_cli_shows_the_canary_unless_the_program_reveals_it() {
    let grant = format!("--allow-env={}", canary::VAR);
    for program in canary::corpus() {
        let path = &program.path;
        let mut seen = String::new();
        let mut commands: Vec<Vec<String>> = vec![
            vec!["check".into()],
            vec!["check".into(), "--output".into(), "json".into()],
        ];
        let action = if program.tests { "test" } else { "run" };
        commands.push(vec![action.into(), grant.clone()]);
        commands.push(vec![
            action.into(),
            grant.clone(),
            "--output".into(),
            "json".into(),
        ]);
        for command in commands {
            let output = sarfar()
                .args(&command)
                .arg(path)
                .env(canary::VAR, canary::CANARY)
                .output()
                .unwrap();
            seen.push_str(&String::from_utf8_lossy(&output.stdout));
            seen.push_str(&String::from_utf8_lossy(&output.stderr));
        }
        if program.reveals {
            canary::assert_present(&seen, &program.name);
        } else {
            canary::assert_absent(&seen, &program.name);
        }
    }
}

#[test]
fn a_file_past_the_line_limit_is_refused_and_its_reveal_never_runs() {
    // v0.76 review: a call on a line numbered like the prelude's was not
    // counted. No file may have more than `MAX_LINES` lines.
    let dir = temp_dir("line-limit");
    let file = dir.join("big.sfr");
    let padding = "\n".repeat(sarfarc::sources::MAX_LINES as usize);
    fs::write(
        &file,
        format!("const PAD := (\n{padding}1)\n\nmain {{\n    s := env_secret(\"{}\").expect(\"set\")\n    echo(reveal(s))\n}}\n", canary::VAR),
    )
    .unwrap();
    for command in [
        &["run", "--allow-env"][..],
        &["check"],
        &["test"],
        &["fmt", "--check"],
    ] {
        let output = sarfar()
            .args(command)
            .arg(&file)
            .env(canary::VAR, canary::CANARY)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{command:?}");
        let all = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(all.contains("SFR-E0046"), "{command:?}: {all}");
        canary::assert_absent(&all, "a file past the line limit");
    }
    let _ = fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------- v0.77

#[test]
fn the_json_example_reads_an_invoice_file_and_writes_its_totals() {
    // v0.77. 12.5 hours at 120.00 and 84.03 of travel are 1,584.03 at
    // 19%, whose VAT is 300.9657, 300.97 half up; three handbooks at 19.99
    // are 59.97 at 7%, whose VAT is 4.1979, 4.20. The second file has an
    // amount of 119.999 euros, which no cent holds: it is refused, with
    // its place, and nothing is rounded.
    let example = workspace().join("examples").join("json_invoice.sfr");
    let data = workspace().join("examples").join("data");
    let output = sarfar()
        .arg("run")
        .arg(format!("--allow-read={}", data.display()))
        .arg(&example)
        .arg("--")
        .arg(data.join("invoice.json"))
        .arg(data.join("invoice-wrong.json"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\"Ok\":{\"value\":{\"invoice\":\"2026-0412\",\"net\":{\"amount\":\"1644.00\",\"currency\":\"EUR\"},\"vat\":{\"amount\":\"305.17\",\"currency\":\"EUR\"},\"gross\":{\"amount\":\"1949.17\",\"currency\":\"EUR\"},\"by_rate\":[{\"rate\":\"0.19\",\"net\":{\"amount\":\"1584.03\",\"currency\":\"EUR\"},\"vat\":{\"amount\":\"300.97\",\"currency\":\"EUR\"}},{\"rate\":\"0.07\",\"net\":{\"amount\":\"59.97\",\"currency\":\"EUR\"},\"vat\":{\"amount\":\"4.20\",\"currency\":\"EUR\"}}]}}}\n{\"Err\":{\"error\":\"$.lines[0].unit_price.amount: the amount 119.999 is finer than the minor unit of EUR, which has 2 decimal places: nothing is rounded (line 6, column 75)\"}}\n"
    );
    // What the program writes is JSON for any reader: Rust's own parser
    // reads both lines, and the amounts are strings.
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let value: serde_json::Value = serde_json::from_str(line).unwrap();
        assert!(value.is_object(), "{line}");
    }
    let first: serde_json::Value = serde_json::from_str(
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .next()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(first["Ok"]["value"]["gross"]["amount"], "1949.17");
    // Without the grant the program does not start (v0.52).
    let refused = sarfar().arg("run").arg(&example).output().unwrap();
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("SFR-E0076"));
    for command in [&["check"][..], &["fmt", "--check"]] {
        let output = sarfar().args(command).arg(&example).output().unwrap();
        assert!(output.status.success(), "{command:?}");
    }
}

#[test]
fn a_type_that_json_cannot_carry_is_sfr_e0114_before_the_run() {
    let example = workspace()
        .join("examples")
        .join("errors")
        .join("json-not-data.sfr");
    for command in ["check", "run"] {
        let output = sarfar()
            .args([command, "--output", "json"])
            .arg(&example)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{command}");
        let report: Report = serde_json::from_slice(&output.stdout).unwrap();
        assert!(!report.ok);
        assert_eq!(report.stdout, "");
        assert_eq!(report.diagnostics.len(), 1, "{command}");
        let d = &report.diagnostics[0];
        assert_eq!(d.id, "SFR-E0114");
        assert_eq!(d.category, sarfarc::Category::Type);
        assert_eq!(
            d.message,
            "`Job` cannot be read from JSON: field `run` of `Job` is a function, `fn(int) -> int`"
        );
        assert_eq!((d.span.start.line, d.span.start.column), (13, 12));
        assert_eq!(d.actual_type.as_deref(), Some("fn(int) -> int"));
        assert_eq!(
            d.suggested_fix.as_deref(),
            Some("JSON carries data, never code. Keep the field out of the type that is read: declare `struct JobData { name: string, retries: int }`, decode that, `data := JobData.from_json(text)?`, and build the value from it, `Job(name: data.name, retries: data.retries, run: <function>)`.")
        );
        assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0114");
    }
    let human = sarfar().arg("check").arg(&example).output().unwrap();
    let stderr = String::from_utf8_lossy(&human.stderr);
    assert!(
        stderr.contains("error[SFR-E0114]: `Job` cannot be read from JSON"),
        "{stderr}"
    );
}

/// The ```` ```sfr ```` blocks of a page, with the `(* ... *)` notes the
/// pages write beside a line taken out.
fn sfr_blocks(page: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Option<String> = None;
    for line in page.lines() {
        match &mut current {
            None if line.trim() == "```sfr" => current = Some(String::new()),
            None => {}
            Some(_) if line.trim() == "```" => blocks.extend(current.take()),
            Some(block) => {
                let code = match (line.find("(*"), line.find("*)")) {
                    (Some(from), Some(to)) if from < to => line[..from].trim_end(),
                    _ => line,
                };
                block.push_str(code);
                block.push('\n');
            }
        }
    }
    blocks
}

#[test]
fn the_programs_of_the_json_pages_run_as_they_are_written() {
    let docs = workspace().join("docs");
    let read = |name: &str| fs::read_to_string(docs.join(name)).unwrap();
    let json = read("json.md");
    let dir = temp_dir("json-docs");
    fs::write(
        dir.join("rates.json"),
        "{\"USD\": \"1.0825\", \"GBP\": 0.83}",
    )
    .unwrap();
    fs::write(
        dir.join("invoice.json"),
        "{\n  \"number\": \"A-1\",\n  \"issued\": \"2026-12-15\",\n  \"lines\": [\n    {\"description\": \"work\", \"net\": {\"amount\": \"100.00\", \"currency\": \"EUR\"}, \"vat_rate\": 0.19}\n  ]\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("lines.json"),
        "[{\"account\": \"1000\", \"debit\": {\"amount\": 5, \"currency\": \"EUR\"}, \"credit\": {\"amount\": 0, \"currency\": \"EUR\"}},\n {\"account\": \"4000\", \"debit\": {\"amount\": 1, \"currency\": \"EUR\"}, \"credit\": {\"amount\": 5, \"currency\": \"EUR\"}}]",
    )
    .unwrap();
    let run = |source: &str| {
        let file = dir.join("page.sfr");
        fs::write(&file, source).unwrap();
        let output = sarfar()
            .arg("run")
            .arg("--allow-read")
            .arg("page.sfr")
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{source}\nstderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).to_string()
    };
    // json.md: the three built-ins, then the card a model is given.
    let blocks = sfr_blocks(&json);
    assert_eq!(blocks.len(), 2, "{blocks:?}");
    assert_eq!(
        run(&blocks[0]),
        "{\"GBP\":\"0.83\",\"USD\":\"1.0825\"}\n{\"GBP\":0.83,\"USD\":1.0825}\n"
    );
    assert_eq!(
        run(&blocks[1]),
        "{\"number\":\"A-1\",\"issued\":\"2026-12-15\",\"due\":null,\"lines\":[{\"description\":\"work\",\"net\":{\"amount\":\"100.00\",\"currency\":\"EUR\"},\"vat_rate\":\"0.19\"}],\"notes\":[]}\n"
    );
    // The errors the page shows are the errors of the first program's
    // types, word for word.
    let types = blocks[0].split("load(text").next().unwrap().to_string();
    let invoice = |lines: &str| {
        format!("{{\n  \"number\": \"A-1\",\n  \"issued\": \"2026-12-15\",\n  \"lines\": [\n{lines}\n  ]\n}}")
    };
    let line = |net: &str, extra: &str| {
        format!("    {{\"description\": \"d\", \"net\": {{\"amount\": {net}, \"currency\": \"EUR\"}}, \"vat_rate\": 0.19{extra}}}")
    };
    let ok = line("1", "");
    let cases = [
        invoice(&format!("{ok},\n{ok},\n{}", line("19.999", ""))),
        invoice(&line("1", ", \"discount\": 5")),
        invoice(&ok).replace("2026-12-15", "15.12.2026"),
        invoice(&format!("{ok},\n{}", line("-1", ""))),
    ];
    for document in cases {
        fs::write(dir.join("case.json"), &document).unwrap();
        let source = format!(
            "{types}\nmain {{\n    match Invoice.from_json(read_file(\"case.json\")?) {{\n        Ok(value) {{ echo(\"read\") }}\n        Err(error) {{ echo(error) }}\n    }}\n}}\n"
        );
        let message = run(&source);
        assert!(
            json.contains(message.trim_end()),
            "docs/json.md does not show this error:\n{message}\nfor\n{document}"
        );
    }
    // grammar.md and contracts.md: their JSON programs.
    let grammar = read("grammar.md");
    let block = sfr_blocks(&grammar)
        .into_iter()
        .find(|block| block.contains("Line.from_json("))
        .expect("the program of Typed JSON (v0.77)");
    assert_eq!(
        run(&block),
        "{\"account\":\"1000\",\"amount\":{\"amount\":\"19.99\",\"currency\":\"EUR\"},\"note\":null}\n{\"account\":\"1000\",\"amount\":{\"amount\":19.99,\"currency\":\"EUR\"},\"note\":null}\n"
    );
    let contracts = read("contracts.md");
    let block = sfr_blocks(&contracts)
        .into_iter()
        .find(|block| block.contains("lines.json"))
        .expect("the program of Rules and data from outside");
    assert_eq!(
        run(&block),
        "$[1]: this `Line` does not meet `invariant sign(debit) == 0 || sign(credit) == 0`\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_file_that_is_not_utf8_never_reaches_from_json() {
    // A SARFAR string is UTF-8, so text that is not cannot be decoded:
    // `read_file` reports it.
    let dir = temp_dir("json-bytes");
    fs::write(dir.join("bytes.json"), b"{\"name\": \"\xff\xfe\"}").unwrap();
    fs::write(
        dir.join("main.sfr"),
        "struct Named {\n    name: string\n}\n\nload() -> Result[Named, string] {\n    text := read_file(\"bytes.json\")?\n    return Named.from_json(text)\n}\n\nmain {\n    match load() {\n        Ok(value) { echo(\"read \" + value.name) }\n        Err(error) { echo(\"refused\") }\n    }\n}\n",
    )
    .unwrap();
    let output = sarfar()
        .args(["run", "--allow-read", "main.sfr"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout), "refused\n");
    let _ = fs::remove_dir_all(dir);
}

// ------------------------------------------------ calling a function (v0.78)

/// `sarfar call` with `args`, in the workspace: stdout, stderr, exit code.
fn call_cli(args: &[&str]) -> (String, String, i32) {
    let output = sarfar()
        .arg("call")
        .args(args)
        .current_dir(workspace())
        .output()
        .unwrap();
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        output.status.code().unwrap(),
    )
}

const VAT_ARGS: &str = r#"{"net": {"amount": "100.00", "currency": "EUR"}, "rate": "0.19"}"#;

#[test]
fn call_prints_the_result_alone_on_stdout_with_documented_exit_codes() {
    let (out, err, code) = call_cli(&["examples/calling.sfr", "vat", "--args", VAT_ARGS]);
    assert_eq!(
        out, "{\"amount\":\"19.00\",\"currency\":\"EUR\"}\n",
        "{err}"
    );
    assert_eq!(err, "");
    assert_eq!(code, 0);
    // `--numbers`: decimals and amounts as JSON numbers.
    let (out, _, code) = call_cli(&[
        "examples/calling.sfr",
        "vat",
        "--args",
        VAT_ARGS,
        "--numbers",
    ]);
    assert_eq!(out, "{\"amount\":19.00,\"currency\":\"EUR\"}\n");
    assert_eq!(code, 0);
    // A wrong currency: refused, exit 5, nothing on stdout.
    let usd = VAT_ARGS.replace("EUR", "USD");
    let (out, err, code) = call_cli(&["examples/calling.sfr", "vat", "--args", &usd]);
    assert_eq!(out, "");
    assert!(err.contains("error[SFR-E0122]"), "{err}");
    assert!(
        err.contains("$.net.currency: expected an amount in EUR, found one in USD"),
        "{err}"
    );
    assert_eq!(code, 5);
    // A `requires` broken by the arguments: the caller's, exit 5.
    let high = VAT_ARGS.replace("0.19", "1.5");
    let (_, err, code) = call_cli(&["examples/calling.sfr", "vat", "--args", &high]);
    assert!(
        err.contains("do not meet `requires rate >= 0d && rate <= 1d` (line 30): rate = 1.5"),
        "{err}"
    );
    assert_eq!(code, 5);
    // Not an entry: exit 5, the entries listed.
    let (_, err, code) = call_cli(&["examples/calling.sfr", "paid_total", "--args", "{}"]);
    assert!(err.contains("error[SFR-E0121]"), "{err}");
    assert!(
        err.contains("`vat(net: money[EUR], rate: decimal) -> money[EUR]`"),
        "{err}"
    );
    assert_eq!(code, 5);
}

#[test]
fn call_reads_its_arguments_from_a_file_or_standard_input_and_answers_in_json() {
    let dir = temp_dir("call-args");
    let file = dir.join("args.json");
    fs::write(&file, VAT_ARGS).unwrap();
    let (out, _, code) = call_cli(&[
        "examples/calling.sfr",
        "vat",
        "--args-file",
        file.to_str().unwrap(),
    ]);
    assert_eq!(out, "{\"amount\":\"19.00\",\"currency\":\"EUR\"}\n");
    assert_eq!(code, 0);
    let mut child = sarfar()
        .args(["call", "examples/calling.sfr", "vat", "--args-stdin"])
        .current_dir(workspace())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), VAT_ARGS.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\"amount\":\"19.00\",\"currency\":\"EUR\"}\n"
    );
    // A missing file: SFR-E0024, exit 3.
    let (_, err, code) = call_cli(&["examples/calling.sfr", "vat", "--args-file", "no-such.json"]);
    assert!(err.contains("SFR-E0024"), "{err}");
    assert_eq!(code, 3);
    // JSON: the report, with the result as the JSON value it is.
    let (out, _, code) = call_cli(&[
        "examples/calling.sfr",
        "vat",
        "--args",
        VAT_ARGS,
        "--output",
        "json",
    ]);
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["ok"], true);
    assert_eq!(report["status"], "returned");
    assert_eq!(report["result"]["amount"], "19.00");
    assert_eq!(code, 0);
    // Every digit of a number in the result is kept in the JSON report.
    let (out, _, _) = call_cli(&[
        "examples/calling.sfr",
        "vat",
        "--args",
        &VAT_ARGS.replace("100.00", "12345678901234567.89"),
        "--numbers",
        "--output",
        "json",
    ]);
    // v0.78: the exact text `to_json_numbers` wrote, as on stdout.
    assert!(
        out.contains("\"result\": {\"amount\":2345678991234567.90,\"currency\":\"EUR\"},"),
        "{out}"
    );
    let (out, _, code) = call_cli(&[
        "examples/calling.sfr",
        "vat",
        "--args",
        "{}",
        "--output",
        "json",
    ]);
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["status"], "refused");
    assert_eq!(report["result"], serde_json::Value::Null);
    assert_eq!(report["diagnostics"][0]["id"], "SFR-E0122");
    assert_eq!(report["diagnostics"][0]["category"], "call");
    assert_eq!(code, 5);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn call_usage_errors_exit_2() {
    for args in [
        vec!["examples/calling.sfr"],
        vec![
            "examples/calling.sfr",
            "vat",
            "--args",
            "{}",
            "--args-stdin",
        ],
        vec!["examples/calling.sfr", "vat", "--list"],
        vec!["examples/calling.sfr", "vat", "extra"],
        vec!["examples/calling.sfr", "vat", "--nope"],
        vec!["examples/calling.sfr", "--list", "--numbers"],
    ] {
        let (_, err, code) = call_cli(&args);
        assert_eq!(code, 2, "{args:?}: {err}");
    }
}

#[test]
fn call_list_names_the_entries_their_types_and_contracts() {
    let (out, _, code) = call_cli(&["examples/calling.sfr", "--list"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("@entry vat(net: money[EUR], rate: decimal) -> money[EUR]\n    requires rate >= 0d && rate <= 1d\n"), "{out}");
    assert!(!out.contains("@entry paid_total"), "{out}");
    let (out, _, _) = call_cli(&["examples/calling.sfr", "--list", "--output", "json"]);
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["entries"][1]["name"], "apply_payment");
    assert_eq!(
        report["entries"][1]["parameters"][1]["schema"]["items"]["$ref"],
        "#/$defs/Invoice"
    );
}

#[test]
fn a_call_with_echo_keeps_the_programs_output_off_stdout() {
    let dir = temp_dir("call-echo");
    let file = dir.join("noisy.sfr");
    fs::write(
        &file,
        "@entry\nnoisy(n: int) -> int {\n    echo(\"working on {n}\")\n    return n + 1\n}\n",
    )
    .unwrap();
    let output = sarfar()
        .args([
            "call",
            file.to_str().unwrap(),
            "noisy",
            "--args",
            "{\"n\": 1}",
        ])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout), "2\n");
    assert_eq!(String::from_utf8_lossy(&output.stderr), "working on 1\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn read_input_reports_text_that_is_not_utf8_and_read_line_stops_there() {
    let dir = temp_dir("read-input");
    let all = dir.join("all.sfr");
    fs::write(&all, "main {\n    match read_input() {\n        Ok(value) { echo(\"read {len(value)}\") }\n        Err(error) { echo(\"refused: {error}\") }\n    }\n}\n").unwrap();
    let lines = dir.join("lines.sfr");
    fs::write(&lines, "main {\n    while true {\n        match read_line() {\n            Some(value) { echo(value) }\n            None { break }\n        }\n    }\n}\n").unwrap();
    let feed = |file: &Path, bytes: &[u8]| {
        let mut child = sarfar()
            .arg("run")
            .arg(file)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), bytes).unwrap();
        let output = child.wait_with_output().unwrap();
        (
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
            output.status.code().unwrap(),
        )
    };
    let (out, err, _) = feed(&all, b"caf\xc3\xa9\n");
    assert_eq!(out, "read 5\n", "{err}");
    let (out, _, code) = feed(&all, b"ok\nbad \xff here\n");
    assert_eq!(out, "refused: standard input is not UTF-8: the byte at offset 7 does not start a UTF-8 character, or ends one too early\n");
    assert_eq!(code, 0);
    // `read_line` stops at the line instead of ending the input there.
    let (out, err, code) = feed(&lines, b"one\nt\xffwo\nthree\n");
    assert_eq!(out, "one\n");
    assert!(err.contains("error[SFR-E0047]"), "{err}");
    assert!(
        err.contains("line 2 of standard input, which is not UTF-8"),
        "{err}"
    );
    assert!(err.contains("read_input()"), "{err}");
    assert_eq!(code, 1);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn no_call_of_the_cli_shows_the_canary() {
    // Every route the arguments take: `--args`, `--args-file`, and
    // `--args-stdin`, in human and JSON output; malformed documents too
    // (v0.78 review).
    let dir = temp_dir("call-canary");
    let file = dir.join("args.json");
    let mut calls = 0;
    for program in canary::corpus() {
        for (function, arguments) in canary::calls(&program) {
            fs::write(&file, &arguments).unwrap();
            for route in ["--args", "--args-file", "--args-stdin"] {
                for output in [&[][..], &["--output", "json"][..]] {
                    let mut command = sarfar();
                    command
                        .arg("call")
                        .arg(&program.path)
                        .arg(&function)
                        .arg(route);
                    match route {
                        "--args" => {
                            command.arg(&arguments);
                        }
                        "--args-file" => {
                            command.arg(&file);
                        }
                        _ => {}
                    }
                    command
                        .args(output)
                        .stdin(std::process::Stdio::piped())
                        .stdout(std::process::Stdio::piped())
                        .stderr(std::process::Stdio::piped());
                    let mut child = command.spawn().unwrap();
                    let mut stdin = child.stdin.take().unwrap();
                    if route == "--args-stdin" {
                        std::io::Write::write_all(&mut stdin, arguments.as_bytes()).unwrap();
                    }
                    drop(stdin);
                    let result = child.wait_with_output().unwrap();
                    let seen = format!(
                        "{}{}",
                        String::from_utf8_lossy(&result.stdout),
                        String::from_utf8_lossy(&result.stderr)
                    );
                    canary::assert_absent(&seen, &format!("{} {function} {route}", program.name));
                    calls += 1;
                }
            }
        }
    }
    assert!(calls >= 100);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_call_that_cannot_read_its_input_reports_in_the_call_s_shape() {
    // v0.78 review: these printed a report without `status`.
    let json = |args: &[&str]| {
        let (out, _, code) = call_cli(args);
        (
            serde_json::from_str::<serde_json::Value>(&out).unwrap(),
            code,
        )
    };
    for args in [
        vec!["no-such.sfr", "vat", "--output", "json"],
        vec![
            "examples/calling.sfr",
            "vat",
            "--args-file",
            "no-such.json",
            "--output",
            "json",
        ],
    ] {
        let (report, code) = json(&args);
        assert_eq!(report["status"], "cannot_be_read", "{report}");
        assert_eq!(report["function"], "vat");
        assert_eq!(report["result"], serde_json::Value::Null);
        assert_eq!(report["diagnostics"][0]["id"], "SFR-E0024");
        assert_eq!(code, 3);
    }
    let (report, code) = json(&["no-such.sfr", "--list", "--output", "json"]);
    assert_eq!(report["entries"], serde_json::json!([]));
    assert_eq!(report["ok"], false);
    assert_eq!(code, 3);
    // Standard input that is not UTF-8.
    let mut child = sarfar()
        .args([
            "call",
            "examples/calling.sfr",
            "vat",
            "--args-stdin",
            "--output",
            "json",
        ])
        .current_dir(workspace())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), b"{\"net\": \"\xff\"}").unwrap();
    let output = child.wait_with_output().unwrap();
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["status"], "cannot_be_read");
    assert_eq!(output.status.code(), Some(3));
    // An arguments file past the limit is the refusal every route gives,
    // and is not read: a sparse file.
    let dir = temp_dir("call-large");
    let file = dir.join("large.json");
    fs::File::create(&file)
        .unwrap()
        .set_len(sarfarc::MAX_ARGUMENT_BYTES as u64 + 1)
        .unwrap();
    let (report, code) = json(&[
        "examples/calling.sfr",
        "vat",
        "--args-file",
        file.to_str().unwrap(),
        "--output",
        "json",
    ]);
    assert_eq!(report["diagnostics"][0]["id"], "SFR-E0122");
    assert_eq!(report["status"], "refused");
    assert_eq!(code, 5);
    let _ = fs::remove_dir_all(dir);
}

// v0.79: limits, strict mode, and the audit log.

#[test]
fn run_takes_step_memory_and_output_limits() {
    let dir = temp_dir("limits");
    let endless = dir.join("endless.sfr");
    fs::write(&endless, "main {\n    while true {\n    }\n}\n").unwrap();
    let output = sarfar()
        .args(["run", "--max-steps", "1000"])
        .arg(&endless)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("SFR-E0064"), "{stderr}");
    assert!(
        stderr.contains("stopped after 1000 interpreter steps"),
        "{stderr}"
    );
    assert!(stderr.contains("`sarfar run --max-steps 2000`"), "{stderr}");

    let big = dir.join("big.sfr");
    fs::write(
        &big,
        "main {\n    s := repeated(\"x\", 100000)\n    echo(\"done\")\n}\n",
    )
    .unwrap();
    let output = sarfar()
        .args(["run", "--max-memory=64K"])
        .arg(&big)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("SFR-E0109"), "{stderr}");
    assert!(
        stderr.contains("`sarfar run --max-memory 131072`"),
        "{stderr}"
    );
    let output = sarfar()
        .args(["run", "--max-memory", "1M"])
        .arg(&big)
        .output()
        .unwrap();
    assert!(output.status.success());

    let loud = dir.join("loud.sfr");
    fs::write(&loud, "main {\n    echo(\"abc\")\n    echo(\"defgh\")\n}\n").unwrap();
    let output = sarfar()
        .args(["run", "--max-output", "6"])
        .arg(&loud)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "abc\n");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("SFR-E0110"), "{stderr}");
    assert!(stderr.contains("`sarfar run --max-output 12`"), "{stderr}");

    for (args, needle) in [
        (vec!["--max-memory", "lots"], "is not a size"),
        (vec!["--max-steps", "0"], "above 0"),
        (vec!["--audit-max-records", "5"], "give `--audit FILE` too"),
        (vec!["--strict", "--strict"], "more than once"),
    ] {
        let output = sarfar().arg("run").args(&args).arg(&loud).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(needle), "{args:?}: {stderr}");
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn strict_refuses_an_undeclared_capability_and_the_fix_runs() {
    let dir = temp_dir("strict");
    let file = dir.join("greet.sfr");
    fs::write(&file, "main {\n    echo(args())\n}\n").unwrap();
    let plain = sarfar()
        .arg("run")
        .arg(&file)
        .args(["--", "x"])
        .output()
        .unwrap();
    assert!(plain.status.success());
    let strict = sarfar()
        .args(["run", "--strict"])
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(strict.status.code(), Some(1));
    assert!(strict.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&strict.stderr);
    assert!(stderr.contains("SFR-E0075"), "{stderr}");
    assert!(stderr.contains("`@allow(args)`"), "{stderr}");
    // The fix, pasted in, runs.
    fs::write(&file, "@allow(args)\n\nmain {\n    echo(args())\n}\n").unwrap();
    let fixed = sarfar()
        .args(["run", "--strict"])
        .arg(&file)
        .args(["--", "x"])
        .output()
        .unwrap();
    assert!(
        fixed.status.success(),
        "{}",
        String::from_utf8_lossy(&fixed.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&fixed.stdout), "[\"x\"]\n");
    // `sarfar test --strict` and `sarfar check --strict` refuse it alike.
    fs::write(&file, "test \"t\" {\n    assert(len(args()) == 0)\n}\n").unwrap();
    let test = sarfar()
        .args(["test", "--strict"])
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(test.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&test.stdout).contains("SFR-E0075")
            || String::from_utf8_lossy(&test.stderr).contains("SFR-E0075")
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn check_strict_prints_the_review_and_its_json() {
    let file = workspace().join("examples").join("audited_invoice.sfr");
    let human = sarfar()
        .args(["check", "--strict"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(
        human.status.success(),
        "{}",
        String::from_utf8_lossy(&human.stderr)
    );
    let stdout = String::from_utf8_lossy(&human.stdout);
    assert!(stdout.contains("review (--strict):"), "{stdout}");
    assert!(stdout.contains("struct `Line`"), "{stdout}");
    assert!(
        stdout.contains("chooses Rounding.HalfUp in vat"),
        "{stdout}"
    );
    assert!(
        stdout.contains("chooses Leftover.First in main"),
        "{stdout}"
    );
    let json = sarfar()
        .args([
            "check",
            "--strict",
            "--max-memory",
            "1G",
            "--output",
            "json",
        ])
        .arg(&file)
        .output()
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(value["review"]["limits"]["max_memory"], 1u64 << 30);
    assert_eq!(value["review"]["limits"]["max_steps"], 100_000_000);
    assert_eq!(value["review"]["choices"].as_array().unwrap().len(), 3);
    // Without `--strict`, no review, and limits are a usage error.
    let plain = sarfar()
        .args(["check", "--output", "json"])
        .arg(&file)
        .output()
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&plain.stdout).unwrap();
    assert!(value.get("review").is_none());
    let output = sarfar()
        .args(["check", "--max-steps", "5"])
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn run_writes_an_audit_log_and_audit_summarize_adds_it_up() {
    let dir = temp_dir("audit");
    let log = dir.join("invoice.jsonl");
    let file = workspace().join("examples").join("audited_invoice.sfr");
    let run = sarfar()
        .args(["run", "--strict", "--audit"])
        .arg(&log)
        .arg(&file)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "net EUR 1324.55, VAT EUR 251.66, total EUR 1576.21\na partner pays EUR 525.41\na partner pays EUR 525.40\na partner pays EUR 525.40\nthe first partner pays USD 569.70\n"
    );
    let text = fs::read_to_string(&log).unwrap();
    let records: Vec<serde_json::Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let kinds: Vec<&str> = records
        .iter()
        .map(|r| r["record"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "header",
            "rounding",
            "split",
            "conversion",
            "contract_passed",
            "contract_passed",
            "contract_passed",
            "end"
        ]
    );
    // 1324.55 * 0.19 = 251.6645; 525.41 * 1.0843 = 569.702063.
    assert_eq!(records[1]["exact"], "251.6645");
    assert_eq!(records[1]["difference"], "-0.0045");
    assert_eq!(records[3]["exact"], "569.702063");
    assert_eq!(records[3]["difference"], "-0.002063");
    // The same run writes the same bytes.
    let again = dir.join("again.jsonl");
    sarfar()
        .args(["run", "--strict", "--audit"])
        .arg(&again)
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(fs::read(&log).unwrap(), fs::read(&again).unwrap());

    let summary = sarfar()
        .args(["audit", "summarize"])
        .arg(&log)
        .output()
        .unwrap();
    assert!(summary.status.success());
    let stdout = String::from_utf8_lossy(&summary.stdout);
    assert!(
        stdout.contains("EUR: sum -0.0045 over 1 rounding"),
        "{stdout}"
    );
    assert!(
        stdout.contains("largest single difference: -0.0045 EUR"),
        "{stdout}"
    );
    let json = sarfar()
        .args(["audit", "summarize", "--output", "json"])
        .arg(&log)
        .output()
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(value["roundings"], 2);
    assert_eq!(value["by_currency"][1]["currency"], "USD");

    // A log that cannot be written: the program does not start.
    let nowhere = dir.join("missing").join("log.jsonl");
    let output = sarfar()
        .args(["run", "--audit"])
        .arg(&nowhere)
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("audit log"));
    fs::remove_dir_all(&dir).unwrap();
}

/// The worked example of `docs/audit.md` is what `sarfar run --audit`
/// writes, record for record (the header's version and hash aside: the
/// hash is of the file's text, which a checkout may give other line ends),
/// and as it stands there it is one hash chain with the seal the page shows.
#[test]
fn the_audit_log_in_the_docs_is_the_one_sarfar_writes() {
    let docs = fs::read_to_string(workspace().join("docs").join("audit.md")).unwrap();
    let documented: Vec<serde_json::Value> = docs
        .lines()
        .filter(|line| line.starts_with("{\"record\":"))
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(documented.len(), 8);
    let log: String = docs
        .lines()
        .filter(|line| line.starts_with("{\"record\":"))
        .map(|line| format!("{line}\n"))
        .collect();
    let seal = docs
        .lines()
        .find_map(|line| line.strip_prefix("audit seal: "))
        .unwrap();
    let found = sarfarc::chain::verify(log.as_bytes(), None, Some(seal)).unwrap();
    assert_eq!(
        found.status,
        sarfarc::chain::ChainStatus::Intact,
        "{found:?}"
    );
    assert!(docs.contains(&format!("chain: intact, seal {seal}\n")));
    let dir = temp_dir("audit-docs");
    let log = dir.join("invoice.jsonl");
    let run = sarfar()
        .current_dir(workspace())
        .args(["run", "--strict", "--audit"])
        .arg(&log)
        .arg(Path::new("examples").join("audited_invoice.sfr"))
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let written: Vec<serde_json::Value> = fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(written.len(), documented.len());
    for (mut wrote, mut doc) in written.into_iter().zip(documented) {
        for record in [&mut wrote, &mut doc] {
            // Over the version too: checked as a chain above.
            record["hash"] = serde_json::Value::Null;
            if record["record"] == "header" {
                record["sarfar"] = serde_json::Value::Null;
                record["files"][0]["sha256"] = serde_json::Value::Null;
                // The file as the command named it, with the platform's
                // separator.
                record["files"][0]["file"] = serde_json::Value::Null;
            }
            if let Some(file) = record.get_mut("file") {
                *file = serde_json::Value::Null;
            }
        }
        assert_eq!(wrote, doc);
    }
    fs::remove_dir_all(&dir).unwrap();
}

/// v0.79 (second review): `--max-source` is a limit of strict mode, on
/// `run`, `test`, and `check`, and a name is at most 255 bytes.
#[test]
fn strict_mode_limits_the_source() {
    let dir = temp_dir("max-source");
    let file = dir.join("p.sfr");
    fs::write(&file, "main {\n    echo(1)\n}\n").unwrap();
    for command in ["run", "test", "check"] {
        let output = sarfar()
            .args([command, "--strict", "--max-source", "16"])
            .arg(&file)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{command}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stderr.contains("SFR-E0046") || stdout.contains("SFR-E0046"),
            "{command}: {stderr} {stdout}"
        );
        // Since the third review `--max-source` holds without `--strict`
        // too (16 MiB by default there).
        let output = sarfar()
            .args([command, "--max-source", "16"])
            .arg(&file)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{command}");
        let both = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(both.contains("SFR-E0046"), "{command}: {both}");
    }
    let output = sarfar()
        .args(["run", "--strict", "--max-source", "1K"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(output.status.success());
    let long = "v".repeat(256);
    fs::write(&file, format!("main {{\n    {long} := 1\n}}\n")).unwrap();
    let output = sarfar().arg("check").arg(&file).output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[SFR-E0005]: the name `vvvvvvvvvvvvvvvv...` is 256 bytes long"),
        "{stderr}"
    );
    fs::remove_dir_all(&dir).unwrap();
}

/// Third review (LOW): `--audit` never overwrites a source file of the
/// program, `@allow(args)` names no flag that does not exist, and a reader
/// that closes the pipe ends the command without a panic.
#[test]
fn the_audit_log_is_never_a_source_file_and_messages_name_real_flags() {
    let dir = temp_dir("audit-self");
    let file = dir.join("p.sfr");
    let source = "@allow(args)\n\nmain {\n    echo(len(args()))\n}\n";
    fs::write(&file, source).unwrap();
    let output = sarfar()
        .args(["run", "--audit"])
        .arg(&file)
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&output.stderr).contains("a source file of the program"));
    assert_eq!(fs::read_to_string(&file).unwrap(), source);
    let output = sarfar().arg("check").arg(&file).output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("@allow(args) needs no grant"), "{stdout}");
    assert!(!stdout.contains("--allow-args"), "{stdout}");
    // `| head -c 1`: the pipe closes; no panic, no exit 101.
    let mut child = sarfar()
        .args(["check", "--output", "json"])
        .arg(&file)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let output = child.wait_with_output().unwrap();
    assert_ne!(output.status.code(), Some(101));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));
    fs::remove_dir_all(&dir).unwrap();
}

/// v0.79: `sarfar call` takes the limits, strict mode, and the audit log
/// of `sarfar run`; its log hashes the arguments and the result and never
/// holds them; a limit met while decoding is exit 1, not 5; and a closed
/// pipe ends it without a panic.
#[test]
fn call_takes_the_limits_strict_mode_and_the_audit_log_of_run() {
    // A step limit, with the fix naming `sarfar call`.
    let (_, err, code) = call_cli(&[
        "examples/calling.sfr",
        "vat",
        "--args",
        VAT_ARGS,
        "--max-steps",
        "10",
    ]);
    assert_eq!(code, 1, "{err}");
    assert!(
        err.contains("SFR-E0064") && err.contains("sarfar call --max-steps 20"),
        "{err}"
    );
    // A memory limit met by the arguments: the program's stop, exit 1.
    let many = format!(
        "{{\"payment\": {{\"amount\": \"1.00\", \"currency\": \"EUR\"}}, \"invoices\": [{}]}}",
        vec![r#"{"number": "n", "open": {"amount": "1.00", "currency": "EUR"}}"#; 2000].join(",")
    );
    // From a file: 130 KB is more than a Windows command line holds.
    let args_dir = temp_dir("call-many-args");
    let args_file = args_dir.join("many.json");
    fs::write(&args_file, &many).unwrap();
    let (_, err, code) = call_cli(&[
        "examples/calling.sfr",
        "apply_payment",
        "--args-file",
        args_file.to_str().unwrap(),
        "--max-memory",
        "64K",
    ]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("SFR-E0109"), "{err}");
    let _ = fs::remove_dir_all(args_dir);
    // Strict mode applies its defaults and its checks.
    let (out, err, code) = call_cli(&[
        "examples/calling.sfr",
        "vat",
        "--args",
        VAT_ARGS,
        "--strict",
    ]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "{\"amount\":\"19.00\",\"currency\":\"EUR\"}\n");
    // The audit log.
    let dir = temp_dir("call-audit");
    let log = dir.join("call.jsonl");
    let (_, err, code) = call_cli(&[
        "examples/calling.sfr",
        "vat",
        "--args",
        VAT_ARGS,
        "--audit",
        log.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{err}");
    let text = fs::read_to_string(&log).unwrap();
    let header: serde_json::Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(header["call"]["function"], "vat");
    assert_eq!(header["call"]["arguments"]["bytes"], VAT_ARGS.len());
    assert!(!text.contains("100.00"), "{text}");
    let end: serde_json::Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    assert_eq!(end["result"]["bytes"], 35);
    // `audit summarize` reads a call's log.
    let summary = sarfar()
        .args(["audit", "summarize"])
        .arg(&log)
        .output()
        .unwrap();
    assert!(
        summary.status.success(),
        "{}",
        String::from_utf8_lossy(&summary.stderr)
    );
    // A closed pipe: no panic.
    let mut child = sarfar()
        .current_dir(workspace())
        .args([
            "call",
            "examples/calling.sfr",
            "vat",
            "--args",
            VAT_ARGS,
            "--output",
            "json",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let output = child.wait_with_output().unwrap();
    assert_ne!(output.status.code(), Some(101));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));
    // A source over `--max-source`.
    let (_, err, code) = call_cli(&[
        "examples/calling.sfr",
        "vat",
        "--args",
        VAT_ARGS,
        "--max-source",
        "100",
    ]);
    assert_eq!(code, 1, "{err}");
    assert!(err.contains("SFR-E0046"), "{err}");
    fs::remove_dir_all(&dir).unwrap();
}

/// v0.94: a person reads what `check --strict` and `call --list` print before
/// they let a program run or serve. No text of the program, a rule's, a
/// directory's, or a comment's, tells the terminal to hide the lines that
/// SARFAR wrote, or to turn one around.
#[test]
fn no_text_of_a_program_paints_over_its_review() {
    let dir = temp_dir("painted");
    let file = dir.join("p.sfr");
    let source = "@allow(write: \"o\u{1b}[8mut/\")

/// Pays.\u{1b}[2K\u{202e}
@entry
pay(who: string) -> int
    requires who != \"\u{1b}[8m\u{202e}\u{9b}2A\"
{
    return write_file(\"out/x\", who).unwrap_or(0)
}
";
    fs::write(&file, source).unwrap();
    for (command, options) in [("check", &["--strict"][..]), ("call", &["--list"])] {
        let output = sarfar()
            .arg(command)
            .arg(&file)
            .args(options)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let out = String::from_utf8(output.stdout).unwrap();
        let err = String::from_utf8(output.stderr).unwrap();
        for text in [&out, &err] {
            assert!(
                text.chars()
                    .all(|c| c == '\n' || !(c.is_control() || c == '\u{202e}')),
                "{text:?}"
            );
        }
        assert!(
            out.contains("requires who != \"\\u{1b}[8m\\u{202e}\\u{9b}2A\"\n"),
            "{out}"
        );
        assert!(
            out.contains("    what a call can do: writes files\n"),
            "{out}"
        );
        assert!(out.contains("    | Pays.\\u{1b}[2K\\u{202e}\n"), "{out}");
        if command == "check" {
            assert!(err.contains("SFR-E0145"), "{err}");
        }
    }
    fs::remove_dir_all(&dir).unwrap();
}
