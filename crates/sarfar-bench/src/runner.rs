//! Running, checking, and timing the programs.

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::suite::{Program, Suite};

/// Which side of the comparison a run is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Implementation {
    /// `sarfar run bench/<name>.sfr -- <size>` on the release binary.
    Sarfar,
    /// The optimized build of `bench/rust/<name>.rs`.
    Rust,
}

impl fmt::Display for Implementation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Implementation::Sarfar => "SARFAR",
            Implementation::Rust => "Rust",
        })
    }
}

/// What one run did.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// From starting the process to its exit, output read.
    pub wall: Duration,
    /// The process exited with status 0.
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Runs a program once. [`ProcessExec`] starts real processes; the tests use
/// a fake.
pub trait Exec {
    fn run(
        &mut self,
        implementation: Implementation,
        program: &str,
        size: u64,
    ) -> io::Result<Outcome>;
}

/// Runs `sarfar run bench/<name>.sfr -- <size>` and `<rust_bin>/<name>
/// <size>` as processes in `root`, with no standard input and both output
/// streams captured.
#[derive(Debug, Clone)]
pub struct ProcessExec {
    /// The working directory: the repository root, which holds `bench/`.
    pub root: PathBuf,
    /// The `sarfar` binary.
    pub sarfar: PathBuf,
    /// The directory of the compiled Rust programs.
    pub rust_bin: PathBuf,
}

impl Exec for ProcessExec {
    fn run(
        &mut self,
        implementation: Implementation,
        program: &str,
        size: u64,
    ) -> io::Result<Outcome> {
        let mut command = match implementation {
            Implementation::Sarfar => {
                let mut command = Command::new(&self.sarfar);
                command
                    .arg("run")
                    .arg(format!("bench/{program}.sfr"))
                    .arg("--");
                command
            }
            Implementation::Rust => Command::new(
                self.rust_bin
                    .join(format!("{program}{}", std::env::consts::EXE_SUFFIX)),
            ),
        };
        command
            .arg(size.to_string())
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let start = Instant::now();
        let output = command.output()?;
        let wall = start.elapsed();
        Ok(Outcome {
            wall,
            success: output.status.success(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

/// Why the suite stopped. Each one means no timing is reported.
#[derive(Debug, Clone, PartialEq)]
pub enum BenchError {
    /// The run printed something other than the checksum.
    Mismatch {
        program: String,
        implementation: Implementation,
        size: u64,
        expected: String,
        actual: String,
    },
    /// The run exited with a failure status.
    Failed {
        program: String,
        implementation: Implementation,
        size: u64,
        stderr: String,
    },
    /// The run could not be started.
    Io {
        program: String,
        implementation: Implementation,
        message: String,
    },
    /// Zero timed runs were asked for.
    NoRuns,
}

impl fmt::Display for BenchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BenchError::Mismatch {
                program,
                implementation,
                size,
                expected,
                actual,
            } => write!(
                f,
                "wrong result: {implementation} `{program}` at size {size} printed `{actual}`, \
                 expected `{expected}`; refusing to report any timing"
            ),
            BenchError::Failed {
                program,
                implementation,
                size,
                stderr,
            } => write!(
                f,
                "{implementation} `{program}` at size {size} failed; refusing to report any \
                 timing\n{}",
                stderr.trim_end()
            ),
            BenchError::Io {
                program,
                implementation,
                message,
            } => write!(
                f,
                "cannot run {implementation} `{program}`: {message}; refusing to report any timing"
            ),
            BenchError::NoRuns => f.write_str("at least one timed run is needed"),
        }
    }
}

impl std::error::Error for BenchError {}

/// `Ok` only when the run succeeded and printed exactly `expected` on one
/// line.
pub fn check_output(
    program: &str,
    implementation: Implementation,
    size: u64,
    expected: &str,
    outcome: &Outcome,
) -> Result<(), BenchError> {
    if !outcome.success {
        return Err(BenchError::Failed {
            program: program.to_string(),
            implementation,
            size,
            stderr: outcome.stderr.clone(),
        });
    }
    let actual = outcome
        .stdout
        .strip_suffix('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .unwrap_or(&outcome.stdout);
    if actual != expected {
        return Err(BenchError::Mismatch {
            program: program.to_string(),
            implementation,
            size,
            expected: expected.to_string(),
            actual: actual.to_string(),
        });
    }
    Ok(())
}

/// How many runs to make of each program in each language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Runs made and checked first, but not timed.
    pub warmups: usize,
    /// Timed runs.
    pub runs: usize,
}

/// The timed runs of one program in one language, in milliseconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Timing {
    pub median_ms: f64,
    pub min_ms: f64,
    pub max_ms: f64,
    /// Every timed run, in the order it was made.
    pub samples_ms: Vec<f64>,
}

impl Timing {
    /// The median (the mean of the middle two for an even count), minimum,
    /// and maximum. `None` without samples.
    pub fn from_samples(samples_ms: Vec<f64>) -> Option<Timing> {
        if samples_ms.is_empty() {
            return None;
        }
        let mut sorted = samples_ms.clone();
        sorted.sort_by(f64::total_cmp);
        let mid = sorted.len() / 2;
        let median_ms = if sorted.len() % 2 == 1 {
            sorted[mid]
        } else {
            (sorted[mid - 1] + sorted[mid]) / 2.0
        };
        Some(Timing {
            median_ms,
            min_ms: sorted[0],
            max_ms: sorted[sorted.len() - 1],
            samples_ms,
        })
    }
}

/// One row of the results.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgramResult {
    pub name: String,
    pub exercises: String,
    pub size: u64,
    pub checksum: String,
    pub sarfar: Timing,
    pub rust: Timing,
    /// SARFAR's median over Rust's.
    pub ratio: f64,
}

