//! What a running program may reach outside itself (v0.18): its arguments,
//! its standard input, where its output goes, and which files it may read or
//! write. File access is denied unless the caller grants it, the way
//! `sarfar run --allow-read` does, and so is reading the environment
//! (v0.67, `--allow-env`). Also how long it may run (v0.40), where the
//! compiler may read its imports from (v0.44), and, since v0.79, how much
//! memory and output it may use, strict mode, and its audit log.

use std::path::PathBuf;

use crate::diagnostics::{Diagnostic, ErrorId};
use crate::span::Span;

/// Options for [`crate::run_source_with`]. The default grants nothing: no
/// arguments, empty standard input, output collected in the report, no
/// file access, and no environment variables. It sets no step limit, and imports come from the directory
/// of the file being run, as for `sarfar run`.
#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    /// What `args()` returns.
    pub args: Vec<String>,
    /// Where `read_line()` reads from.
    pub stdin: Input,
    /// Write `echo` and `print` output to the process's stdout as it happens
    /// instead of collecting it in [`crate::Report::stdout`].
    pub stream: bool,
    /// Files `read_file` may open.
    pub read: Access,
    /// Files `write_file` may create or replace.
    pub write: Access,
    /// Environment variables `env` may read (v0.67). Without a grant, a
    /// call of `env` stops the program with `SFR-E0094`, so the process's
    /// environment, under `sarfar mcp` the server's, never reaches it.
    pub env: EnvAccess,
    /// The databases the program may use (v0.86), each by its name. Without
    /// a grant the program does not start, since it always declares them.
    pub databases: crate::db::Databases,
    /// Where a person's approvals are found (v0.87). Without a store no run
    /// goes past a call of `require_approval`.
    pub approvals: crate::approvals::Approvals,
    /// Interpreter steps the program may take (v0.40). Past them, the next
    /// loop turn or call stops it with `SFR-E0064`. `None`: no limit, as
    /// for `sarfar run`. `sarfar test` gives each test
    /// [`crate::DEFAULT_TEST_STEPS`] unless told otherwise, and `sarfar mcp`
    /// gives a run or each test [`DEFAULT_MCP_STEPS`] (v0.44).
    pub max_steps: Option<u64>,
    /// Where `import`s are read from (v0.44). Also used by
    /// [`crate::check_source_with`].
    pub imports: Imports,
    /// The interface the program is run through (v0.47), whose words a
    /// message uses for what to do next: the CLI's flags and commands, or
    /// the arguments and tools of `sarfar mcp`. Only wording depends on it,
    /// never what is allowed.
    pub interface: Interface,
    /// The `@allow` declarations of the file being run (v0.52), once the
    /// run has narrowed `read`, `write`, and `env` to them. Only the wording of a
    /// refusal uses it: a path outside the declared directories is refused
    /// because of the declaration, not for want of a flag. Callers leave it
    /// empty; [`crate::run_source_with`] and the test runner fill it in.
    pub declared: Vec<crate::ast::AllowDecl>,
    /// The directory a relative path in `read_file` or `write_file` starts
    /// from (v0.54). `None` is the process's working directory, as for
    /// `sarfar run`. `sarfar mcp` sets it to the call's `root`, which its
    /// relative grants and the program's declared directories start from
    /// too. Only where a path starts changes: the grant is still checked on
    /// the path after `..` and links are resolved.
    pub files_dir: Option<PathBuf>,
    /// The JSON text of the arguments of a call of an `@entry` function
    /// (v0.78). Only the code the compiler writes for the call
    /// reads it, as a value while the call runs: it never becomes source
    /// text. `None` outside a call.
    pub entry_arguments: Option<String>,
    /// Of a call: the environment variables that its entry was found to read
    /// (v0.94), among those that `env` grants. `None`: any of them. Apart
    /// from `env`, so that a refusal names what the person granted.
    pub entry_env: Option<EnvAccess>,
    /// The memory budget, in bytes, of the program's values (v0.79): past
    /// it the program stops with `SFR-E0109`. Counted by the interpreter
    /// in a fixed model (`docs/security.md`), not read from the operating
    /// system, so a program stops at the same point on every machine.
    /// `None`: no budget.
    pub max_memory: Option<u64>,
    /// The bytes `echo`, `print`, and `write_file` may produce together
    /// (v0.79): a write that would pass it stops the program with
    /// `SFR-E0110`, and nothing of that write is made. `None`: no cap.
    pub max_output: Option<u64>,
    /// Strict mode (v0.79): every use of a capability needs an `@allow`
    /// declaration in its own file, `args` and `read_line` included, and a
    /// run without a step, memory, or output limit gets the defaults
    /// ([`RunOptions::with_strict_defaults`]).
    pub strict: bool,
    /// Under `strict` (v0.79, second review): the most bytes of source,
    /// the file and everything it imports, the run or check takes. A larger
    /// program is `SFR-E0046` before it is checked further, since the time
    /// of a step and of the check grow with the source. `None` under
    /// `strict` is [`DEFAULT_STRICT_SOURCE`].
    pub max_source: Option<u64>,
    /// Write an audit log of the run (v0.79). `None`: none.
    pub audit: Option<AuditOptions>,
    /// The host's key for the log's hash chain ([`crate::chain`]). `None`:
    /// the chain has no key. Never the program's to see.
    pub audit_key: Option<crate::chain::AuditKey>,
    /// The hard limits of the worker process the run is done in, for the
    /// log's header: whoever starts the worker sets them.
    pub audit_hard: Option<crate::audit::AuditHardLimits>,
    /// What a server calls this call of an entry, for the header of the
    /// call's audit log. `None`: the header does not say, and the same call
    /// gives the same log, as for `sarfar call`.
    pub call_name: Option<CallName>,
    /// What the operating system is asked to refuse the program once it is
    /// checked (v0.88, `docs/security.md`, "The sandbox"). `None`: nothing.
    pub sandbox: Option<Sandbox>,
}

