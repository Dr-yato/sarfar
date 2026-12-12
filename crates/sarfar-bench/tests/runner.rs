//! v0.49: the benchmark runner's logic, with a fake executor, so no test
//! starts `sarfar` or times a benchmark (the one process test runs shell
//! scripts). The full suite never runs under `cargo test`.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::time::Duration;

use sarfar_bench::{
    changed_paths, check_output, cpu_model, markdown, os_pretty_name, parse_args, parse_loadavg,
    result_stem, run_suite, utc_timestamp, verify_suite, BenchError, Exec, Git, Implementation,
    Machine, Options, Outcome, Results, Settings, Suite, Timing, Toolchain,
};

const SUITE: &str = r#"{
  "programs": [
    { "name": "alpha", "exercises": "loops", "size": 1000, "checksum": "42",
      "smoke_size": 5, "smoke_checksum": "7" },
    { "name": "beta", "exercises": "strings", "size": 20, "checksum": "USD 1.00",
      "smoke_size": 2, "smoke_checksum": "USD 0.10" }
  ]
}"#;

fn suite() -> Suite {
    Suite::parse(SUITE).expect("the test suite parses")
}

fn ok(stdout: &str, ms: u64) -> Outcome {
    Outcome {
        wall: Duration::from_millis(ms),
        success: true,
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

/// Answers every run with the checksum the suite expects at that size, and
/// a wall time taken from a queue per implementation and program (1 ms once
/// it is empty). `wrong` makes the n-th call (from 0) print a wrong result.
struct FakeExec {
    suite: Suite,
    times: HashMap<(Implementation, String), VecDeque<u64>>,
    wrong: Option<usize>,
    calls: Vec<(Implementation, String, u64)>,
}

impl FakeExec {
    fn new() -> Self {
        FakeExec {
            suite: suite(),
            times: HashMap::new(),
            wrong: None,
            calls: Vec::new(),
        }
    }

    fn times(mut self, implementation: Implementation, program: &str, ms: &[u64]) -> Self {
        self.times.insert(
            (implementation, program.to_string()),
            ms.iter().copied().collect(),
        );
        self
    }
}

impl Exec for FakeExec {
    fn run(
        &mut self,
        implementation: Implementation,
        program: &str,
        size: u64,
    ) -> io::Result<Outcome> {
        let call = self.calls.len();
        self.calls.push((implementation, program.to_string(), size));
        let p = self
            .suite
            .programs
            .iter()
            .find(|p| p.name == program)
            .expect("a program of the suite");
        let checksum = if size == p.smoke_size {
            p.smoke_checksum.clone()
        } else {
            p.checksum.clone()
        };
        let ms = self
            .times
            .get_mut(&(implementation, program.to_string()))
            .and_then(|queue| queue.pop_front())
            .unwrap_or(1);
        if self.wrong == Some(call) {
            return Ok(ok("41", ms));
        }
        Ok(ok(&format!("{checksum}\n"), ms))
    }
}

// --- checking one run ------------------------------------------------------

#[test]
fn the_expected_checksum_passes_with_its_line_end() {
    assert!(check_output("alpha", Implementation::Sarfar, 1000, "42", &ok("42\n", 5)).is_ok());
    assert!(check_output("alpha", Implementation::Rust, 1000, "42", &ok("42\r\n", 5)).is_ok());
}

#[test]
fn a_wrong_checksum_is_refused() {
    let err = check_output("alpha", Implementation::Sarfar, 1000, "42", &ok("41\n", 5))
        .expect_err("a wrong checksum must be refused");
    match &err {
        BenchError::Mismatch {
            program,
            implementation,
            size,
            expected,
            actual,
        } => {
            assert_eq!(program, "alpha");
            assert_eq!(*implementation, Implementation::Sarfar);
            assert_eq!(*size, 1000);
            assert_eq!(expected, "42");
            assert_eq!(actual, "41");
        }
        other => panic!("expected a mismatch, got {other:?}"),
    }
    let message = err.to_string();
    assert!(message.contains("alpha"), "{message}");
    assert!(message.contains("expected `42`"), "{message}");
    assert!(message.contains("printed `41`"), "{message}");
}

#[test]
fn extra_output_is_a_wrong_checksum() {
    let err = check_output(
        "alpha",
        Implementation::Rust,
        1000,
        "42",
        &ok("42\n42\n", 5),
    )
    .expect_err("two lines are not the checksum");
    assert!(matches!(err, BenchError::Mismatch { .. }));
    let err = check_output("alpha", Implementation::Rust, 1000, "42", &ok("", 5))
        .expect_err("no output is not the checksum");
    assert!(matches!(err, BenchError::Mismatch { .. }));
}

#[test]
fn a_failed_run_is_refused_even_with_the_right_output() {
    let outcome = Outcome {
        wall: Duration::from_millis(5),
        success: false,
        stdout: "42\n".into(),
        stderr: "error[SFR-E0020]: overflow\n".into(),
    };
    let err = check_output("alpha", Implementation::Sarfar, 1000, "42", &outcome)
        .expect_err("a run that failed must be refused");
    match &err {
        BenchError::Failed {
            program, stderr, ..
        } => {
            assert_eq!(program, "alpha");
            assert!(stderr.contains("SFR-E0020"));
        }
        other => panic!("expected a failed run, got {other:?}"),
    }
}

// --- statistics ------------------------------------------------------------

#[test]
fn median_min_and_max_of_an_odd_number_of_runs() {
    let t = Timing::from_samples(vec![30.0, 10.0, 20.0, 50.0, 40.0]).unwrap();
    assert_eq!(t.median_ms, 30.0);
    assert_eq!(t.min_ms, 10.0);
    assert_eq!(t.max_ms, 50.0);
    // The samples stay in the order they were measured.
    assert_eq!(t.samples_ms, vec![30.0, 10.0, 20.0, 50.0, 40.0]);
}

#[test]
fn the_median_of_an_even_number_of_runs_is_the_mean_of_the_middle_two() {
    let t = Timing::from_samples(vec![4.0, 1.0, 3.0, 2.0]).unwrap();
    assert_eq!(t.median_ms, 2.5);
    assert_eq!(t.min_ms, 1.0);
    assert_eq!(t.max_ms, 4.0);
    let one = Timing::from_samples(vec![7.5]).unwrap();
    assert_eq!((one.median_ms, one.min_ms, one.max_ms), (7.5, 7.5, 7.5));
}

#[test]
fn no_samples_give_no_timing() {
    assert!(Timing::from_samples(Vec::new()).is_none());
}

// --- the suite -------------------------------------------------------------

#[test]
fn every_checksum_is_verified_before_anything_is_timed() {
    // Both sizes of both implementations of both programs: 8 checks.
    let mut exec = FakeExec::new();
    verify_suite(&mut exec, &suite(), &mut |_| {}).unwrap();
    assert_eq!(exec.calls.len(), 8);
    for size in [5, 1000] {
        for implementation in [Implementation::Sarfar, Implementation::Rust] {
            assert!(exec
                .calls
                .contains(&(implementation, "alpha".to_string(), size)));
        }
    }

    // The very last check fails: run_suite stops there, with no timed run.
    let mut exec = FakeExec::new();
    exec.wrong = Some(7);
    let settings = Settings {
        warmups: 2,
        runs: 5,
    };
    let err = run_suite(&mut exec, &suite(), &settings, &mut |_| {})
        .expect_err("a wrong checksum must stop the suite");
    assert!(matches!(err, BenchError::Mismatch { .. }));
    assert_eq!(exec.calls.len(), 8, "nothing may be timed after a mismatch");
}

#[test]
fn a_wrong_result_during_the_timed_runs_discards_the_suite() {
    let settings = Settings {
        warmups: 1,
        runs: 3,
    };
    // After the 8 checks, alpha's SARFAR runs come first: a warmup and three
    // timed runs. The second timed run prints a wrong result.
    let mut exec = FakeExec::new();
    exec.wrong = Some(8 + 2);
    let err = run_suite(&mut exec, &suite(), &settings, &mut |_| {})
        .expect_err("a wrong result in a timed run must be refused");
    match err {
        BenchError::Mismatch {
            program, actual, ..
        } => {
            assert_eq!(program, "alpha");
            assert_eq!(actual, "41");
        }
        other => panic!("expected a mismatch, got {other:?}"),
    }
}

#[test]
fn warmups_are_not_timed_and_the_ratio_compares_medians() {
    let settings = Settings {
        warmups: 2,
        runs: 3,
    };
    let mut exec = FakeExec::new()
        // Two checks, two warmups (900 ms each, ignored), three timed runs.
        .times(
            Implementation::Sarfar,
            "alpha",
            &[1, 1, 900, 900, 30, 10, 20],
        )
        .times(Implementation::Rust, "alpha", &[1, 1, 900, 900, 3, 1, 2])
        .times(Implementation::Sarfar, "beta", &[1, 1, 900, 900, 8, 8, 8])
        .times(Implementation::Rust, "beta", &[1, 1, 900, 900, 2, 4, 6]);
    let results = run_suite(&mut exec, &suite(), &settings, &mut |_| {}).unwrap();
    assert_eq!(results.len(), 2);

    let alpha = &results[0];
    assert_eq!(alpha.name, "alpha");
    assert_eq!(alpha.size, 1000);
    assert_eq!(alpha.checksum, "42");
    assert_eq!(alpha.sarfar.samples_ms, vec![30.0, 10.0, 20.0]);
    assert_eq!(alpha.sarfar.median_ms, 20.0);
    assert_eq!(alpha.sarfar.min_ms, 10.0);
    assert_eq!(alpha.sarfar.max_ms, 30.0);
    assert_eq!(alpha.rust.median_ms, 2.0);
    assert_eq!(alpha.ratio, 10.0);

    let beta = &results[1];
    assert_eq!(beta.sarfar.median_ms, 8.0);
    assert_eq!(beta.rust.median_ms, 4.0);
    assert_eq!(beta.ratio, 2.0);

    // 8 checks, then 2 programs x 2 implementations x (2 + 3) runs.
    assert_eq!(exec.calls.len(), 8 + 2 * 2 * 5);
    // Every timed run is at the full size.
    assert!(exec.calls[8..]
        .iter()
        .all(|(_, program, size)| *size == if program == "alpha" { 1000 } else { 20 }));
}

#[test]
fn no_timed_runs_is_an_error() {
    let mut exec = FakeExec::new();
    let settings = Settings {
        warmups: 1,
        runs: 0,
    };
    let err = run_suite(&mut exec, &suite(), &settings, &mut |_| {}).unwrap_err();
    assert!(matches!(err, BenchError::NoRuns));
}

#[test]
fn suites_with_bad_programs_are_refused() {
    assert!(Suite::parse(r#"{ "programs": [] }"#).is_err());
    let twice = r#"{ "programs": [
        { "name": "a", "exercises": "x", "size": 2, "checksum": "1", "smoke_size": 1, "smoke_checksum": "1" },
        { "name": "a", "exercises": "x", "size": 2, "checksum": "1", "smoke_size": 1, "smoke_checksum": "1" }
    ] }"#;
    assert!(Suite::parse(twice).unwrap_err().contains("twice"));
    let path_like = r#"{ "programs": [
        { "name": "../a", "exercises": "x", "size": 2, "checksum": "1", "smoke_size": 1, "smoke_checksum": "1" }
    ] }"#;
    assert!(Suite::parse(path_like).is_err());
    let same_sizes = r#"{ "programs": [
        { "name": "a", "exercises": "x", "size": 1, "checksum": "1", "smoke_size": 1, "smoke_checksum": "1" }
    ] }"#;
    assert!(Suite::parse(same_sizes).is_err());
    assert!(Suite::parse(r#"{ "programs": [ { "name": "a" } ] }"#).is_err());
}

// --- the results file ------------------------------------------------------

fn results() -> Results {
    let settings = Settings {
        warmups: 2,
        runs: 3,
    };
    let mut exec = FakeExec::new()
        .times(
            Implementation::Sarfar,
            "alpha",
            &[1, 1, 1, 1, 1250, 1200, 1300],
        )
        .times(Implementation::Rust, "alpha", &[1, 1, 1, 1, 5, 4, 6])
        .times(Implementation::Sarfar, "beta", &[1, 1, 1, 1, 90, 80, 86])
        .times(Implementation::Rust, "beta", &[1, 1, 1, 1, 20, 18, 30]);
    let programs = run_suite(&mut exec, &suite(), &settings, &mut |_| {}).unwrap();
    Results {
        format: 1,
        date: "2026-12-11T22:50:00Z".into(),
        git: Git {
            commit: "35413bc554eda76564518df0b682540cef5b0682".into(),
            dirty: true,
            changed: vec!["bench/suite.json".into()],
        },
        machine: Machine {
            cpu: "AMD EPYC Processor (with IBPB)".into(),
            logical_cpus: 12,
            os: "Ubuntu 24.04.3 LTS".into(),
            kernel: "Linux 6.8.0-151-generic".into(),
        },
        load_average_start: Some([0.5, 0.25, 0.75]),
        load_average_end: None,
        toolchain: Toolchain {
            rustc: "rustc 1.100.1 (20ddd0171 2026-11-25)".into(),
            sarfar: "sarfar 0.46.0".into(),
            sarfar_build: "cargo build --release -p sarfar".into(),
            rust_flags: vec!["-C".into(), "opt-level=3".into()],
        },
        settings,
        programs,
    }
}

#[test]
fn the_results_json_has_the_documented_shape() {
    let value = serde_json::to_value(results()).unwrap();
    assert_eq!(value["format"], 1);
    assert_eq!(value["date"], "2026-12-11T22:50:00Z");
    assert_eq!(
        value["git"]["commit"],
        "35413bc554eda76564518df0b682540cef5b0682"
    );
    assert_eq!(value["git"]["dirty"], true);
    assert_eq!(value["git"]["changed"][0], "bench/suite.json");
    assert_eq!(value["machine"]["cpu"], "AMD EPYC Processor (with IBPB)");
    assert_eq!(value["machine"]["logical_cpus"], 12);
    assert_eq!(value["machine"]["os"], "Ubuntu 24.04.3 LTS");
    assert_eq!(value["machine"]["kernel"], "Linux 6.8.0-151-generic");
    assert_eq!(
        value["load_average_start"],
        serde_json::json!([0.5, 0.25, 0.75])
    );
    assert!(value["load_average_end"].is_null());
    assert_eq!(
        value["toolchain"]["rustc"],
        "rustc 1.100.1 (20ddd0171 2026-11-25)"
    );
    assert_eq!(value["toolchain"]["sarfar"], "sarfar 0.46.0");
    assert_eq!(value["toolchain"]["rust_flags"][1], "opt-level=3");
    assert_eq!(value["settings"]["warmups"], 2);
    assert_eq!(value["settings"]["runs"], 3);

    let programs = value["programs"].as_array().unwrap();
    assert_eq!(programs.len(), 2);
    let alpha = &programs[0];
    let mut keys: Vec<&str> = alpha
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "checksum",
            "exercises",
            "name",
            "ratio",
            "rust",
            "sarfar",
            "size"
        ]
    );
    assert_eq!(alpha["name"], "alpha");
    assert_eq!(alpha["size"], 1000);
    assert_eq!(alpha["checksum"], "42");
    for implementation in ["sarfar", "rust"] {
        let timing = alpha[implementation].as_object().unwrap();
        let mut keys: Vec<&str> = timing.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["max_ms", "median_ms", "min_ms", "samples_ms"]);
        assert_eq!(timing["samples_ms"].as_array().unwrap().len(), 3);
    }
    assert_eq!(alpha["sarfar"]["median_ms"], 1250.0);
    assert_eq!(alpha["rust"]["median_ms"], 5.0);
    assert_eq!(alpha["ratio"], 250.0);
}

