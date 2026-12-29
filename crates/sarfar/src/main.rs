//! `sarfar` command line. The library behind it is `sarfarc`.
//!
//! `run` and `check` share one diagnostic type. `--output json` prints that
//! type; the default prints the same data for humans.

// Unsafe code is refused everywhere but in `os`, which declares the few
// operating-system calls a worker process needs and the allocator that
// counts its heap.
#![deny(unsafe_code)]

mod approve;
mod dbcheck;
mod hard;
mod http;
mod lsp;
mod mcp;
mod os;
mod protocol;
mod sandbox;
mod scan;
mod serve;
mod strict;
mod uri;

use std::collections::HashMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use sarfarc::approvals::Approvals;
use sarfarc::db::Databases;
use sarfarc::package::{self, Graph, LockCheck, LockNote};
use sarfarc::sources::resolve;
use sarfarc::{
    check_package_source, check_source_with, format_source, io_diagnostic, list_tests,
    package_test_files, render_human, report_exit_code, run_source_with, test_directory,
    test_files, test_package, test_source_opts, Access, AuditOptions, AuditTo, Capability,
    Diagnostic, EnvAccess, Imports, Input, Interface, Report, RunOptions, SuiteReport, TestFile,
    TestOptions, TestOutcome, TestReport, TestStatus, DEFAULT_AUDIT_BYTES, DEFAULT_AUDIT_RECORDS,
    DEFAULT_STRICT_MEMORY, DEFAULT_STRICT_OUTPUT, DEFAULT_STRICT_STEPS, DEFAULT_TEST_STEPS,
    VERSION,
};

use sarfarc::chain::{AuditKey, ChainStatus};

use hard::{Hard, Role};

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

/// The exit code of a command whose reader closed the pipe: 128 and the
/// number of `SIGPIPE`, as a shell reports a program that signal ended.
const BROKEN_PIPE_EXIT: i32 = 141;

