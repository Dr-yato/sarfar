//! The results file (`bench/results/<date>-<commit>.json`) and its markdown
//! table.

use serde::{Deserialize, Serialize};

use crate::runner::{ProgramResult, Settings};

/// The version of the results format. Change it when a field changes.
pub const FORMAT: u32 = 1;

/// Everything one run of the suite measured, and where.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Results {
    pub format: u32,
    /// When the suite finished, UTC, ISO 8601.
    pub date: String,
    pub git: Git,
    pub machine: Machine,
    /// `/proc/loadavg` (1, 5, and 15 minutes) before anything was built.
    pub load_average_start: Option<[f64; 3]>,
    /// The same after the last timed run.
    pub load_average_end: Option<[f64; 3]>,
    pub toolchain: Toolchain,
    pub settings: Settings,
    pub programs: Vec<ProgramResult>,
}

/// The source that was measured, read before anything is built.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Git {
    /// `git rev-parse HEAD`.
    pub commit: String,
    /// Whether the working tree differed from `commit`.
    pub dirty: bool,
    /// The paths that differed, from `git status --porcelain`.
    pub changed: Vec<String>,
}

/// The machine it ran on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Machine {
    /// The CPU model from `/proc/cpuinfo`.
    pub cpu: String,
    /// The CPUs this process could use.
    pub logical_cpus: usize,
    /// `PRETTY_NAME` from `/etc/os-release`.
    pub os: String,
    /// The kernel name and release.
    pub kernel: String,
}

/// How both sides were built.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Toolchain {
    /// `rustc --version`, which built the Rust programs (and, unless a
    /// binary was given, `sarfar`).
    pub rustc: String,
    /// `sarfar --version` of the binary that ran.
    pub sarfar: String,
    /// How that binary was built, or the path it was given as.
    pub sarfar_build: String,
    /// The `rustc` arguments for each Rust program, before the file.
    pub rust_flags: Vec<String>,
}

/// `2026-12-11-35413bc`: the date and the short commit, for file names.
pub fn result_stem(results: &Results) -> String {
    let date = results.date.get(..10).unwrap_or("undated");
    let commit = results.git.commit.get(..7).unwrap_or(&results.git.commit);
    format!("{date}-{commit}")
}

/// A short description of the run, then one table row per program.
pub fn markdown(results: &Results) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Measured {} at commit {}",
        results.date, results.git.commit
    ));
    if results.git.dirty {
        let n = results.git.changed.len();
        out.push_str(&format!(
            ", with uncommitted changes to {n} {}",
            if n == 1 { "path" } else { "paths" }
        ));
    }
    out.push_str(".\n\n");
    let m = &results.machine;
    out.push_str(&format!(
        "- Machine: {}, {} logical CPUs, {}, {}\n",
        m.cpu, m.logical_cpus, m.os, m.kernel
    ));
    out.push_str(&format!(
        "- Load average (1, 5, 15 min): {} at the start, {} at the end\n",
        load(results.load_average_start),
        load(results.load_average_end)
    ));
    let t = &results.toolchain;
    out.push_str(&format!(
        "- SARFAR: {}, the tree-walking interpreter, built with `{}`\n",
        t.sarfar, t.sarfar_build
    ));
    out.push_str(&format!(
        "- Rust: {}, `rustc {}`\n",
        t.rustc,
        t.rust_flags.join(" ")
    ));
    out.push_str(&format!(
        "- Runs: {} warmups, then {} timed runs of each program in each language; wall time of \
         the whole process\n\n",
        results.settings.warmups, results.settings.runs
    ));
    out.push_str(
        "| Program | Exercises | Size | SARFAR median (min to max) | Rust median (min to max) \
         | SARFAR / Rust |\n",
    );
    out.push_str("| --- | --- | ---: | ---: | ---: | ---: |\n");
    for p in &results.programs {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} |\n",
            p.name,
            p.exercises,
            group_digits(p.size),
            timing(&p.sarfar),
            timing(&p.rust),
            ratio(p.ratio)
        ));
    }
    out
}

fn load(value: Option<[f64; 3]>) -> String {
    match value {
        Some([one, five, fifteen]) => format!("{one:.2} {five:.2} {fifteen:.2}"),
        None => "unknown".into(),
    }
}

/// `1250 ms (1200 to 1300)`, with the median's precision for all three:
/// whole milliseconds from 100 ms, one place from 10 ms, two below.
fn timing(t: &crate::runner::Timing) -> String {
    let places = if t.median_ms >= 100.0 {
        0
    } else if t.median_ms >= 10.0 {
        1
    } else {
        2
    };
    format!(
        "{:.places$} ms ({:.places$} to {:.places$})",
        t.median_ms, t.min_ms, t.max_ms
    )
}

fn ratio(r: f64) -> String {
    if r >= 10.0 {
        format!("{r:.0}x")
    } else {
        format!("{r:.1}x")
    }
}

fn group_digits(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}