#[test]
fn results_read_back_from_json_render_the_same_markdown() {
    let results = results();
    let text = serde_json::to_string_pretty(&results).unwrap();
    let back: Results = serde_json::from_str(&text).unwrap();
    assert_eq!(back, results);
    assert_eq!(markdown(&back), markdown(&results));
}

#[test]
fn the_markdown_table() {
    let table = markdown(&results());
    assert_eq!(
        table,
        "\
Measured 2026-12-11T22:50:00Z at commit 35413bc554eda76564518df0b682540cef5b0682, with uncommitted changes to 1 path.

- Machine: AMD EPYC Processor (with IBPB), 12 logical CPUs, Ubuntu 24.04.3 LTS, Linux 6.8.0-151-generic
- Load average (1, 5, 15 min): 0.50 0.25 0.75 at the start, unknown at the end
- SARFAR: sarfar 0.46.0, the tree-walking interpreter, built with `cargo build --release -p sarfar`
- Rust: rustc 1.100.1 (20ddd0171 2026-11-25), `rustc -C opt-level=3`
- Runs: 2 warmups, then 3 timed runs of each program in each language; wall time of the whole process

| Program | Exercises | Size | SARFAR median (min to max) | Rust median (min to max) | SARFAR / Rust |
| --- | --- | ---: | ---: | ---: | ---: |
| alpha | loops | 1,000 | 1250 ms (1200 to 1300) | 5.00 ms (4.00 to 6.00) | 250x |
| beta | strings | 20 | 86.0 ms (80.0 to 90.0) | 20.0 ms (18.0 to 30.0) | 4.3x |
"
    );
}

