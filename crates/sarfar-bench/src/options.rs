//! The runner's command line.

use std::path::PathBuf;

use crate::runner::Settings;

pub const USAGE: &str = "\
sarfar-bench: run bench/ on the release SARFAR interpreter and on optimized Rust,
and, when asked, on an earlier SARFAR binary and in Python

USAGE:
    cargo run --release -p sarfar-bench -- [options]

OPTIONS:
    --runs N          timed runs of each program in each language (default 10)
    --warmups N       untimed runs before them (default 2)
    --sarfar PATH     time this sarfar binary instead of building target/release/sarfar
    --baseline PATH   also time this sarfar binary, an earlier version, and report how
                      many times faster than it SARFAR is
    --python PATH     also time bench/python/ with this interpreter, a path or a command
                      such as python3 (3.10 or later)
    --out DIR         where to write the results (default bench/results)
    --check           build and check every checksum, then stop; times nothing
    --render FILE     print the markdown table of a results file and stop
    -h, --help        show this help

Every program is checked at two sizes in every implementation before anything
is timed, and every timed run is checked again. A wrong or failed run stops the
suite with exit code 1 and writes no results. With --baseline or --python the
implementations take turns, one timed run each, so that a busy moment on the
machine falls on all of them alike.
";

/// What the command line asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub settings: Settings,
    pub sarfar: Option<PathBuf>,
    /// An earlier `sarfar` binary to time as well.
    pub baseline: Option<PathBuf>,
    /// The Python interpreter to time `bench/python/` with as well.
    pub python: Option<PathBuf>,
    pub out: Option<PathBuf>,
    pub render: Option<PathBuf>,
    pub check_only: bool,
}

/// Parse the arguments after the program name. `--help` is the caller's.
pub fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut runs: Option<usize> = None;
    let mut warmups: Option<usize> = None;
    let mut sarfar: Option<PathBuf> = None;
    let mut baseline: Option<PathBuf> = None;
    let mut python: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut render: Option<PathBuf> = None;
    let mut check_only = false;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_string())),
            _ => (arg.as_str(), None),
        };
        let mut value = || -> Result<String, String> {
            if let Some(value) = inline.clone() {
                return Ok(value);
            }
            index += 1;
            args.get(index)
                .cloned()
                .ok_or_else(|| format!("`{flag}` needs a value"))
        };
        match flag {
            "--runs" => set(&mut runs, flag, count(flag, &value()?, 1)?)?,
            "--warmups" => set(&mut warmups, flag, count(flag, &value()?, 0)?)?,
            "--sarfar" => set(&mut sarfar, flag, PathBuf::from(value()?))?,
            "--baseline" => set(&mut baseline, flag, path(flag, value()?)?)?,
            "--python" => set(&mut python, flag, path(flag, value()?)?)?,
            "--out" => set(&mut out, flag, PathBuf::from(value()?))?,
            "--render" => set(&mut render, flag, PathBuf::from(value()?))?,
            "--check" if inline.is_none() => {
                if check_only {
                    return Err("`--check` is given twice".into());
                }
                check_only = true;
            }
            _ => return Err(format!("unknown option `{arg}`")),
        }
        index += 1;
    }
    Ok(Options {
        settings: Settings {
            warmups: warmups.unwrap_or(2),
            runs: runs.unwrap_or(10),
        },
        sarfar,
        baseline,
        python,
        out,
        render,
        check_only,
    })
}

fn set<T>(slot: &mut Option<T>, flag: &str, value: T) -> Result<(), String> {
    if slot.is_some() {
        return Err(format!("`{flag}` is given twice"));
    }
    *slot = Some(value);
    Ok(())
}

fn path(flag: &str, value: String) -> Result<PathBuf, String> {
    if value.is_empty() {
        return Err(format!("`{flag}` needs a path"));
    }
    Ok(PathBuf::from(value))
}

fn count(flag: &str, value: &str, least: usize) -> Result<usize, String> {
    match value.parse::<usize>() {
        Ok(n) if n >= least => Ok(n),
        _ => Err(format!(
            "`{flag}` needs a whole number of at least {least}, found `{value}`"
        )),
    }
}
