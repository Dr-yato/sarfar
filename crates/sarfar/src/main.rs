//! `sarfar` command line. The library behind it is `sarfarc`.
//!
//! `run` and `check` share one diagnostic type. `--output json` prints that
//! type; the default prints the same data for humans.

#![forbid(unsafe_code)]

mod lsp;
mod mcp;
mod strict;
mod uri;

use std::collections::HashMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use sarfarc::package::{self, Graph, LockCheck, LockNote};
use sarfarc::sources::resolve;
use sarfarc::{
    check_package_source, check_source_with, format_source, io_diagnostic, list_tests,
    package_test_files, render_human, report_exit_code, run_source_with, test_directory,
    test_files, test_package, test_source_opts, Access, AuditOptions, AuditTo, Capability,
    Diagnostic, EnvAccess, Imports, Input, Interface, Report, RunOptions, SuiteReport, TestFile,
    TestOptions, TestOutcome, TestReport, TestStatus, DEFAULT_AUDIT_BYTES, DEFAULT_AUDIT_RECORDS,
    VERSION,
};

/// The address-space limit of this process, when it is below what sarfar
/// needs to start (limits, third review: under 63 MB the process aborted
/// with "memory allocation failed" after its compiler thread started).
/// Linux only: elsewhere the limit is not read.
fn small_address_space() -> Option<u64> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let limits = std::fs::read_to_string("/proc/self/limits").ok()?;
    let line = limits
        .lines()
        .find(|l| l.starts_with("Max address space"))?;
    let soft: u64 = line
        .trim_start_matches("Max address space")
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    (soft < sarfarc::MIN_ADDRESS_SPACE as u64).then_some(soft)
}

fn main() -> ExitCode {
    // A reader that closes the pipe early (`sarfar check ... | head`)
    // ends the command quietly, as other command-line tools do, and not
    // with a panic (limits).
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info.to_string();
        if message.contains("Broken pipe") || message.contains("failed printing to stdout") {
            std::process::exit(141);
        }
        default_hook(info);
    }));
    if let Some(limit) = small_address_space() {
        eprintln!(
            "error: sarfar needs at least {} MiB of address space, and `ulimit -v` gives it {} KiB: raise the limit",
            sarfarc::MIN_ADDRESS_SPACE >> 20,
            limit >> 10
        );
        return ExitCode::from(3);
    }
    // `env::args` panics on an argument that is not UTF-8 (v0.47 fix).
    let raw: Vec<OsString> = env::args_os().skip(1).collect();
    let args: Vec<String> = raw
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let outcome = match raw.iter().position(|arg| arg.to_str().is_none()) {
        Some(bad) => not_utf8(&args, bad),
        None => dispatch(&args),
    };
    match outcome {
        Ok(code) => ExitCode::from(code as u8),
        Err(usage) => {
            eprintln!("error: {usage}");
            eprintln!("note: run `sarfar --help` for usage.");
            ExitCode::from(2)
        }
    }
}

/// An argument that is not valid UTF-8 (v0.47), shown with `U+FFFD` in
/// place of the bytes that are not. SARFAR takes paths and program
/// arguments as UTF-8 text, so it cannot use it. Where a command reads a
/// path (the file or directory of `run`, `check`, `test`, and `fmt`, or the
/// `DIR` of `--allow-read=DIR` and `--allow-write=DIR`), it is `SFR-E0024`,
/// exit 3, as for any path that cannot be read, in the format `--output`
/// asks for. Anything else (a command, an option, an option's value, a
/// program argument after `--`) is a usage error, exit 2.
fn not_utf8(args: &[String], bad: usize) -> Result<i32, String> {
    let arg = &args[bad];
    let usage = |what: &str| Err(format!("{what} `{arg}` is not valid UTF-8"));
    let command = args[0].as_str();
    if bad == 0 {
        return usage("the command");
    }
    if !matches!(command, "run" | "check" | "test" | "fmt" | "audit") {
        return usage("the argument");
    }
    // Everything after `--` belongs to the program, whose `args()` are
    // strings.
    let split = args.iter().position(|a| a == "--").unwrap_or(args.len());
    if command == "run" && bad > split {
        return usage("the program argument");
    }
    let previous = args[bad - 1].as_str();
    for flag in [
        "--output",
        "--filter",
        "--skip",
        "--timeout-steps",
        "--max-steps",
        "--max-memory",
        "--max-output",
        "--audit",
        "--audit-max-records",
        "--audit-max-bytes",
    ] {
        if previous == flag || arg.starts_with(&format!("{flag}=")) {
            return usage(&format!("the value of `{flag}`"));
        }
    }
    let path = match arg
        .strip_prefix("--allow-read=")
        .or_else(|| arg.strip_prefix("--allow-write="))
    {
        Some(dir) => dir,
        None if arg.starts_with('-') => return usage("the option"),
        None => arg.as_str(),
    };
    let own = &args[1..split];
    let json = command != "fmt"
        && (own.windows(2).any(|w| w == ["--output", "json"])
            || own.iter().any(|a| a == "--output=json"));
    let mut diagnostic = io_diagnostic(path, "the path is not valid UTF-8");
    diagnostic.suggested_fix = Some(
        "SARFAR reads paths as UTF-8 text. Rename the file or directory to a UTF-8 name."
            .to_string(),
    );
    let output = if json { Output::Json } else { Output::Human };
    Ok(emit(&Report::failure("", vec![diagnostic]), output))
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
        "mcp" => match args.get(1) {
            None => Ok(mcp::serve()),
            Some(arg) => Err(format!(
                "unexpected argument `{arg}` (`sarfar mcp` takes none; see docs/mcp.md)"
            )),
        },
        "build" => Ok(stub("build")),
        "test" => cmd_test(&args[1..]),
        "call" => cmd_call(&args[1..]),
        "lock" => cmd_lock(&args[1..]),
        "audit" => cmd_audit(&args[1..]),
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
    run [<file>] [options] [-- args...]  Execute a .sfr program; without <file>, inside a package,
                                         the package's main file
        --allow-read[=DIR]               Let read_file open files (anywhere, or under DIR; repeatable)
        --allow-write[=DIR]              Let write_file create files (anywhere, or under DIR; repeatable)
        --allow-env[=NAME,...]           Let env read environment variables (all, or the NAMEs;
                                         repeatable)
                                         A program's @allow(...) declarations narrow these grants
        --max-steps N                    Stop after N interpreter steps (SFR-E0064; no limit by
                                         default)
        --max-memory BYTES               Stop when the program's values would take more than BYTES,
                                         counted by the interpreter (SFR-E0109); K, M, G suffixes
        --max-output BYTES               Stop before output and files written pass BYTES (SFR-E0110)
        --strict                         Every capability, args() and read_line() too, must be
                                         declared with @allow; limits default to 100000000 steps,
                                         256M memory, 16M output, 1M of source (docs/security.md)
        --max-source BYTES               Refuse more source than BYTES, imports included, before
                                         reading it (SFR-E0046; 16M by default, 1M with --strict)
        --audit FILE                     Write an audit log of every rounding, split, conversion,
                                         capability use, and contract check (JSON Lines,
                                         docs/audit.md)
        --audit-max-records N            Cap on its event records (default 100000)
        --audit-max-bytes BYTES          Cap on their bytes (default 64M)
        --output human|json              Diagnostics format (human output streams as it runs)
    check [<file>] [--output human|json] Parse, typecheck, and check moves and @allow declarations;
                                         do not run. Lists what the program declares. Without
                                         <file>, inside a package, every .sfr file of the package
        --strict                         Check as `run --strict` would, and list for review every
                                         contract, convention chosen, and amount() call, with the
                                         limits a strict run applies (--max-* change them)
    test [<file|dir>] [options]          Run the `test "name" {{ ... }}` blocks of a file, or of
                                         every .sfr file under a directory; without either,
                                         inside a package, of every file of the package
        --filter TEXT                    Only the tests whose name contains TEXT
        --skip TEXT                      Leave out tests whose name contains TEXT (repeatable)
        --list                           Print the test names; run nothing
        --timeout-steps N                Fail a test after N interpreter steps (default 50000000);
                                         --max-steps N is the same
        --max-memory BYTES               As for run, for each test on its own
        --max-output BYTES               As for run, for each test on its own
        --strict                         As for run (the step default stays 50000000)
        --max-source BYTES               As for run
        --allow-read[=DIR]               As for run
        --allow-write[=DIR]              As for run
        --allow-env[=NAME,...]           As for run
        --output human|json              Report format
    call <file> <function> [options]     Call an @entry function with its arguments as one JSON
                                         object, and print its result as JSON (docs/calling.md)
        --args JSON                      The arguments: {{"name": value, ...}} (default {{}})
        --args-file FILE                 Read the arguments from FILE
        --args-stdin                     Read the arguments from standard input
        --numbers                        Write decimals and amounts as JSON numbers (to_json_numbers)
        --list                           List the file's entries, their types and contracts
        --allow-read[=DIR], --allow-write[=DIR], --allow-env[=NAME,...]
                                         As for run
        --max-steps, --max-memory, --max-output, --max-source, --strict,
        --audit FILE, --audit-max-records, --audit-max-bytes
                                         As for run; the arguments' decode and
                                         the result's encode count (a limit hit
                                         there is exit 1, not 5)
        --output human|json              Result and diagnostics format
    fmt <file> [--write | --check]       Canonical format (parse, then pretty-print)
    new <name>                           Scaffold a package: <name>/sarfar.toml and <name>/main.sfr
    audit summarize <file> [--output human|json]
                                         Totals of an audit log: roundings per rule, the sum of
                                         rounding differences per currency, the largest one
    lock                                 Write the package's sarfar.lock again, after a dependency
                                         changed (check, run, and test write a missing one when
                                         they succeed)
    lsp                                  Language server over stdin/stdout for editors
    mcp                                  Model Context Protocol server over stdin/stdout for AI
                                         agents: check, run, test, fmt, explain, and symbols, types,
                                         definitions, and references (docs/mcp.md)
    build                                Not implemented in v0.79