fn main() -> ExitCode {
    // A reader that closes the pipe early (`sarfar check ... | head`)
    // ends the command quietly, as other command-line tools do, and not
    // with a panic (limits).
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info.to_string();
        if message.contains("failed printing to stdout") {
            // Only Unix names a closed pipe the same way in every language.
            if cfg!(unix) && !message.contains("Broken pipe") {
                let _ = writeln!(
                    std::io::stderr(),
                    "error: cannot write standard output: what is there is not the whole output"
                );
                std::process::exit(3);
            }
            std::process::exit(BROKEN_PIPE_EXIT);
        }
        if message.contains("Broken pipe") {
            std::process::exit(BROKEN_PIPE_EXIT);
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
        // A worker (`hard`): lower this process's limits before anything
        // else, then do the command it was given.
        None if args.first().is_some_and(|arg| arg == hard::WORKER_ARG) => {
            hard::enter_worker(&args[1..]).and_then(|rest| match rest[0].as_str() {
                hard::REQUEST_JOB if rest.len() == 1 => Ok(mcp::work()),
                hard::LSP_JOB if rest.len() == 1 => Ok(lsp::work()),
                hard::SERVE_JOB if rest.len() == 1 => Ok(serve::work_call()),
                hard::SERVE_LOAD_JOB if rest.len() == 1 => Ok(serve::work_load()),
                _ => dispatch(rest),
            })
        }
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
    if command == "call" && bad > 0 {
        // Never quoted: the arguments of a call may hold a secret, and a
        // slip on the command line can put them anywhere.
        let (what, value) = match arg.strip_prefix("--args=") {
            Some(value) => ("the value of `--args`".to_string(), value),
            None if args[bad - 1] == "--args" => {
                ("the value of `--args`".to_string(), arg.as_str())
            }
            None => (format!("argument {bad} of `sarfar call`"), arg.as_str()),
        };
        // `args` holds the text with U+FFFD where it is not UTF-8.
        let at = value.find('\u{FFFD}').unwrap_or(0);
        return Err(format!("{what} is not valid UTF-8 at byte {at}"));
    }
    if bad == 0 {
        return usage("the command");
    }
    if command == "db" {
        // Nor here: it may be the address of a database.
        return Err(format!("argument {bad} of `sarfar db` is not valid UTF-8"));
    }
    if !matches!(
        command,
        "run" | "check" | "test" | "fmt" | "audit" | "approve"
    ) {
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
        "--audit-key-file",
        "--approvals",
        "--approval-key-file",
        "--key-file",
        "--by",
        "--reason",
        "--valid-for",
        "--seal",
        "--hard-memory",
        "--hard-seconds",
        "--hard-wall-seconds",
        "--hard-output",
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
        "lsp" => lsp::serve(&args[1..]),
        "mcp" => mcp::serve(&args[1..]),
        "serve" => serve::serve(&args[1..]),
        "build" => Ok(stub("build")),
        "test" => cmd_test(&args[1..]),
        "call" => cmd_call(&args[1..]),
        "lock" => cmd_lock(&args[1..]),
        "audit" => cmd_audit(&args[1..]),
        "approve" => approve::approve(&args[1..]),
        "db" => dbcheck::command(&args[1..]),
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
        --allow-db-read NAME=URL         Let the program read the PostgreSQL database it calls NAME,
                                         at postgres://USER@HOST:PORT/DATABASE, in READ ONLY
                                         transactions (repeatable; docs/databases.md). A password is
                                         never in the URL: ?password_file=FILE or ?password_env=NAME
        --allow-db-write NAME=URL        The same, and let it change the database
        --db-seconds N                   How long connecting, and each statement, may take
                                         (default 30)
        --db-plain-host HOST             There is no TLS: let a database's server be on HOST, another
                                         machine, in plain text (repeatable; none by default)
        --approvals DIR                  Let a person approve the steps for which the program calls
                                         require_approval: a question goes into DIR, the run ends with
                                         exit code 7, and goes on past it when it is started again
                                         after `sarfar approve` (docs/approvals.md)
        --approval-key-file FILE         The key the answers in DIR are checked with (32 to 4096
                                         bytes), which the program can never read. Whoever can read it
                                         can approve
                                         A program's @allow(...) declarations narrow these grants
        --max-steps N                    Stop after N interpreter steps (SFR-E0064; no limit by
                                         default)
        --max-memory BYTES               Stop when the program's values would take more than BYTES,
                                         counted by the interpreter (SFR-E0109); K, M, G suffixes
        --max-output BYTES               Stop before output and files written pass BYTES (SFR-E0110)
        --strict                         Every capability, args() and read_line() too, must be
                                         declared with @allow; limits default to 100000000 steps,
                                         256M memory, 16M output, 1M of source (docs/security.md);
                                         a package's dependencies must match its sarfar.lock
        --max-source BYTES               Refuse more source than BYTES, imports included, before
                                         reading it (SFR-E0046; 16M by default, 1M with --strict)
        --audit FILE                     Write an audit log of every rounding, split, conversion,
                                         capability use, and contract check (JSON Lines,
                                         docs/audit.md)
        --audit-max-records N            Cap on its event records (default 100000)
        --audit-max-bytes BYTES          Cap on their bytes (default 64M)
        --audit-key-file FILE            Chain the log with the key in FILE (32 to 4096 bytes), which
                                         the program can never read. With or without it, the log's
                                         last hash, its seal, is the last line of standard error
                                         (`audit_seal` in JSON): store it away from the log
        --hard-memory BYTES              Do the work in a worker process that may take BYTES of
                                         memory, enforced outside the interpreter (SFR-E0112); at
                                         least 512M. Under --strict: 512M plus 4 times --max-memory
        --hard-seconds N                 Stop the worker after N seconds of CPU time (SFR-E0112).
                                         Under --strict: 30 plus 1 per million steps
        --hard-wall-seconds N            Stop the worker after N seconds of elapsed time
                                         (SFR-E0112). Default: twice --hard-seconds
        --hard-output BYTES              Pass on at most BYTES of the worker's standard output, and
                                         as many of its standard error (SFR-E0112). Under --strict:
                                         1M plus 8 times --max-output
                                         check, test, fmt, and audit summarize take the four
                                         --hard-* flags too (docs/security.md, "Two layers of
                                         limits")
        --sandbox=required|on|off        Have the kernel refuse the program what the grants do not
                                         need, in a worker process: files outside the granted
                                         directories, sockets, other processes (64-bit Linux only;
                                         docs/security.md, "The sandbox"). `on`, what this system
                                         has, with --strict; `off` without. `required`: all of it, or
                                         nothing runs (SFR-E0132)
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
        --sandbox=required|on|off        As for run; of a directory, around each file's tests
        --allow-read[=DIR]               As for run
        --allow-write[=DIR]              As for run
        --allow-env[=NAME,...]           As for run
        --allow-db-read, --allow-db-write, --db-seconds, --db-plain-host
                                         As for run; what a test does to a database is rolled back
                                         when it ends. Without a grant, only the tests that reach
                                         one fail
        --output human|json              Report format
    db check <file> [options]            Have the database read and describe every statement the
                                         program can send, before it runs: names, the types of its
                                         values, and the columns of its rows against the program's
                                         types (docs/databases.md). Nothing of the program runs, and no
                                         statement is executed
        --allow-db-read NAME=URL, --db-seconds N, --db-plain-host HOST
                                         As for run. --allow-db-write is taken and only reads too
        --structs                        Print for each query a struct that takes its rows
        --strict                         Check the program as `run --strict` would, in a worker process
                                         under the default hard limits; --max-source and the --hard-*
                                         flags are as for run
        --output human|json              Report format
    call <file> <function> [options]     Call an @entry function with its arguments as one JSON
                                         object, and print its result as JSON (docs/calling.md)
        --args JSON                      The arguments: {{"name": value, ...}} (default {{}})
        --args-file FILE                 Read the arguments from FILE
        --args-stdin                     Read the arguments from standard input
        --numbers                        Write decimals and amounts as JSON numbers (to_json_numbers)
        --list                           List the file's entries, their types and contracts
        --allow-read[=DIR], --allow-write[=DIR], --allow-env[=NAME,...],
        --allow-db-read, --allow-db-write, --db-seconds, --db-plain-host
                                         As for run
        --approvals DIR, --approval-key-file FILE
                                         As for run
        --max-steps, --max-memory, --max-output, --max-source, --strict, --sandbox,
        --audit FILE, --audit-max-records, --audit-max-bytes, --audit-key-file
                                         As for run; the arguments' decode and
                                         the result's encode count (a limit hit
                                         there is exit 1, not 5)
        --output human|json              Result and diagnostics format
    serve <file> [options]               Serve the file's @entry functions over HTTP: POST /call/NAME
                                         with the arguments as a JSON object, GET /entries,
                                         /openapi.json, /health (docs/serving.md). The program is
                                         checked once, at the start; every call runs in a worker
                                         process of its own, under the limits of a strict call. Plain
                                         HTTP: a reverse proxy adds TLS. POST /mcp gives an AI agent the
                                         same functions as tools of the Model Context Protocol
        --stdio                          Open no port: read messages of the Model Context Protocol from
                                         standard input, one on each line, and answer on standard
                                         output, for the agent host that starts this process
        --listen ADDR:PORT               Where (default 127.0.0.1:7370, this machine only; port 0:
                                         any free one). The address is the last line written at the
                                         start: `sarfar serve: listening on http://ADDR:PORT`
        --token-file FILE                Every request but /health needs `Authorization: Bearer
                                         TOKEN`, with the token in FILE (32 to 4096 characters), which
                                         the program can never read
        --no-token                       Listen where other machines reach it without a token
        --allow-host NAME                A name clients may use in `Host`, besides localhost and
                                         addresses (repeatable)
        --allow-origin ORIGIN            Take requests from web pages of this origin (repeatable;
                                         none by default)
        --max-body BYTES                 The largest body, or message with --stdio (default 1M, at
                                         most 64M)
        --max-connections N              Connections at once (default 128)
        --max-calls N                    Calls at once (default: one for each core); others wait
        --queue-seconds N                How long they wait (default 10)
        --request-seconds N              The time a request, and its answer, may take on the wire
                                         (default 30)
        --ready-workers N                Workers started before there is a call for them, each for
                                         one call (default: as many as calls at once; 1 with --stdio)
        --private-errors                 Say why a call failed in the server's log only, and put what
                                         the program prints there too
        --audit DIR                      One audit log for each call, in DIR
        --numbers, --allow-read[=DIR], --allow-write[=DIR], --allow-env[=NAME,...],
        --allow-db-read, --allow-db-write, --db-seconds, --db-plain-host,
        --approvals, --approval-key-file, --strict,
        --max-steps, --max-memory, --max-output, --max-source, --audit-max-records,
        --audit-max-bytes, --audit-key-file, --hard-memory, --hard-seconds, --hard-wall-seconds
                                         As for call, for every call
        --sandbox=required|on|off        As for run, for every call; `on` by default
        --hard-output BYTES              The largest answer (default 4M)
    fmt <file> [--write | --check]       Canonical format (parse, then pretty-print)
        --strict                         Format in a worker process under the default hard limits
    new <name>                           Scaffold a package: <name>/sarfar.toml and <name>/main.sfr
    audit summarize <file> [--output human|json]
                                         Totals of an audit log: roundings per rule, the sum of
                                         rounding differences per currency, the largest one
        --strict                         Read the log in a worker process under the default hard
                                         limits
        --audit-key-file FILE            The key the log was chained with, if it had one
    audit verify <file> [--seal HASH] [--output human|json]
                                         Check a log's hash chain, and that it ends in HASH: exit 0
                                         intact and complete, 4 intact but incomplete, 1 altered,
                                         not chained, or not checked. Takes --audit-key-file and
                                         --strict as summarize does
    approve <request> --key-file KEY     Show what a program asks a person (a .request.json file of
                                         --approvals DIR), ask on the terminal, and write the answer
                                         next to it. Reads and runs no program
        --by NAME                        Who answers, for the log (default: the user's name)
        --valid-for TIME                 How long the answer holds: 30m, 8h, 2d (default 1h, at most
                                         30d). A yes is good for one time, whatever is left of it
        --deny [--reason TEXT]           Say no, without asking
        --yes                            Say yes, without asking
    lock                                 Write the package's sarfar.lock again, after a dependency
                                         changed (check, run, and test write a missing one when
                                         they succeed)
    lsp                                  Language server over stdin/stdout for editors; each check
                                         of a document runs in a worker process
        --hard-memory BYTES              Memory of that worker (default 1536M)
        --hard-seconds N                 Its CPU seconds (default 10; elapsed time: twice that)
    mcp                                  Model Context Protocol server over stdin/stdout for AI
                                         agents: check, run, test, fmt, explain, and symbols, types,
                                         definitions, and references (docs/mcp.md); each call runs
                                         in a worker process under hard limits
        --hard-memory BYTES              Memory of each call's worker (default 1536M)
        --hard-seconds N                 Its CPU seconds (default 60; elapsed time: twice that)
        --max-request BYTES              The longest request line read (default 8M)
        --max-result BYTES               The largest tool result returned (default 16M)
        --approvals DIR, --approval-key-file FILE
                                         As for run, for the runs and calls of every client: no tool
                                         call can give, name, or make an approval
        --sandbox=required|on|off        As for run, for every call that runs a program; `on` by
                                         default
    build                                Not implemented in v0.91

OPTIONS:
    --version                            Print sarfar {VERSION}
    --help                               Print this help

EXIT CODES:
    0    success
    1    the program reported diagnostics, a test failed, or fmt --check would change the file
    2    usage error, or a command that is not implemented in v0.91
    3    input/output error (missing file, unreadable path, scaffold conflict, an address `serve`
         cannot listen on); db check: a statement was not checked, whatever else was found
    4    call: the function returned the Err of its Result; audit verify: the log is incomplete
    5    call: refused for what the caller passed (not an entry, or arguments refused)
    6    the worker process of the command was stopped by a hard limit (SFR-E0112) or ended
         abnormally (SFR-E0113); what it had found is not reported
    7    run, call: stopped at a step that a person has to approve (SFR-E0128)
    8    run, call: a person said no to a step (SFR-E0129)

Human output is the default. `--output json` prints the same diagnostics as
JSON on stdout. See docs/diagnostics.md."#
    );
}

fn stub(command: &str) -> i32 {
    eprintln!("error: `sarfar {command}` is not implemented yet in v0.91");
    eprintln!(
        "note: v0.91 runs programs with an interpreter. This command is reserved for a later phase."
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
    let mut databases = Databases::default();
    let mut approvals = approve::Flags::default();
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
        } else if database_flag(&mut databases, arg, mine, &mut index)?
            || approvals.flag(arg, mine, &mut index)?
        {
        } else if !limits.flag(arg, mine, &mut index, LimitFlags::Run)? {
            own.push(arg.clone());
        }
        index += 1;
    }
    let (file, output) = parse_file_output(&own)?;
    let audit = limits.audit_options()?;
    let audit_key = match limits.audit_key() {
        Ok(key) => key,
        Err(diagnostic) => return Ok(emit(&Report::failure("", vec![*diagnostic]), output)),
    };
    if let Err(diagnostic) = ready_databases(&mut databases)? {
        return Ok(emit(&Report::failure("", vec![diagnostic]), output));
    }
    let store = match approvals.store()? {
        Ok(store) => store,
        Err(diagnostic) => return Ok(emit(&Report::failure("", vec![*diagnostic]), output)),
    };
    // With hard limits the work is a worker's, and this process only
    // watches it: nothing of the program is read here.
    if let Role::Supervise(hard) =
        hard::role(&limits.hard(LimitFlags::Run, None), limits.sandboxed())?
    {
        return Ok(supervise(Supervised {
            command: "run",
            args: args.to_vec(),
            input: hard::Input::Inherit,
            hard,
            output,
            shape: Shape::Report,
            file: file.as_deref().unwrap_or("."),
            audit: limits.audit.as_deref(),
            audit_key: audit_key.as_ref(),
        }));
    }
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
                let lock = here.lock(&graph, false, RUN_PASSES, limits.strict);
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
    let when = if limits.sandboxed() {
        "the program runs without an error and without a sandbox"
    } else {
        RUN_PASSES
    };
    let lock = |ok: bool| {
        let lock = package
            .as_ref()
            .and_then(|(here, graph)| here.lock(graph, ok, when, limits.strict));
        // Under `--strict` a lock that is not current is the error itself.
        if output == Output::Human && !limits.strict {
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
        databases,
        approvals: Approvals::from(store),
        // `sarfar run` has no limit but those asked for (v0.79), or under
        // `--strict` its defaults.
        max_steps: limits.max_steps,
        max_memory: limits.max_memory,
        max_output: limits.max_output,
        strict: limits.strict,
        max_source: limits.max_source,
        audit,
        audit_key,
        audit_hard: limits.hard(LimitFlags::Run, None).audit(),
        imports: Imports::FileDir,
        interface: Interface::Cli,
        declared: Vec::new(),
        // Paths start from where the command runs.
        files_dir: None,
        entry_arguments: None,
        entry_env: None,
        call_name: None,
        sandbox: limits.sandbox().sandbox(true),
    };
    // From inside the sandbox no lock is read or written: it is compared
    // before, and a missing one stays missing.
    let before = limits.sandboxed().then(|| lock(false));
    let report = run_source_with(&file, &source, &options);
    let lock = before.unwrap_or_else(|| lock(report.ok));
    let seal = report.audit_seal.clone();
    let mut code = emit(&with_lock(report, lock), output);
    if sarfarc::interpreter::output_lost() {
        code = write_failed(&hard::End::WriteFailed(
            "some of the program's output was lost".to_string(),
        ));
    }
    if output == Output::Human {
        print_seal(seal.as_ref().map(|seal| seal.as_str()));
    }
    Ok(code)
}

/// `sarfar call <file> <function>` (v0.78): call an `@entry`
/// function with its arguments as one JSON object, and print its result
/// as JSON: the result alone on stdout, so a host can read it; what the
/// program writes with `echo`, and diagnostics, on stderr. `--list`
/// prints the file's entries instead.
fn cmd_call(args: &[String]) -> Result<i32, String> {
    let mut positional = Vec::new();
    let mut arguments: Option<(String, String)> = None;
    // Where on the command line `--args` is, for a worker's command line.
    let mut args_at = None;
    let mut numbers = false;
    let mut list = false;
    let mut output = Output::Human;
    let mut read = Access::Denied;
    let mut write = Access::Denied;
    let mut env = EnvAccess::Denied;
    let mut databases = Databases::default();
    let mut approvals = approve::Flags::default();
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
        if arg == "--args" || arg.starts_with("--args=") {
            args_at = Some(index);
        }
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
        } else if database_flag(&mut databases, arg, args, &mut index)?
            || approvals.flag(arg, args, &mut index)?
            || limits.flag(arg, args, &mut index, LimitFlags::Run)?
        {
        } else if arg.starts_with('-') {
            return Err(unknown_option(arg));
        } else {
            positional.push(arg.clone());
        }
        index += 1;
    }
    let audit = limits.audit_options()?;
    let audit_key = limits.audit_key();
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
    if positional.len() > 2 {
        return Err(
            "unexpected argument after the function's name; the function's arguments are one JSON object, given with `--args`"
                .to_string(),
        );
    }
    if positional
        .get(1)
        .is_some_and(|name| name.trim_start().starts_with(['{', '[', '"']))
    {
        return Err(
            "expected the function's name after the file, found JSON; give the arguments with `--args`"
                .to_string(),
        );
    }
    if list && (arguments.is_some() || numbers) {
        return Err("`--list` runs nothing, so it takes no arguments or `--numbers`".to_string());
    }
    if list && audit.is_some() {
        return Err("`--list` runs nothing, so it writes no audit log".to_string());
    }
    let audit_key = match (audit_key, &function) {
        (Ok(key), _) => key,
        (Err(diagnostic), function) => {
            return Ok(emit_call(
                &sarfarc::entry::CallReport::cannot_be_read(
                    function.as_deref().unwrap_or_default(),
                    vec![*diagnostic],
                ),
                output,
            ))
        }
    };
    if let Err(diagnostic) = ready_databases(&mut databases)? {
        return Ok(emit_call(
            &sarfarc::entry::CallReport::cannot_be_read(
                function.as_deref().unwrap_or_default(),
                vec![diagnostic],
            ),
            output,
        ));
    }
    let store = match approvals.store()? {
        Ok(store) => store,
        Err(diagnostic) => {
            return Ok(emit_call(
                &sarfarc::entry::CallReport::cannot_be_read(
                    function.as_deref().unwrap_or_default(),
                    vec![*diagnostic],
                ),
                output,
            ))
        }
    };
    // With hard limits the call is a worker's. The arguments given with
    // `--args` do not go on its command line, where every process of the
    // machine could read them and where their length is limited: the
    // worker is told `--args-stdin` and gets them through a pipe. A file
    // of arguments the worker reads itself, and standard input it
    // inherits; either way at most the 64 MiB a call reads.
    if let Role::Supervise(hard) =
        hard::role(&limits.hard(LimitFlags::Run, None), limits.sandboxed())?
    {
        let (worker_args, input) = match &arguments {
            Some((flag, value)) if flag == "--args" => (
                args_through_stdin(args, args_at),
                hard::Input::bytes(value.clone().into_bytes()),
            ),
            _ => (args.to_vec(), hard::Input::Inherit),
        };
        return Ok(supervise(Supervised {
            command: "call",
            args: worker_args,
            input,
            hard,
            output,
            shape: Shape::Call {
                function: function.as_deref(),
            },
            file: &file,
            audit: limits.audit.as_deref(),
            audit_key: audit_key.as_ref(),
        }));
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
        databases,
        approvals: Approvals::from(store),
        // The program has no standard input of its own: `--args-stdin`
        // may read it.
        stdin: Input::Text(String::new()),
        max_steps: limits.max_steps,
        max_memory: limits.max_memory,
        max_output: limits.max_output,
        strict: limits.strict,
        max_source: limits.max_source,
        audit,
        audit_key,
        audit_hard: limits.hard(LimitFlags::Run, None).audit(),
        sandbox: limits.sandbox().sandbox(true),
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

/// The arguments of `sarfar call` with `--args JSON` (in either
/// spelling) replaced by `--args-stdin`: what a worker's command line
/// shows of a call whose arguments it gets through a pipe.
fn args_through_stdin(args: &[String], at: Option<usize>) -> Vec<String> {
    let mut out = args.to_vec();
    if let Some(at) = at {
        // `--args JSON` is two arguments, `--args=JSON` is one.
        let last = if args[at] == "--args" { at + 1 } else { at };
        out.splice(at..=last, ["--args-stdin".to_string()]);
    }
    out
}

/// A call's report as JSON text: its fields, with `result` the exact
/// text `to_json` wrote (v0.78: not read back and written again, so the
/// fields keep their declared order and every number its digits).
/// `exit_code` is added for `sarfar_call`, and `log_text`, its audit log as
/// the text of the file it would be, in place of the records.
pub(crate) fn call_json(
    report: &sarfarc::entry::CallReport,
    exit_code: Option<i32>,
    lock: Option<&LockNote>,
    log_text: Option<&str>,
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
        audit: &'a [sarfarc::chain::ChainedRecord],
        #[serde(skip_serializing_if = "Option::is_none")]
        audit_text: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        audit_seal: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        approval: Option<&'a sarfarc::approvals::Pending>,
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
        audit: if log_text.is_some() {
            &[]
        } else {
            &report.audit
        },
        audit_text: log_text,
        audit_seal: report.audit_seal.as_deref(),
        approval: report.approval.as_ref(),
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
            print_seal(report.audit_seal.as_deref());
        }
        Output::Json => write_streams(
            &format!("{}\n", call_json(report, None, None, None, true)),
            "",
        ),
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
                out.push_str(&format!("    what a call can do: {}\n", entry.reach.text));
                if let Some(note) = &entry.author_note {
                    out.push_str(&format!("    {}:\n", sarfarc::docs::HEADING));
                    for line in note.split('\n') {
                        out.push_str(format!("    | {line}").trim_end());
                        out.push('\n');
                    }
                }
            }
            if report.ok && report.entries.is_empty() {
                out.push_str("no entries: no function of this file is marked `@entry`\n");
            }
            // A rule quotes texts of the program: see `Review::render_human`.
            write_streams(
                &sarfarc::docs::visible(&out),
                &render_human(&report.diagnostics),
            );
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
    let mut databases = Databases::default();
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
        } else if database_flag(&mut databases, &arg, args, &mut index)? {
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
    if let Err(diagnostic) = ready_databases(&mut databases)? {
        return Ok(emit(&Report::failure("", vec![diagnostic]), output));
    }
    if let Role::Supervise(hard) = hard::role(
        &limits.hard(LimitFlags::Test, options.max_steps),
        limits.sandboxed(),
    )? {
        return Ok(supervise(Supervised {
            command: "test",
            args: args.to_vec(),
            input: hard::Input::Inherit,
            hard,
            output,
            shape: Shape::Tests { list },
            file: path.as_deref().unwrap_or("."),
            audit: None,
            audit_key: None,
        }));
    }
    options.run = RunOptions {
        read,
        write,
        env,
        databases,
        max_memory: limits.max_memory,
        max_output: limits.max_output,
        strict: limits.strict,
        max_source: limits.max_source,
        // Only around the thread of each file's tests when there are more
        // files: those that follow have still to be read.
        sandbox: limits.sandbox().sandbox(
            path.as_deref()
                .is_some_and(|path| !Path::new(path).is_dir()),
        ),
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
    // Asked once, before any file is loaded: a package without a test
    // must not pass a strict gate on a lock that does not match.
    if options.run.strict {
        if let Some(problem) = package::strict_lock(&graph) {
            return emit(&Report::failure("", vec![problem]), output);
        }
    }
    if list {
        if output == Output::Human {
            print_lock_note(
                here.lock(&graph, false, TESTS_PASS, options.run.strict)
                    .as_ref(),
            );
        }
        return list_files(package_test_files(&here.root), options, output);
    }
    let mut suite = test_package(&here.root, options);
    // After the tests (v0.63): the lock is written only when some ran and
    // all passed.
    let lock = here.lock(
        &graph,
        suite.ok && !suite.files.is_empty(),
        TESTS_PASS,
        options.run.strict,
    );
    if output == Output::Human && !options.run.strict {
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

/// The error of a flag there is none of: its name only, since what follows
/// may be the arguments of a call (`--arg={"account": ...}`) or the address
/// of a database with a password in it.
fn unknown_option(arg: &str) -> String {
    let name: String = arg
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(40)
        .collect();
    format!("unknown option `{name}`")
}

/// Read `arg` (at `index` of `args`) if it is one of the flags of databases
/// (v0.86): `--allow-db-read NAME=URL`, `--allow-db-write NAME=URL`,
/// `--db-seconds N`, `--db-plain-host HOST`.
fn database_flag(
    databases: &mut Databases,
    arg: &str,
    args: &[String],
    index: &mut usize,
) -> Result<bool, String> {
    for (flag, writes) in [("--allow-db-read", false), ("--allow-db-write", true)] {
        if let Some(value) = flag_value(flag, arg, args, index)? {
            databases.grant(flag, &value, writes)?;
            return Ok(true);
        }
    }
    if let Some(value) = flag_value("--db-seconds", arg, args, index)? {
        once("--db-seconds", databases.seconds.is_some())?;
        let seconds = positive("--db-seconds", &value, "seconds")?;
        if seconds > sarfarc::db::MAX_SECONDS {
            return Err(format!(
                "`--db-seconds` is at most {}, a day, found `{value}`",
                sarfarc::db::MAX_SECONDS
            ));
        }
        databases.seconds = Some(seconds);
        return Ok(true);
    }
    if let Some(value) = flag_value("--db-plain-host", arg, args, index)? {
        databases.plain_hosts.push(value);
        return Ok(true);
    }
    Ok(false)
}

/// Check where the granted databases are, and read their passwords, before
/// anything of the program is read: from here on no program this process
/// runs can read one. The first error is of the command line, the second,
/// in the inner `Result`, of a file or the environment.
fn ready_databases(databases: &mut Databases) -> Result<Result<(), Diagnostic>, String> {
    databases.check_hosts()?;
    Ok(databases.prepare().map_err(|why| {
        let mut diagnostic = io_diagnostic("<command line>", &format!("{why}, so nothing ran"));
        diagnostic.message = format!("{why}, so nothing ran");
        diagnostic.suggested_fix = Some("Name a file that holds the password alone, on one line, and that only you can read, with `?password_file=FILE` at the end of the address, or a variable that is set, with `?password_env=NAME`.".to_string());
        diagnostic
    }))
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
    if let Role::Supervise(hard) = hard::role(&limits.hard(LimitFlags::Check, None), false)? {
        return Ok(supervise(Supervised {
            command: "check",
            args: args.to_vec(),
            input: hard::Input::Inherit,
            hard,
            output,
            shape: Shape::Report,
            file: file.as_deref().unwrap_or("."),
            audit: None,
            audit_key: None,
        }));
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
                let mut report = check_source_with(&file, &source, &options);
                // The review lists the hard limits a strict run with the
                // same flags gives its worker, beside the counted ones.
                if let Some(review) = &mut report.review {
                    review.limits.hard = limits.hard(LimitFlags::Run, None).review();
                }
                report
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
    /// `fmt` and `audit summarize`, which run nothing and count nothing:
    /// `--strict` and the `--hard-*` flags only.
    Plain,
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
    audit_key_file: Option<PathBuf>,
    /// The `--hard-*` flags as given.
    hard: Hard,
    /// `--sandbox` as given.
    sandbox: Option<sandbox::Mode>,
}

impl Limits {
    /// The hard limits of `command`'s worker: those given, and under
    /// `--strict` the others derived from the counted limits
    /// ([`Hard::resolve`]). `test_steps` is `--timeout-steps`.
    fn hard(&self, command: LimitFlags, test_steps: Option<u64>) -> Hard {
        let counted = self.strict.then(|| hard::Counted {
            steps: match command {
                LimitFlags::Run => Some(self.max_steps.unwrap_or(DEFAULT_STRICT_STEPS)),
                LimitFlags::Test => Some(test_steps.unwrap_or(DEFAULT_TEST_STEPS)),
                LimitFlags::Check | LimitFlags::Plain => None,
            },
            each_test: command == LimitFlags::Test,
            memory: self.max_memory.unwrap_or(DEFAULT_STRICT_MEMORY),
            output: self.max_output.unwrap_or(DEFAULT_STRICT_OUTPUT),
            source: self.max_source.unwrap_or(sarfarc::DEFAULT_STRICT_SOURCE),
        });
        Hard::resolve(self.hard, counted)
    }

    /// The sandbox of the run (v0.88): what `--sandbox` says, and under
    /// `--strict` what this system has.
    fn sandbox(&self) -> sandbox::Mode {
        self.sandbox.unwrap_or(if self.strict {
            sandbox::Mode::On
        } else {
            sandbox::Mode::Off
        })
    }

    /// Whether the command puts one up, in its worker.
    fn sandboxed(&self) -> bool {
        self.sandbox() != sandbox::Mode::Off
    }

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
        if let Some(value) = flag_value("--hard-memory", arg, args, index)? {
            once("--hard-memory", self.hard.memory.is_some())?;
            let bytes =
                sarfarc::parse_bytes(&value).map_err(|e| format!("`--hard-memory`: {e}"))?;
            let bytes = hard::at_least_min_memory(bytes, &value)?;
            self.hard.memory = Some(bytes);
            return Ok(true);
        }
        if let Some(value) = flag_value("--hard-output", arg, args, index)? {
            once("--hard-output", self.hard.output.is_some())?;
            let bytes =
                sarfarc::parse_bytes(&value).map_err(|e| format!("`--hard-output`: {e}"))?;
            self.hard.output = Some(bytes);
            return Ok(true);
        }
        for (flag, wall) in [("--hard-seconds", false), ("--hard-wall-seconds", true)] {
            if let Some(value) = flag_value(flag, arg, args, index)? {
                let slot = if wall {
                    &mut self.hard.wall
                } else {
                    &mut self.hard.seconds
                };
                once(flag, slot.is_some())?;
                *slot = Some(positive(flag, &value, "seconds")?);
                return Ok(true);
            }
        }
        if command == LimitFlags::Plain {
            return Ok(false);
        }
        // `check` runs nothing.
        if command != LimitFlags::Check {
            if let Some(value) = flag_value("--sandbox", arg, args, index)? {
                once("--sandbox", self.sandbox.is_some())?;
                self.sandbox = Some(sandbox::Mode::parse(&value)?);
                return Ok(true);
            }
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
            if self.key_flag(arg, args, index)? {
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

    /// Read `--audit-key-file FILE`, for a command that writes a log or
    /// reads one.
    fn key_flag(&mut self, arg: &str, args: &[String], index: &mut usize) -> Result<bool, String> {
        let Some(value) = flag_value("--audit-key-file", arg, args, index)? else {
            return Ok(false);
        };
        once("--audit-key-file", self.audit_key_file.is_some())?;
        self.audit_key_file = Some(PathBuf::from(value));
        Ok(true)
    }

    /// The key of the log, read from its file, which no program can read
    /// from then on. The error says nothing of what the file holds.
    fn audit_key(&self) -> Result<Option<AuditKey>, Box<Diagnostic>> {
        let Some(file) = &self.audit_key_file else {
            return Ok(None);
        };
        AuditKey::read(file).map(Some).map_err(|why| {
            let shown = file.display().to_string();
            let mut diagnostic =
                io_diagnostic(&shown, &format!("{why}, so it is no key for an audit log, and nothing ran"));
            diagnostic.suggested_fix = Some(format!(
                "Name a file with {} to {} random bytes that only you can read, such as one written by `openssl rand -out audit.key 32`: `--audit-key-file audit.key`.",
                sarfarc::chain::MIN_KEY,
                sarfarc::chain::MAX_KEY
            ));
            Box::new(diagnostic)
        })
    }

    fn audit_options(&self) -> Result<Option<AuditOptions>, String> {
        if self.audit.is_none() && self.audit_key_file.is_some() {
            return Err(
                "`--audit-key-file` is the key of the log `--audit FILE` writes: give `--audit FILE` too"
                    .to_string(),
            );
        }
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

/// `sarfar audit summarize FILE` (v0.79), the totals of an audit log, and
/// `sarfar audit verify FILE`, whether its hash chain holds.
fn cmd_audit(args: &[String]) -> Result<i32, String> {
    let verify = match args.first().map(String::as_str) {
        Some("summarize") => false,
        Some("verify") => true,
        Some(other) => {
            return Err(format!(
                "unknown `sarfar audit` command `{other}` (expected `summarize` or `verify`)"
            ))
        }
        None => {
            return Err(
                "missing `sarfar audit` command (expected `summarize FILE` or `verify FILE`)"
                    .into(),
            )
        }
    };
    let what = if verify { "verify" } else { "summarize" };
    let mut own = Vec::new();
    let mut limits = Limits::default();
    let mut seal = None;
    let mut index = 1;
    while index < args.len() {
        let arg = &args[index];
        if limits.flag(arg, args, &mut index, LimitFlags::Plain)?
            || limits.key_flag(arg, args, &mut index)?
        {
        } else if let (true, Some(value)) = (verify, flag_value("--seal", arg, args, &mut index)?) {
            once("--seal", seal.is_some())?;
            seal = Some(sarfarc::chain::parse_seal(&value).ok_or(
                "`--seal` needs the 64 hexadecimal digits the run gave as its audit seal",
            )?);
        } else {
            own.push(arg.clone());
        }
        index += 1;
    }
    let (file, output) = parse_file_output(&own)?;
    let file = file.ok_or_else(|| format!("missing audit log: `sarfar audit {what} FILE`"))?;
    let key = match limits.audit_key() {
        Ok(key) => key,
        Err(diagnostic) => return Ok(emit(&Report::failure("", vec![*diagnostic]), output)),
    };
    // A log is text a program's run wrote: with hard limits it is read in
    // a worker.
    if let Role::Supervise(hard) = hard::role(&limits.hard(LimitFlags::Plain, None), false)? {
        return Ok(supervise(Supervised {
            command: "audit",
            args: args.to_vec(),
            input: hard::Input::Inherit,
            hard,
            output,
            shape: Shape::Report,
            file: &file,
            audit: None,
            audit_key: None,
        }));
    }
    let cannot_read = |err: std::io::Error| {
        let mut diagnostic = io_diagnostic(&file, &err.to_string());
        diagnostic.suggested_fix = Some(format!(
            "Name the file `sarfar run --audit FILE` wrote: `sarfar audit {what} FILE`."
        ));
        emit(&Report::failure("", vec![diagnostic]), output)
    };
    // Read a line at a time: a log of any size takes little memory.
    // Not a pipe or a device, which could wait or go on for ever: asked
    // before it is opened, since opening a pipe waits for its writer.
    let regular = fs::metadata(&file).and_then(|meta| {
        if meta.is_file() || meta.is_dir() {
            Ok(())
        } else {
            Err(std::io::Error::other("it is not a regular file"))
        }
    });
    let opened = regular
        .and_then(|()| fs::File::open(&file))
        .and_then(|log| {
            let meta = log.metadata()?;
            if meta.is_dir() {
                return Err(std::io::Error::other("it is a directory"));
            }
            if meta.len() == 0 && meta.is_file() && !verify {
                return Err(std::io::Error::other("it is empty"));
            }
            Ok(std::io::BufReader::with_capacity(64 * 1024, log))
        });
    let log = match opened {
        Ok(log) => log,
        Err(err) => return Ok(cannot_read(err)),
    };
    let (json, human, code) = if verify {
        let found = match sarfarc::chain::verify(log, key.as_ref(), seal.as_deref()) {
            Ok(found) => found,
            Err(err) => return Ok(cannot_read(err)),
        };
        (
            serde_json::to_string_pretty(&found),
            found.render_human(),
            found.exit_code(),
        )
    } else {
        match sarfarc::audit::summarize_from(log, key.as_ref()) {
            Ok(summary) => (
                serde_json::to_string_pretty(&summary),
                summary.render_human(),
                // A key was given and the log's chain was not made with
                // it: the sums are of a log nobody vouches for.
                i32::from(
                    key.is_some()
                        && summary.chain != ChainStatus::Intact
                        && summary.chain != ChainStatus::Incomplete,
                ),
            ),
            Err(err) => {
                eprintln!("error: `{file}` is not an audit log that can be summed: {err}");
                return Ok(1);
            }
        }
    };
    match (output, json) {
        (Output::Human, _) => print!("{human}"),
        (Output::Json, Ok(json)) => println!("{json}"),
        (Output::Json, Err(err)) => {
            eprintln!("error: failed to encode the result: {err}");
            return Ok(2);
        }
    }
    Ok(code)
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
        // One that several files import is listed once (v0.92).
        for capability in report.capabilities {
            if !capabilities.contains(&capability) {
                capabilities.push(capability);
            }
        }
    }
    // After the check (v0.63): the lock is written only when it passed.
    let lock = here.lock(&graph, diagnostics.is_empty(), CHECK_PASSES, false);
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
    ///
    /// Under `--strict` nothing is written: what does not match the lock is
    /// refused (`SFR-E0123`), and only a person accepts it.
    fn lock(&self, graph: &Graph, ok: bool, when: &str, strict: bool) -> Option<LockNote> {
        let entries = package::lock_entries(graph);
        let file = self.file(package::LOCK);
        let shown = file.display().to_string();
        let check = package::check_lock(&file, &entries);
        if strict && !(check == LockCheck::Missing && entries.is_empty()) {
            return LockNote::about(
                &check,
                &shown,
                "under `--strict` nothing runs until a person has reviewed the dependencies and `sarfar lock` has recorded them",
            );
        }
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
            // A database (v0.86): the flag's address is the person's to say.
            _ if cap.kind.starts_with("db_") => {
                let name = cap.name.as_deref().unwrap_or_default();
                (
                    format!("@allow({}: {name:?})", cap.kind),
                    format!("{} {name}=URL", flag.replace('_', "-")),
                )
            }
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
        let line = format!(
            "{}:{}:{}: {declared} needs {needs}",
            cap.file, cap.span.start.line, cap.span.start.column
        );
        println!("{}", sarfarc::docs::visible(&line));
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
            return Err(unknown_option(arg));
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
    let mut limits = Limits::default();
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--write" {
            write = true;
        } else if arg == "--check" {
            check = true;
        } else if limits.flag(arg, args, &mut index, LimitFlags::Plain)? {
        } else if arg.starts_with('-') {
            return Err(unknown_option(arg));
        } else if file.is_some() {
            return Err(format!("unexpected argument `{arg}`"));
        } else {
            file = Some(arg.clone());
        }
        index += 1;
    }
    if write && check {
        return Err("`--write` and `--check` cannot be used together".to_string());
    }
    let file = file.ok_or_else(|| "missing source file".to_string())?;
    if let Role::Supervise(hard) = hard::role(&limits.hard(LimitFlags::Plain, None), false)? {
        return Ok(supervise(Supervised {
            command: "fmt",
            args: args.to_vec(),
            input: hard::Input::Inherit,
            hard,
            output: Output::Human,
            shape: Shape::Report,
            file: &file,
            audit: None,
            audit_key: None,
        }));
    }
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

/// What `--output json` prints when a command's worker did not end by
/// itself: the command's own report, so a reader of its JSON finds
/// `ok: false` and the diagnostic where it looks for them.
#[derive(Clone, Copy)]
enum Shape<'a> {
    /// A [`Report`] with the one diagnostic.
    Report,
    /// `sarfar test`: a [`TestReport`] for a file, a [`SuiteReport`] for
    /// a directory or a package, with status `stopped`; under `--list`
    /// the listing's shape, with no test.
    Tests { list: bool },
    /// `sarfar db check`: a report with no statement.
    Databases,
    /// `sarfar call`: the call's report with status `stopped`, or with
    /// `--list` (no function) the list's report, with no entry.
    Call { function: Option<&'a str> },
}

/// A command whose work a worker does.
struct Supervised<'a> {
    /// The command, and its arguments for the worker's command line: as
    /// they were given, but for what must not be shown there.
    command: &'a str,
    args: Vec<String>,
    /// The worker's standard input: this process's own, or bytes that
    /// reach it through a pipe (the arguments of a call).
    input: hard::Input,
    hard: Hard,
    output: Output,
    shape: Shape<'a>,
    /// What the diagnostic of a stop names: the file or directory the
    /// command was given, `.` for a package.
    file: &'a str,
    /// The run's audit log, which this process ends when the worker
    /// cannot.
    audit: Option<&'a Path>,
    /// The key of its hash chain.
    audit_key: Option<&'a AuditKey>,
}

/// Start the worker of a command, pass its output on within the hard
/// output limit, and return the exit code: the worker's own when it ended
/// by itself, else 6, after one diagnostic (`SFR-E0112` or `SFR-E0113`).
/// Human output streams as the worker writes it; JSON is passed on whole
/// or not at all, so what is printed is always one well-formed document.
fn supervise(job: Supervised) -> i32 {
    // What is at the log's path now, to tell afterwards whether the
    // worker began a log there.
    let log_before = job.audit.map(hard::AuditMark::before);
    let mut args = vec![job.command.to_string()];
    args.extend(job.args);
    let json = job.output == Output::Json;
    let ended = hard::run(hard::Job {
        args,
        hard: job.hard,
        input: job.input,
        stdout: if json {
            hard::Relay::Keep
        } else {
            hard::Relay::Stream
        },
        stdout_cap: job.hard.output,
        stderr_cap: job.hard.output,
        stderr_stops: true,
    });
    // Never `print!`: a closed pipe must not panic the supervisor.
    // An answer that was not written is never a success: the exit code
    // says so, whatever the worker's was.
    let out = |bytes: &[u8], code: i32| {
        let mut stdout = std::io::stdout().lock();
        match stdout.write_all(bytes).and_then(|()| stdout.flush()) {
            Ok(()) => code,
            Err(err) => write_failed(&hard::write_end(&err)),
        }
    };
    let err = |bytes: &[u8]| {
        let _ = std::io::stderr().lock().write_all(bytes);
    };
    let what = format!("`sarfar {}`", job.command);
    let stop = match &ended.end {
        // An exit code of a command: the worker's output and its code
        // are the command's, byte for byte.
        hard::End::Exited(code) if hard::is_command_exit(*code) => {
            let code = out(&ended.stdout, *code);
            err(&ended.stderr);
            return code;
        }
        // The reader of this command's output went away (`... | head`):
        // the worker was stopped, and the command ends quietly with the
        // exit code every command gives for a closed pipe.
        // Its audit log says that it was stopped, unless it had ended.
        end @ (hard::End::BrokenPipe | hard::End::WriteFailed(_)) => {
            let mut seal = None;
            if let (false, Some(audit), Some(before), Some(stop)) = (
                ended.finished,
                job.audit,
                &log_before,
                end.stop(&what, &job.hard, hard::Reader::Cli),
            ) {
                seal = hard::end_audit(audit, before, &stop, job.audit_key);
            }
            let code = write_failed(end);
            print_seal(seal.as_deref());
            return code;
        }
        hard::End::Exited(code) => hard::exit_stop(&what, *code),
        end => end
            .stop(&what, &job.hard, hard::Reader::Cli)
            .unwrap_or_else(|| hard::exit_stop(&what, -1)),
    };
    // What the worker itself said (a panic's message, say), then how it
    // ended.
    err(&ended.stderr);
    if !ended.stderr.is_empty() && !ended.stderr.ends_with(b"\n") {
        err(b"\n");
    }
    let seal = match (job.audit, &log_before) {
        (Some(audit), Some(before)) => hard::end_audit(audit, before, &stop, job.audit_key),
        _ => None,
    };
    let diagnostic = stop.diagnostic(job.file);
    if !json {
        err(render_human(std::slice::from_ref(&diagnostic)).as_bytes());
        print_seal(seal.as_deref());
        return hard::STOPPED_EXIT;
    }
    let tests = || TestReport::worker_ended(vec![diagnostic.clone()]);
    let directory = job.file == "." || Path::new(job.file).is_dir();
    let text = match job.shape {
        Shape::Report => {
            let mut report = Report::failure("", vec![diagnostic]);
            report.audit_seal = seal.map(Box::new);
            serde_json::to_string_pretty(&report)
        }
        Shape::Databases => {
            serde_json::to_string_pretty(&sarfarc::db::check::DatabaseReport::failure(vec![
                diagnostic,
            ]))
        }
        Shape::Tests { list: true } if directory => Ok(serde_json::json!({
            "files": [{"file": job.file, "tests": [], "diagnostics": [diagnostic]}]
        })
        .to_string()),
        Shape::Tests { list: true } => {
            Ok(serde_json::json!({"tests": [], "diagnostics": [diagnostic]}).to_string())
        }
        Shape::Tests { list: false } if directory => {
            serde_json::to_string_pretty(&SuiteReport::from_files(vec![sarfarc::FileTests {
                file: job.file.to_string(),
                report: tests(),
            }]))
        }
        Shape::Tests { list: false } => serde_json::to_string_pretty(&tests()),
        Shape::Call {
            function: Some(function),
        } => {
            let mut report = sarfarc::entry::CallReport::worker_ended(function, vec![diagnostic]);
            report.audit_seal = seal;
            Ok(call_json(&report, None, None, None, true))
        }
        Shape::Call { function: None } => {
            serde_json::to_string_pretty(&sarfarc::entry::EntriesReport {
                ok: false,
                entries: Vec::new(),
                diagnostics: vec![diagnostic],
            })
        }
    };
    match text {
        Ok(text) => out(format!("{text}\n").as_bytes(), hard::STOPPED_EXIT),
        Err(problem) => {
            err(format!("error: failed to encode the JSON report: {problem}\n").as_bytes());
            hard::STOPPED_EXIT
        }
    }
}

/// The exit code of a command whose output could not be written: 141 and
/// no word for a reader that went away, 3 and a message for anything else
/// (a full disk).
fn write_failed(end: &hard::End) -> i32 {
    match end {
        hard::End::WriteFailed(problem) => {
            let _ = writeln!(
                std::io::stderr(),
                "error: cannot write standard output ({problem}): what is there is not the whole output"
            );
            3
        }
        _ => BROKEN_PIPE_EXIT,
    }
}

/// The seal of the audit log a command wrote, for the host to store away
/// from the log: always the last line of standard error, after everything
/// the program or the tool says there, so that no text of a program can
/// stand for it.
fn print_seal(seal: Option<&str>) {
    if let Some(seal) = seal {
        let _ = writeln!(std::io::stderr(), "audit seal: {seal}");
    }
}

fn read_source(path: &str) -> Result<String, Report> {
    match sarfarc::paths::read_text(Path::new(path)) {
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
