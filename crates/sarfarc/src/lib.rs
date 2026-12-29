//! SARFAR compiler library (`sarfarc`) v0.91.
//!
//! Pipeline implemented here:
//!
//! `source -> lexer -> parser -> AST -> static type check -> move and borrow check -> interpreter`
//!
//! The interpreter is a temporary prototype so programs can run. It is not a
//! native compiler, not an LLVM backend, and not a transpiler. IR, optimization,
//! and code generation are later phases. See `docs/roadmap.md`.
//!
//! Human diagnostics and `--output json` are two renderings of the same
//! [`Diagnostic`] values.

#![forbid(unsafe_code)]

pub mod approvals;
pub mod ast;
pub mod audit;
pub mod builtins;
pub mod capabilities;
pub mod chain;
pub mod check;
pub mod contracts;
pub mod currency;
pub mod date;
pub mod db;
pub mod decimal;
mod declared;
pub mod diagnostics;
pub mod docs;
pub mod entry;
pub mod exact;
pub mod interpreter;
pub mod json;
mod lend_fix;
pub mod lexer;
pub mod lines;
pub mod money;
pub mod namespaces;
pub mod navigation;
pub mod ownership;
pub mod package;
pub mod parser;
pub mod paths;
pub mod prelude;
pub mod pretty;
pub mod reach;
pub mod review;
pub mod run_options;
pub mod sources;
pub mod span;
pub mod testing;
pub mod types;

pub use capabilities::{allow_at, Capability};
pub use diagnostics::{
    io_diagnostic, render_human, report_exit_code, Category, Diagnostic, Report, Severity,
};
pub use diagnostics::{MAX_NAME_BYTES, MAX_NESTING, MAX_PROGRAM_TYPE_PARTS, MAX_TYPE_PARTS};
pub use navigation::{
    completions_at, completions_at_open, definition_at, definition_at_open, document_symbols,
    prepare_rename_at, prepare_rename_at_open, references_at, rename_at, Completion,
    CompletionKind, Location, Symbol, SymbolKind, TextEdit,
};
pub use navigation::{contracts_at, note_at, Note};
// The symbols of a file and of a workspace, signature help, and the calls
// `sarfar mcp` makes with its own imports (v0.57).
pub use navigation::{
    definition_at_with, file_symbols, file_symbols_open, file_symbols_with, import_hover_at,
    references_at_with, signature_help_at, signature_help_at_open, workspace_symbols, FileSymbol,
    ParameterLabel, Signature, SignatureHelp, WorkspaceSymbol, MAX_WORKSPACE_SYMBOLS,
};
pub use package::{LockNote, LockStatus};
pub use run_options::{
    parse_bytes, same_env_name, sandbox_held, Access, AuditOptions, AuditTo, CallName, EnvAccess,
    Imports, Input, Interface, RunOptions, Sandbox, DEFAULT_AUDIT_BYTES, DEFAULT_AUDIT_RECORDS,
    DEFAULT_MCP_MEMORY, DEFAULT_MCP_OUTPUT, DEFAULT_MCP_STEPS, DEFAULT_STRICT_MEMORY,
    DEFAULT_STRICT_OUTPUT, DEFAULT_STRICT_SOURCE, DEFAULT_STRICT_STEPS,
};
pub use span::{Pos, Span};
pub use testing::{
    FileTests, SuiteReport, TestFile, TestOptions, TestOutcome, TestReport, TestStatus,
    DEFAULT_TEST_STEPS,
};

use ast::Program;
use ast::Type;
use interpreter::{execute_audited, execute_tests};
use lexer::lex;
use ownership::check_moves;
use parser::parse;

pub use types::{typecheck, TypeCheck};

/// Crate version. The CLI prints this from `sarfar --version`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Stack for the compiler thread. Every pass recurses over the tree, and
/// [`MAX_NESTING`] bounds how deep it goes; this leaves room for that depth:
/// 256 MiB in unoptimized builds, 32 MiB in a release build, which needs
/// 16 MiB for code nested as deep as the limit allows (measured; limits).
/// It is address space: pages are only used as the stack actually grows,
/// but a process under `ulimit -v` cannot reserve more than it has.
const COMPILER_STACK_BYTES: usize = if cfg!(debug_assertions) {
    256 << 20
} else {
    32 << 20
};

/// Run `work` on a thread with [`COMPILER_STACK_BYTES`] of stack, as rustc
/// does, so deep but legal programs do not depend on the caller's stack size.
pub(crate) fn on_compiler_stack<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    // The stack is address space only, but a process under a small
    // address-space limit (`ulimit -v`) cannot reserve 256 MiB: then a
    // smaller stack is tried, down to [`MIN_COMPILER_STACK_BYTES`], which a
    // release build needs for code nested as deep as [`MAX_NESTING`]
    // allows (limits: the thread failed to start, and the process ended
    // in a panic, under about 270 MB).
    // While it waits, the calling thread does what [`on_waiting_thread`]
    // hands it.
    let cell = std::sync::Mutex::new(Some(work));
    std::thread::scope(|scope| {
        for size in [COMPILER_STACK_BYTES, MIN_COMPILER_STACK_BYTES] {
            let cell = &cell;
            // The work stays in `cell` until a thread starts and takes it,
            // so a refused start can be tried again with less.
            let (hand, handed) = std::sync::mpsc::channel();
            let job = move || {
                // Dropped with the thread, which ends the calling thread's
                // wait below.
                WAITING.with(|waiting| waiting.replace(Some(hand)));
                let work = cell.lock().ok().and_then(|mut slot| slot.take());
                work.map(|work| work())
            };
            if let Ok(handle) = std::thread::Builder::new()
                .name("sarfarc".into())
                .stack_size(size)
                .spawn_scoped(scope, job)
            {
                for work in handed {
                    work();
                }
                match handle.join() {
                    Ok(Some(value)) => return value,
                    Ok(None) => unreachable!("the work runs once"),
                    Err(panic) => std::panic::resume_unwind(panic),
                }
            }
        }
        eprintln!(
            "error: sarfar could not start its compiler thread: the operating system refused even {} MiB of stack. Run it with at least {} MiB of address space (`ulimit -v`).",
            MIN_COMPILER_STACK_BYTES >> 20,
            MIN_ADDRESS_SPACE >> 20
        );
        std::process::exit(3);
    })
}

type Handed = Box<dyn FnOnce() + Send>;

thread_local! {
    /// The way to the thread that waits for this one.
    static WAITING: std::cell::RefCell<Option<std::sync::mpsc::Sender<Handed>>> =
        const { std::cell::RefCell::new(None) };
}

/// From the thread a program runs on ([`Sandbox::raise`]), do `work` on the
/// one that waits for it, and return what it gives. `None` on any other
/// thread: nothing was done.
pub fn on_waiting_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (give, given) = std::sync::mpsc::channel();
    let job: Handed = Box::new(move || {
        let _ = give.send(work());
    });
    WAITING.with(|waiting| waiting.borrow().as_ref()?.send(job).ok())?;
    given.recv().ok()
}

/// The smallest stack the compiler thread is started with (limits).
pub const MIN_COMPILER_STACK_BYTES: usize = 16 << 20;