OPTIONS:
    --version                            Print sarfar {VERSION}
    --help                               Print this help

EXIT CODES:
    0    success
    1    the program reported diagnostics, a test failed, or fmt --check would change the file
    2    usage error, or a command that is not implemented in v0.79
    3    input/output error (missing file, unreadable path, scaffold conflict)
    4    call: the function returned the Err of its Result
    5    call: refused for what the caller passed (not an entry, or arguments refused)

Human output is the default. `--output json` prints the same diagnostics as
JSON on stdout. See docs/diagnostics.md."#
    );
}

fn stub(command: &str) -> i32 {
    eprintln!("error: `sarfar {command}` is not implemented yet in v0.79");
    eprintln!(
        "note: v0.79 runs programs with an interpreter. This command is reserved for a later phase."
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
    let mut env = EnvAccess::Denied;
    let mut limits = Limits::default();
    let mine = &args[..split];
    let mut index = 0;
    while index < mine.len() {
        let arg = &mine[index];
        if let Some(rest) = arg.strip_prefix("--allow-read") {
            grant(&mut read, rest, "--allow-read")?;
        } else if let Some(rest) = arg.strip_prefix("--allow-write") {
            grant(&mut write, rest, "--allow-write")?;
        } else if let Some(rest) = arg.strip_prefix("--allow-env") {
            grant_env(&mut env, rest)?;
        } else if !limits.flag(arg, mine, &mut index, LimitFlags::Run)? {
            own.push(arg.clone());
        }
        index += 1;
    }
    let (file, output) = parse_file_output(&own)?;
    let audit = limits.audit_options()?;
    // Without a file, inside a package: its main file (v0.59).
    let (file, package) = match file {
        Some(file) => (file, None),
        None => {
            let here = package_here("run")?;
            let graph = match here.load() {
                Ok(graph) => graph,
                Err(report) => return Ok(emit(&report, output)),
            };
            let main = here.file(&graph.root().main);
            if !main.is_file() {
                let lock = here.lock(&graph, false, RUN_PASSES);
                if output == Output::Human {
                    print_lock_note(lock.as_ref());
                }
                let mut diagnostic = io_diagnostic(&main.display().to_string(), "no such file");
                diagnostic.suggested_fix = Some(format!(
                    "`sarfar run` runs the package's main file: `{}`, unless sarfar.toml names another with `main = \"...\"` under `[package]`. Create it, or set `main`.",
                    package::DEFAULT_MAIN
                ));
                return Ok(emit(
                    &with_lock(Report::failure("", vec![diagnostic]), lock),
                    output,
                ));
            }
            (main.display().to_string(), Some((here, graph)))
        }
    };
    // After the run (v0.63): the lock is written only when it succeeded.
    let lock = |ok: bool| {
        let lock = package
            .as_ref()
            .and_then(|(here, graph)| here.lock(graph, ok, RUN_PASSES));
        if output == Output::Human {
            print_lock_note(lock.as_ref());
        }
        lock
    };
    let source = match read_source(&file) {
        Ok(source) => source,
        Err(report) => {
            let lock = lock(false);
            return Ok(emit(&with_lock(report, lock), output));
        }
    };
    let options = RunOptions {
        args: program_args,
        stdin: Input::Inherit,
        // JSON output carries stdout inside the report, so only human output
        // streams.
        stream: output == Output::Human,
        read,
        write,
        env,
        // `sarfar run` has no limit but those asked for (v0.79), or under
        // `--strict` its defaults.
        max_steps: limits.max_steps,
        max_memory: limits.max_memory,
        max_output: limits.max_output,
        strict: limits.strict,
        max_source: limits.max_source,
        audit,
        imports: Imports::FileDir,
        interface: Interface::Cli,
        declared: Vec::new(),
        // Paths start from where the command runs.
        files_dir: None,
        entry_arguments: None,
    };
    let report = run_source_with(&file, &source, &options);
    let lock = lock(report.ok);
    Ok(emit(&with_lock(report, lock), output))
}

/// `sarfar call <file> <function>` (v0.78): call an `@entry`
/// function with its arguments as one JSON object, and print its result
/// as JSON: the result alone on stdout, so a host can read it; what the
/// program writes with `echo`, and diagnostics, on stderr. `--list`
/// prints the file's entries instead.
fn cmd_call(args: &[String]) -> Result<i32, String> {
    let mut positional = Vec::new();
    let mut arguments: Option<(String, String)> = None;
    let mut numbers = false;
    let mut list = false;
    let mut output = Output::Human;
    let mut read = Access::Denied;
    let mut write = Access::Denied;
    let mut env = EnvAccess::Denied;
    // The limits, strict mode, and audit log of `sarfar run` (limits).
    let mut limits = Limits::default();
    let mut index = 0;
    let given = |flag: &str, value: String, arguments: &mut Option<(String, String)>| {
        if let Some((first, _)) = arguments {
            return Err(format!(
                "`{flag}` and `{first}` both give the arguments; give them once"
            ));
        }
        *arguments = Some((flag.to_string(), value));
        Ok(())
    };
    while index < args.len() {
        let arg = &args[index];
        if arg == "--args" || arg == "--args-file" {
            index += 1;
            let value = args
                .get(index)
                .ok_or_else(|| format!("missing value for {arg}"))?;
            given(arg, value.clone(), &mut arguments)?;
        } else if let Some(value) = arg.strip_prefix("--args=") {
            given("--args", value.to_string(), &mut arguments)?;
        } else if let Some(value) = arg.strip_prefix("--args-file=") {
            given("--args-file", value.to_string(), &mut arguments)?;
        } else if arg == "--args-stdin" {
            given(arg, String::new(), &mut arguments)?;
        } else if arg == "--numbers" {
            once("--numbers", numbers)?;
            numbers = true;
        } else if arg == "--list" {
            once("--list", list)?;
            list = true;
        } else if arg == "--output" {
            index += 1;
            let value = args
                .get(index)
                .ok_or_else(|| "missing value for --output".to_string())?;
            output = parse_output(value)?;
        } else if let Some(value) = arg.strip_prefix("--output=") {
            output = parse_output(value)?;
        } else if let Some(rest) = arg.strip_prefix("--allow-read") {
            grant(&mut read, rest, "--allow-read")?;
        } else if let Some(rest) = arg.strip_prefix("--allow-write") {
            grant(&mut write, rest, "--allow-write")?;
        } else if let Some(rest) = arg.strip_prefix("--allow-env") {
            grant_env(&mut env, rest)?;
        } else if limits.flag(arg, args, &mut index, LimitFlags::Run)? {
        } else if arg.starts_with('-') {
            return Err(format!("unknown option `{arg}`"));
        } else {
            positional.push(arg.clone());
        }
        index += 1;
    }
    let audit = limits.audit_options()?;
    let file = positional
        .first()
        .ok_or_else(|| "missing file (`sarfar call <file> <function> --args JSON`)".to_string())?
        .clone();
    let function = match (positional.get(1), list) {
        (Some(_), true) => return Err("`--list` takes the file alone, not a function".to_string()),
        (None, false) => {
            return Err(format!(
                "missing function (`sarfar call {file} <function> --args JSON`; `sarfar call {file} --list` lists the entries)"
            ))
        }
        (function, _) => function.cloned(),
    };
    if let Some(extra) = positional.get(2) {
        return Err(format!("unexpected argument `{extra}`"));
    }
    if list && (arguments.is_some() || numbers) {
        return Err("`--list` runs nothing, so it takes no arguments or `--numbers`".to_string());
    }
    if list && audit.is_some() {
        return Err("`--list` runs nothing, so it writes no audit log".to_string());
    }
    // Whatever cannot be read is reported in the shape of the command's
    // report (v0.78): a call's, with status `cannot_be_read`, or a list.
    let cannot = |diagnostic: Diagnostic| match &function {
        Some(function) => emit_call(
            &sarfarc::entry::CallReport::cannot_be_read(function, vec![diagnostic]),
            output,
        ),
        None => emit_entries(
            &sarfarc::entry::EntriesReport {
                ok: false,
                entries: Vec::new(),
                diagnostics: vec![diagnostic],
            },
            output,
        ),
    };
    let source = match read_source(&file) {
        Ok(source) => source,
        Err(report) => return Ok(cannot(report.diagnostics[0].clone())),
    };
    let options = RunOptions {
        read,
        write,
        env,
        // The program has no standard input of its own: `--args-stdin`
        // may read it.
        stdin: Input::Text(String::new()),
        max_steps: limits.max_steps,
        max_memory: limits.max_memory,
        max_output: limits.max_output,
        strict: limits.strict,
        max_source: limits.max_source,
        audit,
        ..RunOptions::default()
    };
    let Some(function) = function.clone() else {
        return Ok(emit_entries(
            &sarfarc::entries_source_with(&file, &source, &options),
            output,
        ));
    };
    let limit = sarfarc::MAX_ARGUMENT_BYTES as u64;
    let too_large = |bytes: u64| {
        emit_call(
            &sarfarc::call_source_too_large(&file, &source, &function, bytes, &options),
            output,
        )
    };
    let text = match arguments {
        None => "{}".to_string(),
        Some((flag, value)) if flag == "--args" => value,
        Some((flag, path)) if flag == "--args-file" => {
            let unreadable = |message: String| io_diagnostic(&path, &message);
            let meta = match fs::metadata(&path) {
                Ok(meta) => meta,
                Err(err) => return Ok(cannot(unreadable(err.to_string()))),
            };
            if !meta.is_file() {
                return Ok(cannot(unreadable("not a regular file".to_string())));
            }
            if meta.len() > limit {
                return Ok(too_large(meta.len()));
            }
            match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(err) => return Ok(cannot(unreadable(err.to_string()))),
            }
        }
        Some(_) => {
            let mut bytes = Vec::new();
            let read = std::io::Read::read_to_end(
                &mut std::io::Read::take(std::io::stdin(), limit + 1),
                &mut bytes,
            );
            if let Err(err) = read {
                return Ok(cannot(io_diagnostic("<stdin>", &err.to_string())));
            }
            if bytes.len() as u64 > limit {
                // How much more there is is not read: at least this.
                return Ok(too_large(bytes.len() as u64));
            }
            match String::from_utf8(bytes) {
                Ok(text) => text,
                Err(err) => {
                    let mut diagnostic = io_diagnostic(
                        "<stdin>",
                        &format!(
                            "the arguments on standard input are not UTF-8 (the byte at offset {})",
                            err.utf8_error().valid_up_to()
                        ),
                    );
                    diagnostic.suggested_fix =
                        Some("Send the arguments as UTF-8 JSON text.".to_string());
                    return Ok(cannot(diagnostic));
                }
            }
        }
    };
    let report = sarfarc::call_source_with(&file, &source, &function, &text, &options, numbers);
    Ok(emit_call(&report, output))
}

