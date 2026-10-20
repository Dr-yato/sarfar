//! `sarfar` command line. The library behind it is `sarfarc`.
//!
//! `run` and `check` share one diagnostic type. `--output json` prints that
//! type; the default prints the same data for humans.

#![forbid(unsafe_code)]

mod lsp;

use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use sarfarc::{
    check_source, format_source, io_diagnostic, render_human, report_exit_code, run_source_with,
    Access, Input, Report, RunOptions, VERSION,
};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match dispatch(&args) {
        Ok(code) => ExitCode::from(code as u8),
        Err(usage) => {
            eprintln!("error: {usage}");
            eprintln!("note: run `sarfar --help` for usage.");
            ExitCode::from(2)
        }
    }
}

fn dispatch(args: &[String]) -> Result<i32, String> {
    if args.is_empty() {
        return Err("missing command".to_string());
    }
    match args[0].as_str() {
        "--help" | "-h" | "help" => {
            print_help();
            Ok(0)
        }
        "--version" | "-V" | "version" => {
            println!("sarfar {VERSION}");
            Ok(0)
        }
        "run" => cmd_run(&args[1..]),
        "check" => cmd_check(&args[1..]),
        "fmt" => cmd_fmt(&args[1..]),
        "new" => cmd_new(&args[1..]),
        "lsp" => Ok(lsp::serve()),
        "build" => Ok(stub("build")),
        "test" => Ok(stub("test")),
        other if other.starts_with('-') => Err(format!("unknown option `{other}`")),
        other => Err(format!("unknown command `{other}`")),
    }
}

fn print_help() {
    println!(
        r#"sarfar {VERSION} — the SARFAR language toolchain

USAGE:
    sarfar <command> [options]

COMMANDS:
    run <file> [options] [-- args...]    Execute a .sfr program
        --allow-read[=DIR]               Let read_file open files (anywhere, or under DIR; repeatable)
        --allow-write[=DIR]              Let write_file create files (anywhere, or under DIR; repeatable)
        --output human|json              Diagnostics format (human output streams as it runs)
    check <file> [--output human|json]   Parse, typecheck, and check moves; do not run
    fmt <file> [--write | --check]       Canonical format (parse, then pretty-print)
    new <name>                           Scaffold <name>/main.sfr
    lsp                                  Language server over stdin/stdout for editors
    build                                Not implemented in v0.21
    test                                 Not implemented in v0.21

OPTIONS:
    --version                            Print sarfar {VERSION}
    --help                               Print this help

EXIT CODES:
    0    success
    1    the program reported diagnostics, or fmt --check would change the file
    2    usage error, or a command that is not implemented in v0.21
    3    input/output error (missing file, unreadable path, scaffold conflict)

Human output is the default. `--output json` prints the same diagnostics as
JSON on stdout. See docs/diagnostics.md."#
    );
}

fn stub(command: &str) -> i32 {
    eprintln!("error: `sarfar {command}` is not implemented yet in v0.21");
    eprintln!(
        "note: v0.21 runs programs with an interpreter. This command is reserved for a later phase."
    );
    2
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Output {
    Human,
    Json,
}

fn cmd_run(args: &[String]) -> Result<i32, String> {
    // Everything after `--` belongs to the program (`args()`).
    let split = args.iter().position(|a| a == "--").unwrap_or(args.len());
    let program_args = args.get(split + 1..).unwrap_or_default().to_vec();
    let mut own = Vec::new();
    let mut read = Access::Denied;
    let mut write = Access::Denied;
    for arg in &args[..split] {
        if let Some(rest) = arg.strip_prefix("--allow-read") {
            grant(&mut read, rest, "--allow-read")?;
        } else if let Some(rest) = arg.strip_prefix("--allow-write") {
            grant(&mut write, rest, "--allow-write")?;
        } else {
            own.push(arg.clone());
        }
    }
    let (file, output) = parse_file_output(&own)?;
    let source = match read_source(&file) {
        Ok(source) => source,
        Err(report) => return Ok(emit(&report, output)),
    };
    let options = RunOptions {
        args: program_args,
        stdin: Input::Inherit,
        // JSON output carries stdout inside the report, so only human output
        // streams.
        stream: output == Output::Human,
        read,
        write,
    };
    Ok(emit(&run_source_with(&file, &source, &options), output))
}

/// `--allow-read` grants every path; `--allow-read=DIR` adds one directory.
fn grant(access: &mut Access, rest: &str, flag: &str) -> Result<(), String> {
    if rest.is_empty() {
        *access = Access::Everywhere;
        return Ok(());
    }
    let dir = rest
        .strip_prefix('=')
        .filter(|dir| !dir.is_empty())
        .ok_or_else(|| format!("unknown option `{flag}{rest}` (use `{flag}` or `{flag}=DIR`)"))?;
    match access {
        Access::Everywhere => {}
        Access::Under(dirs) => dirs.push(dir.into()),
        Access::Denied => *access = Access::Under(vec![dir.into()]),
    }
    Ok(())
}

fn cmd_check(args: &[String]) -> Result<i32, String> {
    let (file, output) = parse_file_output(args)?;
    let source = match read_source(&file) {
        Ok(source) => source,
        Err(report) => return Ok(emit(&report, output)),
    };
    Ok(emit(&check_source(&file, &source), output))
}

fn parse_file_output(args: &[String]) -> Result<(String, Output), String> {
    let mut file = None;
    let mut output = Output::Human;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--output" {
            index += 1;
            let value = args
                .get(index)
                .ok_or_else(|| "missing value for --output".to_string())?;
            output = parse_output(value)?;
        } else if let Some(value) = arg.strip_prefix("--output=") {
            output = parse_output(value)?;
        } else if arg.starts_with('-') {
            return Err(format!("unknown option `{arg}`"));
        } else if file.is_some() {
            return Err(format!("unexpected argument `{arg}`"));
        } else {
            file = Some(arg.clone());
        }
        index += 1;
    }
    let file = file.ok_or_else(|| "missing source file".to_string())?;
    Ok((file, output))
}