/// The least address space (`ulimit -v`) in which the release build of
/// `sarfar` checks and runs a small program, and checks one nested as deep
/// as the limit allows (measured on Linux x86-64 with glibc: 66 MB and
/// 75 MB; limits). A program's values, its source, and the checker's work
/// on it come on top.
pub const MIN_ADDRESS_SPACE: usize = 80 << 20;

/// Lex, parse, typecheck, and move-check `source`. Does not execute it.
pub fn check_source(path: &str, source: &str) -> Report {
    on_compiler_stack(|| check_source_here(path, source, &Imports::FileDir, None))
}

/// [`check_source`], with imports read as `options.imports` says (v0.44).
/// Nothing runs. With `options.strict` (v0.79) every capability the code
/// uses must be declared, and a program that checks gets a
/// [`review::Review`] with the limits a strict run with these options
/// applies.
pub fn check_source_with(path: &str, source: &str, options: &RunOptions) -> Report {
    on_compiler_stack(|| {
        let strict = options.strict.then_some(options);
        with_call_limit(options, || {
            check_source_here(path, source, &options.imports, strict)
        })
    })
}

/// The report of a program that checks: with a warning for each doc comment
/// that nobody is told, or not as it is written (v0.94).
fn checked(map: &sources::SourceMap) -> Report {
    Report {
        diagnostics: map.fix_all(map.docs().warnings().to_vec()),
        ..Report::success("")
    }
}

fn check_source_here(
    path: &str,
    source: &str,
    imports: &Imports,
    strict: Option<&RunOptions>,
) -> Report {
    let compiled = compile_as(path, source, Mode::Check, imports, &|_| None, strict);
    let mut report = match compiled.result {
        Ok(_) => checked(&compiled.map),
        Err(diagnostics) => Report::failure("", diagnostics),
    };
    report.review = compiled.review.map(Box::new);
    // What the program declares it needs (v0.52), even when it does not check.
    report.with_capabilities(compiled.declared.listed(path, imports))
}

/// Check the program at `path`, and then every statement it can send against
/// the databases that `options` grants, by the names it calls them (v0.91).
/// Nothing of the program runs, and none of its statements is executed: the
/// server reads and describes each, in a transaction that may only read and
/// is rolled back. The program needs no `main`. With `options.strict` it is
/// checked as a strict run checks it. See [`db::check`].
pub fn check_databases(
    path: &str,
    source: &str,
    options: &RunOptions,
) -> db::check::DatabaseReport {
    on_compiler_stack(|| {
        with_call_limit(options, || {
            let strict = options.strict.then_some(options);
            let compiled = compile_as(
                path,
                source,
                Mode::Statements,
                &options.imports,
                &|_| None,
                strict,
            );
            let mut report = match &compiled.result {
                Err(diagnostics) => db::check::DatabaseReport::failure(diagnostics.clone()),
                Ok(_) => db::check::Check {
                    path,
                    source,
                    map: &compiled.map,
                    declared: &compiled.declared,
                    databases: &options.databases,
                }
                .run(&compiled.statements),
            };
            report.capabilities = compiled.declared.listed(path, &options.imports);
            report
        })
    })
}

/// [`check_source`] for one file of a package that `sarfar check` checks
/// as a whole (v0.59): a file with no `main` is a library there, so it
/// gets no `SFR-E0013`. Otherwise as [`check_source`], imports and
/// dependencies included.
pub fn check_package_source(path: &str, source: &str) -> Report {
    on_compiler_stack(|| {
        let compiled = compile_as(
            path,
            source,
            Mode::Library,
            &Imports::FileDir,
            &|_| None,
            None,
        );
        let report = match compiled.result {
            Ok(_) => checked(&compiled.map),
            Err(diagnostics) => Report::failure("", diagnostics),
        };
        let listed = compiled.declared.listed(path, &Imports::FileDir);
        report.with_capabilities(listed)
    })
}

/// [`check_source`] for an editor (v0.47). `open` holds the files the
/// editor has open, as (path, text): an imported file that is open is read
/// from that text, saved or not, even when it is not on disk yet. Imports
/// still resolve against the importing file and stay inside the main
/// file's directory. Also returns every file of the program, in load
/// order: `path` first, then each imported file by its resolved path
/// ([`sources::resolve`]), so an editor knows whose checks a change to an
/// open file affects. A file with no `main` that declares a function,
/// struct, enum, trait, `impl` block, or constant is a library here, and
/// gets no `SFR-E0013` (v0.54); `check` and `run` still report it.
pub fn check_source_open(
    path: &str,
    source: &str,
    open: &[(String, String)],
) -> (Report, Vec<String>) {
    on_compiler_stack(|| {
        let buffers = sources::Buffers::new(open);
        let compiled = compile_as(
            path,
            source,
            Mode::Editor,
            &Imports::FileDir,
            &|p| buffers.text(p),
            None,
        );
        let files = compiled
            .map
            .files()
            .map(|(file, _, _)| file.to_string())
            .collect();
        let report = match compiled.result {
            Ok(_) => checked(&compiled.map),
            Err(diagnostics) => Report::failure("", diagnostics),
        };
        // As for `check` (v0.52).
        let listed = compiled.declared.listed(path, &Imports::FileDir);
        (report.with_capabilities(listed), files)
    })
}

/// Lex, parse, typecheck, move-check, and interpret `source`.
///
/// Output already produced by `echo` is kept in [`Report::stdout`] when a
/// runtime diagnostic stops the program. Static errors leave `stdout` empty
/// because the program is not started.
pub fn run_source(path: &str, source: &str) -> Report {
    run_source_with(path, source, &RunOptions::default())
}

/// Like [`run_source`], with arguments, standard input, output streaming, and
/// file permissions from `options` (v0.18), its step limit (v0.40), and where
/// its imports come from (v0.44). A program that declares capabilities
/// (v0.52) gets only the access it declares, and does not start when the
/// grant in `options` does not cover a declaration (`SFR-E0076`).
pub fn run_source_with(path: &str, source: &str, options: &RunOptions) -> Report {
    on_compiler_stack(|| with_call_limit(options, || run_source_here(path, source, options)))
}