/// A call's report as JSON text: its fields, with `result` the exact
/// text `to_json` wrote (v0.78: not read back and written again, so the
/// fields keep their declared order and every number its digits).
/// `exit_code` is added for `sarfar_call`.
pub(crate) fn call_json(
    report: &sarfarc::entry::CallReport,
    exit_code: Option<i32>,
    lock: Option<&LockNote>,
    pretty: bool,
) -> String {
    #[derive(serde::Serialize)]
    struct Out<'a> {
        ok: bool,
        status: sarfarc::entry::CallStatus,
        #[serde(skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
        function: &'a str,
        result: Option<Box<serde_json::value::RawValue>>,
        stdout: &'a str,
        diagnostics: &'a [Diagnostic],
        #[serde(skip_serializing_if = "<[_]>::is_empty")]
        capabilities: &'a [Capability],
        #[serde(skip_serializing_if = "Option::is_none")]
        lock: Option<&'a LockNote>,
        #[serde(skip_serializing_if = "<[_]>::is_empty")]
        audit: &'a [sarfarc::audit::AuditRecord],
    }
    let out = Out {
        ok: report.ok,
        status: report.status,
        exit_code,
        function: &report.function,
        result: report
            .result
            .as_ref()
            .and_then(|text| serde_json::value::RawValue::from_string(text.clone()).ok()),
        stdout: &report.stdout,
        diagnostics: &report.diagnostics,
        capabilities: &report.capabilities,
        lock,
        audit: &report.audit,
    };
    let text = if pretty {
        serde_json::to_string_pretty(&out)
    } else {
        serde_json::to_string(&out)
    };
    text.unwrap_or_else(|_| "null".to_string())
}