/// The sandbox of a run (v0.88). This crate knows when it goes up, after
/// the program was read and checked and before any of it runs; what it is
/// made of is the caller's, since the calls of the operating system are.
#[derive(Debug, Clone, Copy)]
pub struct Sandbox {
    /// A run that cannot have all of it does not start (`SFR-E0132`), and
    /// the header of its audit log says that it was required.
    pub required: bool,
    /// Around the whole process, which can then only finish; else around
    /// the thread the program runs on, for a process that has another
    /// program to load afterwards.
    pub whole: bool,
    /// What this system lacks for a sandbox around a run with these
    /// options, each in words that finish "this system lacks ...". Changes
    /// nothing.
    pub missing: fn(&RunOptions) -> Vec<String>,
    /// Put the sandbox up, for good, and say what could not be.
    pub raise: fn(&RunOptions) -> Vec<String>,
    /// How a program inside reaches a database on a Unix socket. `None`: as
    /// one outside does, with a thread that waits.
    #[cfg(unix)]
    pub connect: Option<crate::db::ConnectUnix>,
}

/// The name of one call among those of a server (`sarfar serve`). The
/// server has made sure that both parts are short and printable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallName {
    /// The server's own id of the call, which no other call has.
    pub id: String,
    /// The client's name for its request (`X-Request-Id`), if it gave one.
    pub request: Option<String>,
}

/// Where the audit log of a run goes, and how many event records it may
/// hold (v0.79).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditOptions {
    pub to: AuditTo,
    /// Event records past this are dropped and counted; the log then has
    /// a `truncated` record, and under strict mode the program stops with
    /// `SFR-E0111`.
    pub max_records: u64,
    /// The same for the bytes of the event records (v0.79), as the file
    /// holds them, and for a log kept for the report as it would be
    /// written: a log never grows past this however long the values a
    /// program puts in its records.
    pub max_bytes: u64,
}

/// Where audit records go (v0.79).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditTo {
    /// A JSON Lines file, created or emptied before the program starts,
    /// one record written as each happens. The program can never read or
    /// write it.
    File(PathBuf),
    /// [`crate::Report::audit`], for `sarfar mcp` and tests.
    Report,
}