fn run_source_here(path: &str, source: &str, options: &RunOptions) -> Report {
    // `--strict` (v0.79) applies its default limits where none was given.
    let strict_options;
    let options = if options.strict {
        strict_options = options.with_strict_defaults();
        &strict_options
    } else {
        options
    };
    let mode = Mode::Run(options.interface);
    let strict = options.strict.then_some(options);
    let compiled = compile_as(path, source, mode, &options.imports, &|_| None, strict);
    let listed = compiled.declared.listed(path, &options.imports);
    let (program, types, checks, json) = match compiled.result {
        Ok(compiled) => compiled,
        Err(diagnostics) => return Report::failure("", diagnostics).with_capabilities(listed),
    };
    let mut options = match capabilities::grant(path, source, &compiled.declared, options, false) {
        Ok(narrowed) => narrowed,
        Err(diagnostics) => return Report::failure("", diagnostics).with_capabilities(listed),
    };
    let files = compiled.map.texts();
    options.approvals.asked = approvals::Asked::of(
        &files,
        || audit::shown_files(path, &files, &options.imports),
        None,
        &options.args,
    );
    if let Err(diagnostic) = options.before_sandbox(path) {
        return Report::failure("", vec![*diagnostic]).with_capabilities(listed);
    }
    // The audit log (v0.79) is opened, and its header written, before
    // the program starts: a run that asks for a log never runs without.
    let mut recorder = match &options.audit {
        Some(audit) => match audit::Recorder::start(path, audit, &options, &files, None) {
            Ok(recorder) => Some(recorder),
            Err(diagnostic) => {
                return Report::failure("", vec![*diagnostic]).with_capabilities(listed)
            }
        },
        None => None,
    };
    let exec = match options.enter_sandbox(path) {
        Ok(()) => execute_audited(
            path,
            source,
            &program,
            &types,
            &checks,
            &json,
            &options,
            recorder.as_mut(),
        ),
        Err(diagnostic) => interpreter::ExecOutput::stopped(*diagnostic),
    };
    let mut diagnostics = compiled.map.fix_all(exec.diagnostics);
    let (mut records, mut seal) = (Vec::new(), None);
    if let Some(recorder) = recorder {
        let id = diagnostics.first().map(|d| d.id.clone());
        let log = recorder.finish(
            path,
            id.as_deref(),
            exec.steps,
            exec.steps_over,
            exec.memory_peak,
            None,
        );
        records = log.records;
        seal = log.seal;
        if let Some(diagnostic) = log.failed {
            diagnostics.push(*diagnostic);
        }
    }
    let mut report = if diagnostics.is_empty() {
        Report::success(exec.stdout)
    } else {
        Report::failure(exec.stdout, diagnostics)
    };
    report.audit = records.into();
    report.audit_seal = seal.map(Box::new);
    report.approval = exec.approval;
    report.with_capabilities(listed)
}

/// The most bytes of arguments a call of an entry reads (v0.78),
/// as for a file `read_file` reads.
pub const MAX_ARGUMENT_BYTES: usize = 64 * 1024 * 1024;

/// Call the `@entry` function `function` of the file at `path` (this
/// version) with `arguments`, the JSON text of an object with one key for
/// each parameter, and give back its result as the JSON `to_json` writes
/// (`to_json_numbers` with `numbers`). The program is checked as a test
/// file is, so it needs no `main`; it gets the access `options` grants,
/// narrowed to what it declares, as for [`run_source_with`], and its
/// step limit. See `docs/calling.md`.
pub fn call_source_with(
    path: &str,
    source: &str,
    function: &str,
    arguments: &str,
    options: &RunOptions,
    numbers: bool,
) -> entry::CallReport {
    let size = arguments.len() as u64;
    on_compiler_stack(|| {
        with_call_limit(options, || {
            call_here(path, source, function, arguments, size, options, numbers)
        })
    })
}

/// [`call_source_with`] for arguments of `bytes` bytes that were not
/// read because they are more than [`MAX_ARGUMENT_BYTES`] (v0.78): the
/// same refusal, `SFR-E0122`, as for arguments of that size passed as
/// text, so every route gives one id and one exit code.
pub fn call_source_too_large(
    path: &str,
    source: &str,
    function: &str,
    bytes: u64,
    options: &RunOptions,
) -> entry::CallReport {
    on_compiler_stack(|| {
        with_call_limit(options, || {
            call_here(path, source, function, "", bytes, options, false)
        })
    })
}

/// The report of a call of `function` with nothing in it yet.
fn call_report(
    function: &str,
    status: entry::CallStatus,
    diagnostics: Vec<Diagnostic>,
) -> entry::CallReport {
    entry::CallReport {
        ok: false,
        status,
        function: entry::shown_name(function),
        result: None,
        stdout: String::new(),
        diagnostics,
        capabilities: Vec::new(),
        audit: Vec::new(),
        audit_seal: None,
        approval: None,
    }
}

fn call_here(
    path: &str,
    source: &str,
    function: &str,
    arguments: &str,
    size: u64,
    options: &RunOptions,
    numbers: bool,
) -> entry::CallReport {
    match prepare_call(path, source, function, size, options, numbers) {
        Ok(ready) => ready.call(path, source, arguments, options),
        Err(report) => *report,
    }
}

/// A call of one entry that is ready but for its arguments: the program
/// checked with the code written for the call, and the grants compared
/// with what it declares. Nothing of the program has run.
struct ReadyCall {
    function: String,
    numbers: bool,
    func: ast::Function,
    driver: entry::Driver,
    returns_result: bool,
    map: sources::SourceMap,
    program: Program,
    types: std::collections::HashMap<Span, Type>,
    checks: currency::CurrencyChecks,
    json: json::Codecs,
    listed: Vec<Capability>,
    /// The options of the run, its grants narrowed to what is declared.
    granted: RunOptions,
    /// What the entry can do (v0.94).
    reach: Option<reach::Reach>,
}

/// Everything of a call that does not depend on its arguments but for
/// their `size`. The error is the call's report.
fn prepare_call(
    path: &str,
    source: &str,
    function: &str,
    size: u64,
    options: &RunOptions,
    numbers: bool,
) -> Result<ReadyCall, Box<entry::CallReport>> {
    use entry::CallStatus;
    let report = |status, diagnostics| Box::new(call_report(function, status, diagnostics));
    // Under `--strict` a call takes the defaults of a strict run (limits).
    let strict_options;
    let options = if options.strict {
        strict_options = options.with_strict_defaults();
        &strict_options
    } else {
        options
    };
    let strict = options.strict.then_some(options);
    let (loaded, map) = load_limited(path, source, &options.imports, &|_| None, strict);
    let program = match loaded {
        Ok(program) => program,
        Err(diagnostics) => return Err(report(CallStatus::DoesNotCheck, diagnostics)),
    };
    // Only an entry of the file named: never a function of a file it
    // imports, a method, or anything the prelude declares.
    let found = program.items.iter().find_map(|item| match item {
        ast::Item::Function(f)
            if f.name == function
                && f.entry.is_some()
                && sources::in_main_file(f.span.start.line) =>
        {
            Some(f.clone())
        }
        _ => None,
    });
    let Some(func) = found else {
        let diag = map.fix(entry::not_an_entry(path, source, &program, function));
        return Err(report(CallStatus::Refused, vec![diag]));
    };
    // Too much to read: refused before anything is compiled or read.
    if size > MAX_ARGUMENT_BYTES as u64 {
        let diag = map.fix(Diagnostic::new(
            path,
            source,
            diagnostics::ErrorId::EntryArguments,
            func.name_span,
            format!(
                "the arguments of `{function}` are {size} bytes, more than the {MAX_ARGUMENT_BYTES} a call reads"
            ),
            Some("Pass less data in one call: split the work into several calls.".into()),
        ));
        return Err(report(CallStatus::Refused, vec![diag]));
    }
    // A mark that cannot be called is reported by the checker; no code is
    // written for it.
    let callable = func.type_params.is_empty()
        && !func
            .params
            .iter()
            .any(|p| matches!(p.ty, ast::Type::RefMut(_)));
    let driver = callable.then(|| entry::driver(&func, numbers));
    let extra = driver.as_ref().map(|d| d.items.clone()).unwrap_or_default();
    let mut compiled = compile_loaded(
        path,
        source,
        Mode::Tests,
        Ok(program),
        map,
        extra,
        &options.imports,
        strict,
    );
    let listed = compiled.declared.listed(path, &options.imports);
    let map = &compiled.map;
    let (program, types, checks, json) = match compiled.result {
        Ok(compiled) => compiled,
        Err(diagnostics) => {
            // What the code written for the call cannot do repeats what
            // the checker said about the mark.
            let own: Vec<Diagnostic> = diagnostics
                .iter()
                .filter(|d| !entry::in_driver(d.span.start.line))
                .cloned()
                .collect();
            let shown = if own.is_empty() { diagnostics } else { own };
            let mut out = report(CallStatus::DoesNotCheck, shown);
            out.capabilities = listed;
            return Err(out);
        }
    };
    let (Some(driver), Some(sig)) = (driver, compiled.entries.iter().find(|e| e.name == function))
    else {
        let diag = map.fix(Diagnostic::new(
            path,
            source,
            diagnostics::ErrorId::Internal,
            func.name_span,
            format!("`{function}` checked, but its call could not be written"),
            None,
        ));
        return Err(report(CallStatus::DoesNotCheck, vec![diag]));
    };
    let granted = match capabilities::grant(path, source, &compiled.declared, options, false) {
        Ok(narrowed) => narrowed,
        Err(diagnostics) => {
            let mut out = report(CallStatus::DoesNotStart, diagnostics);
            out.capabilities = listed;
            return Err(out);
        }
    };
    let returns_result = sig.returns_result;
    Ok(ReadyCall {
        function: function.to_string(),
        numbers,
        func,
        driver,
        returns_result,
        map: compiled.map,
        program,
        types,
        checks,
        json,
        listed,
        granted,
        reach: compiled.reaches.remove(function),
    })
}