fn emit_call(report: &sarfarc::entry::CallReport, output: Output) -> i32 {
    match output {
        // The program's own output, then the result: stdout holds the
        // result alone.
        Output::Human => {
            let out = match &report.result {
                Some(result) => format!("{result}\n"),
                None => String::new(),
            };
            let mut err = report.stdout.clone();
            if !report.diagnostics.is_empty() {
                err.push_str(&render_human(&report.diagnostics));
            }
            write_streams(&out, &err);
        }
        Output::Json => write_streams(&format!("{}\n", call_json(report, None, None, true)), ""),
    }
    report.exit_code()
}

fn emit_entries(report: &sarfarc::entry::EntriesReport, output: Output) -> i32 {
    match output {
        Output::Human => {
            let mut out = String::new();
            for entry in &report.entries {
                out.push_str(&format!("@entry {}\n", entry.signature));
                for clause in &entry.contracts {
                    out.push_str(&format!("    {clause}\n"));
                }
            }
            if report.ok && report.entries.is_empty() {
                out.push_str("no entries: no function of this file is marked `@entry`\n");
            }
            write_streams(&out, &render_human(&report.diagnostics));
        }
        Output::Json => match serde_json::to_string_pretty(report) {
            Ok(json) => write_streams(&format!("{json}\n"), ""),
            Err(err) => {
                eprintln!("error: failed to encode JSON: {err}");
                return 2;
            }
        },
    }
    if report.ok {
        0
    } else {
        report_exit_code(&Report::failure("", report.diagnostics.clone()))
    }
}

/// `sarfar test <file|dir>` (v0.24, directories since v0.40): check the
/// program, then run each `test` block on its own and report every outcome.
fn cmd_test(args: &[String]) -> Result<i32, String> {
    let mut own = Vec::new();
    let mut options = TestOptions::default();
    let mut read = Access::Denied;
    let mut write = Access::Denied;
    let mut env = EnvAccess::Denied;
    let mut list = false;
    let mut limits = Limits::default();
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].clone();
        if let Some(rest) = arg.strip_prefix("--allow-read") {
            grant(&mut read, rest, "--allow-read")?;
        } else if let Some(rest) = arg.strip_prefix("--allow-write") {
            grant(&mut write, rest, "--allow-write")?;
        } else if let Some(rest) = arg.strip_prefix("--allow-env") {
            grant_env(&mut env, rest)?;
        } else if arg == "--list" {
            list = true;
        } else if let Some(value) = flag_value("--filter", &arg, args, &mut index)? {
            once("--filter", options.filter.is_some())?;
            options.filter = Some(value);
        } else if let Some(value) = flag_value("--skip", &arg, args, &mut index)? {
            options.skip.push(value);
        } else if let Some((flag, value)) = ["--timeout-steps", "--max-steps"]
            .into_iter()
            .map(|flag| flag_value(flag, &arg, args, &mut index).map(|v| v.map(|v| (flag, v))))
            .find_map(Result::transpose)
            .transpose()?
        {
            // `--max-steps` (v0.79) is `--timeout-steps` by the name `run` uses.
            once("--timeout-steps", options.max_steps.is_some())?;
            options.max_steps = Some(positive(flag, &value, "steps")?);
        } else if limits.flag(&arg, args, &mut index, LimitFlags::Test)? {
        } else {
            own.push(arg);
        }
        index += 1;
    }
    let (path, output) = parse_file_output(&own)?;
    options.run = RunOptions {
        read,
        write,
        env,
        max_memory: limits.max_memory,
        max_output: limits.max_output,
        strict: limits.strict,
        max_source: limits.max_source,
        ..RunOptions::default()
    };
    // Without a file or directory, inside a package: all of it (v0.59).
    let Some(path) = path else {
        let here = package_here("test")?;
        return Ok(test_whole_package(&here, &options, output, list));
    };
    if Path::new(&path).is_dir() {
        return Ok(test_dir(&path, &options, output, list));
    }
    let source = match read_source(&path) {
        Ok(source) => source,
        Err(report) => return Ok(emit(&report, output)),
    };
    if list {
        return Ok(list_file(&path, &source, &options, output));
    }
    let report = test_source_opts(&path, &source, &options);
    match output {
        Output::Json => match serde_json::to_string_pretty(&report) {
            Ok(json) => println!("{json}"),
            Err(err) => {
                eprintln!("error: failed to encode the JSON test report: {err}");
                return Ok(2);
            }
        },
        Output::Human => print_test_report(&report),
    }
    Ok(report.exit_code())
}

/// A flag that takes one value may be given once (v0.40): only one of two
/// would be used, so a second is a usage error rather than silently winning.
fn once(flag: &str, given: bool) -> Result<(), String> {
    if given {
        Err(format!("`{flag}` given more than once"))
    } else {
        Ok(())
    }
}

/// The value of `--name VALUE` or `--name=VALUE` when `arg` is that flag.
fn flag_value(
    flag: &str,
    arg: &str,
    args: &[String],
    index: &mut usize,
) -> Result<Option<String>, String> {
    if arg == flag {
        *index += 1;
        return args
            .get(*index)
            .cloned()
            .map(Some)
            .ok_or_else(|| format!("missing value for {flag}"));
    }
    Ok(arg.strip_prefix(&format!("{flag}=")).map(str::to_string))
}