#[test]
fn the_result_file_is_named_by_date_and_short_commit() {
    assert_eq!(result_stem(&results()), "2026-12-11-35413bc");
}

// --- machine description ---------------------------------------------------

#[test]
fn the_cpu_model_comes_from_cpuinfo() {
    let cpuinfo = "processor\t: 0\nvendor_id\t: AuthenticAMD\nmodel name\t: AMD EPYC Processor (with IBPB)\nflags\t\t: fpu\n\nprocessor\t: 1\nmodel name\t: AMD EPYC Processor (with IBPB)\n";
    assert_eq!(
        cpu_model(cpuinfo).as_deref(),
        Some("AMD EPYC Processor (with IBPB)")
    );
    assert_eq!(cpu_model("processor\t: 0\n"), None);
}

#[test]
fn the_os_name_comes_from_os_release() {
    let os_release =
        "NAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nPRETTY_NAME=\"Ubuntu 24.04.3 LTS\"\nID=ubuntu\n";
    assert_eq!(
        os_pretty_name(os_release).as_deref(),
        Some("Ubuntu 24.04.3 LTS")
    );
    assert_eq!(
        os_pretty_name("PRETTY_NAME=Plain\n").as_deref(),
        Some("Plain")
    );
    assert_eq!(os_pretty_name("NAME=x\n"), None);
}