impl ReadyCall {
    /// Make the call with `arguments`. Its audit log, and what the host
    /// calls the request, are those of `asked`: they may only be known
    /// now.
    fn call(
        self,
        path: &str,
        source: &str,
        arguments: &str,
        asked: &RunOptions,
    ) -> entry::CallReport {
        use entry::CallStatus;
        let ReadyCall {
            function,
            numbers,
            func,
            driver,
            returns_result,
            map,
            program,
            types,
            checks,
            json,
            listed,
            granted,
            reach,
        } = self;
        let function = function.as_str();
        let report = |status, diagnostics| call_report(function, status, diagnostics);
        let files = map.texts();
        let mut run = RunOptions {
            stream: false,
            approvals: approvals::Approvals {
                asked: approvals::Asked::of(
                    &files,
                    || audit::shown_files(path, &files, &granted.imports),
                    Some((function, arguments)),
                    &[],
                ),
                store: granted.approvals.store.clone(),
            },
            entry_arguments: Some(arguments.to_string()),
            audit: asked.audit.clone(),
            call_name: asked.call_name.clone(),
            ..granted
        };
        if let Err(diagnostic) = run.before_sandbox(path) {
            let mut out = report(CallStatus::DoesNotStart, vec![*diagnostic]);
            out.capabilities = listed;
            return out;
        }
        // The audit log of a call (limits): its header names the function and
        // the length and SHA-256 of the arguments, never the arguments, and
        // its `end` the result's, never the result: either may hold secrets.
        let mut recorder = match &run.audit {
            Some(audit) => {
                match audit::Recorder::start(path, audit, &run, &files, Some((function, numbers))) {
                    Ok(recorder) => Some(recorder),
                    Err(diagnostic) => {
                        let mut out = report(CallStatus::CannotBeRead, vec![*diagnostic]);
                        out.capabilities = listed;
                        return out;
                    }
                }
            }
            None => None,
        };
        // The call gets no more than what the entry was found to use (v0.94),
        // so what is said of an entry would hold also if that were wrong. The
        // log says what was granted, as before.
        if let Some(reach) = &reach {
            run = reach.narrow(run);
        }
        let exec = match run.enter_sandbox(path) {
            Ok(()) => interpreter::execute_entry(
                path,
                source,
                &program,
                &types,
                &checks,
                &json,
                &run,
                recorder.as_mut(),
            ),
            Err(diagnostic) => interpreter::ExecOutput::stopped(*diagnostic),
        };
        let mut out = report(CallStatus::Returned, Vec::new());
        out.stdout = exec.stdout;
        out.capabilities = listed;
        out.approval = exec.approval.map(|approval| *approval);
        // What the stop means for the caller comes first: the log ends with
        // the id the report has (a refused argument is `SFR-E0122` in both).
        let classify = |diag| entry::classify(path, source, &func, &driver, diag);
        let mut stop = exec.diagnostics.into_iter().next().map(classify);
        let returned = if stop.is_none() {
            Some(exec.result.unwrap_or_else(|| "null".to_string()))
        } else {
            None
        };
        if let Some(recorder) = recorder {
            let id = stop.as_ref().map(|(_, d)| d.id.clone());
            let log = recorder.finish(
                path,
                id.as_deref(),
                exec.steps,
                exec.steps_over,
                exec.memory_peak,
                returned.as_deref(),
            );
            out.audit = log.records;
            out.audit_seal = log.seal;
            if let (Some(diagnostic), None) = (log.failed, &stop) {
                // The log could not take the call's last records: under
                // `--strict` the call does not count as returned.
                stop = Some(classify(*diagnostic));
            }
        }
        let Some((status, diag)) = stop else {
            let result = returned.unwrap_or_else(|| "null".to_string());
            if returns_result && result.starts_with("{\"Err\":") {
                out.status = CallStatus::ReturnedErr;
            }
            out.ok = true;
            out.result = Some(result);
            return out;
        };
        out.status = status;
        out.diagnostics = vec![map.fix(diag)];
        out
    }
}

/// The `@entry` functions of the file at `path` (v0.78), with the
/// types and the JSON Schema of their parameters and results and their
/// contracts, for `sarfar call --list` and the `sarfar_entries` tool.
/// Only when the program checks; else its diagnostics.
pub fn entries_source_with(path: &str, source: &str, options: &RunOptions) -> entry::EntriesReport {
    on_compiler_stack(|| {
        let strict = options.strict.then_some(options);
        let compiled = with_call_limit(options, || {
            compile_as(
                path,
                source,
                Mode::Tests,
                &options.imports,
                &|_| None,
                strict,
            )
        });
        match compiled.result {
            Ok(_) => entry::EntriesReport {
                ok: true,
                entries: entries_of(&compiled, path),
                diagnostics: Vec::new(),
            },
            Err(diagnostics) => entry::EntriesReport {
                ok: false,
                entries: Vec::new(),
                diagnostics,
            },
        }
    })
}

/// What each entry of the main file can set off (v0.94). `program` is what
/// the type checker was given.
fn reaches_of(
    program: &Program,
    typed: &TypeCheck,
    declared: &capabilities::Declared,
    files: &[String],
) -> std::collections::HashMap<String, reach::Reach> {
    let own = |e: &&entry::EntrySig| sources::in_main_file(e.name_span.start.line);
    let mut entries = typed.entries.iter().filter(own).peekable();
    if entries.peek().is_none() {
        return Default::default();
    }
    let paths = reach::Paths::new(program, &typed.lowered, declared);
    entries
        .map(|e| {
            let shapes = |c: &json::Codec| {
                let holds = |s: &json::Shape| matches!(s, json::Shape::Struct(_));
                c.shapes.iter().any(holds)
            };
            let decodes = e.params.iter().any(|p| shapes(&p.codec));
            (e.name.clone(), paths.reach(&e.name, decodes, files))
        })
        .collect()
}