fn run_checked(
    exec: &mut dyn Exec,
    implementation: Implementation,
    program: &str,
    size: u64,
    expected: &str,
) -> Result<Outcome, BenchError> {
    let outcome = exec
        .run(implementation, program, size)
        .map_err(|err| BenchError::Io {
            program: program.to_string(),
            implementation,
            message: err.to_string(),
        })?;
    check_output(program, implementation, size, expected, &outcome)?;
    Ok(outcome)
}

/// Run every program in both languages at its smoke size and at its full
/// size, and check each checksum. Nothing is timed.
pub fn verify_suite(
    exec: &mut dyn Exec,
    suite: &Suite,
    log: &mut dyn FnMut(&str),
) -> Result<(), BenchError> {
    for p in &suite.programs {
        for (size, checksum) in [(p.smoke_size, &p.smoke_checksum), (p.size, &p.checksum)] {
            for implementation in [Implementation::Sarfar, Implementation::Rust] {
                log(&format!("check {implementation} {} at size {size}", p.name));
                run_checked(exec, implementation, &p.name, size, checksum)?;
            }
        }
    }
    Ok(())
}

/// `settings.warmups` untimed runs, then `settings.runs` timed ones, of one
/// program in one language at its full size. Every run's output is checked.
pub fn measure(
    exec: &mut dyn Exec,
    program: &Program,
    implementation: Implementation,
    settings: &Settings,
) -> Result<Timing, BenchError> {
    if settings.runs == 0 {
        return Err(BenchError::NoRuns);
    }
    for _ in 0..settings.warmups {
        run_checked(
            exec,
            implementation,
            &program.name,
            program.size,
            &program.checksum,
        )?;
    }
    let mut samples = Vec::with_capacity(settings.runs);
    for _ in 0..settings.runs {
        let outcome = run_checked(
            exec,
            implementation,
            &program.name,
            program.size,
            &program.checksum,
        )?;
        samples.push(outcome.wall.as_secs_f64() * 1000.0);
    }
    Timing::from_samples(samples).ok_or(BenchError::NoRuns)
}

/// [`verify_suite`], then [`measure`] each program, SARFAR first, then
/// Rust. Any wrong or failed run stops it: there are no partial results.
pub fn run_suite(
    exec: &mut dyn Exec,
    suite: &Suite,
    settings: &Settings,
    log: &mut dyn FnMut(&str),
) -> Result<Vec<ProgramResult>, BenchError> {
    if settings.runs == 0 {
        return Err(BenchError::NoRuns);
    }
    verify_suite(exec, suite, log)?;
    let mut results = Vec::with_capacity(suite.programs.len());
    for p in &suite.programs {
        log(&format!("time SARFAR {} at size {}", p.name, p.size));
        let sarfar = measure(exec, p, Implementation::Sarfar, settings)?;
        log(&format!("time Rust {} at size {}", p.name, p.size));
        let rust = measure(exec, p, Implementation::Rust, settings)?;
        let ratio = sarfar.median_ms / rust.median_ms;
        results.push(ProgramResult {
            name: p.name.clone(),
            exercises: p.exercises.clone(),
            size: p.size,
            checksum: p.checksum.clone(),
            sarfar,
            rust,
            ratio,
        });
    }
    Ok(results)
}
