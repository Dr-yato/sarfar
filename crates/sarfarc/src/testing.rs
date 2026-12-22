//! Results of `sarfar test` (v0.24): one outcome per `test` block, plus the
//! totals. Human output and `--output json` are two views of [`TestReport`],
//! as with [`crate::Report`]. Since v0.40 a whole directory of test files
//! gives one [`SuiteReport`].

use serde::{Deserialize, Serialize};

use crate::diagnostics::Diagnostic;
use crate::package::LockNote;
use crate::run_options::RunOptions;

/// Interpreter steps one test may take before it fails with `SFR-E0064`,
/// unless [`TestOptions::max_steps`] says otherwise (v0.40). Generous: a
/// test that takes this long is almost always a loop that never ends.
pub const DEFAULT_TEST_STEPS: u64 = 50_000_000;

/// Which tests run, and how (v0.40).
#[derive(Debug, Clone, Default)]
pub struct TestOptions {
    /// Arguments, input, and file permissions, as for a program. Output is
    /// always collected per test, never streamed.
    pub run: RunOptions,
    /// Only tests whose name contains this.
    pub filter: Option<String>,
    /// Leave out tests whose name contains any of these.
    pub skip: Vec<String>,
    /// Steps each test may take; `None` is [`DEFAULT_TEST_STEPS`].
    pub max_steps: Option<u64>,
}

impl TestOptions {
    /// Whether a test of this name runs: `Some(true)` runs it, `Some(false)`
    /// skips it, and `None` means the filter leaves it out.
    pub fn selects(&self, name: &str) -> Option<bool> {
        if self.filter.as_deref().is_some_and(|f| !name.contains(f)) {
            return None;
        }
        Some(!self.skip.iter().any(|s| name.contains(s.as_str())))
    }
}

/// How one `test` block went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestOutcome {
    pub name: String,
    /// True when the block ran to its end.
    pub ok: bool,
    /// What the test printed with `echo` and `print`, its first 64 KiB
    /// at most, and no more than 4 MiB for all the tests of a report
    /// together (limits).
    pub stdout: String,
    /// When `stdout` was cut: how many bytes the test printed in all.
    /// Left out otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_cut: Option<u64>,
    /// The run-time diagnostic that stopped the test: a failed `assert`
    /// (`SFR-E0059`) or any other. Empty when `ok`.
    pub diagnostics: Vec<Diagnostic>,
}

/// Whether a file's tests ran, and if not, why (v0.54). Human output
/// prints [`TestStatus::label`]; JSON has the snake-case name, such as
/// `does_not_start`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestStatus {
    /// The program checked and started, and its selected tests ran, passed
    /// or not.
    #[default]
    Ran,
    /// The file could not be read (`SFR-E0024`).
    CannotBeRead,
    /// A static diagnostic: no test ran.
    DoesNotCheck,
    /// The program checked, but a capability it declares was not granted
    /// (`SFR-E0076`), so no test ran.
    DoesNotStart,
    /// The worker process that ran the tests was stopped by a hard limit
    /// or ended abnormally (`SFR-E0112`, `SFR-E0113`): what the tests that
    /// had finished found went with it, so none is reported.
    Stopped,
}

impl TestStatus {
    /// The words human output uses.
    pub fn label(self) -> &'static str {
        match self {
            TestStatus::Ran => "ran",
            TestStatus::CannotBeRead => "cannot be read",
            TestStatus::DoesNotCheck => "does not check",
            TestStatus::DoesNotStart => "does not start",
            TestStatus::Stopped => "stopped",
        }
    }
}

/// Every test that ran, in program order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestReport {
    /// No static diagnostic and no failed test.
    pub ok: bool,
    /// Whether the tests ran (v0.54). A report without the field reads as
    /// `ran`.
    #[serde(default)]
    pub status: TestStatus,
    /// Static diagnostics. When there are any, no test ran.
    pub diagnostics: Vec<Diagnostic>,
    pub tests: Vec<TestOutcome>,
    pub passed: usize,
    pub failed: usize,
    /// Tests skipped because their name does not contain the filter.
    pub filtered_out: usize,
    /// Tests left out with `--skip` (v0.40).
    #[serde(default)]
    pub skipped: usize,
    /// What the command found about `sarfar.lock` (v0.59), as for
    /// [`crate::Report::lock`]. Left out when it is current.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock: Option<Box<LockNote>>,
}

