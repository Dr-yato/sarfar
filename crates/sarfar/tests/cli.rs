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
        "sarfar 0.23.0"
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
fn build_and_test_are_honest_stubs() {
    for command in ["build", "test"] {
        let output = sarfar().arg(command).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{command}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("not implemented yet in v0.23"),
            "{command}: {stderr}"
        );
    }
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