/// `sarfar test <file> --list` (v0.40): the names of the tests that would
/// run, one per line, or `{"tests": [...], "diagnostics": [...]}`. Exit 1
/// when the file does not parse.
fn list_file(path: &str, source: &str, options: &TestOptions, output: Output) -> i32 {
    let (names, diagnostics) = match list_tests(path, source, options) {
        Ok(names) => (names, Vec::new()),
        Err(diagnostics) => (Vec::new(), diagnostics),
    };
    match output {
        Output::Json => println!(
            "{}",
            serde_json::json!({ "tests": names, "diagnostics": diagnostics })
        ),
        Output::Human => {
            for name in &names {
                println!("{name}");
            }
            eprint!("{}", render_human(&diagnostics));
        }
    }
    list_exit_code(&diagnostics)
}

/// `0` for a listing without diagnostics, `3` when a file could not be
/// read, otherwise `1`, as for a run.
fn list_exit_code(diagnostics: &[sarfarc::Diagnostic]) -> i32 {
    if diagnostics.is_empty() {
        0
    } else {
        report_exit_code(&Report::failure("", diagnostics.to_vec()))
    }
}

/// `sarfar test` inside a package (v0.59): every test file of the package,
/// with its dependencies locked first.
fn test_whole_package(here: &Here, options: &TestOptions, output: Output, list: bool) -> i32 {
    let graph = match here.load() {
        Ok(graph) => graph,
        Err(report) => return emit(&report, output),
    };
    if list {
        if output == Output::Human {
            print_lock_note(here.lock(&graph, false, TESTS_PASS).as_ref());
        }
        return list_files(package_test_files(&here.root), options, output);
    }
    let mut suite = test_package(&here.root, options);
    // After the tests (v0.63): the lock is written only when some ran and
    // all passed.
    let lock = here.lock(&graph, suite.ok && !suite.files.is_empty(), TESTS_PASS);
    if output == Output::Human {
        print_lock_note(lock.as_ref());
    }
    suite.lock = lock.map(Box::new);
    print_suite(&suite, output)
}

/// `sarfar test <dir>` (v0.40): every test file under the directory, or
/// with `--list`, the names of their tests.
fn test_dir(dir: &str, options: &TestOptions, output: Output, list: bool) -> i32 {
    if list {
        return list_dir(dir, options, output);
    }
    let suite = test_directory(Path::new(dir), options);
    print_suite(&suite, output)
}

fn print_suite(suite: &SuiteReport, output: Output) -> i32 {
    match output {
        Output::Json => match serde_json::to_string_pretty(&suite) {
            Ok(json) => println!("{json}"),
            Err(err) => {
                eprintln!("error: failed to encode the JSON test report: {err}");
                return 2;
            }
        },
        Output::Human => print_suite_report(suite),
    }
    suite.exit_code()
}

/// `sarfar test <dir> --list` (v0.40): `file: name` per test, or
/// `{"files": [{"file", "tests", "diagnostics"}, ...]}`. A file that does
/// not parse lists no tests and gives its diagnostics; the others are
/// still listed.
fn list_dir(dir: &str, options: &TestOptions, output: Output) -> i32 {
    list_files(test_files(Path::new(dir)), options, output)
}

fn list_files(found: Vec<TestFile>, options: &TestOptions, output: Output) -> i32 {
    let mut all = Vec::new();
    let mut files = Vec::new();
    for found in found {
        let file = found.file;
        let listed = match &found.source {
            Ok(source) => list_tests(&file, source, options),
            Err(err) => Err(vec![io_diagnostic(&file, err)]),
        };
        let (names, diagnostics) = match listed {
            Ok(names) => (names, Vec::new()),
            Err(diagnostics) => (Vec::new(), diagnostics),
        };
        all.extend(diagnostics.iter().cloned());
        files.push((file, names, diagnostics));
    }
    match output {
        Output::Json => {
            let files: Vec<_> = files
                .iter()
                .map(|(file, names, diagnostics)| {
                    serde_json::json!({ "file": file, "tests": names, "diagnostics": diagnostics })
                })
                .collect();
            println!("{}", serde_json::json!({ "files": files }));
        }
        Output::Human => {
            for (file, names, _) in &files {
                for name in names {
                    println!("{file}: {name}");
                }
            }
            eprint!("{}", render_human(&all));
        }
    }
    list_exit_code(&all)
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("{n} {word}")
    } else {
        format!("{n} {word}s")
    }
}

/// The totals line shared by a file and a directory run.
fn totals(ok: bool, passed: usize, failed: usize, filtered: usize, skipped: usize) -> String {
    let verdict = if ok { "ok" } else { "FAILED" };
    let mut line = format!(
        "test result: {verdict}. {passed} passed; {failed} failed; {filtered} filtered out"
    );
    if skipped > 0 {
        line.push_str(&format!("; {skipped} skipped"));
    }
    line
}

/// One test's failure: what it printed, then the diagnostic that stopped it.
fn print_failure(header: &str, test: &TestOutcome) {
    println!();
    println!("---- {header} ----");
    print!("{}", test.stdout);
    if !test.stdout.is_empty() && !test.stdout.ends_with('\n') {
        println!();
    }
    if let Some(all) = test.stdout_cut {
        println!(
            "[output cut: the test printed {all} bytes; a report keeps {} of them]",
            test.stdout.len()
        );
    }
    print!("{}", render_human(&test.diagnostics));
}

/// The human view of a [`TestReport`]: one line per test, then the output
/// and diagnostic of each failure, then the totals.
fn print_test_report(report: &TestReport) {
    if !report.diagnostics.is_empty() {
        eprint!("{}", render_human(&report.diagnostics));
        return;
    }
    println!("running {}", plural(report.tests.len(), "test"));
    for test in &report.tests {
        let verdict = if test.ok { "ok" } else { "FAILED" };
        println!("test {} ... {verdict}", test.name);
    }
    let failures: Vec<_> = report.tests.iter().filter(|t| !t.ok).collect();
    if !failures.is_empty() {
        println!();
        println!("failures:");
        for test in failures {
            print_failure(&test.name, test);
        }
    }
    println!();
    println!(
        "{}",
        totals(
            report.ok,
            report.passed,
            report.failed,
            report.filtered_out,
            report.skipped
        )
    );
}

