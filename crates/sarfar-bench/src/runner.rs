//! Running, checking, and timing the programs.

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::suite::{Program, Suite};

/// Which side of the comparison a run is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Implementation {
    /// `sarfar run bench/<name>.sfr -- <size>` on the release binary.
    Sarfar,
    /// The same on an earlier `sarfar` binary (`--baseline`).
    Baseline,
    /// The optimized build of `bench/rust/<name>.rs`.
    Rust,
    /// `python3 bench/python/<name>.py <size>` (`--python`).
    Python,
}

impl fmt::Display for Implementation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Implementation::Sarfar => "SARFAR",
            Implementation::Baseline => "baseline SARFAR",
            Implementation::Rust => "Rust",
            Implementation::Python => "Python",
        })
    }
}

/// Which implementations a run of the suite compares: always SARFAR and
/// Rust, and each of the other two when it was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Lineup {
    pub baseline: bool,
    pub python: bool,
}

impl Lineup {
    /// The implementations, in the order they take turns.
    pub fn implementations(self) -> Vec<Implementation> {
        let mut all = vec![Implementation::Sarfar];
        if self.baseline {
            all.push(Implementation::Baseline);
        }
        all.push(Implementation::Rust);
        if self.python {
            all.push(Implementation::Python);
        }
        all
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

/// Runs `sarfar run bench/<name>.sfr -- <size>`, `<rust_bin>/<name> <size>`,
/// and `<python> bench/python/<name>.py <size>` as processes in `root`, with
/// no standard input and both output streams captured.
#[derive(Debug, Clone)]
pub struct ProcessExec {
    /// The working directory: the repository root, which holds `bench/`.
    pub root: PathBuf,
    /// The `sarfar` binary.
    pub sarfar: PathBuf,
    /// The earlier `sarfar` binary, when there is one to compare with.
    pub baseline: Option<PathBuf>,
    /// The Python interpreter, when Python is measured.
    pub python: Option<PathBuf>,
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
        let sarfar = |binary: &Path| {
            let mut command = Command::new(binary);
            command
                .arg("run")
                .arg(format!("bench/{program}.sfr"))
                .arg("--");
            command
        };
        let given = |path: &Option<PathBuf>| {
            path.clone()
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "none was given"))
        };
        let mut command = match implementation {
            Implementation::Sarfar => sarfar(&self.sarfar),
            Implementation::Baseline => sarfar(&given(&self.baseline)?),
            Implementation::Python => {
                let mut command = Command::new(given(&self.python)?);
                command.arg(format!("bench/python/{program}.py"));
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

/// How many runs to make of each program in each implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Runs made and checked first, but not timed.
    pub warmups: usize,
    /// Timed runs.
    pub runs: usize,
}

/// The timed runs of one program in one implementation, in milliseconds.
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
    /// The earlier `sarfar` binary, when the run had one (format 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<Timing>,
    /// The baseline's median over SARFAR's: how many times faster than the
    /// baseline SARFAR is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_over_sarfar: Option<f64>,
    /// Python, when the run measured it (format 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub python: Option<Timing>,
    /// SARFAR's median over Python's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sarfar_over_python: Option<f64>,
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

/// Run every program in every implementation at its smoke size and at its full
/// size, and check each checksum. Nothing is timed.
pub fn verify_suite(
    exec: &mut dyn Exec,
    suite: &Suite,
    lineup: Lineup,
    log: &mut dyn FnMut(&str),
) -> Result<(), BenchError> {
    for p in &suite.programs {
        for (size, checksum) in [(p.smoke_size, &p.smoke_checksum), (p.size, &p.checksum)] {
            for implementation in lineup.implementations() {
                log(&format!("check {implementation} {} at size {size}", p.name));
                run_checked(exec, implementation, &p.name, size, checksum)?;
            }
        }
    }
    Ok(())
}

/// `settings.warmups` untimed runs of each implementation, then
/// `settings.runs` timed ones, of one program at its full size. The
/// implementations take turns, one run each, so that a busy moment on the
/// machine falls on all of them alike. Every run's output is checked. The
/// timings are in the order of `implementations`.
pub fn measure(
    exec: &mut dyn Exec,
    program: &Program,
    implementations: &[Implementation],
    settings: &Settings,
) -> Result<Vec<Timing>, BenchError> {
    if settings.runs == 0 {
        return Err(BenchError::NoRuns);
    }
    let mut samples = vec![Vec::with_capacity(settings.runs); implementations.len()];
    for turn in 0..settings.warmups + settings.runs {
        for (implementation, samples) in implementations.iter().zip(&mut samples) {
            let outcome = run_checked(
                exec,
                *implementation,
                &program.name,
                program.size,
                &program.checksum,
            )?;
            if turn >= settings.warmups {
                samples.push(outcome.wall.as_secs_f64() * 1000.0);
            }
        }
    }
    samples
        .into_iter()
        .map(|samples| Timing::from_samples(samples).ok_or(BenchError::NoRuns))
        .collect()
}

/// [`verify_suite`], then [`measure`] each program. SARFAR and Rust alone run
/// one after the other, as they always have; with a baseline or Python, all
/// of them take turns. Any wrong or failed run stops it: there are no partial
/// results.
pub fn run_suite(
    exec: &mut dyn Exec,
    suite: &Suite,
    lineup: Lineup,
    settings: &Settings,
    log: &mut dyn FnMut(&str),
) -> Result<Vec<ProgramResult>, BenchError> {
    if settings.runs == 0 {
        return Err(BenchError::NoRuns);
    }
    verify_suite(exec, suite, lineup, log)?;
    let all = lineup.implementations();
    let in_turn = if lineup == Lineup::default() {
        1
    } else {
        all.len()
    };
    let mut results = Vec::with_capacity(suite.programs.len());
    for p in &suite.programs {
        let mut timings = HashMap::new();
        for group in all.chunks(in_turn) {
            let names: Vec<String> = group.iter().map(ToString::to_string).collect();
            log(&format!(
                "time {} {} at size {}",
                names.join(", "),
                p.name,
                p.size
            ));
            let measured = measure(exec, p, group, settings)?;
            timings.extend(group.iter().copied().zip(measured));
        }
        let mut take = |implementation| timings.remove(&implementation);
        let sarfar = take(Implementation::Sarfar).ok_or(BenchError::NoRuns)?;
        let rust = take(Implementation::Rust).ok_or(BenchError::NoRuns)?;
        let baseline = take(Implementation::Baseline);
        let python = take(Implementation::Python);
        results.push(ProgramResult {
            name: p.name.clone(),
            exercises: p.exercises.clone(),
            size: p.size,
            checksum: p.checksum.clone(),
            ratio: sarfar.median_ms / rust.median_ms,
            baseline_over_sarfar: baseline.as_ref().map(|t| t.median_ms / sarfar.median_ms),
            sarfar_over_python: python.as_ref().map(|t| sarfar.median_ms / t.median_ms),
            sarfar,
            rust,
            baseline,
            python,
        });
    }
    Ok(results)
}
