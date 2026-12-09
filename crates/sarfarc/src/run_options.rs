//! What a running program may reach outside itself (v0.18): its arguments,
//! its standard input, where its output goes, and which files it may read or
//! write. File access is denied unless the caller grants it, the way
//! `sarfar run --allow-read` does.

use std::path::PathBuf;

/// Options for [`crate::run_source_with`]. The default grants nothing: no
/// arguments, empty standard input, output collected in the report, and no
/// file access.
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
    /// Interpreter steps the program may take (v0.40). Past them, the next
    /// loop turn or call stops it with `SFR-E0064`. `None`: no limit, as
    /// for `sarfar run`. `sarfar test` gives each test
    /// [`crate::DEFAULT_TEST_STEPS`] unless told otherwise.
    pub max_steps: Option<u64>,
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
