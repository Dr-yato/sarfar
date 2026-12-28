//! Hard limits and the worker process of the command line
//! (`docs/security.md`, "Two layers of limits"). Each test starts the real
//! binary on a program that hits one limit, and checks the kind of end,
//! not a number: the exit code, the diagnostic's id, and that what the
//! supervising process wrote is bounded and well formed.
//!
//! Every test bounds itself: a command that has not ended after
//! [`PATIENCE`] is killed and the test fails, and every limit a program
//! is meant to hit is small (512 MiB of address space, of which 128 MiB
//! is heap; one or two seconds), so a failure cannot exhaust the machine.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use sarfarc::{Report, SuiteReport, TestReport, TestStatus};

#[path = "../../sarfarc/tests/support/canary.rs"]
mod canary;

/// How long a command of these tests may take before the test kills it.
/// Generous: a loaded CI machine starts processes slowly.
const PATIENCE: Duration = Duration::from_secs(90);

fn sarfar() -> Command {
    Command::new(env!("CARGO_BIN_EXE_sarfar"))
}

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "sarfar-hardtest-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

/// `text` written to `name` in `dir`.
fn program(dir: &Path, name: &str, text: &str) -> PathBuf {
    let file = dir.join(name);
    fs::write(&file, text).unwrap();
    file
}

struct Ended {
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: String,
    took: Duration,
}

impl Ended {
    fn out(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

/// Wait for `child`, reading both of its streams; kill it and fail when
/// it does not end within [`PATIENCE`].
fn finish(mut child: Child) -> Ended {
    let started = Instant::now();
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let out = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = out.read_to_end(&mut bytes);
        bytes
    });
    let err = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = err.read_to_end(&mut bytes);
        bytes
    });
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > PATIENCE {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the command did not end within {PATIENCE:?}");
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    Ended {
        code: status.code(),
        stdout: out.join().unwrap(),
        stderr: String::from_utf8_lossy(&err.join().unwrap()).into_owned(),
        took: started.elapsed(),
    }
}

/// Run `command` with no input.
fn run(command: &mut Command) -> Ended {
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    finish(child)
}

/// A program that never ends and allocates nothing.
const SPIN: &str = "main {\n    mut n := 0\n    while true {\n        n = n + 1\n    }\n}\n";
/// A program that allocates until something stops it.
const GROW: &str =
    "main {\n    mut xs := [\"\"]\n    line := repeated(\"x\", 65536)\n    while true {\n        push(&mut xs, line + \"y\")\n    }\n}\n";
/// A program that prints until something stops it.
const PRINT: &str =
    "main {\n    while true {\n        echo(\"0123456789012345678901234567890123456789\")\n    }\n}\n";
/// A program that waits for a line of input.
const WAIT: &str = "main {\n    line := read_line()\n    echo(\"read {line}\")\n}\n";

/// The log at `log` of a stopped command: one chain that holds up to its
/// last record, which is `last` (a record without its hash) and whose hash
/// is the seal the command gave: `stderr`'s last line, or the report's
/// `audit_seal`.
fn assert_ends_with(log: &Path, last: &str, ended: &Ended) {
    let text = fs::read(log).unwrap();
    let seal = match ended.stderr.lines().last() {
        Some(line) => line
            .strip_prefix("audit seal: ")
            .unwrap_or_else(|| panic!("no seal at the end of {}", ended.stderr))
            .to_string(),
        None => serde_json::from_slice::<serde_json::Value>(&ended.stdout).unwrap()["audit_seal"]
            .as_str()
            .expect("a seal in the report")
            .to_string(),
    };
    let found = sarfarc::chain::verify(&text[..], None, Some(&seal)).unwrap();
    assert_eq!(
        found.status,
        sarfarc::chain::ChainStatus::Incomplete,
        "{found:?}"
    );
    assert_eq!(found.seal_matches, Some(true));
    let text = String::from_utf8(text).unwrap();
    let line = text.lines().last().unwrap();
    assert_eq!(
        line,
        format!("{},\"hash\":\"{seal}\"}}", last.strip_suffix('}').unwrap())
    );
}

/// The one hard-limit diagnostic of a stopped command, in human form.
fn assert_stopped(ended: &Ended, id: &str, says: &[&str]) {
    assert_eq!(ended.code, Some(6), "stderr={}", ended.stderr);
    assert_eq!(
        ended.stderr.matches("error[SFR-E").count(),
        1,
        "{}",
        ended.stderr
    );
    assert!(
        ended.stderr.contains(&format!("error[{id}]")),
        "{}",
        ended.stderr
    );
    for text in says {
        assert!(ended.stderr.contains(text), "`{text}` in {}", ended.stderr);
    }
    // Bounded: one diagnostic is a few hundred bytes.
    assert!(ended.stderr.len() < 4096, "{}", ended.stderr.len());
}