impl TestReport {
    /// A program that failed to check: nothing ran.
    pub fn not_run(diagnostics: Vec<Diagnostic>) -> Self {
        Self::stopped(TestStatus::DoesNotCheck, diagnostics)
    }

    /// A program that checked but did not start, because a capability it
    /// declares was not granted (v0.54): nothing ran.
    pub fn not_started(diagnostics: Vec<Diagnostic>) -> Self {
        Self::stopped(TestStatus::DoesNotStart, diagnostics)
    }

    /// A file that could not be read (v0.54): nothing ran.
    pub fn unreadable(diagnostics: Vec<Diagnostic>) -> Self {
        Self::stopped(TestStatus::CannotBeRead, diagnostics)
    }

    /// A run whose worker process was stopped by a hard limit or ended
    /// abnormally (`SFR-E0112`, `SFR-E0113`): no outcome is reported.
    pub fn worker_ended(diagnostics: Vec<Diagnostic>) -> Self {
        Self::stopped(TestStatus::Stopped, diagnostics)
    }

    fn stopped(status: TestStatus, diagnostics: Vec<Diagnostic>) -> Self {
        Self {
            ok: false,
            status,
            diagnostics,
            tests: Vec::new(),
            passed: 0,
            failed: 0,
            filtered_out: 0,
            skipped: 0,
            lock: None,
        }
    }

    pub fn from_outcomes(tests: Vec<TestOutcome>, filtered_out: usize, skipped: usize) -> Self {
        let passed = tests.iter().filter(|t| t.ok).count();
        let failed = tests.len() - passed;
        Self {
            ok: failed == 0,
            status: TestStatus::Ran,
            diagnostics: Vec::new(),
            tests,
            passed,
            failed,
            filtered_out,
            skipped,
            lock: None,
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

/// The tests of one file of a directory run (v0.40).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileTests {
    /// The file, as the directory and its relative path joined.
    pub file: String,
    pub report: TestReport,
}

/// A file a directory run covers (v0.40), from [`crate::test_files`]: its
/// path as text, and its source or why it could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestFile {
    pub file: String,
    pub source: Result<String, String>,
}

/// `sarfar test <dir>` (v0.40): every file under the directory that has a
/// `test` block, sorted by path, with the totals over all of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuiteReport {
    /// No failed test and no file that failed to check.
    pub ok: bool,
    pub files: Vec<FileTests>,
    pub passed: usize,
    pub failed: usize,
    pub filtered_out: usize,
    pub skipped: usize,
    /// Files that could not be read, did not check, or did not start, so
    /// none of their tests ran.
    pub files_failed: usize,
    /// Of those, the files that did not start (v0.54): they checked, but a
    /// capability they declare was not granted.
    #[serde(default)]
    pub files_not_started: usize,
    /// What `sarfar test` found about `sarfar.lock` when it ran a whole
    /// package (v0.59), as for [`crate::Report::lock`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock: Option<Box<LockNote>>,
}

impl SuiteReport {
    pub fn from_files(files: Vec<FileTests>) -> Self {
        let sum = |f: fn(&TestReport) -> usize| files.iter().map(|t| f(&t.report)).sum();
        let passed = sum(|r| r.passed);
        let failed = sum(|r| r.failed);
        let filtered_out = sum(|r| r.filtered_out);
        let skipped = sum(|r| r.skipped);
        let files_failed = files
            .iter()
            .filter(|f| !f.report.diagnostics.is_empty())
            .count();
        let files_not_started = files
            .iter()
            .filter(|f| f.report.status == TestStatus::DoesNotStart)
            .count();
        Self {
            ok: failed == 0 && files_failed == 0,
            files,
            passed,
            failed,
            filtered_out,
            skipped,
            files_failed,
            files_not_started,
            lock: None,
        }
    }

    /// `0` when everything passed, `3` when a file could not be read,
    /// otherwise `1`.
    pub fn exit_code(&self) -> i32 {
        if self.files.iter().any(|f| f.report.exit_code() == 3) {
            3
        } else {
            i32::from(!self.ok)
        }
    }
}