/// The entries of the file at `path` itself, in a program that checked,
/// with types as the file writes them (v0.78): a name an import list
/// brings in, `Q` for `(P as Q)`, not `lib.P`.
fn entries_of(compiled: &Compilation, path: &str) -> Vec<entry::EntryInfo> {
    compiled
        .entries
        .iter()
        .filter(|e| sources::in_main_file(e.name_span.start.line))
        .map(|e| {
            let named = |text: &str| compiled.map.namespaces().listed_names(0, text);
            let reach = compiled.reaches.get(&e.name).cloned().unwrap_or_default();
            let doc = compiled.map.docs().of(e.name_span);
            let mut info = entry::EntryInfo::of(e, path, reach.outside(), doc, &compiled.type_docs);
            info.signature = named(&info.signature);
            for param in &mut info.parameters {
                param.ty = named(&param.ty);
            }
            if let Some(result) = &mut info.result {
                result.ty = named(&result.ty);
            }
            info
        })
        .collect()
}

/// A program that may be served: it checks, it has an entry, and the
/// grants cover what it declares ([`load_service`]).
#[derive(Debug, Clone)]
pub struct Service {
    pub entries: Vec<entry::EntryInfo>,
    /// The program as it was checked. Every call is made of it
    /// ([`call_when_asked`]), never of its files again.
    pub snapshot: sources::Snapshot,
}

/// Load and check the program at `path` once, for `sarfar serve`: like
/// [`entries_source_with`], and refused too when it has no entry
/// (`SFR-E0121`) or declares what `options` do not grant (`SFR-E0076`),
/// so that what every call would be refused for is said before the first.
pub fn load_service(
    path: &str,
    source: &str,
    options: &RunOptions,
) -> Result<Service, Vec<Diagnostic>> {
    on_compiler_stack(|| {
        let strict_options = options.with_strict_defaults();
        let options = &strict_options;
        let strict = options.strict.then_some(options);
        let compiled = with_call_limit(options, || {
            compile_as(
                path,
                source,
                Mode::Tests,
                &options.imports,
                &|_| None,
                strict,
            )
        });
        let entries = entries_of(&compiled, path);
        compiled.result?;
        if entries.is_empty() {
            return Err(vec![Diagnostic::new(
                path,
                source,
                diagnostics::ErrorId::NotAnEntry,
                Span::point(1, 1),
                "this file has no entry, so there is nothing to serve".to_string(),
                Some("Write `@entry` on the line before each top-level function that a client may call (docs/calling.md).".to_string()),
            )]);
        }
        capabilities::grant(path, source, &compiled.declared, options, false)?;
        Ok(Service {
            entries,
            snapshot: compiled.map.snapshot(),
        })
    })
}

/// What a client asks of a service: one call ([`call_when_asked`]).
#[derive(Debug, Clone)]
pub struct Asked {
    pub function: String,
    /// The JSON text of the arguments.
    pub arguments: String,
    /// Where this call's audit log goes.
    pub audit: Option<AuditOptions>,
    /// The name of this call ([`RunOptions::call_name`]).
    pub name: Option<CallName>,
}

/// Make one call of the program in `snapshot` ([`load_service`]), whose
/// request may come later: with `likely`, the program is made ready for a
/// call of that entry first, then `ask` waits for the request. A request
/// for another entry is answered in the same way, only later, since the
/// program is then made ready again. The report is the one
/// [`call_source_with`] gives for the same files. `None` when `ask` has no
/// request.
pub fn call_when_asked(
    snapshot: std::sync::Arc<sources::Snapshot>,
    likely: Option<&str>,
    options: &RunOptions,
    numbers: bool,
    ask: impl FnOnce() -> Option<Asked> + Send,
) -> Option<entry::CallReport> {
    on_compiler_stack(|| {
        let mut options = options.clone();
        options.imports = Imports::Snapshot(snapshot.clone());
        let (path, source) = snapshot.main();
        let prepare = |function: &str, size: u64, options: &RunOptions| {
            with_call_limit(options, || {
                prepare_call(path, source, function, size, options, numbers)
            })
        };
        let ready = likely.map(|function| (function, prepare(function, 0, &options)));
        let asked = ask()?;
        options.audit = asked.audit;
        options.call_name = asked.name;
        let size = asked.arguments.len() as u64;
        let ready = match ready {
            // What did not get ready is tried again: a granted directory that
            // was missing then may be back.
            Some((function, Ok(ready)))
                if function == asked.function && size <= MAX_ARGUMENT_BYTES as u64 =>
            {
                Ok(ready)
            }
            _ => prepare(&asked.function, size, &options),
        };
        Some(match ready {
            Ok(ready) => ready.call(path, source, &asked.arguments, &options),
            Err(report) => *report,
        })
    })
}

/// Check `source` like [`check_source`], without requiring `main`, then run
/// each of its `test` blocks on its own (v0.24). Nothing runs when a check
/// fails; the report then carries the static diagnostics.
pub fn test_source(path: &str, source: &str) -> TestReport {
    test_source_opts(path, source, &TestOptions::default())
}

/// Like [`test_source`], with file permissions from `options` and only the
/// tests whose name contains `filter`. Test output is always collected per
/// test, never streamed. `options.max_steps` limits each test on its own,
/// and `options.imports` says where imports come from (v0.44).
pub fn test_source_with(
    path: &str,
    source: &str,
    options: &RunOptions,
    filter: Option<&str>,
) -> TestReport {
    let options = TestOptions {
        run: options.clone(),
        filter: filter.map(str::to_string),
        ..TestOptions::default()
    };
    test_source_opts(path, source, &options)
}

/// [`test_source`] with every choice of [`TestOptions`] (v0.40): which
/// tests run, and how many steps each may take. The step limit is
/// `options.max_steps`, else `options.run.max_steps`, else
/// [`DEFAULT_TEST_STEPS`].
pub fn test_source_opts(path: &str, source: &str, options: &TestOptions) -> TestReport {
    on_compiler_stack(|| with_call_limit(&options.run, || test_source_here(path, source, options)))
}

fn test_source_here(path: &str, source: &str, options: &TestOptions) -> TestReport {
    let strict_run;
    let run_options = if options.run.strict {
        // Under `--strict` (v0.79) a test keeps the test step limit and
        // takes the strict memory and output limits.
        strict_run = RunOptions {
            max_steps: options.run.max_steps,
            ..options.run.with_strict_defaults()
        };
        &strict_run
    } else {
        &options.run
    };
    let strict = run_options.strict.then_some(run_options);
    let compiled = compile_as(
        path,
        source,
        Mode::Tests,
        &options.run.imports,
        &|_| None,
        strict,
    );
    let map = compiled.map;
    let (program, types, checks, json) = match compiled.result {
        Ok(compiled) => compiled,
        Err(diagnostics) => return TestReport::not_run(diagnostics),
    };
    // The declarations of the file are compared with the grant before any
    // test runs (v0.52), as for `run`.
    let granted = match capabilities::grant(path, source, &compiled.declared, run_options, true) {
        Ok(narrowed) => narrowed,
        // It checked, and did not start (v0.54).
        Err(diagnostics) => return TestReport::not_started(diagnostics),
    };
    let mut run = RunOptions {
        stream: false,
        // A test never writes an audit log.
        audit: None,
        max_steps: Some(
            options
                .max_steps
                .or(options.run.max_steps)
                .unwrap_or(DEFAULT_TEST_STEPS),
        ),
        ..granted
    };
    if let Err(diagnostic) = run
        .before_sandbox(path)
        .and_then(|()| run.enter_sandbox(path))
    {
        return TestReport::not_started(vec![*diagnostic]);
    }
    let select = |name: &str| options.selects(name);
    let (runs, filtered_out, skipped) = execute_tests(
        path, source, &program, &types, &checks, &json, &run, &select,
    );
    let tests = runs
        .into_iter()
        .map(|run| TestOutcome {
            ok: run.output.diagnostics.is_empty(),
            name: run.name,
            stdout: run.output.stdout,
            stdout_cut: run.output.stdout_cut,
            diagnostics: map.fix_all(run.output.diagnostics),
        })
        .collect();
    TestReport::from_outcomes(tests, filtered_out, skipped)
}