#[test]
fn a_worker_gives_the_output_and_exit_code_the_command_gives_without_one() {
    let dir = temp_dir("same");
    let ok = program(
        &dir,
        "ok.sfr",
        "main {\n    echo(\"one\")\n    print(\"two\")\n}\n",
    );
    let stops = program(
        &dir,
        "stops.sfr",
        "main {\n    echo(\"before\")\n    xs := [1]\n    echo(xs[3])\n}\n",
    );
    let broken = program(&dir, "broken.sfr", "main {\n    echo(nope)\n}\n");
    let missing = dir.join("missing.sfr");
    let tests = program(
        &dir,
        "tests.sfr",
        "test \"passes\" {\n    assert(1 + 1 == 2)\n}\ntest \"fails\" {\n    echo(\"said\")\n    assert(1 == 2)\n}\n",
    );
    // (command, file, extra arguments, exit code)
    let cases: Vec<(&str, &Path, Vec<&str>, i32)> = vec![
        ("run", &ok, vec![], 0),
        ("run", &ok, vec!["--output", "json"], 0),
        ("run", &stops, vec![], 1),
        ("run", &stops, vec!["--output", "json"], 1),
        ("run", &broken, vec![], 1),
        ("run", &missing, vec![], 3),
        ("check", &ok, vec![], 0),
        ("check", &broken, vec!["--output", "json"], 1),
        ("test", &tests, vec![], 1),
        ("test", &tests, vec!["--output", "json"], 1),
        ("test", &tests, vec!["--list"], 0),
        ("fmt", &ok, vec![], 0),
        ("fmt", &ok, vec!["--check"], 0),
        ("fmt", &broken, vec!["--check"], 0),
        ("run", &ok, vec!["--no-such-flag"], 2),
    ];
    for (command, file, extra, code) in cases {
        let plain = run(sarfar().arg(command).arg(file).args(&extra));
        let worker = run(sarfar()
            .arg(command)
            .arg(file)
            .args(&extra)
            .args(["--hard-seconds", "60"]));
        assert_eq!(
            plain.code,
            Some(code),
            "{command} {extra:?}: {}",
            plain.stderr
        );
        assert_eq!(worker.code, plain.code, "{command} {extra:?}");
        assert_eq!(worker.out(), plain.out(), "{command} {extra:?}");
        assert_eq!(worker.stderr, plain.stderr, "{command} {extra:?}");
    }
    // Program arguments and standard input reach the program through
    // the worker.
    let echoes = program(
        &dir,
        "echoes.sfr",
        "main {\n    echo(args())\n    echo(read_line())\n}\n",
    );
    let mut child = sarfar()
        .args(["run", "--hard-seconds", "60"])
        .arg(&echoes)
        .args(["--", "a", "--strict", "__worker"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(b"typed\n").unwrap();
    }
    let ended = finish(child);
    assert_eq!(ended.code, Some(0), "{}", ended.stderr);
    assert_eq!(
        ended.out(),
        "[\"a\", \"--strict\", \"__worker\"]\nOption.Some(value: \"typed\")\n"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_strict_run_has_a_worker_and_runs_as_before() {
    let example = workspace().join("examples").join("audited_invoice.sfr");
    let dir = temp_dir("strict");
    let strict = run(sarfar().args(["run", "--strict"]).arg(&example));
    let plain = run(sarfar().arg("run").arg(&example));
    assert_eq!(strict.code, Some(0), "{}", strict.stderr);
    assert_eq!(strict.out(), plain.out());
    assert_eq!(strict.stderr, "");
    // The review lists the hard limits of a strict run with its flags:
    // 256 MiB, 4 times the memory limit, and 3,072 times the source
    // limit; 60 s and one per million steps; twice that of elapsed time;
    // 1 MiB and 8 times the output.
    let review = run(sarfar()
        .args([
            "check",
            "--strict",
            "--max-memory",
            "64M",
            "--max-steps",
            "5000000",
        ])
        .arg(&example));
    assert_eq!(review.code, Some(0), "{}", review.stderr);
    let line = format!(
        "hard limits: --hard-memory {} --hard-seconds 65 --hard-wall-seconds 130 --hard-output {}\n",
        (256u64 << 20) + 4 * (64 << 20) + 3072 * (1 << 20),
        (1u64 << 20) + 8 * (16 << 20)
    );
    assert!(review.out().ends_with(&line), "{}", review.out());
    // Given limits win, and the JSON has the same numbers.
    let json = run(sarfar()
        .args(["check", "--strict", "--output", "json"])
        .args(["--hard-memory", "1G", "--hard-seconds", "7"])
        .args(["--hard-wall-seconds", "9", "--hard-output", "5K"])
        .arg(&example));
    let report: Report = serde_json::from_slice(&json.stdout).unwrap();
    let hard = report.review.unwrap().limits.hard.unwrap();
    assert_eq!(
        (
            hard.hard_memory,
            hard.hard_seconds,
            hard.hard_wall_seconds,
            hard.hard_output
        ),
        (1 << 30, 7, 9, 5 * 1024)
    );
    // `fmt` and `audit summarize` take `--strict` for the hard limits.
    let formatted = run(sarfar().args(["fmt", "--strict"]).arg(&example));
    assert_eq!(formatted.code, Some(0), "{}", formatted.stderr);
    assert_eq!(formatted.out(), fs::read_to_string(&example).unwrap());
    let log = dir.join("log.jsonl");
    let audited = run(sarfar()
        .args(["run", "--strict", "--audit"])
        .arg(&log)
        .arg(&example));
    assert_eq!(audited.code, Some(0), "{}", audited.stderr);
    let text = fs::read_to_string(&log).unwrap();
    assert!(text
        .lines()
        .last()
        .unwrap()
        .starts_with("{\"record\":\"end\""));
    assert!(!text.contains("aborted"), "{text}");
    let summary = run(sarfar().args(["audit", "summarize", "--strict"]).arg(&log));
    assert_eq!(summary.code, Some(0), "{}", summary.stderr);
    assert!(
        summary.out().contains("status: finished"),
        "{}",
        summary.out()
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_hard_memory_limit_stops_a_program_that_allocates_without_end() {
    let dir = temp_dir("memory");
    let grow = program(&dir, "grow.sfr", GROW);
    // No counted limit: only the worker's limit stops it, at 192 MiB of
    // heap (256 MiB less what a worker has besides its heap) or before.
    let ended = run(sarfar().args(["run", "--hard-memory", "256M"]).arg(&grow));
    assert_stopped(
        &ended,
        "SFR-E0112",
        &[
            "passed the hard memory limit of 268435456 bytes",
            "raise the limit: `--hard-memory 536870912`",
            "grow.sfr:1:1",
        ],
    );
    assert!(ended.stdout.is_empty());
    // JSON: one report with the one diagnostic, whatever the worker did.
    let json = run(sarfar()
        .args(["run", "--hard-memory", "256M", "--output", "json"])
        .arg(&grow));
    assert_eq!(json.code, Some(6));
    let report: Report = serde_json::from_slice(&json.stdout).unwrap();
    assert!(!report.ok);
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(report.diagnostics[0].id, "SFR-E0112");
    assert_eq!(report.diagnostics[0].category, sarfarc::Category::Limit);
    assert_eq!(json.stderr, "");
    // With an audit log, the log ends with the supervisor's record after
    // the one rounding the program made. (The example
    // `errors/too-much-at-once.sfr` does the same with four million
    // postings; `docs/tour.md` runs it, on a release build.)
    let example = program(
        &dir,
        "holds-too-much.sfr",
        &GROW.replacen(
            "main {\n",
            "main {\n    echo(\"the fee is {mul(money(189.90d, \"EUR\"), 0.02d, Rounding.HalfUp)}\")\n",
            1,
        ),
    );
    let log = dir.join("fees.jsonl");
    let ended = run(sarfar()
        .args(["run", "--hard-memory", "128M", "--audit"])
        .arg(&log)
        .arg(&example));
    assert_stopped(
        &ended,
        "SFR-E0112",
        &[
            "passed the hard memory limit of 134217728 bytes",
            "holds-too-much.sfr:1:1",
        ],
    );
    assert_eq!(ended.out(), "the fee is EUR 3.80\n");
    assert_ends_with(
        &log,
        "{\"record\":\"aborted\",\"seq\":3,\"reason\":\"memory\",\"diagnostic\":\"SFR-E0112\"}",
        &ended,
    );
    // With the limit raised as the fix says, the program gets further: a
    // counted limit, set below what the raised hard limit allows, is what
    // stops it now.
    let raised = run(sarfar()
        .args(["run", "--hard-memory", "536870912", "--max-memory", "32M"])
        .arg(&grow));
    assert_eq!(raised.code, Some(1), "{}", raised.stderr);
    assert!(
        raised.stderr.contains("error[SFR-E0109]"),
        "{}",
        raised.stderr
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_hard_cpu_limit_stops_a_program_that_spins() {
    let dir = temp_dir("cpu");
    let spin = program(&dir, "spin.sfr", SPIN);
    // The wall clock is far off, so the CPU limit is what is met.
    let ended = run(sarfar()
        .args(["run", "--hard-seconds", "1", "--hard-wall-seconds", "80"])
        .arg(&spin));
    // Where the kernel counts CPU time it stops the worker; elsewhere
    // the supervisor's clock does, after as many seconds.
    let how = if cfg!(any(target_os = "linux", target_os = "macos")) {
        "used more than 1 second of CPU time"
    } else {
        "ran for more than 1 second"
    };
    assert_stopped(
        &ended,
        "SFR-E0112",
        &[how, "raise the limit: `--hard-seconds 2`"],
    );
    assert!(ended.took >= Duration::from_millis(900), "{:?}", ended.took);
    // The example that never ends, as its own comment runs it.
    let example = workspace()
        .join("examples")
        .join("errors")
        .join("never-ends.sfr");
    let ended = run(sarfar().args(["run", "--hard-seconds", "1"]).arg(&example));
    assert_stopped(&ended, "SFR-E0112", &["never-ends.sfr:1:1"]);
    // Under `--strict` the counted step limit is met first, and that
    // stop is the same on every machine.
    let strict = run(sarfar()
        .args(["run", "--strict", "--max-steps", "100000"])
        .arg(&example));
    assert_eq!(strict.code, Some(1), "{}", strict.stderr);
    assert!(
        strict.stderr.contains("error[SFR-E0064]"),
        "{}",
        strict.stderr
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_wall_clock_stops_a_worker_that_waits_and_one_that_spins() {
    let dir = temp_dir("wall");
    // A read that never returns uses no CPU: only the clock ends it. The
    // test holds the other end of the pipe open.
    let wait = program(&dir, "wait.sfr", WAIT);
    let mut child = sarfar()
        .args(["run", "--hard-seconds", "60", "--hard-wall-seconds", "1"])
        .arg(&wait)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let held = child.stdin.take().unwrap();
    let ended = finish(child);
    drop(held);
    assert_stopped(
        &ended,
        "SFR-E0112",
        &[
            "did not end within 1 second of elapsed time",
            "raise the limit: `--hard-wall-seconds 2`",
        ],
    );
    assert!(ended.took >= Duration::from_millis(900), "{:?}", ended.took);
    // A busy loop with CPU seconds to spare meets the clock too.
    let spin = program(&dir, "spin.sfr", SPIN);
    let ended = run(sarfar()
        .args(["run", "--hard-seconds", "60", "--hard-wall-seconds", "1"])
        .arg(&spin));
    assert_stopped(&ended, "SFR-E0112", &["the hard wall-clock limit"]);
    // The wall clock defaults to twice the CPU seconds, so one flag
    // bounds a waiting program as well.
    let mut child = sarfar()
        .args(["run", "--hard-seconds", "1"])
        .arg(&wait)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let held = child.stdin.take().unwrap();
    let ended = finish(child);
    drop(held);
    // (Where the supervisor's clock stands in for the kernel's count of
    // CPU time, the one second is over first.)
    let how = if cfg!(any(target_os = "linux", target_os = "macos")) {
        "did not end within 2 seconds of elapsed time"
    } else {
        "ran for more than 1 second"
    };
    assert_stopped(&ended, "SFR-E0112", &[how]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_hard_output_limit_cuts_what_is_passed_on() {
    let dir = temp_dir("output");
    let print = program(&dir, "print.sfr", PRINT);
    let ended = run(sarfar().args(["run", "--hard-output", "4096"]).arg(&print));
    assert_stopped(
        &ended,
        "SFR-E0112",
        &[
            "wrote more than 4096 bytes to standard output",
            "raise the limit: `--hard-output 8192`",
        ],
    );
    // Exactly the limit was passed on, and it is the program's output.
    assert_eq!(ended.stdout.len(), 4096);
    assert!(ended.out().starts_with("0123456789"));
    // JSON output is passed on whole or not at all: a report that would
    // be cut is replaced by the report of the stop.
    let says = program(
        &dir,
        "says.sfr",
        "main {\n    repeat 200 {\n        echo(\"0123456789012345678901234567890123456789\")\n    }\n}\n",
    );
    let json = run(sarfar()
        .args(["run", "--hard-output", "4096", "--output", "json"])
        .arg(&says));
    assert_eq!(json.code, Some(6));
    let report: Report = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(report.diagnostics[0].id, "SFR-E0112");
    assert_eq!(report.stdout, "");
    // Within the limit the same program's report comes through.
    let json = run(sarfar()
        .args(["run", "--hard-output", "1M", "--output", "json"])
        .arg(&says));
    assert_eq!(json.code, Some(0), "{}", json.stderr);
    let report: Report = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(report.stdout.len(), 200 * 41);
    // The formatter's output is under the same limit.
    let formatted = run(sarfar().args(["fmt", "--hard-output", "20"]).arg(&says));
    assert_stopped(&formatted, "SFR-E0112", &["wrote more than 20 bytes"]);
    assert_eq!(formatted.stdout.len(), 20);
    // Standard error is under it as well: 100 diagnostics do not fit in
    // 2 KiB, and what is passed on stops there.
    let mut broken = String::from("main {\n");
    for i in 0..200 {
        broken.push_str(&format!("    echo(nope{i})\n"));
    }
    broken.push_str("}\n");
    let broken = program(&dir, "broken.sfr", &broken);
    let ended = run(sarfar()
        .args(["check", "--hard-output", "2048"])
        .arg(&broken));
    assert_eq!(ended.code, Some(6));
    assert!(
        ended
            .stderr
            .contains("wrote more than 2048 bytes to standard error"),
        "{}",
        ended.stderr
    );
    assert!(ended.stderr.len() < 2048 + 4096, "{}", ended.stderr.len());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn sarfar_test_reports_a_stopped_worker_in_its_own_shapes() {
    let dir = temp_dir("tests");
    let spins = program(
        &dir,
        "spins.sfr",
        "test \"quick\" {\n    assert(true)\n}\ntest \"spins\" {\n    mut n := 0\n    while true {\n        n = n + 1\n    }\n}\n",
    );
    // The step limit of a test is put out of reach, so the hard limit is
    // what stops the command.
    let limits = [
        "--timeout-steps",
        "1000000000000",
        "--hard-seconds",
        "1",
        "--hard-wall-seconds",
        "80",
    ];
    let human = run(sarfar().arg("test").args(limits).arg(&spins));
    assert_stopped(
        &human,
        "SFR-E0112",
        &["the worker process of `sarfar test`"],
    );
    let json = run(sarfar()
        .arg("test")
        .args(limits)
        .args(["--output", "json"])
        .arg(&spins));
    assert_eq!(json.code, Some(6));
    let report: TestReport = serde_json::from_slice(&json.stdout).unwrap();
    assert!(!report.ok);
    assert_eq!(report.status, TestStatus::Stopped);
    assert!(report.tests.is_empty());
    assert_eq!(report.diagnostics[0].id, "SFR-E0112");
    assert_eq!(report.exit_code(), 6);
    assert!(
        json.out().contains("\"status\": \"stopped\""),
        "{}",
        json.out()
    );
    // A directory: one suite report, with the directory as the file that
    // did not run.
    let json = run(sarfar()
        .arg("test")
        .args(limits)
        .args(["--output", "json"])
        .arg(&dir));
    assert_eq!(json.code, Some(6));
    let suite: SuiteReport = serde_json::from_slice(&json.stdout).unwrap();
    assert!(!suite.ok);
    assert_eq!(suite.files.len(), 1);
    assert_eq!(suite.files_failed, 1);
    assert_eq!(suite.files[0].report.status, TestStatus::Stopped);
    assert_eq!(suite.files[0].file, dir.display().to_string());
    // Under `--strict` the counted step limit of a test comes first, and
    // the command reports its tests as ever.
    let strict = run(sarfar()
        .args(["test", "--strict", "--timeout-steps", "100000"])
        .arg(&spins));
    assert_eq!(strict.code, Some(1), "{}", strict.stderr);
    assert!(
        strict.out().contains("test quick ... ok"),
        "{}",
        strict.out()
    );
    assert!(strict.out().contains("SFR-E0064"), "{}", strict.out());
    // `--list` reads the program too, so it has a worker as well.
    let list = run(sarfar()
        .args(["test", "--list", "--strict", "--output", "json"])
        .arg(&spins));
    assert_eq!(list.code, Some(0), "{}", list.stderr);
    assert_eq!(
        list.out().trim(),
        "{\"diagnostics\":[],\"tests\":[\"quick\",\"spins\"]}"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_audit_log_of_a_stopped_run_ends_with_the_supervisors_record() {
    let dir = temp_dir("audit");
    // One rounding, then allocation without end.
    let grows = program(
        &dir,
        "grows.sfr",
        "main {\n    tax := mul(money(10.50d, \"EUR\"), 0.19d, Rounding.HalfUp)\n    echo(tax)\n    mut xs := [0]\n    while true {\n        push(&mut xs, 1)\n    }\n}\n",
    );
    let log = dir.join("log.jsonl");
    // An older log at the same path: the worker replaces it.
    fs::write(&log, "{\"record\":\"header\",\"seq\":1,\"old\":true}\n").unwrap();
    let ended = run(sarfar()
        .args(["run", "--hard-memory", "256M", "--audit"])
        .arg(&log)
        .arg(&grows));
    assert_stopped(&ended, "SFR-E0112", &["hard memory limit"]);
    assert_eq!(ended.out(), "EUR 2.00\n");
    let text = fs::read_to_string(&log).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(text.ends_with('\n'));
    assert_eq!(lines.len(), 3, "{text}");
    assert!(lines[0].starts_with("{\"record\":\"header\",\"seq\":1,\"sarfar\""));
    assert!(lines[1].starts_with("{\"record\":\"rounding\",\"seq\":2,"));
    assert_ends_with(
        &log,
        "{\"record\":\"aborted\",\"seq\":3,\"reason\":\"memory\",\"diagnostic\":\"SFR-E0112\"}",
        &ended,
    );
    // Nothing of the program's is in the supervisor's record, and every
    // line is a record.
    for line in &lines {
        serde_json::from_str::<sarfarc::audit::AuditRecord>(line).unwrap();
    }
    // The summary says the log is incomplete, and why.
    let summary = run(sarfar().args(["audit", "summarize"]).arg(&log));
    assert_eq!(summary.code, Some(0), "{}", summary.stderr);
    assert!(
        summary.out().contains("status: incomplete (SFR-E0112)\nINCOMPLETE: the worker process passed its hard memory limit; the log ends where the run was stopped and has no totals\n"),
        "{}",
        summary.out()
    );
    let json = run(sarfar()
        .args(["audit", "summarize", "--output", "json"])
        .arg(&log));
    let summary: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(summary["status"], "incomplete");
    assert_eq!(summary["reason"], "memory");
    assert_eq!(summary["diagnostic"], "SFR-E0112");
    assert_eq!(summary["roundings"], 1);
    // Each other limit names itself in the record.
    let spin = program(&dir, "spin.sfr", SPIN);
    for (limits, reason) in [
        (
            ["--hard-seconds", "1", "--hard-wall-seconds", "80"],
            "cpu_time",
        ),
        (
            ["--hard-seconds", "60", "--hard-wall-seconds", "1"],
            "wall_clock",
        ),
    ] {
        let ended = run(sarfar()
            .arg("run")
            .args(limits)
            .arg("--audit")
            .arg(&log)
            .arg(&spin));
        assert_eq!(ended.code, Some(6), "{}", ended.stderr);
        assert_ends_with(
            &log,
            &format!("{{\"record\":\"aborted\",\"seq\":2,\"reason\":\"{reason}\",\"diagnostic\":\"SFR-E0112\"}}"),
            &ended,
        );
    }
    let print = program(&dir, "print.sfr", PRINT);
    let ended = run(sarfar()
        .args(["run", "--hard-output", "1000", "--audit"])
        .arg(&log)
        .arg(&print));
    assert_eq!(ended.code, Some(6));
    assert_ends_with(
        &log,
        "{\"record\":\"aborted\",\"seq\":2,\"reason\":\"output\",\"diagnostic\":\"SFR-E0112\"}",
        &ended,
    );
    // The supervisor ends only a log this run began. A worker that is
    // stopped before it opens its log (here, while it checks a source
    // too large for its memory) leaves an older log at that path as it
    // was, never with a record of this run added to it.
    let old = "{\"record\":\"header\",\"seq\":1,\"old\":true}\n";
    fs::write(&log, old).unwrap();
    let large = program(&dir, "large.sfr", &large_source());
    let ended = run(sarfar()
        .args(["run", "--hard-memory", "256M", "--audit"])
        .arg(&log)
        .arg(&large));
    assert_stopped(&ended, "SFR-E0112", &["hard memory limit"]);
    assert_eq!(fs::read_to_string(&log).unwrap(), old);
    assert!(!ended.stderr.contains("audit seal"), "{}", ended.stderr);
    // With no file there, the record is the whole log, which the
    // summary reads as a run that was stopped before it began.
    let fresh = dir.join("fresh.jsonl");
    let ended = run(sarfar()
        .args(["run", "--hard-memory", "256M", "--audit"])
        .arg(&fresh)
        .arg(&large));
    assert_eq!(ended.code, Some(6));
    assert_ends_with(
        &fresh,
        "{\"record\":\"aborted\",\"seq\":1,\"reason\":\"memory\",\"diagnostic\":\"SFR-E0112\",\"chain\":\"sha256-v1\"}",
        &ended,
    );
    assert_eq!(fs::read_to_string(&fresh).unwrap().lines().count(), 1);
    let summary = run(sarfar().args(["audit", "summarize"]).arg(&fresh));
    assert_eq!(summary.code, Some(0), "{}", summary.stderr);
    assert!(summary.out().contains("status: incomplete (SFR-E0112)"));
    // A program that does not check starts no log, with a worker as
    // without one: an older log stays.
    let broken = program(&dir, "broken.sfr", "main {\n    echo(nope)\n}\n");
    let ended = run(sarfar()
        .args(["run", "--hard-seconds", "60", "--audit"])
        .arg(&log)
        .arg(&broken));
    assert_eq!(ended.code, Some(1));
    assert_eq!(fs::read_to_string(&log).unwrap(), old);
    // A log named as a source file of the program is refused by the
    // worker, once it has loaded the program; the supervisor has not
    // touched the file, and adds nothing to it afterwards.
    let source = fs::read_to_string(&grows).unwrap();
    let ended = run(sarfar()
        .args(["run", "--strict", "--audit"])
        .arg(&grows)
        .arg(&grows));
    assert_eq!(ended.code, Some(3), "{}", ended.stderr);
    assert!(
        ended.stderr.contains("error[SFR-E0024]"),
        "{}",
        ended.stderr
    );
    assert!(ended.stderr.contains("a source file of the program"));
    assert_eq!(fs::read_to_string(&grows).unwrap(), source);
    fs::remove_dir_all(dir).unwrap();
}

/// A log's `aborted` record through the library: the summary's fields,
/// after an `end` record too, and a reason this version does not know.
#[test]
fn a_summary_calls_a_log_with_an_aborted_record_incomplete() {
    let header = "{\"record\":\"header\",\"seq\":1,\"sarfar\":\"0\",\"files\":[],\"limits\":{\"max_steps\":null,\"max_memory\":null,\"max_output\":null,\"max_records\":1,\"max_bytes\":1},\"strict\":false}\n";
    let end = "{\"record\":\"end\",\"seq\":2,\"status\":\"finished\",\"diagnostic\":null,\"steps\":1,\"steps_over\":0,\"memory_peak\":1,\"records\":2,\"dropped\":0}\n";
    let aborted = |seq: u32, reason: &str| {
        format!(
            "{}\n",
            serde_json::json!({"record": "aborted", "seq": seq, "reason": reason, "diagnostic": "SFR-E0113"})
        )
    };
    let finished = sarfarc::audit::summarize(&format!("{header}{end}")).unwrap();
    assert_eq!(finished.status, "finished");
    assert_eq!(finished.reason, None);
    assert!(!finished.render_human().contains("INCOMPLETE"));
    for (reason, says) in [
        ("cpu_time", "passed its hard CPU time limit"),
        ("wall_clock", "passed its hard wall-clock limit"),
        ("output", "passed its hard output limit"),
        ("crashed", "ended abnormally"),
        ("not_started", "could not be started"),
        // A log is data: an unknown reason is shown by its letters only.
        ("x\u{1b}[31m;rm -rf", "was stopped (`x31mrmrf`)"),
    ] {
        // In place of `end`, after it, and as the whole log: the three
        // places the supervisor's record can stand.
        for log in [
            format!("{header}{}", aborted(2, reason)),
            format!("{header}{end}{}", aborted(3, reason)),
            aborted(1, reason),
        ] {
            let summary = sarfarc::audit::summarize(&log).unwrap();
            assert_eq!(summary.status, "incomplete");
            assert_eq!(summary.reason.as_deref(), Some(reason));
            assert_eq!(summary.diagnostic.as_deref(), Some("SFR-E0113"));
            let human = summary.render_human();
            assert!(
                human.contains(&format!("INCOMPLETE: the worker process {says};")),
                "{human}"
            );
        }
    }
    // Nothing follows it, it does not stand for a header before other
    // records, and its number is the next one: a log edited out of
    // shape is refused, as before.
    for (log, why) in [
        (
            format!("{header}{}{end}", aborted(2, "memory")),
            "a record follows the `aborted` record",
        ),
        (
            format!("{}{}", aborted(1, "memory"), aborted(2, "memory")),
            "a record follows the `aborted` record",
        ),
        (
            format!("{header}{}", aborted(5, "memory")),
            "`seq` is 5, where 2 follows",
        ),
        (
            format!("{header}{end}{end}"),
            "a record follows the `end` record",
        ),
    ] {
        let refused = sarfarc::audit::summarize(&log).unwrap_err();
        assert!(refused.contains(why), "{refused}");
    }
    // A log that just stops, with no record of why, reads as before.
    let cut = sarfarc::audit::summarize(header).unwrap();
    assert_eq!((cut.status.as_str(), cut.reason), ("incomplete", None));
}

#[test]
fn hard_limit_flags_are_checked_before_anything_runs() {
    let dir = temp_dir("flags");
    let ok = program(&dir, "ok.sfr", "main {\n    echo(\"ran\")\n}\n");
    let cases: Vec<(Vec<&str>, &str)> = vec![
        (
            vec!["run", "--hard-memory", "100M"],
            "`--hard-memory` must be at least 128M (134217728 bytes), found `100M`",
        ),
        (
            vec!["run", "--hard-memory", "lots"],
            "`--hard-memory`: `lots` is not a size",
        ),
        (
            vec!["run", "--hard-seconds", "0"],
            "`--hard-seconds` needs a whole number of seconds above 0, found `0`",
        ),
        (
            vec!["check", "--hard-wall-seconds", "soon"],
            "`--hard-wall-seconds` needs a whole number of seconds above 0",
        ),
        (
            vec!["test", "--hard-output", "0"],
            "`--hard-output`: `0` is not a size",
        ),
        (
            vec!["run", "--hard-seconds", "1", "--hard-seconds=2"],
            "`--hard-seconds` given more than once",
        ),
        (
            vec!["fmt", "--hard-output=x"],
            "`--hard-output`: `x` is not a size",
        ),
        (
            vec!["fmt", "--max-memory", "1G"],
            "unknown option `--max-memory`",
        ),
        (
            vec!["audit", "summarize", "--hard-seconds", "x"],
            "`--hard-seconds` needs a whole number",
        ),
    ];
    for (args, says) in cases {
        let ended = run(sarfar().args(&args).arg(&ok));
        assert_eq!(ended.code, Some(2), "{args:?}: {}", ended.stderr);
        assert!(ended.stderr.contains(says), "{args:?}: {}", ended.stderr);
        assert!(ended.stdout.is_empty(), "{args:?} ran");
    }
    // Every command that reads a program takes the four flags.
    for command in [
        vec!["run"],
        vec!["check"],
        vec!["test"],
        vec!["fmt", "--check"],
    ] {
        let ended = run(sarfar()
            .args(&command)
            .args(["--hard-memory=600M", "--hard-seconds=30"])
            .args(["--hard-wall-seconds", "40", "--hard-output", "1M"])
            .arg(&ok));
        assert_eq!(ended.code, Some(0), "{command:?}: {}", ended.stderr);
    }
    let help = run(sarfar().arg("--help"));
    for flag in [
        "--hard-memory BYTES",
        "--hard-seconds N",
        "--hard-wall-seconds N",
        "--hard-output BYTES",
    ] {
        assert!(help.out().contains(flag), "{flag}");
    }
    assert!(help
        .out()
        .contains("    6    the worker process of the command was stopped"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_worker_argument_cannot_be_used_to_run_under_weaker_limits() {
    let dir = temp_dir("internal");
    let ok = program(&dir, "ok.sfr", "main {\n    echo(args())\n}\n");
    // Not a command: too few arguments, or limits that are not numbers.
    for args in [
        vec!["__worker"],
        vec!["__worker", "0", "0"],
        vec!["__worker", "0", "0", "0", "run"],
        vec!["__worker", "x", "0", "0", "0", "run"],
        vec!["__worker", "-1", "0", "0", "0", "run"],
        vec!["__worker", "0", "0", "0", "x", "run"],
    ] {
        let ended = run(sarfar().args(&args));
        assert_eq!(ended.code, Some(2), "{args:?}");
        assert!(
            ended.stderr.contains("`__worker` is internal"),
            "{}",
            ended.stderr
        );
    }
    // A strict command started as a worker with no limits, or with other
    // limits than its own flags give: refused, nothing runs.
    for limits in [["0", "0", "0", "0"], ["2147483648", "130", "9999", "0"]] {
        let ended = run(sarfar()
            .arg("__worker")
            .args(limits)
            .args(["run", "--strict"])
            .arg(&ok));
        assert_eq!(ended.code, Some(2), "{limits:?}");
        assert!(
            ended
                .stderr
                .contains("its limits are not those of the command it was given"),
            "{}",
            ended.stderr
        );
        assert!(ended.stdout.is_empty());
    }
    // Only the first argument is read as the worker's: anywhere else it
    // is a file name or a program argument.
    let ended = run(sarfar()
        .arg("run")
        .arg(&ok)
        .args(["--", "__worker", "0", "0", "0"]));
    assert_eq!(ended.code, Some(0), "{}", ended.stderr);
    assert_eq!(ended.out(), "[\"__worker\", \"0\", \"0\", \"0\"]\n");
    let ended = run(sarfar().args(["run", "__worker"]).current_dir(&dir));
    assert_eq!(ended.code, Some(3), "{}", ended.stderr);
    assert!(
        ended.stderr.contains("cannot read `__worker`"),
        "{}",
        ended.stderr
    );
    // The jobs of the servers' workers are internal as well.
    for job in ["__request", "__lsp-check"] {
        let ended = run(sarfar().args(["__worker", "0", "0", "0", "0", job]));
        assert_eq!(ended.code, Some(2), "{job}");
        assert!(ended.stderr.contains("is internal"), "{}", ended.stderr);
    }
    fs::remove_dir_all(dir).unwrap();
}

/// A source the checker, and the formatter too, needs far more than the
/// 64 MiB of heap of the smallest worker for: about 3 MiB of statements. Used where a test needs the checker itself, not
/// the program, to pass a memory limit.
fn large_source() -> String {
    let mut text = String::from("main {\n");
    let mut i = 0;
    while text.len() < 3 << 20 {
        text.push_str(&format!("    v{i} := {i} + 1\n"));
        i += 1;
    }
    text.push_str("}\n");
    text
}

#[test]
fn the_checker_and_the_formatter_are_under_the_hard_limits_too() {
    let dir = temp_dir("checker");
    let large = program(&dir, "large.sfr", &large_source());
    for command in [
        vec!["check"],
        vec!["run"],
        vec!["test"],
        vec!["fmt", "--check"],
    ] {
        let ended = run(sarfar()
            .args(&command)
            .args(["--hard-memory", "128M"])
            .arg(&large));
        assert_stopped(&ended, "SFR-E0112", &["hard memory limit"]);
    }
    // The checker bombs of the third review of the counted limits, each
    // under `--strict` with two seconds: whatever stops them (a counted
    // cap or the hard limit), the command ends in time with diagnostics
    // of bounded size and one of the two exit codes.
    let mut tuple = String::from("main {\n    t := (");
    tuple.push_str(&vec!["false"; 30].join(", "));
    tuple.push_str(")\n    match t {\n");
    for arm in 0..30 {
        let mut columns = vec!["_"; 30];
        columns[arm] = "true";
        if arm < 29 {
            columns[29] = "true";
        }
        tuple.push_str(&format!("        ({}) {{ echo(1) }}\n", columns.join(", ")));
    }
    let mut last = vec!["_"; 30];
    last[29] = "false";
    tuple.push_str(&format!(
        "        ({}) {{ echo(1) }}\n    }}\n}}\n",
        last.join(", ")
    ));
    let mut chain = String::from("main {\n    mut s := \"a\"\n");
    for _ in 0..40 {
        chain.push_str(&format!("    s = s{}\n", ".trim()".repeat(499)));
    }
    chain.push_str("    echo(s)\n}\n");
    let nested = format!("main {{\n{}{}\n}}\n", "{".repeat(900), "}".repeat(900)).repeat(1);
    for (name, text) in [
        ("tuple.sfr", tuple),
        ("chain.sfr", chain),
        ("nested.sfr", nested),
    ] {
        let file = program(&dir, name, &text);
        for command in ["check", "run", "test"] {
            let ended = run(sarfar()
                .arg(command)
                .args(["--strict", "--hard-seconds", "2", "--hard-memory", "256M"])
                .arg(&file));
            assert!(
                matches!(ended.code, Some(0 | 1 | 6)),
                "{name} {command}: {:?} {}",
                ended.code,
                ended.stderr
            );
            assert!(
                ended.took < Duration::from_secs(30),
                "{name} {command}: {:?}",
                ended.took
            );
            assert!(ended.stderr.len() < 1 << 20, "{name} {command}");
            assert!(ended.stdout.len() < 1 << 20, "{name} {command}");
            if ended.code == Some(6) {
                assert_eq!(
                    ended.stderr.matches("error[SFR-E0112]").count(),
                    1,
                    "{}",
                    ended.stderr
                );
            }
        }
        let ended = run(sarfar()
            .args([
                "fmt",
                "--strict",
                "--hard-seconds",
                "2",
                "--hard-memory",
                "256M",
            ])
            .args(["--hard-output", "64K"])
            .arg(&file));
        assert!(
            matches!(ended.code, Some(0 | 1 | 6)),
            "{name} fmt: {:?}",
            ended.code
        );
        assert!(
            ended.stdout.len() <= 64 << 10,
            "{name} fmt: {}",
            ended.stdout.len()
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

/// The process ids of the workers `parent` started and has not reaped
/// (Linux: from `/proc`).
#[cfg(target_os = "linux")]
fn children_of(parent: u32) -> Vec<u32> {
    let mut found = Vec::new();
    for entry in fs::read_dir("/proc").unwrap().flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
            continue;
        };
        // `pid (comm) state ppid ...`; the name may hold spaces.
        let after = stat.rsplit_once(')').map_or("", |(_, rest)| rest);
        let mut fields = after.split_whitespace();
        let state = fields.next().unwrap_or("");
        let ppid = fields.next().and_then(|p| p.parse::<u32>().ok());
        if ppid == Some(parent) && state != "Z" {
            found.push(pid);
        }
    }
    found
}

/// Every process whose command line names `marker` (Linux: from `/proc`).
#[cfg(target_os = "linux")]
fn processes_naming(marker: &str) -> Vec<u32> {
    let mut found = Vec::new();
    for entry in fs::read_dir("/proc").unwrap().flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(line) = fs::read(format!("/proc/{pid}/cmdline")) else {
            continue;
        };
        if String::from_utf8_lossy(&line).contains(marker) {
            found.push(pid);
        }
    }
    found
}

/// Wait until `parent` has a worker, and return its process id. A child
/// that was forked and has not yet become the worker is a copy of its
/// parent, command line included, and is waited for.
#[cfg(target_os = "linux")]
fn worker_of(parent: u32) -> u32 {
    let line = |pid: u32| fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let started = Instant::now();
    loop {
        if let Some(pid) = children_of(parent).first() {
            let own = line(*pid);
            if !own.is_empty() && own != line(parent) {
                return *pid;
            }
        }
        assert!(started.elapsed() < PATIENCE, "no worker was started");
        std::thread::sleep(Duration::from_millis(5));
    }
}

// Linux only: the test sends a signal to the worker, which it finds
// through `/proc`. On Windows there are no signals: a worker that dies
// there ends with an exit code no command gives, which is `SFR-E0113`
// by the same rule (`hard::exit_stop`, unit-tested on every platform).
#[cfg(target_os = "linux")]
#[test]
fn a_worker_that_dies_is_a_diagnostic_not_a_dead_command() {
    let dir = temp_dir("dies");
    let spin = program(&dir, "spin.sfr", SPIN);
    let log = dir.join("log.jsonl");
    // (Not SIGSEGV: Rust's own handler for it, which tells a stack
    // overflow from another fault, lets one that is sent from outside
    // pass once.)
    for (signal, says, json) in [
        ("-ABRT", "ended abnormally (signal 6, SIGABRT", false),
        ("-TERM", "ended abnormally (signal 15, SIGTERM", true),
        ("-KILL", "ended abnormally (signal 9, SIGKILL", false),
    ] {
        // Not the log of the signal before: its length would end the wait
        // below before this worker has opened its own.
        let _ = fs::remove_file(&log);
        let mut command = sarfar();
        command
            .args(["run", "--hard-seconds", "60", "--audit"])
            .arg(&log);
        if json {
            command.args(["--output", "json"]);
        }
        let child = command
            .arg(&spin)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let worker = worker_of(child.id());
        // Let the worker open its log, so the record is the second.
        let started = Instant::now();
        while fs::metadata(&log).map_or(0, |m| m.len()) == 0 && started.elapsed() < PATIENCE {
            std::thread::sleep(Duration::from_millis(5));
        }
        let sent = Command::new("kill")
            .args([signal, &worker.to_string()])
            .status()
            .unwrap();
        assert!(sent.success());
        let ended = finish(child);
        assert_eq!(ended.code, Some(6), "{signal}: {}", ended.stderr);
        if json {
            let report: Report = serde_json::from_slice(&ended.stdout).unwrap();
            assert_eq!(report.diagnostics.len(), 1);
            assert_eq!(report.diagnostics[0].id, "SFR-E0113");
            assert_eq!(report.diagnostics[0].category, sarfarc::Category::Internal);
            assert!(report.diagnostics[0].message.contains(says));
        } else {
            assert_stopped(&ended, "SFR-E0113", &[says, "Do not use partial output"]);
        }
        // No core file was left, and the log says the worker crashed.
        assert!(!dir.join("core").exists());
        assert_ends_with(
            &log,
            "{\"record\":\"aborted\",\"seq\":2,\"reason\":\"crashed\",\"diagnostic\":\"SFR-E0113\"}",
            &ended,
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

// Linux only: there the kernel enforces a limit on address space, and
// `sh` sets one for the command (`ulimit -v`, in KiB).
#[cfg(target_os = "linux")]
#[test]
fn an_outer_address_space_limit_is_kept_and_never_a_panic() {
    let dir = temp_dir("outer");
    let ok = program(&dir, "ok.sfr", "main {\n    echo(\"ran\")\n}\n");
    let grow = program(&dir, "grow.sfr", GROW);
    let under = |kib: u32, args: &str, file: &Path| {
        run(Command::new("sh")
            .arg("-c")
            .arg(format!("ulimit -v {kib} && exec \"$0\" {args} \"$1\""))
            .arg(env!("CARGO_BIN_EXE_sarfar"))
            .arg(file))
    };
    // Less than `sarfar` starts in at all: the supervisor itself says
    // so and starts no worker (exit 3), as every command does.
    let ended = under(60_000, "run --strict", &ok);
    assert_eq!(ended.code, Some(3), "{}", ended.stderr);
    assert!(
        ended
            .stderr
            .contains("needs at least 80 MiB of address space"),
        "{}",
        ended.stderr
    );
    assert!(!ended.stderr.contains("panicked"), "{}", ended.stderr);
    assert!(ended.stdout.is_empty());
    // An outer limit that leaves room is kept: the worker never raises
    // a limit, and the program runs.
    let ended = under(1_000_000, "run --strict", &ok);
    assert_eq!(ended.code, Some(0), "{}", ended.stderr);
    assert_eq!(ended.out(), "ran\n");
    // A worker's own limit above the outer one does not lift it: the
    // program that allocates without end is stopped under the outer
    // 400 MB, and reported as a stop for memory.
    let ended = under(400_000, "run --hard-memory 4G", &grow);
    assert_stopped(
        &ended,
        "SFR-E0112",
        &["memory limit of 409600000 bytes that is set outside `sarfar`"],
    );
    assert!(!ended.stderr.contains("panicked"), "{}", ended.stderr);
    fs::remove_dir_all(dir).unwrap();
}

// Linux only: workers are counted through `/proc`, and a worker is
// killed with its supervisor by `PR_SET_PDEATHSIG`, which only Linux
// has. Elsewhere a worker whose supervisor is killed ends at its own
// limits, or at its next write to the closed pipe.
#[cfg(target_os = "linux")]
#[test]
fn no_worker_is_left_behind() {
    let dir = temp_dir("leaks");
    let marker = dir.display().to_string();
    let spin = program(&dir, "spin.sfr", SPIN);
    let grow = program(&dir, "grow.sfr", GROW);
    let print = program(&dir, "print.sfr", PRINT);
    // Several supervised commands at once, each stopped by a limit of
    // its own worker: no state is shared between them.
    let commands: Vec<(Vec<&str>, &Path)> = vec![
        (vec!["--hard-seconds", "1"], &spin),
        (
            vec!["--hard-seconds", "60", "--hard-wall-seconds", "1"],
            &spin,
        ),
        (vec!["--hard-memory", "256M"], &grow),
        (vec!["--hard-output", "100000"], &print),
        (vec!["--hard-seconds", "1"], &spin),
        (vec!["--hard-memory", "256M"], &grow),
    ];
    let children: Vec<Child> = commands
        .iter()
        .map(|(limits, file)| {
            sarfar()
                .arg("run")
                .args(limits)
                .arg(file)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .collect();
    for child in children {
        let ended = finish(child);
        assert_eq!(ended.code, Some(6), "{}", ended.stderr);
        assert_eq!(ended.stderr.matches("error[SFR-E0112]").count(), 1);
    }
    assert_eq!(processes_naming(&marker), Vec::<u32>::new());
    // A supervisor that is killed takes its worker with it.
    let mut child = sarfar()
        .args(["run", "--hard-seconds", "60"])
        .arg(&spin)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let worker = worker_of(child.id());
    child.kill().unwrap();
    child.wait().unwrap();
    let started = Instant::now();
    while processes_naming(&marker).contains(&worker) {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the worker lives on"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    fs::remove_dir_all(dir).unwrap();
}

// Unix only: a closed pipe is how a reader that went away looks there.
#[cfg(unix)]
#[test]
fn a_reader_that_goes_away_ends_the_command_quietly() {
    let dir = temp_dir("pipe");
    let print = program(&dir, "print.sfr", PRINT);
    // Exit code 141 and nothing on standard error, as every command ends
    // when its pipe is closed (`sarfar check ... | head`); the worker,
    // which would write for ever, is stopped.
    let mut child = sarfar()
        .args(["run", "--hard-seconds", "60"])
        .arg(&print)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Read a little, then close the pipe.
    let mut out = child.stdout.take().unwrap();
    let mut some = [0u8; 100];
    out.read_exact(&mut some).unwrap();
    drop(out);
    let mut err = child.stderr.take().unwrap();
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > PATIENCE {
            let _ = child.kill();
            panic!("the command did not end");
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let mut stderr = String::new();
    err.read_to_string(&mut stderr).unwrap();
    assert_eq!(status.code(), Some(141), "{stderr}");
    assert_eq!(stderr, "");
    // No worker is left writing into the closed pipe.
    #[cfg(target_os = "linux")]
    {
        let started = Instant::now();
        while !processes_naming(&dir.display().to_string()).is_empty() {
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "a worker lives on"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

/// A file of entries: one that returns, one whose `Result` is an `Err`
/// for a negative number, one that never returns, and one that takes a
/// secret and never returns.
const ENTRIES: &str = "@entry\ndouble(n: int) -> int {\n    echo(\"doubling\")\n    return n + n\n}\n\n@entry\nroot(n: int) -> Result[int, string] {\n    if n < 0 {\n        return Result.Err(error: \"negative\")\n    }\n    return Result.Ok(value: n)\n}\n\n@entry\nforever(n: int) -> int {\n    mut m := n\n    while true {\n        m = m + 1\n    }\n    return m\n}\n\n@entry\nhold(account: secret[string], n: int) -> int {\n    mut m := n\n    while account != secret(\"\") {\n        m = m + 1\n    }\n    return m\n}\n";

/// Run `command` with `input` on its standard input.
fn run_with_input(command: &mut Command, input: &str) -> Ended {
    use std::io::Write;
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        // A command that does not read its input closes the pipe.
        let _ = stdin.write_all(input.as_bytes());
    }
    finish(child)
}

#[test]
fn a_call_through_a_worker_is_the_call_byte_for_byte() {
    let dir = temp_dir("call");
    let entries = program(&dir, "entries.sfr", ENTRIES);
    let file = dir.join("args.json");
    // (function, arguments, exit code): a result, an `Err` of the
    // function's `Result` (4), arguments refused (5), no entry (5).
    let calls = [
        ("double", "{\"n\": 21}", 0),
        ("root", "{\"n\": 9}", 0),
        ("root", "{\"n\": -9}", 4),
        ("double", "{\"n\": \"21\"}", 5),
        ("double", "{\"n\": 21, \"n\": 22}", 5),
        ("nothing", "{}", 5),
    ];
    for (function, arguments, code) in calls {
        fs::write(&file, arguments).unwrap();
        let equals = format!("--args={arguments}");
        // Every way the arguments are given, in both output forms.
        let routes: [Vec<&str>; 4] = [
            vec!["--args", arguments],
            vec![&equals],
            vec!["--args-file", file.to_str().unwrap()],
            vec!["--args-stdin"],
        ];
        for route in &routes {
            for output in [&[][..], &["--output", "json"][..]] {
                let call = |limits: &[&str]| {
                    run_with_input(
                        sarfar()
                            .arg("call")
                            .arg(&entries)
                            .arg(function)
                            .args(route)
                            .args(output)
                            .args(limits),
                        arguments,
                    )
                };
                let plain = call(&[]);
                let worker = call(&["--hard-seconds", "60"]);
                let what = format!("{function} {route:?} {output:?}");
                assert_eq!(plain.code, Some(code), "{what}: {}", plain.stderr);
                assert_eq!(worker.code, plain.code, "{what}");
                assert_eq!(worker.out(), plain.out(), "{what}");
                assert_eq!(worker.stderr, plain.stderr, "{what}");
            }
        }
    }
    // The result alone is on standard output, as the call wrote it.
    let ended = run(sarfar().args(["call", "--strict"]).arg(&entries).args([
        "double",
        "--args",
        "{\"n\": 21}",
    ]));
    assert_eq!(ended.code, Some(0), "{}", ended.stderr);
    assert_eq!(ended.out(), "42\n");
    assert_eq!(ended.stderr, "doubling\n");
    // The list of entries reads the program too, so it has a worker.
    let plain = run(sarfar().arg("call").arg(&entries).arg("--list"));
    let worker = run(sarfar()
        .arg("call")
        .arg(&entries)
        .args(["--list", "--strict"]));
    assert_eq!(plain.code, Some(0), "{}", plain.stderr);
    assert_eq!((worker.code, worker.out()), (plain.code, plain.out()));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_call_whose_worker_is_stopped_reports_it_in_the_calls_shapes() {
    let dir = temp_dir("call-stopped");
    let entries = program(&dir, "entries.sfr", ENTRIES);
    let limits = ["--hard-seconds", "1", "--hard-wall-seconds", "80"];
    let human = run(sarfar()
        .arg("call")
        .arg(&entries)
        .args(["forever", "--args", "{\"n\": 1}"])
        .args(limits));
    assert_stopped(
        &human,
        "SFR-E0112",
        &["the worker process of `sarfar call`", "entries.sfr:1:1"],
    );
    assert!(human.stdout.is_empty());
    // JSON: the call's report, with status `stopped` and no result.
    let json = run(sarfar()
        .arg("call")
        .arg(&entries)
        .args(["forever", "--args", "{\"n\": 1}", "--output", "json"])
        .args(limits));
    assert_eq!(json.code, Some(6));
    let report: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["status"], "stopped");
    assert_eq!(report["function"], "forever");
    assert_eq!(report["result"], serde_json::Value::Null);
    assert_eq!(report["stdout"], "");
    assert_eq!(report["diagnostics"].as_array().unwrap().len(), 1);
    assert_eq!(report["diagnostics"][0]["id"], "SFR-E0112");
    assert_eq!(json.stderr, "");
    // Under `--strict` the counted step limit of the call is met first:
    // the program's stop, status `failed`, exit code 1.
    let strict = run(sarfar()
        .arg("call")
        .arg(&entries)
        .args(["forever", "--args", "{\"n\": 1}", "--output", "json"])
        .args(["--strict", "--max-steps", "100000"]));
    assert_eq!(strict.code, Some(1), "{}", strict.stderr);
    let report: serde_json::Value = serde_json::from_slice(&strict.stdout).unwrap();
    assert_eq!(report["status"], "failed");
    assert_eq!(report["diagnostics"][0]["id"], "SFR-E0064");
    // The list, of a source the smallest worker cannot read: the list's
    // report, with no entry.
    let large = program(&dir, "large.sfr", &large_source());
    let list = run(sarfar().arg("call").arg(&large).args([
        "--list",
        "--output",
        "json",
        "--hard-memory",
        "128M",
    ]));
    assert_eq!(list.code, Some(6), "{}", list.stderr);
    let report: serde_json::Value = serde_json::from_slice(&list.stdout).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["entries"], serde_json::json!([]));
    assert_eq!(report["diagnostics"][0]["id"], "SFR-E0112");
    // The audit log of a call that is stopped ends as a run's does.
    let log = dir.join("call.jsonl");
    let ended = run(sarfar()
        .arg("call")
        .arg(&entries)
        .args(["forever", "--args", "{\"n\": 1}", "--audit"])
        .arg(&log)
        .args(limits));
    assert_eq!(ended.code, Some(6), "{}", ended.stderr);
    let text = fs::read_to_string(&log).unwrap();
    assert!(
        text.starts_with("{\"record\":\"header\",\"seq\":1,"),
        "{text}"
    );
    assert_ends_with(
        &log,
        "{\"record\":\"aborted\",\"seq\":2,\"reason\":\"cpu_time\",\"diagnostic\":\"SFR-E0112\"}",
        &ended,
    );
    fs::remove_dir_all(dir).unwrap();
}

// Linux only: another process's command line and environment are read
// from `/proc`. Everywhere the arguments take the same way, a pipe.
#[cfg(target_os = "linux")]
#[test]
fn the_arguments_of_a_call_are_not_on_the_workers_command_line() {
    let dir = temp_dir("call-secret");
    let entries = program(&dir, "entries.sfr", ENTRIES);
    let arguments = format!("{{\"account\": \"{}\", \"n\": 1}}", canary::CANARY);
    for route in [
        vec!["--args".to_string(), arguments.clone()],
        vec![format!("--args={arguments}")],
    ] {
        // The call holds the secret and never returns, so its worker is
        // there to be looked at; its supervisor is killed afterwards,
        // which takes the worker with it.
        let mut child = sarfar()
            .arg("call")
            .arg(&entries)
            .arg("hold")
            .args(&route)
            .args(["--hard-seconds", "60"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let worker = worker_of(child.id());
        let read = |what: &str| {
            String::from_utf8_lossy(&fs::read(format!("/proc/{worker}/{what}")).unwrap())
                .replace('\0', " ")
        };
        let line = read("cmdline");
        let environment = read("environ");
        child.kill().unwrap();
        child.wait().unwrap();
        // The worker got the command, without the arguments' text.
        assert!(line.contains("__worker"), "{line}");
        assert!(line.contains(" call "), "{line}");
        assert!(line.contains(" hold "), "{line}");
        assert!(line.contains("--args-stdin"), "{line}");
        assert!(!line.contains("account"), "{line}");
        canary::assert_absent(&line, "the worker's command line");
        canary::assert_absent(&environment, "the worker's environment");
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn no_supervised_command_shows_the_canary() {
    let dir = temp_dir("canary");
    let grant = format!("--allow-env={}", canary::VAR);
    let mut commands = 0;
    for program in canary::corpus() {
        let action = if program.tests { "test" } else { "run" };
        // Through a worker that ends by itself: what the command shows
        // is what it shows without one.
        let mut seen = String::new();
        for output in [&[][..], &["--output", "json"][..]] {
            let ended = run(sarfar()
                .args([action, &grant, "--hard-seconds", "60"])
                .args(output)
                .arg(&program.path)
                .env(canary::VAR, canary::CANARY));
            assert!(matches!(ended.code, Some(0 | 1)), "{}", program.name);
            seen.push_str(&ended.out());
            seen.push_str(&ended.stderr);
            commands += 1;
        }
        if program.reveals {
            canary::assert_present(&seen, &program.name);
        } else {
            canary::assert_absent(&seen, &program.name);
        }
        // Through a worker that is stopped (it may pass on one byte of
        // output): the supervisor's diagnostic and report hold nothing
        // of the program's, whatever the program does with the secret.
        for output in [&[][..], &["--output", "json"][..]] {
            let ended = run(sarfar()
                .args([action, &grant, "--hard-output", "1"])
                .args(output)
                .arg(&program.path)
                .env(canary::VAR, canary::CANARY));
            let all = format!("{}{}", ended.out(), ended.stderr);
            canary::assert_absent(&all, &format!("{} with one byte of output", program.name));
            commands += 1;
        }
        // Calls with the secret in the arguments, by the way that puts
        // it on the supervisor's own command line.
        for (function, arguments) in canary::calls(&program) {
            for output in [&[][..], &["--output", "json"][..]] {
                let ended = run(sarfar()
                    .arg("call")
                    .arg(&program.path)
                    .arg(&function)
                    .args(["--args", &arguments, "--hard-seconds", "60"])
                    .args(output));
                let all = format!("{}{}", ended.out(), ended.stderr);
                canary::assert_absent(&all, &format!("{} {function}", program.name));
                commands += 1;
            }
        }
    }
    assert!(commands >= 100, "{commands}");
    // A program that holds the secret when its worker is stopped, for
    // memory and for time, with an audit log: nothing of the secret is
    // in what the supervisor writes or in the log it ends.
    let holds = program_text_holding_the_secret();
    let file = program(&dir, "holds.sfr", &holds);
    let log = dir.join("holds.jsonl");
    for limits in [
        ["--hard-memory", "256M", "--hard-seconds", "60"],
        ["--hard-memory", "4G", "--hard-seconds", "1"],
    ] {
        for output in [&[][..], &["--output", "json"][..]] {
            let ended = run(sarfar()
                .args(["run", &grant, "--audit"])
                .arg(&log)
                .args(limits)
                .args(output)
                .arg(&file)
                .env(canary::VAR, canary::CANARY));
            assert_eq!(ended.code, Some(6), "{}", ended.stderr);
            let text = fs::read_to_string(&log).unwrap();
            assert!(text.contains("\"record\":\"aborted\""), "{text}");
            let all = format!("{}{}{text}", ended.out(), ended.stderr);
            canary::assert_absent(&all, "a stopped worker that held the secret");
        }
    }
    // A stopped call with the secret in its arguments, in both forms.
    let entries = program(&dir, "entries.sfr", ENTRIES);
    let arguments = format!("{{\"account\": \"{}\", \"n\": 1}}", canary::CANARY);
    for output in [&[][..], &["--output", "json"][..]] {
        let ended = run(sarfar()
            .arg("call")
            .arg(&entries)
            .args(["hold", "--args", &arguments, "--audit"])
            .arg(&log)
            .args(["--hard-seconds", "1", "--hard-wall-seconds", "80"])
            .args(output));
        assert_eq!(ended.code, Some(6), "{}", ended.stderr);
        let text = fs::read_to_string(&log).unwrap();
        let all = format!("{}{}{text}", ended.out(), ended.stderr);
        canary::assert_absent(&all, "a stopped call that held the secret");
    }
    fs::remove_dir_all(dir).unwrap();
}

/// A program that reads the canary as a secret, shows it masked, and
/// then grows a list of copies of it without end (and so also never
/// ends).
fn program_text_holding_the_secret() -> String {
    format!(
        "@allow(env: \"{var}\")\n\nmain {{\n    s := env_secret(\"{var}\").expect(\"the canary is set\")\n    echo(mask(s, 4))\n    mut held := [mask(s, 4)]\n    more := repeated(\"x\", 4096)\n    while s != secret(\"\") {{\n        push(&mut held, mask(s, 4) + more)\n    }}\n}}\n",
        var = canary::VAR
    )
}

// ------------------------------------------ the fourth review's findings

/// Run `script` with `sh`, `$S` the binary, in `dir`.
#[cfg(unix)]
fn shell(dir: &Path, script: &str) -> Ended {
    run(Command::new("sh")
        .args(["-c", script])
        .env("S", env!("CARGO_BIN_EXE_sarfar"))
        .current_dir(dir))
}

/// Started with `SIGCHLD` ignored, as some service managers do it, the
/// supervisor still learns how its worker ended.
#[cfg(unix)]
#[test]
fn an_ignored_sigchld_does_not_hide_how_the_worker_ended() {
    let dir = temp_dir("sigchld");
    program(&dir, "p.sfr", "main {\n    echo(\"done\")\n}\n");
    let ended = shell(&dir, "trap '' CHLD; exec \"$S\" run --strict p.sfr");
    assert_eq!(ended.code, Some(0), "{}", ended.stderr);
    assert_eq!(ended.out(), "done\n");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_time_limit_past_the_clocks_range_is_no_deadline_and_no_panic() {
    let dir = temp_dir("eternity");
    let file = program(&dir, "p.sfr", "main {\n    echo(\"done\")\n}\n");
    for value in ["9000000000000000000", "18446744073709551615"] {
        for flag in ["--hard-seconds", "--hard-wall-seconds"] {
            let ended = run(sarfar().args(["run", "--strict", flag, value]).arg(&file));
            assert_eq!(ended.code, Some(0), "{flag} {value}: {}", ended.stderr);
            assert_eq!(ended.out(), "done\n");
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

/// A report that could not be written is not a success.
#[cfg(target_os = "linux")]
#[test]
fn a_full_disk_is_an_io_error_with_a_worker_and_without_one() {
    let dir = temp_dir("full");
    program(&dir, "p.sfr", "main {\n    echo(\"done\")\n}\n");
    for command in [
        "run p.sfr",
        "run --strict p.sfr",
        "run --strict --output json p.sfr",
        "check --strict --output json p.sfr",
        "test --strict --output json p.sfr",
    ] {
        let ended = shell(&dir, &format!("exec \"$S\" {command} > /dev/full"));
        assert_eq!(ended.code, Some(3), "{command}: {}", ended.stderr);
        assert!(
            ended.stderr.contains("cannot write standard output"),
            "{command}: {}",
            ended.stderr
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

/// A slip on the command line of a call never shows its arguments.
#[test]
fn a_usage_error_of_a_call_does_not_quote_the_arguments() {
    let file = "examples/calling.sfr";
    for args in [
        vec!["call", file, "vat", r#"{"account": "CANARY77"}"#],
        vec!["call", file, r#"{"account": "CANARY77"}"#],
        vec!["call", file, "vat", r#"--arg={"account": "CANARY77"}"#],
        vec!["call", file, "vat", r#"--{"account": "CANARY77"}"#],
    ] {
        let ended = run(sarfar().args(&args).current_dir(workspace()));
        assert_eq!(ended.code, Some(2), "{args:?}");
        assert!(!ended.stderr.contains("CANARY77"), "{}", ended.stderr);
    }
}

#[cfg(unix)]
#[test]
fn arguments_that_are_not_utf_8_are_not_quoted() {
    use std::os::unix::ffi::OsStrExt;
    let text = std::ffi::OsStr::from_bytes(b"{\"a\":\"CANARY77\xff\"}");
    let mut joined = std::ffi::OsString::from("--args=");
    joined.push(text);
    for args in [vec!["--args".into(), text.to_os_string()], vec![joined]] {
        let ended = run(sarfar()
            .args(["call", "examples/calling.sfr", "vat"])
            .args(args)
            .current_dir(workspace()));
        assert_eq!(ended.code, Some(2));
        assert!(!ended.stderr.contains("CANARY77"), "{}", ended.stderr);
        assert!(
            ended
                .stderr
                .contains("the value of `--args` is not valid UTF-8 at byte 14"),
            "{}",
            ended.stderr
        );
    }
}

/// An outer limit that is lower stays, a soft one too, and the
/// diagnostic says whose limit it was.
#[cfg(target_os = "linux")]
#[test]
fn an_outer_soft_limit_is_not_raised_and_is_named_as_outside() {
    let dir = temp_dir("outer-soft");
    program(&dir, "spin.sfr", SPIN);
    program(&dir, "grow.sfr", GROW);
    let ended = shell(
        &dir,
        "ulimit -St 1; exec \"$S\" run --hard-seconds 60 spin.sfr",
    );
    assert_stopped(
        &ended,
        "SFR-E0112",
        &["1 second of CPU time", "set outside `sarfar`", "ulimit -t"],
    );
    // 600 MiB: a debug build's stacks fit too.
    let ended = shell(
        &dir,
        "ulimit -Sv 614400; exec \"$S\" run --hard-memory 8G --hard-seconds 60 grow.sfr",
    );
    assert_stopped(
        &ended,
        "SFR-E0112",
        &["memory limit of 629145600 bytes", "set outside `sarfar`"],
    );
    fs::remove_dir_all(dir).unwrap();
}

/// A run that ended in time is not reported as timed out because its
/// output is read late.
#[cfg(unix)]
#[test]
fn a_slow_reader_does_not_turn_a_finished_run_into_a_stopped_one() {
    let dir = temp_dir("slow-reader");
    program(
        &dir,
        "p.sfr",
        "main {\n    for i in 0..2000 {\n        echo(\"0123456789012345678901234567890123456789012345678\")\n    }\n}\n",
    );
    let ended = shell(
        &dir,
        "{ \"$S\" run --hard-wall-seconds 3 p.sfr; echo $? > code; } | { sleep 5; wc -c; }; cat code",
    );
    assert_eq!(
        ended.out().split_whitespace().collect::<Vec<_>>(),
        ["100000", "0"],
        "{}",
        ended.stderr
    );
    fs::remove_dir_all(dir).unwrap();
}

/// A worker whose supervisor is gone before it starts does no work.
#[cfg(unix)]
#[test]
fn a_worker_without_the_supervisor_that_started_it_does_nothing() {
    let dir = temp_dir("orphan");
    let file = program(&dir, "p.sfr", "main {\n    echo(\"done\")\n}\n");
    // Not this process's id, and of a process that cannot have started it.
    let ended = run(sarfar()
        .args(["__worker", "0", "0", "0", "4294967295", "run"])
        .arg(&file));
    assert_eq!(ended.code, Some(113), "{}", ended.stderr);
    assert!(ended.stdout.is_empty());
    let own = std::process::id().to_string();
    let ended = run(sarfar()
        .args(["__worker", "0", "0", "0", &own, "run"])
        .arg(&file));
    assert_eq!(ended.out(), "done\n", "{}", ended.stderr);
    fs::remove_dir_all(dir).unwrap();
}

/// The audit log of a run whose reader went away says that it was stopped.
#[cfg(unix)]
#[test]
fn the_audit_log_of_a_run_with_a_closed_pipe_says_so() {
    let dir = temp_dir("closed-audit");
    program(&dir, "p.sfr", PRINT);
    let ended = shell(
        &dir,
        "\"$S\" run --hard-wall-seconds 60 --audit log.jsonl p.sfr | head -n 1; tail -n 1 log.jsonl; \"$S\" audit summarize log.jsonl",
    );
    assert!(
        ended
            .out()
            .contains("\"reason\":\"output_closed\",\"diagnostic\":\"SFR-E0113\""),
        "{}",
        ended.out()
    );
    assert!(ended.out().contains("INCOMPLETE"), "{}", ended.out());
    fs::remove_dir_all(dir).unwrap();
}

/// A log file named `--args` does not put the arguments on the worker's
/// command line.
#[cfg(target_os = "linux")]
#[test]
fn only_the_flag_itself_is_taken_for_the_arguments() {
    let dir = temp_dir("args-name");
    program(
        &dir,
        "p.sfr",
        "@entry\nspin(account: secret[string]) -> int {\n    mut n := 0\n    while true {\n        n = n + 1\n    }\n    return n\n}\n",
    );
    let mut child = sarfar()
        .args(["call", "--hard-seconds", "60", "p.sfr", "spin"])
        .args(["--audit", "--args", "--args"])
        .arg(r#"{"account": "CANARY77"}"#)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let worker = worker_of(child.id());
    let line = fs::read(format!("/proc/{worker}/cmdline")).unwrap();
    let _ = child.kill();
    let _ = child.wait();
    let line = String::from_utf8_lossy(&line).replace('\0', " ");
    assert!(
        line.contains("__worker") && line.contains("--args-stdin"),
        "{line}"
    );
    assert!(!line.contains("CANARY77"), "{line}");
    fs::remove_dir_all(dir).unwrap();
}
