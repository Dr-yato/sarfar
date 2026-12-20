//! What a running program may reach outside itself (v0.18): its arguments,
//! its standard input, where its output goes, and which files it may read or
//! write. File access is denied unless the caller grants it, the way
//! `sarfar run --allow-read` does, and so is reading the environment
//! (v0.67, `--allow-env`). Also how long it may run (v0.40), and where the
//! compiler may read its imports from (v0.44).

use std::path::PathBuf;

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