/// The steps a strict run gets when it names none (v0.79).
pub const DEFAULT_STRICT_STEPS: u64 = 100_000_000;
/// The memory budget a strict run gets when it names none (v0.79): 256 MiB.
pub const DEFAULT_STRICT_MEMORY: u64 = 256 * 1024 * 1024;
/// The output cap a strict run gets when it names none (v0.79): 16 MiB.
pub const DEFAULT_STRICT_OUTPUT: u64 = 16 * 1024 * 1024;
/// The source a strict run or check takes when it names no limit (v0.79,
/// second review): 1 MiB, the program and its imports together. Checking
/// holds a few hundred bytes for each byte of source (measured: up to
/// about 400), so this keeps a strict check under about 400 MB.
pub const DEFAULT_STRICT_SOURCE: u64 = 1 << 20;
/// The memory budget of a `sarfar mcp` run or test that names none (v0.79).
pub const DEFAULT_MCP_MEMORY: u64 = 256 * 1024 * 1024;
/// The output cap of a `sarfar mcp` run or test that names none (v0.79).
pub const DEFAULT_MCP_OUTPUT: u64 = 16 * 1024 * 1024;
/// The event records an audit log holds when the caller names no cap
/// (v0.79).
pub const DEFAULT_AUDIT_RECORDS: u64 = 100_000;

/// The bytes of event records an audit log may hold when no cap is
/// named (v0.79): 64 MiB.
pub const DEFAULT_AUDIT_BYTES: u64 = 64 << 20;

impl RunOptions {
    /// Before the log of a run is opened: refuse one whose required sandbox
    /// this system does not have, and find the servers of the databases,
    /// which cannot be done from inside of it.
    pub(crate) fn before_sandbox(&mut self, path: &str) -> Result<(), Box<Diagnostic>> {
        let Some(sandbox) = self.sandbox else {
            return Ok(());
        };
        // A program that never asks a person needs nothing of the directory.
        if self.approvals.asked.is_none() {
            self.approvals.store = None;
        }
        if sandbox.required {
            sandbox_held(path, (sandbox.missing)(self))?;
        }
        self.databases.locate(
            #[cfg(unix)]
            sandbox.connect,
        );
        Ok(())
    }

    /// Put the sandbox up: the last thing before the program runs.
    pub(crate) fn enter_sandbox(&self, path: &str) -> Result<(), Box<Diagnostic>> {
        let Some(sandbox) = self.sandbox else {
            return Ok(());
        };
        let missing = (sandbox.raise)(self);
        if sandbox.required {
            sandbox_held(path, missing)?;
        }
        Ok(())
    }

    /// These options, with the default step, memory, and output limits
    /// filled in when `strict` is set and the limit is not (v0.79). A
    /// strict run is never unlimited. Without `strict`, unchanged.
    pub fn with_strict_defaults(&self) -> RunOptions {
        let mut options = self.clone();
        if options.strict {
            options.max_steps = options.max_steps.or(Some(DEFAULT_STRICT_STEPS));
            options.max_memory = options.max_memory.or(Some(DEFAULT_STRICT_MEMORY));
            options.max_output = options.max_output.or(Some(DEFAULT_STRICT_OUTPUT));
            options.max_source = options.max_source.or(Some(DEFAULT_STRICT_SOURCE));
        }
        options
    }
}

/// `SFR-E0132` when a sandbox that is required lacks something.
pub fn sandbox_held(path: &str, missing: Vec<String>) -> Result<(), Box<Diagnostic>> {
    if missing.is_empty() {
        return Ok(());
    }
    Err(Box::new(Diagnostic::new(
        path,
        "",
        ErrorId::Sandbox,
        Span::point(1, 1),
        format!(
            "the program did not start: `--sandbox=required` asks for all of the sandbox, and this system lacks {}",
            missing.join("; and ")
        ),
        Some("Run it on 64-bit Linux 6.12 or later (x86-64 or ARM64; an older one has all of it for some runs, docs/security.md, \"The sandbox\") with Landlock switched on, where the container, if there is one, allows Landlock and seccomp. `--sandbox=on` runs it with what this system has.".to_string()),
    )))
}

