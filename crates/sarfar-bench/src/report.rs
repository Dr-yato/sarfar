//! The results file (`bench/results/<date>-<commit>.json`) and its markdown
//! table.

use serde::{Deserialize, Serialize};

use crate::runner::{ProgramResult, Settings, Timing};

/// The version of the results format. Change it when a field changes.
///
/// - 1 (v0.49): SARFAR and Rust.
/// - 2 (v0.83): may also hold a baseline `sarfar` binary (`baseline`,
///   `baseline_build`, `baseline_over_sarfar`) and Python (`python`,
///   `python_command`, `sarfar_over_python`). A field is absent when that
///   implementation was not measured. Files of format 1 still read and render
///   as they did.
pub const FORMAT: u32 = 2;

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

/// How each implementation was built.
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
    /// `sarfar --version` of the baseline binary, when there was one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<String>,
    /// The path the baseline binary was given as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_build: Option<String>,
    /// `python3 --version` of the interpreter, when Python was measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub python: Option<String>,
    /// The interpreter as it was given: a path or a command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub python_command: Option<String>,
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
    // Every interpreter measured in format 1 walked the syntax tree.
    let interpreter = if results.format < 2 {
        "the tree-walking interpreter"
    } else {
        "the interpreter"
    };
    out.push_str(&format!(
        "- SARFAR: {}, {interpreter}, built with `{}`\n",
        t.sarfar, t.sarfar_build
    ));
    if let Some(baseline) = &t.baseline {
        out.push_str(&format!(
            "- Baseline: {baseline}, {}\n",
            t.baseline_build.as_deref().unwrap_or("unknown")
        ));
    }
    out.push_str(&format!(
        "- Rust: {}, `rustc {}`\n",
        t.rustc,
        t.rust_flags.join(" ")
    ));
    if let Some(python) = &t.python {
        out.push_str(&format!(
            "- Python: {python}, `{} bench/python/<name>.py`\n",
            t.python_command.as_deref().unwrap_or("python3")
        ));
    }

    let baseline = results.programs.iter().any(|p| p.baseline.is_some());
    let python = results.programs.iter().any(|p| p.python.is_some());
    let runs = if baseline || python {
        let mut turns = vec!["SARFAR"];
        turns.extend(baseline.then_some("baseline"));
        turns.push("Rust");
        turns.extend(python.then_some("Python"));
        format!("implementation, in turn ({})", turns.join(", "))
    } else {
        "language".into()
    };
    out.push_str(&format!(
        "- Runs: {} warmups, then {} timed runs of each program in each {runs}; wall time of \
         the whole process\n\n",
        results.settings.warmups, results.settings.runs
    ));

    let mut columns = vec!["Program", "Exercises", "Size", "SARFAR median (min to max)"];
    columns.extend(baseline.then_some("Baseline median (min to max)"));
    columns.push("Rust median (min to max)");
    columns.extend(python.then_some("Python median (min to max)"));
    columns.push("SARFAR / Rust");
    columns.extend(python.then_some("SARFAR / Python"));
    columns.extend(baseline.then_some("Baseline / SARFAR"));
    out.push_str(&format!("| {} |\n", columns.join(" | ")));
    out.push_str(&format!(
        "| --- | --- |{}\n",
        " ---: |".repeat(columns.len() - 2)
    ));
    let missing = || "not measured".to_string();
    for p in &results.programs {
        let mut cells = vec![
            p.name.clone(),
            p.exercises.clone(),
            group_digits(p.size),
            timing(&p.sarfar),
        ];
        if baseline {
            cells.push(p.baseline.as_ref().map_or_else(missing, timing));
        }
        cells.push(timing(&p.rust));
        if python {
            cells.push(p.python.as_ref().map_or_else(missing, timing));
        }
        cells.push(ratio(p.ratio));
        if python {
            cells.push(p.sarfar_over_python.map_or_else(missing, ratio));
        }
        if baseline {
            cells.push(p.baseline_over_sarfar.map_or_else(missing, ratio));
        }
        out.push_str(&format!("| {} |\n", cells.join(" | ")));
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
fn timing(t: &Timing) -> String {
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

/// `12x` from 10, `4.3x` from 1, and `0.96x` below, where one
/// place would hide a small slowdown.
fn ratio(r: f64) -> String {
    if r >= 10.0 {
        format!("{r:.0}x")
    } else if r < 0.995 {
        format!("{r:.2}x")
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