#[test]
fn the_load_average_comes_from_proc_loadavg() {
    assert_eq!(
        parse_loadavg("0.18 0.25 0.55 1/495 74658\n"),
        Some([0.18, 0.25, 0.55])
    );
    assert_eq!(parse_loadavg("0.18 0.25\n"), None);
    assert_eq!(parse_loadavg("a b c\n"), None);
}

#[test]
fn changed_paths_come_from_git_status() {
    let porcelain = " M Cargo.toml\n?? bench/fib.sfr\nR  old.md -> docs/new.md\nA  crates/sarfar-bench/src/lib.rs\n";
    assert_eq!(
        changed_paths(porcelain),
        [
            "Cargo.toml",
            "bench/fib.sfr",
            "docs/new.md",
            "crates/sarfar-bench/src/lib.rs"
        ]
    );
    assert!(changed_paths("").is_empty());
}

#[test]
fn timestamps_are_utc_iso_8601() {
    assert_eq!(utc_timestamp(0), "1970-01-01T00:00:00Z");
    assert_eq!(utc_timestamp(951_782_400), "2000-02-29T00:00:00Z");
    assert_eq!(utc_timestamp(1_797_029_400), "2026-12-11T22:50:00Z");
    assert_eq!(utc_timestamp(4_107_542_399), "2100-02-28T23:59:59Z");
}