/// The names of the tests [`test_source_opts`] would run, in the order it
/// would run them, without checking or running anything (v0.40). Only the
/// program and its imports have to parse.
pub fn list_tests(
    path: &str,
    source: &str,
    options: &TestOptions,
) -> Result<Vec<String>, Vec<Diagnostic>> {
    on_compiler_stack(|| {
        let (loaded, _) = sources::load(path, source);
        let program = loaded?;
        Ok(program
            .items
            .iter()
            .filter_map(|item| match item {
                ast::Item::Test(test) if options.selects(&test.name) == Some(true) => {
                    Some(test.name.clone())
                }
                _ => None,
            })
            .collect())
    })
}

/// Whether the file itself declares a `test` block (v0.40), which is what
/// makes `sarfar test <dir>` include it. A file that does not parse counts
/// when one of its lines starts with `test "`.
pub fn declares_tests(path: &str, source: &str) -> bool {
    on_compiler_stack(|| {
        let lexed = lex(path, source);
        if lexed.diagnostics.is_empty() {
            let parsed = parse(path, source, lexed.tokens);
            if parsed.diagnostics.is_empty() {
                return parsed
                    .program
                    .items
                    .iter()
                    .any(|item| matches!(item, ast::Item::Test(_)));
            }
        }
        lines::lines(source).any(|line| line.starts_with("test \""))
    })
}

/// `sarfar test <dir>` (v0.40): run [`test_source_opts`] on every file
/// [`test_files`] finds under `dir`, sorted by path. A file or directory
/// that cannot be read is reported with `SFR-E0024`, and the other files
/// still run.
pub fn test_directory(dir: &std::path::Path, options: &TestOptions) -> SuiteReport {
    run_test_files(test_files(dir), options)
}

fn run_test_files(found: Vec<TestFile>, options: &TestOptions) -> SuiteReport {
    let files = found
        .into_iter()
        .map(|found| {
            let report = match &found.source {
                Ok(source) => test_source_opts(&found.file, source, options),
                Err(err) => TestReport::unreadable(vec![io_diagnostic(&found.file, err)]),
            };
            FileTests {
                file: found.file,
                report,
            }
        })
        .collect();
    SuiteReport::from_files(files)
}

/// What [`test_directory`] runs, sorted by path, each file read once
/// (v0.40): every regular `.sfr` file under `dir`, or link to one, that
/// [`declares_tests`]. Hidden files and directories (names starting with
/// `.`) are left out, and links to directories are not followed. A file or
/// directory that cannot be read is in the list with the reason, and so is
/// a test file whose path is not UTF-8, since its imports could not be
/// found by name.
pub fn test_files(dir: &std::path::Path) -> Vec<TestFile> {
    let mut found = Vec::new();
    collect_sfr_files(dir, &mut found, false);
    found.sort_by(|a, b| a.0.cmp(&b.0));
    read_test_files(found)
}

/// [`test_files`] for the package whose root is `dir` (v0.59): the files
/// of [`package::package_files`], so not those of a package inside it.
/// When `dir` is `.`, the paths are given without `./`, as the files of
/// the package you are in.
pub fn package_test_files(dir: &std::path::Path) -> Vec<TestFile> {
    let found = package::package_files(dir)
        .into_iter()
        .map(|(path, problem)| (strip_dot(dir, path), problem))
        .collect();
    read_test_files(found)
}

/// `path` without the leading `./` that walking `.` gives it.
pub(crate) fn strip_dot(dir: &std::path::Path, path: std::path::PathBuf) -> std::path::PathBuf {
    if dir == std::path::Path::new(".") {
        if let Ok(rest) = path.strip_prefix(".") {
            return rest.to_path_buf();
        }
    }
    path
}

/// `sarfar test` in a package (v0.59): [`test_directory`] over
/// [`package_test_files`].
pub fn test_package(dir: &std::path::Path, options: &TestOptions) -> SuiteReport {
    run_test_files(package_test_files(dir), options)
}

fn read_test_files(found: Vec<(std::path::PathBuf, Option<String>)>) -> Vec<TestFile> {
    found
        .into_iter()
        .filter_map(|(path, problem)| {
            let file = path.display().to_string();
            let source = match problem {
                Some(problem) => Err(problem),
                None => match paths::read_text(&path) {
                    Ok(source) if !declares_tests(&file, &source) => return None,
                    Ok(_) if path.to_str().is_none() => {
                        Err("the path is not valid UTF-8; rename it to test it".to_string())
                    }
                    Ok(source) => Ok(source),
                    Err(err) => Err(err.to_string()),
                },
            };
            Some(TestFile { file, source })
        })
        .collect()
}

/// Every regular `.sfr` file under `dir` (or link to one), and every
/// directory or entry that could not be read, with the reason. With
/// `skip_packages` (v0.59), a directory under `dir` that holds a
/// `sarfar.toml` is another package, and is passed over. Also how the
/// language server's workspace symbols (v0.57) find files.
pub(crate) fn collect_sfr_files(
    dir: &std::path::Path,
    out: &mut Vec<(std::path::PathBuf, Option<String>)>,
    skip_packages: bool,
) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            out.push((dir.to_path_buf(), Some(err.to_string())));
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                out.push((dir.to_path_buf(), Some(err.to_string())));
                break;
            }
        };
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        let sfr = path.extension().is_some_and(|ext| ext == "sfr");
        let kind = match entry.file_type() {
            Ok(kind) => kind,
            Err(err) => {
                if sfr {
                    out.push((path, Some(err.to_string())));
                }
                continue;
            }
        };
        if kind.is_dir() {
            if !(skip_packages && path.join(package::MANIFEST).is_file()) {
                collect_sfr_files(&path, out, skip_packages);
            }
        } else if sfr
            // Only regular files: reading a named pipe or a device could
            // wait forever. A link counts when it leads to a regular file;
            // one to a directory is not followed, so the walk cannot loop.
            && (kind.is_file() || (kind.is_symlink() && path.is_file()))
        {
            out.push((path, None));
        }
    }
}

/// Parse `source` and pretty-print it.
///
/// Comments are kept. Runs of blank lines collapse to one blank line. A lex or
/// parse error is returned as a report and nothing is printed. Type errors do
/// not block formatting.
pub fn format_source(path: &str, source: &str) -> Result<String, Report> {
    on_compiler_stack(|| format_source_here(path, source))
}

