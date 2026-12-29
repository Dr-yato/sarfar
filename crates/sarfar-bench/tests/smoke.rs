//! v0.49: every program of `bench/` still runs and prints its checksum, at
//! the tiny smoke size from `bench/suite.json`, so the suite keeps working as
//! the language changes. This runs the interpreter in process, in whatever
//! profile `cargo test` built; it times nothing. The Python counterparts run
//! too, where there is a Python 3.10 or later.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use sarfar_bench::{python_is_new_enough, Suite};
use sarfarc::{render_human, run_source_with, RunOptions};

fn bench_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../bench")
}

fn suite() -> Suite {
    Suite::load(&bench_dir().join("suite.json")).expect("bench/suite.json loads")
}

#[test]
fn the_suite_covers_the_planned_programs() {
    let names: Vec<String> = suite().programs.into_iter().map(|p| p.name).collect();
    assert_eq!(
        names,
        [
            "loops", "fib", "sort", "strings", "maps", "match", "closures", "money", "invoices",
            "ledger", "csv", "rules"
        ]
    );
}

#[test]
fn every_bench_program_prints_its_checksum_at_the_smoke_size() {
    for program in suite().programs {
        let path = bench_dir().join(format!("{}.sfr", program.name));
        let source = fs::read_to_string(&path).expect("the SARFAR program exists");
        let options = RunOptions {
            args: vec![program.smoke_size.to_string()],
            ..RunOptions::default()
        };
        let report = run_source_with(&path.display().to_string(), &source, &options);
        assert!(
            report.ok,
            "{} failed:\n{}",
            program.name,
            render_human(&report.diagnostics)
        );
        assert_eq!(
            report.stdout.trim_end(),
            program.smoke_checksum,
            "{} at size {}",
            program.name,
            program.smoke_size
        );
    }
}

#[test]
fn every_program_has_a_rust_counterpart_and_defaults_to_its_benchmark_size() {
    for program in suite().programs {
        let sfr = fs::read_to_string(bench_dir().join(format!("{}.sfr", program.name))).unwrap();
        let usage = format!(
            "sarfar run bench/{}.sfr -- {}\n",
            program.name, program.size
        );
        assert!(
            sfr.contains(&usage),
            "{} should document `{usage}`",
            program.name
        );
        let default = format!("mut n := {}\n", program.size);
        assert!(
            sfr.contains(&default),
            "{} should default to {}",
            program.name,
            program.size
        );

        let rs = fs::read_to_string(bench_dir().join(format!("rust/{}.rs", program.name)))
            .expect("the Rust counterpart exists");
        // `.map_or(10_000, ...)`: the default size, with Rust's `_` separators.
        let default = rs
            .split_once(".map_or(")
            .and_then(|(_, rest)| rest.split_once(','))
            .map(|(size, _)| size.replace('_', ""));
        assert_eq!(
            default,
            Some(program.size.to_string()),
            "rust/{}.rs should default to {}",
            program.name,
            program.size
        );
        assert!(
            rs.contains(&format!("bench/{}.sfr", program.name)),
            "rust/{}.rs should name its SARFAR program",
            program.name
        );
    }
}

/// Skipped where there is no Python 3.10, which `bench/python/match.py`
/// needs; CI's Linux and macOS have one.
#[test]
fn every_python_program_prints_its_checksum_at_the_smoke_size() {
    let python = ["python3", "python"].into_iter().find(|name| {
        Command::new(name)
            .arg("--version")
            .stdin(Stdio::null())
            .output()
            .is_ok_and(|output| {
                output.status.success()
                    && python_is_new_enough(String::from_utf8_lossy(&output.stdout).trim())
            })
    });
    let Some(python) = python else {
        eprintln!("skipped: no Python 3.10 or later");
        return;
    };
    for program in suite().programs {
        let output = Command::new(python)
            .arg(bench_dir().join(format!("python/{}.py", program.name)))
            .arg(program.smoke_size.to_string())
            .stdin(Stdio::null())
            .output()
            .expect("Python starts");
        assert!(
            output.status.success(),
            "python/{}.py failed:\n{}",
            program.name,
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim_end(),
            program.smoke_checksum,
            "python/{}.py at size {}",
            program.name,
            program.smoke_size
        );
    }
}

#[test]
fn every_program_has_a_python_counterpart_that_defaults_to_its_benchmark_size() {
    for program in suite().programs {
        let py = fs::read_to_string(bench_dir().join(format!("python/{}.py", program.name)))
            .expect("the Python counterpart exists");
        let default = format!(
            "int(sys.argv[1]) if len(sys.argv) > 1 else {}",
            program.size
        );
        assert!(
            py.contains(&default),
            "python/{}.py should default to {}",
            program.name,
            program.size
        );
        assert!(
            py.contains(&format!("bench/{}.sfr", program.name)),
            "python/{}.py should name its SARFAR program",
            program.name
        );
    }
}

#[test]
fn bench_programs_are_formatted() {
    for program in suite().programs {
        let path = bench_dir().join(format!("{}.sfr", program.name));
        let source = fs::read_to_string(&path).unwrap();
        let formatted = sarfarc::format_source(&path.display().to_string(), &source)
            .expect("the program parses");
        assert_eq!(formatted, source, "{}.sfr is not canonical", program.name);
    }
}