/// The human view of a [`SuiteReport`] (v0.40): each file and its tests,
/// then every failure, then the files that did not check, then those that
/// did not start (v0.54), then the totals.
fn print_suite_report(suite: &SuiteReport) {
    let tests: usize = suite.files.iter().map(|f| f.report.tests.len()).sum();
    println!(
        "running {} in {}",
        plural(tests, "test"),
        plural(suite.files.len(), "file")
    );
    for file in &suite.files {
        println!();
        println!("{}", file.file);
        if file.report.status != TestStatus::Ran {
            println!("{}", file.report.status.label());
        }
        for test in &file.report.tests {
            let verdict = if test.ok { "ok" } else { "FAILED" };
            println!("test {} ... {verdict}", test.name);
        }
    }
    if suite.failed > 0 {
        println!();
        println!("failures:");
        for file in &suite.files {
            for test in file.report.tests.iter().filter(|t| !t.ok) {
                print_failure(&format!("{}: {}", file.file, test.name), test);
            }
        }
    }
    // A file that checked but did not start (v0.54) is listed apart.
    let not_checked = suite.files_failed - suite.files_not_started;
    let stopped = |started: bool| {
        suite.files.iter().filter(move |f| {
            !f.report.diagnostics.is_empty()
                && (f.report.status == TestStatus::DoesNotStart) == started
        })
    };
    for (count, started, what) in [
        (not_checked, false, "did not check"),
        (suite.files_not_started, true, "did not start"),
    ] {
        if count > 0 {
            println!();
            println!("files that {what}:");
            for file in stopped(started) {
                println!();
                println!("---- {} ----", file.file);
                print!("{}", render_human(&file.report.diagnostics));
            }
        }
    }
    println!();
    let mut line = totals(
        suite.ok,
        suite.passed,
        suite.failed,
        suite.filtered_out,
        suite.skipped,
    );
    if not_checked > 0 {
        line.push_str(&format!("; {} did not check", plural(not_checked, "file")));
    }
    if suite.files_not_started > 0 {
        line.push_str(&format!(
            "; {} did not start",
            plural(suite.files_not_started, "file")
        ));
    }
    println!("{line}");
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

/// `--allow-env` grants every variable; `--allow-env=HOME,PATH` adds those
/// names (v0.67). A name no platform allows, empty or with `=` in it, is a
/// usage error.
fn grant_env(env: &mut EnvAccess, rest: &str) -> Result<(), String> {
    if rest.is_empty() {
        *env = EnvAccess::All;
        return Ok(());
    }
    let list = rest.strip_prefix('=').ok_or_else(|| {
        format!("unknown option `--allow-env{rest}` (use `--allow-env` or `--allow-env=NAME,...`)")
    })?;
    let mut names = Vec::new();
    for name in list.split(',') {
        if name.is_empty() || name.contains('=') || name.contains('\0') {
            let what = if name.is_empty() {
                "an empty name is not one".to_string()
            } else {
                format!("`{name}` is not one")
            };
            return Err(format!(
                "`--allow-env={list}` needs environment variable names separated by commas, such as `--allow-env=HOME,PATH`; {what}"
            ));
        }
        names.push(name.to_string());
    }
    match env {
        EnvAccess::All => {}
        EnvAccess::Names(granted) => granted.extend(names),
        EnvAccess::Denied => *env = EnvAccess::Names(names),
    }
    Ok(())
}

fn cmd_check(args: &[String]) -> Result<i32, String> {
    let mut own = Vec::new();
    let mut limits = Limits::default();
    let mut index = 0;
    while index < args.len() {
        if !limits.flag(&args[index], args, &mut index, LimitFlags::Check)? {
            own.push(args[index].clone());
        }
        index += 1;
    }
    let (file, output) = parse_file_output(&own)?;
    if !limits.strict && limits.any() {
        return Err(
            "`sarfar check` takes `--max-steps`, `--max-memory`, and `--max-output` only with `--strict`, for the limits its review lists".to_string(),
        );
    }
    if limits.strict && file.is_none() {
        return Err("`sarfar check --strict` checks one file: name it".to_string());
    }
    let report = match file {
        Some(file) => match read_source(&file) {
            Ok(source) if limits.strict => {
                let options = RunOptions {
                    max_steps: limits.max_steps,
                    max_memory: limits.max_memory,
                    max_output: limits.max_output,
                    strict: true,
                    max_source: limits.max_source,
                    ..RunOptions::default()
                };
                check_source_with(&file, &source, &options)
            }
            Ok(source) => {
                // The source limit (`--max-source`, 16 MiB by default) holds
                // without `--strict` too.
                let options = RunOptions {
                    max_source: limits.max_source,
                    ..RunOptions::default()
                };
                check_source_with(&file, &source, &options)
            }
            Err(report) => return Ok(emit(&report, output)),
        },
        // Without a file, inside a package: every file of it (v0.59).
        None => match check_whole_package(&package_here("check")?, output) {
            Ok(report) => report,
            Err(report) => return Ok(emit(&report, output)),
        },
    };
    if output == Output::Human {
        print_capabilities(&report.capabilities);
        if let Some(review) = &report.review {
            print!("{}", review.render_human());
        }
    }
    Ok(emit(&report, output))
}

/// Which command reads [`Limits`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum LimitFlags {
    Run,
    Test,
    Check,
}

/// The limits, strict mode, and audit log of a command (v0.79).
#[derive(Default)]
struct Limits {
    max_steps: Option<u64>,
    max_memory: Option<u64>,
    max_output: Option<u64>,
    /// `--max-source BYTES`: 1 MiB by default under `--strict`, 16 MiB
    /// without.
    max_source: Option<u64>,
    strict: bool,
    audit: Option<PathBuf>,
    audit_max_records: Option<u64>,
    audit_max_bytes: Option<u64>,
}

impl Limits {
    fn any(&self) -> bool {
        self.max_steps.is_some() || self.max_memory.is_some() || self.max_output.is_some()
    }

