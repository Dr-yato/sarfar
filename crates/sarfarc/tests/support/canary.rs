//! The canary scan of secret values (v0.76), shared by the test crates of
//! `sarfarc` and `sarfar` (`#[path]`).
//!
//! Every program under `tests/data/secrets/` reads one secret, the value
//! of the environment variable [`VAR`], with `env_secret`, and does
//! something with it that the compiler accepts: shows it masked or
//! redacted, hands it to generic code or a `dyn` that would show it,
//! breaks a contract or an assertion about it, returns it in an `Err`.
//! The secret is never in a source file, so no snippet can carry it. A
//! test runs the corpus through one route (`run`, `test`, `check`, the
//! CLI, the MCP tools, the language server) with [`CANARY`] as the value,
//! and asserts with [`assert_absent`] that no byte of what comes back
//! holds it, unless the program calls `reveal` ([`Program::reveals`]),
//! for which [`assert_present`] proves that the scan would see it.

#![allow(dead_code)]

use std::path::{Path, PathBuf};

/// The environment variable the corpus reads its secret from.
pub const VAR: &str = "SARFAR_CANARY";

/// The secret: unique, 28 characters, so `mask(s, 4)` may show its last 4
/// (`RINT`) and nothing else of it.
pub const CANARY: &str = "CANARY-7f3a9c41-DO-NOT-PRINT";

/// The part of the canary that no `mask` of at most half of it shows.
const HEAD: &str = "CANARY-7f3a9c";

/// One program of the corpus.
pub struct Program {
    pub name: String,
    pub path: PathBuf,
    pub source: String,
    /// Whether it calls `reveal`, so that the canary may be in its output.
    pub reveals: bool,
    /// Whether it has `test` blocks and no `main`.
    pub tests: bool,
}

/// The directory of the corpus, from either test crate.
pub fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("sarfarc")
        .join("tests")
        .join("data")
        .join("secrets")
}

/// Every program of the corpus, by name.
pub fn corpus() -> Vec<Program> {
    let mut out: Vec<Program> = std::fs::read_dir(corpus_dir())
        .expect("the corpus directory")
        .map(|entry| entry.expect("a corpus entry").path())
        .filter(|path| path.extension().is_some_and(|e| e == "sfr"))
        .map(|path| {
            let source = std::fs::read_to_string(&path).expect("a corpus file");
            Program {
                name: path.file_name().unwrap().to_string_lossy().into_owned(),
                reveals: source.contains("reveal("),
                tests: source.contains("\ntest \"") && !source.contains("\nmain {"),
                source,
                path,
            }
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    assert!(out.len() >= 12, "the corpus is missing programs");
    assert!(
        out.iter().all(|p| !p.source.contains(HEAD)),
        "the canary is never written in a source file"
    );
    out
}

/// Panics when `output` holds the canary, or the part of it that no
/// `mask` shows.
pub fn assert_absent(output: &str, what: &str) {
    assert!(
        !output.contains(CANARY) && !output.contains(HEAD),
        "the secret leaked through {what}:\n{output}"
    );
}

/// Panics unless `output` holds the canary: the control for a program that
/// calls `reveal`, which shows that the scan sees a leak.
pub fn assert_present(output: &str, what: &str) {
    assert!(
        output.contains(CANARY),
        "{what} should show the revealed secret:\n{output}"
    );
}

/// The calls of the `@entry` functions of a corpus program (this
/// version), from its lines `// call: FUNCTION ARGUMENTS`, with
/// `$CANARY` in the arguments replaced by [`CANARY`]: the secret reaches
/// the program as an argument of a call, in a parameter declared
/// `secret[T]`, and must not come back in anything the call returns.
pub fn calls(program: &Program) -> Vec<(String, String)> {
    program
        .source
        .lines()
        .filter_map(|line| line.trim().strip_prefix("// call: "))
        .map(|rest| {
            let (function, arguments) = rest.split_once(' ').expect("// call: FUNCTION ARGUMENTS");
            (function.to_string(), arguments.replace("$CANARY", CANARY))
        })
        .collect()
}
