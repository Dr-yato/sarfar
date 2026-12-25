//! The SARFAR benchmark runner (v0.49), the first step of roadmap phase 12.
//!
//! It runs the programs of `bench/` on the release `sarfar` binary (the
//! interpreter) and their Rust counterparts in `bench/rust/`, compiled with
//! optimizations, and compares wall times. Since v0.83 it can also run an
//! earlier `sarfar` binary and the Python counterparts in `bench/python/`, in
//! turn with the others. Every result is
//! checked against the checksum in `bench/suite.json` first, at two sizes,
//! and every timed run is checked again: a run that prints anything else, or
//! fails, stops the suite, and no timing is reported for it.
//!
//! This is a tool for this repository, not a SARFAR feature: it is not a
//! `sarfar` subcommand, and it is not run by `cargo test`. The logic lives
//! here so it can be tested with a fake [`Exec`]; `main.rs` gathers the
//! machine description and writes the files.

#![forbid(unsafe_code)]

mod machine;
mod options;
mod report;
mod runner;
mod suite;

pub use machine::{
    changed_paths, cpu_model, describe_machine, git_info, os_pretty_name, parse_loadavg,
    python_is_new_enough, read_loadavg, utc_timestamp,
};
pub use options::{parse_args, Options, USAGE};
pub use report::{markdown, result_stem, Git, Machine, Results, Toolchain, FORMAT};
pub use runner::{
    check_output, measure, run_suite, verify_suite, BenchError, Exec, Implementation, Lineup,
    Outcome, ProcessExec, ProgramResult, Settings, Timing,
};
pub use suite::{Program, Suite};