fn parse_output(value: &str) -> Result<Output, String> {
    match value {
        "human" => Ok(Output::Human),
        "json" => Ok(Output::Json),
        other => Err(format!(
            "unknown output `{other}` (expected `human` or `json`)"
        )),
    }
}

fn cmd_fmt(args: &[String]) -> Result<i32, String> {
    let mut file = None;
    let mut write = false;
    let mut check = false;
    for arg in args {
        if arg == "--write" {
            write = true;
        } else if arg == "--check" {
            check = true;
        } else if arg.starts_with('-') {
            return Err(format!("unknown option `{arg}`"));
        } else if file.is_some() {
            return Err(format!("unexpected argument `{arg}`"));
        } else {
            file = Some(arg.clone());
        }
    }
    if write && check {
        return Err("`--write` and `--check` cannot be used together".to_string());
    }
    let file = file.ok_or_else(|| "missing source file".to_string())?;
    let source = match read_source(&file) {
        Ok(source) => source,
        Err(report) => return Ok(emit(&report, Output::Human)),
    };
    match format_source(&file, &source) {
        Ok(formatted) => {
            if check {
                if formatted == source {
                    Ok(0)
                } else {
                    eprintln!("error: `{file}` is not formatted canonically");
                    eprintln!("note: run `sarfar fmt --write {file}` to rewrite it");
                    Ok(1)
                }
            } else if write {
                if formatted != source && fs::write(&file, &formatted).is_err() {
                    let report = Report::failure(
                        "",
                        vec![io_diagnostic(&file, "could not write the formatted source")],
                    );
                    return Ok(emit(&report, Output::Human));
                }
                Ok(0)
            } else {
                print!("{formatted}");
                Ok(0)
            }
        }
        Err(report) => Ok(emit(&report, Output::Human)),
    }
}

fn cmd_new(args: &[String]) -> Result<i32, String> {
    if args.len() != 1 {
        return Err("usage: sarfar new <name>".to_string());
    }
    let name = &args[0];
    if !valid_project_name(name) {
        return Err(
            "project name must start with a letter and contain only letters, digits, `_`, or `-`"
                .to_string(),
        );
    }
    let dir = Path::new(name);
    if dir.exists() {
        eprintln!("error: `{name}` already exists");
        eprintln!("note: choose a new directory name");
        return Ok(3);
    }
    if fs::create_dir(dir).is_err() {
        eprintln!("error: could not create directory `{name}`");
        return Ok(3);
    }
    let source = format!("main {{\n    echo(\"Hello from {name}\")\n}}\n");
    if fs::write(dir.join("main.sfr"), source).is_err() {
        eprintln!("error: could not write `{name}/main.sfr`");
        return Ok(3);
    }
    println!("created {name}/main.sfr");
    Ok(0)
}

fn valid_project_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(ch) if ch.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
}

fn read_source(path: &str) -> Result<String, Report> {
    match fs::read_to_string(path) {
        Ok(source) => Ok(source),
        Err(err) => Err(Report::failure(
            "",
            vec![io_diagnostic(path, &err.to_string())],
        )),
    }
}

fn emit(report: &Report, output: Output) -> i32 {
    match output {
        Output::Human => {
            print!("{}", report.stdout);
            if !report.diagnostics.is_empty() {
                eprint!("{}", render_human(&report.diagnostics));
            }
        }
        Output::Json => match serde_json::to_string_pretty(report) {
            Ok(json) => println!("{json}"),
            Err(err) => {
                eprintln!("error: failed to encode JSON diagnostics: {err}");
                return 2;
            }
        },
    }
    report_exit_code(report)
}