/// A size in bytes as `--max-memory` and `--max-output` take it (v0.79):
/// a whole number above zero, alone or followed by `K`, `M`, or `G`
/// (either case) for KiB, MiB, or GiB: `64M` is 67,108,864 bytes.
pub fn parse_bytes(text: &str) -> Result<u64, String> {
    let bad = || {
        format!("`{text}` is not a size: write a whole number of bytes above 0, or one followed by K, M, or G, such as `64M` or `1G`")
    };
    let (digits, unit) = match text.char_indices().last() {
        Some((i, c)) if c.is_ascii_alphabetic() => (&text[..i], c.to_ascii_uppercase()),
        _ => (text, 'B'),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    let scale: u64 = match unit {
        'B' => 1,
        'K' => 1 << 10,
        'M' => 1 << 20,
        'G' => 1 << 30,
        _ => return Err(bad()),
    };
    digits
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(scale))
        .filter(|n| *n > 0)
        .ok_or_else(bad)
}

/// Who runs a program (v0.47), for the advice in messages: a refused
/// `read_file` names `--allow-read` or the `allow_read` argument, and
/// running a test file names `sarfar test` or the `sarfar_test` tool.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Interface {
    /// The `sarfar` command line, and library callers. The default.
    #[default]
    Cli,
    /// The tools of `sarfar mcp`.
    Mcp,
}

/// The steps `sarfar mcp` gives a run, or each test, when the call sets no
/// `max_steps` (v0.44).
pub const DEFAULT_MCP_STEPS: u64 = 10_000_000;

/// Where the compiler may read a program's imports from (v0.44). Imports
/// are always confined to one directory, after resolving `..` and symbolic
/// links.
#[derive(Debug, Clone, Default)]
pub enum Imports {
    /// Relative to the importing file, inside the directory of the main
    /// file's path. The CLI and the language server use this.
    #[default]
    FileDir,
    /// The main file is not on disk, so its path is only a name to show:
    /// its imports are resolved against this directory, and every import
    /// must stay inside it. `sarfar mcp` with a `root`.
    Under(PathBuf),
    /// Every `import` is `SFR-E0051` and nothing is read. `sarfar mcp`
    /// without a `root`.
    Denied,
    /// From the texts of a program that loaded before, and never from a
    /// file. Where declared directories start and how files are named is as
    /// for [`Imports::FileDir`]. The calls of `sarfar serve`.
    Snapshot(std::sync::Arc<crate::sources::Snapshot>),
}

/// Standard input for a run.
#[derive(Debug, Clone)]
pub enum Input {
    /// Fixed text, split into lines. Tests use this.
    Text(String),
    /// The process's own standard input. The CLI uses this.
    Inherit,
}

impl Default for Input {
    fn default() -> Self {
        Input::Text(String::new())
    }
}

/// Which files a program may touch.
#[derive(Debug, Clone, Default)]
pub enum Access {
    /// None. The default.
    #[default]
    Denied,
    /// Any path the process itself can reach.
    Everywhere,
    /// Paths inside these directories, after resolving `..` and symbolic
    /// links, so neither can lead outside.
    Under(Vec<PathBuf>),
}

/// Which environment variables a program may read (v0.67).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum EnvAccess {
    /// None. The default.
    #[default]
    Denied,
    /// Every variable of the process: `--allow-env`.
    All,
    /// The variables of these names: `--allow-env=HOME,PATH`. Names are
    /// compared as the platform compares them ([`same_env_name`]).
    Names(Vec<String>),
}

impl EnvAccess {
    /// Whether `name` may be read.
    pub fn allows(&self, name: &str) -> bool {
        match self {
            EnvAccess::Denied => false,
            EnvAccess::All => true,
            EnvAccess::Names(names) => names
                .iter()
                .any(|granted| same_env_name(granted, name, cfg!(windows))),
        }
    }
}

/// Whether two names are one environment variable (v0.67): on Windows,
/// whose variables are looked up without regard to case, when they are
/// equal after upper-casing; elsewhere when they are equal. The platform is
/// an argument so that both rules are tested on every host.
pub fn same_env_name(a: &str, b: &str, windows: bool) -> bool {
    if windows {
        a == b || a.to_uppercase() == b.to_uppercase()
    } else {
        a == b
    }
}
