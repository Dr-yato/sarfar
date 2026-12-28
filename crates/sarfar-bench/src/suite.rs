//! `bench/suite.json`: the programs, their sizes, and their checksums.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The fixed set of benchmark programs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suite {
    pub programs: Vec<Program>,
}

/// One program: `bench/<name>.sfr`, `bench/rust/<name>.rs`, and
/// `bench/python/<name>.py`. Each takes the size as its only argument and prints
/// one line, the checksum.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Program {
    pub name: String,
    /// What part of the interpreter it exercises, for the table.
    pub exercises: String,
    /// The size that is timed.
    pub size: u64,
    /// What every implementation prints at `size`.
    pub checksum: String,
    /// A tiny size, checked before timing and by the smoke test.
    pub smoke_size: u64,
    /// What every implementation prints at `smoke_size`.
    pub smoke_checksum: String,
}

impl Suite {
    /// Read and check a suite. A name must be a plain file stem, unique, and
    /// each checksum one non-empty line, with a smoke size below the size.
    pub fn parse(text: &str) -> Result<Suite, String> {
        let suite: Suite =
            serde_json::from_str(text).map_err(|err| format!("invalid suite: {err}"))?;
        if suite.programs.is_empty() {
            return Err("the suite has no programs".into());
        }
        let mut names = HashSet::new();
        for p in &suite.programs {
            let plain = p.name.starts_with(|c: char| c.is_ascii_lowercase())
                && p.name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
            if !plain {
                return Err(format!(
                    "`{}` is not a program name: use lower-case letters, digits, and `_`",
                    p.name
                ));
            }
            if !names.insert(p.name.as_str()) {
                return Err(format!("`{}` is in the suite twice", p.name));
            }
            if p.smoke_size >= p.size {
                return Err(format!(
                    "`{}`: the smoke size {} must be below the size {}",
                    p.name, p.smoke_size, p.size
                ));
            }
            for checksum in [&p.checksum, &p.smoke_checksum] {
                if checksum.trim().is_empty()
                    || checksum.contains('\n')
                    || checksum.trim() != checksum
                {
                    return Err(format!(
                        "`{}`: a checksum is one line without surrounding spaces, found {checksum:?}",
                        p.name
                    ));
                }
            }
        }
        Ok(suite)
    }

    /// [`Suite::parse`] the file at `path`.
    pub fn load(path: &Path) -> Result<Suite, String> {
        let text = fs::read_to_string(path)
            .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        Suite::parse(&text).map_err(|err| format!("{}: {err}", path.display()))
    }
}
