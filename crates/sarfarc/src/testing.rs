//! Results of `sarfar test` (v0.24): one outcome per `test` block, plus the
//! totals. Human output and `--output json` are two views of [`TestReport`],
//! as with [`crate::Report`].

use serde::{Deserialize, Serialize};

use crate::diagnostics::Diagnostic;

/// How one `test` block went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestOutcome {
    pub name: String,
    /// True when the block ran to its end.
    pub ok: bool,
    /// What the test printed with `echo` and `print`.
    pub stdout: String,
    /// The run-time diagnostic that stopped the test: a failed `assert`
    /// (`SFR-E0059`) or any other. Empty when `ok`.
    pub diagnostics: Vec<Diagnostic>,
}

/// Every test that ran, in program order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestReport {
    /// No static diagnostic and no failed test.
    pub ok: bool,
    /// Static diagnostics. When there are any, no test ran.
    pub diagnostics: Vec<Diagnostic>,
    pub tests: Vec<TestOutcome>,
    pub passed: usize,
    pub failed: usize,
    /// Tests skipped because their name does not contain the filter.
    pub filtered_out: usize,
}

impl TestReport {
    /// A program that failed to check: nothing ran.
    pub fn not_run(diagnostics: Vec<Diagnostic>) -> Self {
        Self {
            ok: false,
            diagnostics,
            tests: Vec::new(),
            passed: 0,
            failed: 0,
            filtered_out: 0,
        }
    }

    pub fn from_outcomes(tests: Vec<TestOutcome>, filtered_out: usize) -> Self {
        let passed = tests.iter().filter(|t| t.ok).count();
        let failed = tests.len() - passed;
        Self {
            ok: failed == 0,
            diagnostics: Vec::new(),
            tests,
            passed,
            failed,
            filtered_out,
        }
    }

    /// `0` when every test passed, `1` otherwise, `3` when the source could
    /// not be read, like [`crate::report_exit_code`].
    pub fn exit_code(&self) -> i32 {
        if !self.diagnostics.is_empty() {
            return crate::report_exit_code(&crate::Report::failure("", self.diagnostics.clone()));
        }
        i32::from(!self.ok)
    }
}