fn format_source_here(path: &str, source: &str) -> Result<String, Report> {
    // The source limit holds for the formatter too (limits).
    if source.len() as u64 > sources::DEFAULT_SOURCE {
        let d = sources::too_much_source(
            path,
            "",
            Span::point(1, 1),
            source.len() as u64,
            sources::DEFAULT_SOURCE,
        );
        return Err(Report::failure("", vec![d]));
    }
    let lexed = lex(path, source);
    if !lexed.diagnostics.is_empty() {
        return Err(Report::failure("", lexed.diagnostics));
    }
    let parsed = parse(path, source, lexed.tokens);
    if !parsed.diagnostics.is_empty() {
        return Err(Report::failure("", parsed.diagnostics));
    }
    pretty::format_program_capped(&parsed.program, source, &lexed.comments).ok_or_else(|| {
        let d = Diagnostic::new(
            path,
            source,
            diagnostics::ErrorId::TooDeep,
            Span::point(1, 1),
            format!(
                "formatted, this file would be more than {} bytes, four times its {} bytes and 16 MiB besides: its blocks are nested too deep for their indentation",
                pretty::max_formatted(source),
                source.len()
            ),
            Some("Nest fewer blocks: move the inner ones into functions.".to_string()),
        );
        Report::failure("", vec![d])
    })
}

/// Lex, parse, and run the type pass.
///
/// Lex or parse errors are `Err` and carry no expression types. A program that
/// only fails type checking is `Ok` with diagnostics and one type per expression.
pub fn analyze_source(path: &str, source: &str) -> Result<Analysis, Vec<Diagnostic>> {
    on_compiler_stack(|| analyze_source_here(path, source))
}

fn analyze_source_here(path: &str, source: &str) -> Result<Analysis, Vec<Diagnostic>> {
    let (loaded, map) = sources::load(path, source);
    let program = prelude::with_prelude(loaded?);
    let typed = typecheck(path, source, &program);
    let mut diagnostics = map.name_diagnostics().to_vec();
    diagnostics.extend(map.fix_all(typed.diagnostics));
    Ok(Analysis {
        diagnostics,
        expr_types: typed.expr_types,
    })
}

/// The type of the innermost expression at `line` and `column` (1-based,
/// columns in Unicode scalars) in the file at `path`, with that expression's
/// span. For editors (v0.21). `None` when there is no typed expression there
/// or the file does not parse.
///
/// Innermost: of the expressions whose span holds the position, the one
/// that spans the fewest lines (v0.21), then the one that starts last, then
/// the one that ends first (v0.47), so a closure that spans several lines
/// wins over the call it is passed to, which spans as many.
pub fn type_at(path: &str, source: &str, line: u32, column: u32) -> Option<(Span, String)> {
    type_at_open(path, source, line, column, &[])
}

/// [`type_at`] with the files the editor has open, as for
/// [`check_source_open`] (v0.47).
pub fn type_at_open(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
    open: &[(String, String)],
) -> Option<(Span, String)> {
    type_at_with(path, source, line, column, open, &Imports::FileDir)
}

/// [`type_at_open`] with imports read as `imports` says (v0.57), for the
/// `sarfar_type_at` tool of `sarfar mcp`.
pub fn type_at_with(
    path: &str,
    source: &str,
    line: u32,
    column: u32,
    open: &[(String, String)],
    imports: &Imports,
) -> Option<(Span, String)> {
    on_compiler_stack(|| {
        let buffers = sources::Buffers::new(open);
        let (loaded, map) = sources::load_with(path, source, imports, &|p| buffers.text(p));
        let program = prelude::with_prelude(loaded.ok()?);
        let typed = typecheck(path, source, &program);
        let at = (line, column);
        // A type an import list brings in, as the file names it (v0.64).
        let named = |ty: &Type| map.namespaces().listed_names(0, &ty.to_string());
        typed
            .types_by_span
            .iter()
            .filter(|(span, ty)| {
                **ty != Type::Error
                    && (span.start.line, span.start.column) <= at
                    && at < (span.end.line, span.end.column)
            })
            .min_by_key(|(span, _)| {
                (
                    span.end.line - span.start.line,
                    std::cmp::Reverse((span.start.line, span.start.column)),
                    (span.end.line, span.end.column),
                )
            })
            .map(|(span, ty)| (*span, named(ty)))
    })
}

/// Result of [`analyze_source`] after a successful parse.
pub struct Analysis {
    pub diagnostics: Vec<Diagnostic>,
    pub expr_types: Vec<Type>,
}

type Compiled = Result<
    (
        Program,
        std::collections::HashMap<Span, Type>,
        currency::CurrencyChecks,
        json::Codecs,
    ),
    Vec<Diagnostic>,
>;

/// Whether the file you check declares an `@entry` function (this
/// version), which makes it a library: it needs no `main`.
fn declares_entries(program: &Program) -> bool {
    program.items.iter().any(|item| {
        matches!(item, ast::Item::Function(f)
            if f.entry.is_some() && sources::in_main_file(f.span.start.line))
    })
}

/// What a program is compiled for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// `check`: `main` is required, unless the file declares tests (v0.47)
    /// or has a `pub` item, which makes it a library (v0.64).
    Check,
    /// An editor's check (v0.54): as `Check`, and a file that declares
    /// items is a library, which needs no `main`.
    Editor,
    /// `run`: `main` is required. The fix for a test file names how to
    /// test it through this interface.
    Run(Interface),
    /// `sarfar test` (v0.24): `main` is optional and never runs.
    Tests,
    /// A file of a package that `sarfar check` checks whole (v0.59): `main`
    /// is optional, since a file without one is a library.
    Library,
    /// `sarfar db check` (v0.91): as `Library`, and the statements of the
    /// program are collected.
    Statements,
}

/// What [`compile_as`] produces.
struct Compilation {
    result: Compiled,
    /// Points diagnostics at the file they belong to.
    map: sources::SourceMap,
    /// The program's `@allow` declarations (v0.52), known once it loaded.
    declared: capabilities::Declared,
    /// Its `@entry` functions (v0.78), when it checked.
    entries: Vec<entry::EntrySig>,
    /// What each of the entries of the main file can set off (v0.94), by its
    /// name, and what the program's types say of themselves.
    reaches: std::collections::HashMap<String, reach::Reach>,
    type_docs: docs::TypeDocs,
    /// The review of a strict check (limits), for a program that checked.
    review: Option<review::Review>,
    /// The statements it sends to databases (v0.91), for
    /// [`Mode::Statements`] and a program that checked.
    statements: Vec<db::check::Call>,
}

thread_local! {
    /// The source limit of the call being made without strict mode
    /// (limits): the options' `max_source`, else
    /// [`sources::DEFAULT_SOURCE`].
    static SOURCE_LIMIT_OF_CALL: std::cell::Cell<u64> = const { std::cell::Cell::new(sources::DEFAULT_SOURCE) };
}

/// Run `work` with the source limit `options` asks for (limits).
fn with_call_limit<R>(options: &RunOptions, work: impl FnOnce() -> R) -> R {
    let limit = options.max_source.unwrap_or(sources::DEFAULT_SOURCE);
    let before = SOURCE_LIMIT_OF_CALL.with(|cell| cell.replace(limit));
    let out = work();
    SOURCE_LIMIT_OF_CALL.with(|cell| cell.set(before));
    out
}