// --- command line -----------------------------------------------------------

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn default_options_are_the_published_settings() {
    let options = parse_args(&[]).unwrap();
    assert_eq!(
        options,
        Options {
            settings: Settings {
                warmups: 2,
                runs: 10,
            },
            sarfar: None,
            out: None,
            render: None,
            check_only: false,
        }
    );
}

#[test]
fn options_are_parsed_and_bad_ones_refused() {
    let options = parse_args(&args(&[
        "--runs",
        "3",
        "--warmups=0",
        "--sarfar",
        "/x/sarfar",
        "--out",
        "o",
        "--check",
    ]))
    .unwrap();
    assert_eq!(
        options.settings,
        Settings {
            warmups: 0,
            runs: 3
        }
    );
    assert_eq!(
        options.sarfar.as_deref(),
        Some(std::path::Path::new("/x/sarfar"))
    );
    assert_eq!(options.out.as_deref(), Some(std::path::Path::new("o")));
    assert!(options.check_only);

    let options = parse_args(&args(&["--render", "bench/results/x.json"])).unwrap();
    assert_eq!(
        options.render.as_deref(),
        Some(std::path::Path::new("bench/results/x.json"))
    );

    assert!(parse_args(&args(&["--runs", "0"])).is_err());
    assert!(parse_args(&args(&["--runs", "many"])).is_err());
    assert!(parse_args(&args(&["--runs"])).is_err());
    assert!(parse_args(&args(&["--fast"])).is_err());
    assert!(parse_args(&args(&["--runs", "3", "--runs", "4"])).is_err());
}

