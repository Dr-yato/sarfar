//! `sarfar-bench`: build the release `sarfar` binary and the optimized Rust
//! programs, check every checksum, time the suite, and write
//! `bench/results/<date>-<commit>.json` and `.md`. See `docs/benchmarks.md`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

use sarfar_bench::{
    describe_machine, git_info, markdown, parse_args, read_loadavg, result_stem, run_suite,
    utc_timestamp, verify_suite, Options, ProcessExec, Results, Suite, Toolchain, FORMAT, USAGE,
};

/// How each Rust program is compiled: what `cargo build --release` does for
/// a single file, with one codegen unit.
const RUST_FLAGS: &[&str] = &[
    "--edition",
    "2021",
    "-C",
    "opt-level=3",
    "-C",
    "codegen-units=1",
];

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let options = match parse_args(&args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(options: &Options) -> Result<(), String> {
    if let Some(path) = &options.render {
        let text = fs::read_to_string(path)
            .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        let results: Results = serde_json::from_str(&text)
            .map_err(|err| format!("{} is not a results file: {err}", path.display()))?;
        print!("{}", markdown(&results));
        return Ok(());
    }

    let load_start = read_loadavg();
    let root = workspace_root()?;
    // The source as it is built, before anything can change during the run.
    let git = git_info(&root);
    let suite = Suite::load(&root.join("bench/suite.json"))?;
    let target = env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .map(|dir| {
            if dir.is_absolute() {
                dir
            } else {
                root.join(dir)
            }
        })
        .unwrap_or_else(|| root.join("target"));
    let rustc = env::var("RUSTC").unwrap_or_else(|_| "rustc".into());

    let (sarfar, sarfar_build) = match &options.sarfar {
        Some(path) => (path.clone(), format!("given as {}", path.display())),
        None => (
            build_sarfar(&root, &target)?,
            "cargo build --release -p sarfar".into(),
        ),
    };
    let rust_bin = target.join("bench-rust");
    compile_rust(&root, &rustc, &suite, &rust_bin)?;

    let mut exec = ProcessExec {
        root: root.clone(),
        sarfar: sarfar.clone(),
        rust_bin,
    };
    let mut log = |line: &str| eprintln!("sarfar-bench: {line}");
    if options.check_only {
        verify_suite(&mut exec, &suite, &mut log).map_err(|err| err.to_string())?;
        eprintln!(
            "sarfar-bench: every checksum matches, at two sizes, for {} programs in both languages",
            suite.programs.len()
        );
        return Ok(());
    }
    let programs =
        run_suite(&mut exec, &suite, &options.settings, &mut log).map_err(|err| err.to_string())?;
    let load_end = read_loadavg();

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| err.to_string())?
        .as_secs();
    let results = Results {
        format: FORMAT,
        date: utc_timestamp(now),
        git,
        machine: describe_machine(),
        load_average_start: load_start,
        load_average_end: load_end,
        toolchain: Toolchain {
            rustc: version(Command::new(&rustc).arg("--version")),
            sarfar: version(Command::new(&sarfar).arg("--version")),
            sarfar_build,
            rust_flags: RUST_FLAGS.iter().map(|s| s.to_string()).collect(),
        },
        settings: options.settings,
        programs,
    };

    let out = match &options.out {
        Some(dir) => dir.clone(),
        None => root.join("bench/results"),
    };
    fs::create_dir_all(&out).map_err(|err| format!("cannot create {}: {err}", out.display()))?;
    let stem = result_stem(&results);
    let json = out.join(format!("{stem}.json"));
    let md = out.join(format!("{stem}.md"));
    let text = serde_json::to_string_pretty(&results).map_err(|err| err.to_string())? + "\n";
    fs::write(&json, text).map_err(|err| format!("cannot write {}: {err}", json.display()))?;
    let table = markdown(&results);
    fs::write(&md, &table).map_err(|err| format!("cannot write {}: {err}", md.display()))?;
    print!("{table}");
    eprintln!(
        "sarfar-bench: wrote {} and {}",
        json.display(),
        md.display()
    );
    Ok(())
}

/// The repository this binary was built from: it holds `bench/`.
fn workspace_root() -> Result<PathBuf, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    root.canonicalize()
        .map_err(|err| format!("cannot find the repository at {}: {err}", root.display()))
}

fn build_sarfar(root: &Path, target: &Path) -> Result<PathBuf, String> {
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    eprintln!("sarfar-bench: cargo build --release -p sarfar");
    let status = Command::new(cargo)
        .args(["build", "--release", "-p", "sarfar"])
        .current_dir(root)
        .status()
        .map_err(|err| format!("cannot run cargo: {err}"))?;
    if !status.success() {
        return Err("`cargo build --release -p sarfar` failed".into());
    }
    let binary = target
        .join("release")
        .join(format!("sarfar{}", env::consts::EXE_SUFFIX));
    if !binary.is_file() {
        return Err(format!("no sarfar binary at {}", binary.display()));
    }
    Ok(binary)
}

fn compile_rust(root: &Path, rustc: &str, suite: &Suite, out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|err| format!("cannot create {}: {err}", out.display()))?;
    for p in &suite.programs {
        let source = root.join(format!("bench/rust/{}.rs", p.name));
        let binary = out.join(format!("{}{}", p.name, env::consts::EXE_SUFFIX));
        eprintln!(
            "sarfar-bench: {rustc} {} bench/rust/{}.rs",
            RUST_FLAGS.join(" "),
            p.name
        );
        let status = Command::new(rustc)
            .args(RUST_FLAGS)
            .arg(&source)
            .arg("-o")
            .arg(&binary)
            .status()
            .map_err(|err| format!("cannot run {rustc}: {err}"))?;
        if !status.success() {
            return Err(format!("{rustc} failed on {}", source.display()));
        }
    }
    Ok(())
}

/// The first line a `--version` command prints, or `unknown`.
fn version(command: &mut Command) -> String {
    command
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| {
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .map(|line| line.trim().to_string())
        })
        .unwrap_or_else(|| "unknown".into())
}