/// The source limit of a load (limits), tested before anything is lexed:
/// under strict mode 1 MiB unless `max_source` says otherwise, else
/// 16 MiB unless the options of the call say otherwise.
fn source_limit(strict: Option<&RunOptions>) -> u64 {
    match strict {
        Some(options) => options
            .with_strict_defaults()
            .max_source
            .unwrap_or(DEFAULT_STRICT_SOURCE),
        None => SOURCE_LIMIT_OF_CALL.with(std::cell::Cell::get),
    }
}

/// [`sources::load_with`] under the source limit of the call (limits), and
/// under strict mode with the package's dependencies as `sarfar.lock`
/// records them.
fn load_limited(
    path: &str,
    source: &str,
    imports: &Imports,
    open: &dyn Fn(&std::path::Path) -> Option<String>,
    strict: Option<&RunOptions>,
) -> (Result<Program, Vec<Diagnostic>>, sources::SourceMap) {
    let (loaded, map) = sources::with_source_limit(source_limit(strict), || {
        sources::load_with(path, source, imports, open)
    });
    // Under strict mode the dependencies of a package are the ones its
    // lock records, or nothing goes on: said alone, before what may be
    // wrong with code nobody locked. Asked here, where every strict check,
    // run, call, and test loads its program.
    if let (Some(_), Some(graph)) = (strict, map.package()) {
        let loaded_files: Vec<(&str, &str)> = map
            .files()
            .skip(1)
            .map(|(file, text, _)| (file, text))
            .collect();
        if let Some(problem) = package::lock_problem(graph, &loaded_files) {
            return (Err(vec![problem]), map);
        }
    }
    (loaded, map)
}

/// Load the program and its imports (v0.20), read as `imports` says (v0.44)
/// and from an editor's buffers when `open` has them (v0.47), then type-
/// and move-check it, and check its `@allow` declarations against its calls
/// (v0.52). Diagnostics point at the file they belong to; the map does the
/// same for run-time diagnostics later.
fn compile_as(
    path: &str,
    source: &str,
    mode: Mode,
    imports: &Imports,
    open: &dyn Fn(&std::path::Path) -> Option<String>,
    strict: Option<&RunOptions>,
) -> Compilation {
    let (loaded, map) = load_limited(path, source, imports, open, strict);
    compile_loaded(path, source, mode, loaded, map, Vec::new(), imports, strict)
}

/// [`compile_as`] for a program already loaded, with `extra`, the code
/// the compiler writes for a call of an entry (v0.78), after the
/// program's own items.
#[allow(clippy::too_many_arguments)]
fn compile_loaded(
    path: &str,
    source: &str,
    mode: Mode,
    loaded: Result<Program, Vec<Diagnostic>>,
    map: sources::SourceMap,
    extra: Vec<ast::Item>,
    imports: &Imports,
    strict: Option<&RunOptions>,
) -> Compilation {
    let done = |result: Compiled, map, declared| Compilation {
        result,
        map,
        declared,
        entries: Vec::new(),
        reaches: Default::default(),
        type_docs: Default::default(),
        review: None,
        statements: Vec::new(),
    };
    let program = match loaded {
        Ok(program) => program,
        Err(diagnostics) => return done(Err(diagnostics), map, Default::default()),
    };
    let mut declared = capabilities::Declared::collect(&program);
    declared.attach(&map);
    let loaded_program = strict.map(|_| program.clone());
    let mut program = prelude::with_prelude(program);
    program.items.extend(extra);
    let typed = match mode {
        // A file with a `pub` item, declared or re-exported, and no `main`
        // is a library (v0.64), which needs no `main`, as in a package.
        // So is a file with an `@entry` function (v0.78): a host
        // calls it, and nothing runs it as a program.
        Mode::Check if map.namespaces().has_pub_items(0) || declares_entries(&program) => {
            types::typecheck_tests(path, source, &program)
        }
        Mode::Check => types::typecheck(path, source, &program),
        Mode::Editor => types::typecheck_editor(path, source, &program),
        Mode::Run(interface) => types::typecheck_run(path, source, &program, interface),
        Mode::Tests | Mode::Library | Mode::Statements => {
            types::typecheck_tests(path, source, &program)
        }
    };
    // Problems with import aliases and `pub` (v0.53) are reported with the
    // type checker's, before them.
    if !typed.diagnostics.is_empty() || !map.name_diagnostics().is_empty() {
        let mut diagnostics = map.name_diagnostics().to_vec();
        diagnostics.extend(map.fix_all(typed.diagnostics));
        diagnostics.truncate(diagnostics::MAX_DIAGNOSTICS);
        return done(Err(diagnostics), map, declared);
    }
    // The move checker reads the program with method calls rewritten (v0.14)
    // and trait methods as functions without bodies; the interpreter runs the
    // lowered one, where calls through a bound name the implementing type (v0.23).
    let moves = check_moves(path, source, &typed.program, &typed.types_by_span);
    // The fix of a use after a move may be a parameter declared as a
    // borrow, which is tried before it is named (v0.81).
    let mut moves = lend_fix::write_fixes(&program, moves, &|edited| {
        let typed = types::typecheck_tests(path, source, edited);
        typed
            .diagnostics
            .is_empty()
            .then(|| check_moves(path, source, &typed.program, &typed.types_by_span))
    });
    // A contract clause that does input or output (v0.74) is reported with
    // the moves and `&mut` loans a clause may not make, each where it
    // stands in the source among them.
    for effect in contracts::check_effects(path, source, &typed.program) {
        let key = |d: &Diagnostic| (d.span.start.line, d.span.start.column);
        let at = moves
            .iter()
            .position(|d| key(d) > key(&effect))
            .unwrap_or(moves.len());
        moves.insert(at, effect);
    }
    // A constant that an invariant, checked while the constant is built,
    // reads again (v0.74).
    moves.extend(contracts::check_constants(path, source, &typed.program));
    moves.truncate(diagnostics::MAX_DIAGNOSTICS);
    if !moves.is_empty() {
        let diagnostics = map.fix_all(moves);
        return done(Err(diagnostics), map, declared);
    }
    // The capability check reads the rewritten program too: every body is
    // there once, and every call of a built-in is a plain call by name.
    let undeclared = capabilities::check(path, source, &declared, &typed.program, strict.is_some());
    if !undeclared.is_empty() {
        let diagnostics = map.fix_all(undeclared);
        return done(Err(diagnostics), map, declared);
    }
    let files: Vec<String> = map.files().map(|(file, _, _)| file.to_string()).collect();
    let files = audit::review_paths(path, &files, imports);
    let reaches = reaches_of(&program, &typed, &declared, &files);
    let type_docs = map.docs().types(&program);
    let review = match (strict, loaded_program) {
        (Some(options), Some(loaded)) => {
            let listed = declared.listed(path, imports);
            Some(review::review(
                &loaded,
                &typed.program,
                &typed.types_by_span,
                &files,
                listed,
                &review::Told {
                    reaches: &reaches,
                    docs: map.docs(),
                    types: &type_docs,
                    entries: &typed.entries,
                },
                options,
            ))
        }
        _ => None,
    };
    let statements = match mode {
        Mode::Statements => review::sql_calls(&typed.program, &typed.types_by_span, &typed.json),
        _ => Vec::new(),
    };
    Compilation {
        result: Ok((
            typed.lowered,
            typed.types_by_span,
            typed.currency_checks,
            typed.json,
        )),
        map,
        declared,
        entries: typed.entries,
        reaches,
        type_docs,
        review,
        statements,
    }
}