    /// Read `arg` (at `index` of `args`) if it is one of the flags
    /// `command` takes; false if it is not one.
    fn flag(
        &mut self,
        arg: &str,
        args: &[String],
        index: &mut usize,
        command: LimitFlags,
    ) -> Result<bool, String> {
        if arg == "--strict" {
            once("--strict", self.strict)?;
            self.strict = true;
            return Ok(true);
        }
        // `sarfar test` reads `--max-steps` as `--timeout-steps`.
        if command != LimitFlags::Test {
            if let Some(value) = flag_value("--max-steps", arg, args, index)? {
                once("--max-steps", self.max_steps.is_some())?;
                self.max_steps = Some(positive("--max-steps", &value, "steps")?);
                return Ok(true);
            }
        }
        for flag in ["--max-memory", "--max-output", "--max-source"] {
            if let Some(value) = flag_value(flag, arg, args, index)? {
                let bytes = sarfarc::parse_bytes(&value).map_err(|e| format!("`{flag}`: {e}"))?;
                let slot = match flag {
                    "--max-memory" => &mut self.max_memory,
                    "--max-output" => &mut self.max_output,
                    _ => &mut self.max_source,
                };
                once(flag, slot.is_some())?;
                *slot = Some(bytes);
                return Ok(true);
            }
        }
        if command == LimitFlags::Run {
            if let Some(value) = flag_value("--audit-max-records", arg, args, index)? {
                once("--audit-max-records", self.audit_max_records.is_some())?;
                self.audit_max_records = Some(positive("--audit-max-records", &value, "records")?);
                return Ok(true);
            }
            if let Some(value) = flag_value("--audit-max-bytes", arg, args, index)? {
                once("--audit-max-bytes", self.audit_max_bytes.is_some())?;
                let bytes = sarfarc::parse_bytes(&value)
                    .map_err(|e| format!("`--audit-max-bytes`: {e}"))?;
                self.audit_max_bytes = Some(bytes);
                return Ok(true);
            }
            if let Some(value) = flag_value("--audit", arg, args, index)? {
                once("--audit", self.audit.is_some())?;
                self.audit = Some(PathBuf::from(value));
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn audit_options(&self) -> Result<Option<AuditOptions>, String> {
        match (&self.audit, self.audit_max_records, self.audit_max_bytes) {
            (None, Some(_), _) => Err(
                "`--audit-max-records` caps the log `--audit FILE` writes: give `--audit FILE` too"
                    .to_string(),
            ),
            (None, None, Some(_)) => Err(
                "`--audit-max-bytes` caps the log `--audit FILE` writes: give `--audit FILE` too"
                    .to_string(),
            ),
            (None, None, None) => Ok(None),
            (Some(file), cap, bytes) => Ok(Some(AuditOptions {
                to: AuditTo::File(file.clone()),
                max_records: cap.unwrap_or(DEFAULT_AUDIT_RECORDS),
                max_bytes: bytes.unwrap_or(DEFAULT_AUDIT_BYTES),
            })),
        }
    }
}

/// A whole number above 0 for `flag`.
fn positive(flag: &str, value: &str, what: &str) -> Result<u64, String> {
    value
        .parse::<u64>()
        .ok()
        .filter(|&n| n > 0)
        .ok_or_else(|| format!("`{flag}` needs a whole number of {what} above 0, found `{value}`"))
}

/// `sarfar audit summarize FILE` (v0.79): the totals of an audit log.
fn cmd_audit(args: &[String]) -> Result<i32, String> {
    match args.first().map(String::as_str) {
        Some("summarize") => {}
        Some(other) => {
            return Err(format!(
                "unknown `sarfar audit` command `{other}` (expected `summarize`)"
            ))
        }
        None => return Err("missing `sarfar audit` command (expected `summarize FILE`)".into()),
    }
    let (file, output) = parse_file_output(&args[1..])?;
    let file =
        file.ok_or_else(|| "missing audit log: `sarfar audit summarize FILE`".to_string())?;
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(err) => {
            let mut diagnostic = io_diagnostic(&file, &err.to_string());
            diagnostic.suggested_fix = Some(
                "Name the file `sarfar run --audit FILE` wrote: `sarfar audit summarize FILE`."
                    .to_string(),
            );
            return Ok(emit(&Report::failure("", vec![diagnostic]), output));
        }
    };
    let summary = match sarfarc::audit::summarize(&text) {
        Ok(summary) => summary,
        Err(err) => {
            eprintln!("error: `{file}` is not an audit log: {err}");
            return Ok(1);
        }
    };
    match output {
        Output::Human => print!("{}", summary.render_human()),
        Output::Json => match serde_json::to_string_pretty(&summary) {
            Ok(json) => println!("{json}"),
            Err(err) => {
                eprintln!("error: failed to encode the summary: {err}");
                return Ok(2);
            }
        },
    }
    Ok(0)
}

/// `sarfar check` inside a package (v0.59): lock its dependencies, then
/// check each `.sfr` file of the package, in order of path, as a file of
/// it: one without `main` is a library, not `SFR-E0013`. One report, with
/// a diagnostic that several files reach (in a file they all import) once.
fn check_whole_package(here: &Here, output: Output) -> Result<Report, Report> {
    let graph = here.load()?;
    let files: Vec<(PathBuf, Option<String>)> = package::package_files(&here.root)
        .into_iter()
        .map(|(path, problem)| (without_dot(&here.root, path), problem))
        .collect();
    // A file of the package that another imports is named in its
    // diagnostics by its resolved path; name it as it is named here.
    let shown: HashMap<PathBuf, String> = files
        .iter()
        .map(|(path, _)| (resolve(path), path.display().to_string()))
        .collect();
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    let mut capabilities = Vec::new();
    for (path, problem) in &files {
        let file = path.display().to_string();
        let source = match problem {
            Some(problem) => Err(problem.clone()),
            None => fs::read_to_string(path).map_err(|err| err.to_string()),
        };
        let report = match source {
            Ok(source) => check_package_source(&file, &source),
            Err(problem) => Report::failure("", vec![io_diagnostic(&file, &problem)]),
        };
        for mut diagnostic in report.diagnostics {
            if let Some(name) = shown.get(&resolve(Path::new(&diagnostic.file))) {
                diagnostic.file = name.clone();
            }
            if !diagnostics.contains(&diagnostic) {
                diagnostics.push(diagnostic);
            }
        }
        capabilities.extend(report.capabilities);
    }
    // After the check (v0.63): the lock is written only when it passed.
    let lock = here.lock(&graph, diagnostics.is_empty(), CHECK_PASSES);
    if output == Output::Human {
        print_lock_note(lock.as_ref());
    }
    let report = if diagnostics.is_empty() {
        Report::success("")
    } else {
        Report::failure("", diagnostics)
    };
    Ok(with_lock(report.with_capabilities(capabilities), lock))
}

/// `path` without the `./` that walking `.` gives it.
fn without_dot(root: &Path, path: PathBuf) -> PathBuf {
    if root == Path::new(".") {
        if let Ok(rest) = path.strip_prefix(".") {
            return rest.to_path_buf();
        }
    }
    path
}

/// The package a command without a file works on (v0.59): the nearest
/// `sarfar.toml` at or above the current directory.
struct Here {
    /// The manifest, as found from here: `sarfar.toml`, `../sarfar.toml`.
    manifest: PathBuf,
    /// Its directory, as found from here: `.` or `..`.
    root: PathBuf,
}

/// The package around the current directory, for `command` without a file.
/// Outside a package this is the usage error a missing file always was.
fn package_here(command: &str) -> Result<Here, String> {
    let manifest = package::find_manifest(Path::new(".")).ok_or_else(|| {
        let what = if command == "test" {
            "file or directory"
        } else {
            "file"
        };
        format!(
            "missing source {what} (`sarfar {command}` without one works inside a package, a directory with a sarfar.toml, and there is none here or above)"
        )
    })?;
    let root = match manifest.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => PathBuf::from("."),
    };
    Ok(Here { manifest, root })
}

impl Here {
    /// The package and its dependencies, or the report of what is wrong
    /// with them (`SFR-E0083`, `SFR-E0084`).
    fn load(&self) -> Result<Graph, Report> {
        let shown = self.manifest.display().to_string();
        Graph::load(&self.manifest, &shown, None).map_err(|found| Report::failure("", found))
    }

    /// A file of the package, by its path relative to the root, as shown
    /// from here.
    fn file(&self, relative: &str) -> PathBuf {
        let mut path = if self.root == Path::new(".") {
            PathBuf::new()
        } else {
            self.root.clone()
        };
        for part in relative.split('/').filter(|p| !p.is_empty() && *p != ".") {
            path.push(part);
        }
        path
    }