// --- running real processes --------------------------------------------------

// Unix only: its stand-in programs are `#!/bin/sh` scripts made
// executable with `chmod`, which Windows cannot run as programs. The
// smoke tests run real programs on every platform.
#[cfg(unix)]
#[test]
fn process_runs_are_timed_and_their_output_and_status_kept() {
    use sarfar_bench::ProcessExec;
    use std::os::unix::fs::PermissionsExt;

    let dir = std::env::temp_dir().join(format!(
        "sarfar-bench-exec-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(dir.join("rust")).unwrap();
    let script = |path: &std::path::Path, body: &str| {
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    // A stand-in for `sarfar` that prints its arguments and working directory.
    script(&dir.join("sarfar"), "echo \"$@\"; pwd >&2");
    script(&dir.join("rust/alpha"), "echo \"size $1\"");
    script(&dir.join("rust/beta"), "echo partial; exit 3");

    let mut exec = ProcessExec {
        root: dir.clone(),
        sarfar: dir.join("sarfar"),
        rust_bin: dir.join("rust"),
    };
    let out = exec.run(Implementation::Sarfar, "alpha", 5).unwrap();
    assert!(out.success);
    assert_eq!(out.stdout, "run bench/alpha.sfr -- 5\n");
    assert!(out
        .stderr
        .trim_end()
        .ends_with(dir.file_name().unwrap().to_str().unwrap()));
    assert!(out.wall > Duration::ZERO);

    let out = exec.run(Implementation::Rust, "alpha", 1000).unwrap();
    assert!(out.success);
    assert_eq!(out.stdout, "size 1000\n");

    let out = exec.run(Implementation::Rust, "beta", 20).unwrap();
    assert!(!out.success);
    assert!(check_output("beta", Implementation::Rust, 20, "partial", &out).is_err());

    assert!(exec.run(Implementation::Rust, "gamma", 1).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}