    /// Compare `sarfar.lock` with the dependencies as they are, and write
    /// it when it is missing. A lock that a dependency no longer matches
    /// is left as it is, with a note: `sarfar lock` writes it again.
    ///
    /// Since v0.63 a missing lock is written only when the command
    /// succeeded (`ok`), with a note saying `when` it will be otherwise,
    /// and never for a package with no dependency, which has nothing to
    /// lock: no file, and no note.
    fn lock(&self, graph: &Graph, ok: bool, when: &str) -> Option<LockNote> {
        let entries = package::lock_entries(graph);
        let file = self.file(package::LOCK);
        let shown = file.display().to_string();
        let check = package::check_lock(&file, &entries);
        if check != LockCheck::Missing {
            return LockNote::about(
                &check,
                &shown,
                "run `sarfar lock` to accept the change, which writes it again",
            );
        }
        if entries.is_empty() {
            return None;
        }
        if !ok {
            return LockNote::about(
                &check,
                &shown,
                &format!("it is written when {when}, or by `sarfar lock`"),
            );
        }
        match fs::write(&file, package::render_lock(&entries)) {
            Ok(()) => Some(LockNote::written(&shown, &entries)),
            Err(err) => {
                LockNote::about(&check, &shown, &format!("it could not be written ({err})"))
            }
        }
    }
}

/// When `sarfar check`, `run`, and `test` write a missing lock (v0.63), in
/// the words of their notes.
const CHECK_PASSES: &str = "the check passes";
const RUN_PASSES: &str = "the program runs without an error";
const TESTS_PASS: &str = "the tests pass";

/// `report` with the note about `sarfar.lock`, if there is one.
fn with_lock(mut report: Report, lock: Option<LockNote>) -> Report {
    report.lock = lock.map(Box::new);
    report
}

/// The human view of a [`LockNote`]: one `note:` line on stderr.
fn print_lock_note(note: Option<&LockNote>) {
    if let Some(note) = note {
        eprintln!("note: {}", note.message);
    }
}

/// `sarfar lock` (v0.59): write the package's `sarfar.lock` from its
/// dependencies as they are now.
fn cmd_lock(args: &[String]) -> Result<i32, String> {
    if let Some(arg) = args.first() {
        return Err(format!(
            "unexpected argument `{arg}` (`sarfar lock` takes none)"
        ));
    }
    let here = package_here("lock").map_err(|_| {
        "`sarfar lock` works inside a package: there is no sarfar.toml here or above".to_string()
    })?;
    let graph = match here.load() {
        Ok(graph) => graph,
        Err(report) => return Ok(emit(&report, Output::Human)),
    };
    let entries = package::lock_entries(&graph);
    let file = here.file(package::LOCK);
    let shown = file.display().to_string();
    let count = match entries.len() {
        1 => "1 dependency".to_string(),
        n => format!("{n} dependencies"),
    };
    let check = package::check_lock(&file, &entries);
    let text = package::render_lock(&entries);
    if check == LockCheck::Current {
        // The same dependencies; the lock is written again only when its
        // text differs, as after a change to the header's comments, so it
        // is always in the form `sarfar lock` writes (added at integration
        // with v0.63).
        if fs::read_to_string(&file).is_ok_and(|old| old != text) {
            if let Err(err) = fs::write(&file, &text) {
                let report = Report::failure("", vec![io_diagnostic(&shown, &err.to_string())]);
                return Ok(emit(&report, Output::Human));
            }
        }
        println!("`{shown}` is up to date: {count}");
        return Ok(0);
    }
    if let Err(err) = fs::write(&file, text) {
        let report = Report::failure("", vec![io_diagnostic(&shown, &err.to_string())]);
        return Ok(emit(&report, Output::Human));
    }
    match check {
        LockCheck::Stale(changes) => {
            println!("updated `{shown}`: {count}");
            for change in changes {
                println!("  {change}");
            }
        }
        _ => println!("wrote `{shown}`: {count}"),
    }
    Ok(0)
}

/// The human view of the `capabilities` that `--output json` lists (v0.52):
/// one line per declaration of the checked file, with the flag that grants
/// it.
fn print_capabilities(capabilities: &[Capability]) {
    for cap in capabilities {
        let flag = format!("--allow-{}", cap.kind);
        // v0.76: `@allow(reveal)` is no grant.
        if cap.kind == "reveal" {
            println!(
                "{}:{}:{}: @allow(reveal) needs no grant: this file may show secret values with `reveal`",
                cap.file, cap.span.start.line, cap.span.start.column
            );
            continue;
        }
        // `@allow(args)` and `@allow(stdin)`: no flag grants them, only
        // `--strict` asks for them (there is no `--allow-args`).
        if cap.kind == "args" || cap.kind == "stdin" {
            println!(
                "{}:{}:{}: @allow({}) needs no grant: `--strict` asks for it of a file that calls `{}`",
                cap.file,
                cap.span.start.line,
                cap.span.start.column,
                cap.kind,
                if cap.kind == "args" { "args" } else { "read_line" }
            );
            continue;
        }
        let (declared, needs) = match (&cap.dir, &cap.path) {
            // `@allow(env: "NAME")` (v0.67): the name is the grant.
            _ if cap.kind == "env" => match &cap.name {
                Some(name) => (format!("@allow(env: {name:?})"), format!("{flag}={name}")),
                None => ("@allow(env)".to_string(), format!("{flag} or {flag}=NAME")),
            },
            (Some(dir), Some(path)) => (
                format!("@allow({}: {dir:?})", cap.kind),
                format!("{flag}={path}"),
            ),
            (Some(dir), None) => (
                format!("@allow({}: {dir:?})", cap.kind),
                format!("{flag}=DIR"),
            ),
            (None, _) => (
                format!("@allow({})", cap.kind),
                format!("{flag} or {flag}=DIR"),
            ),
        };
        println!(
            "{}:{}:{}: {declared} needs {needs}",
            cap.file, cap.span.start.line, cap.span.start.column
        );
    }
}

/// The file argument, if there is one (v0.59: without one, the command
/// works on the package around the current directory), and `--output`.
fn parse_file_output(args: &[String]) -> Result<(Option<String>, Output), String> {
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
    // A package since v0.59: its manifest beside `main.sfr`, which stays
    // at the root, where scripts written before found it.
    let source = format!("main {{\n    echo(\"Hello from {name}\")\n}}\n");
    let manifest = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n");
    for (file, text) in [("main.sfr", source), (package::MANIFEST, manifest)] {
        let path = dir.join(file);
        if fs::write(&path, text).is_err() {
            eprintln!("error: could not write `{}`", path.display());
            return Ok(3);
        }
        println!("created {}", path.display());
    }
    Ok(0)
}

/// The rule for a package's name (v0.59: the one `sarfar.toml` takes).
fn valid_project_name(name: &str) -> bool {
    package::valid_name(name)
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
            let err = if report.diagnostics.is_empty() {
                String::new()
            } else {
                render_human(&report.diagnostics)
            };
            write_streams(&report.stdout, &err);
        }
        Output::Json => match serde_json::to_string_pretty(report) {
            Ok(json) => write_streams(&format!("{json}\n"), ""),
            Err(err) => {
                eprintln!("error: failed to encode JSON diagnostics: {err}");
                return 2;
            }
        },
    }
    report_exit_code(report)
}

/// The one place a command's report is written (v0.78): `text` on
/// standard output, `errors` on standard error. `emit`, and `sarfar
/// call`'s `emit_call` and `emit_entries`, all write through it.
fn write_streams(text: &str, errors: &str) {
    print!("{text}");
    if !errors.is_empty() {
        eprint!("{errors}");
    }
}
