//! The audit log of a run (v0.79): one JSON record per money-relevant
//! event, in order, written by the interpreter, never by the program.
//! `docs/audit.md` is the schema. Records carry no time and no value of
//! the environment, so the same program and inputs give the same bytes.
//! Each line ends in a hash that chains it to the one before
//! ([`crate::chain`]).
//!
//! [`summarize`] reads a log back and adds up its roundings: per rule, per
//! currency, and the largest single difference, all exactly.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::chain::{
    next_line, text_of, AuditKey, Chain, ChainStatus, ChainedRecord, Checker, Digits, Line,
};
use crate::diagnostics::{Diagnostic, ErrorId};
use crate::exact::{push_u64, Ratio, Scaled, Sum};
use crate::paths::Withheld;
use crate::run_options::{Access, AuditOptions, AuditTo, EnvAccess, Imports, RunOptions};
use crate::sources::{file_index, local_line};
use crate::span::Span;

impl AuditRecord {
    /// The record's place in the log, from 1.
    pub fn seq(&self) -> u64 {
        match self {
            AuditRecord::Header { seq, .. }
            | AuditRecord::Rounding { seq, .. }
            | AuditRecord::Conversion { seq, .. }
            | AuditRecord::Split { seq, .. }
            | AuditRecord::Allocate { seq, .. }
            | AuditRecord::Capability { seq, .. }
            | AuditRecord::Database { seq, .. }
            | AuditRecord::Transaction { seq, .. }
            | AuditRecord::Approval { seq, .. }
            | AuditRecord::Secret { seq, .. }
            | AuditRecord::ContractFailed { seq, .. }
            | AuditRecord::ContractPassed { seq, .. }
            | AuditRecord::Truncated { seq, .. }
            | AuditRecord::End { seq, .. }
            | AuditRecord::Aborted { seq, .. } => *seq,
        }
    }
}

/// One line of the log. `seq` counts the records of the log from 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "record", rename_all = "snake_case")]
pub enum AuditRecord {
    /// The first record: the SARFAR version, the SHA-256 of each source
    /// file of the program, and the limits of the run.
    Header {
        seq: u64,
        sarfar: String,
        /// How the log's lines are chained ([`Chain::name`]); absent in the
        /// logs of v0.79 and v0.80, which are not.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chain: Option<String>,
        files: Vec<SourceHash>,
        limits: AuditLimits,
        strict: bool,
        /// What the program may reach: the grants of the run, narrowed to
        /// what the program declares.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        access: Option<AuditAccess>,
        /// For a call of an `@entry` function (`sarfar call`, `sarfar_call`):
        /// the function and the length and SHA-256 of the arguments'
        /// text, never the arguments, which may hold secrets.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        call: Option<CallHeader>,
        /// `required` when the run was one that does not start without the
        /// whole sandbox (v0.88). Absent for every other: what a run got of
        /// a sandbox it can do without depends on the machine, and the log
        /// is the same on every one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sandbox: Option<String>,
    },
    /// A value rounded once: `exact` is the unrounded value, `result` the
    /// rounded one, `difference` is `result - exact`. `named` is false for
    /// the older forms that round without a `Rounding` argument
    /// (`round_to(d, places)`, `to_fixed(d, places)`, `to_int(d)`), whose
    /// fixed rule `rule` names. `currency` is the result's, `null` for a
    /// `decimal`, an `int`, or a text.
    Rounding {
        seq: u64,
        file: String,
        line: u32,
        function: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        function_cut: Option<Cut>,
        builtin: String,
        rule: String,
        named: bool,
        currency: Option<String>,
        exact: String,
        result: String,
        difference: String,
        /// Set when `exact` is a text of the program's cut short (v0.79).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exact_cut: Option<Cut>,
    },
    /// `convert` or `convert_div`: an amount in `from` turned into `to` at
    /// `rate`, rounded once as for [`AuditRecord::Rounding`].
    Conversion {
        seq: u64,
        file: String,
        line: u32,
        function: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        function_cut: Option<Cut>,
        builtin: String,
        rule: String,
        from: String,
        to: String,
        amount: String,
        rate: String,
        exact: String,
        result: String,
        difference: String,
    },
    /// `split(m, n, leftover)`: the amount, the parts, and where the
    /// left-over minor units went.
    Split {
        seq: u64,
        file: String,
        line: u32,
        function: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        function_cut: Option<Cut>,
        currency: String,
        amount: String,
        parts: i64,
        rule: String,
        result: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result_cut: Option<ListCut>,
    },
    /// `allocate(m, weights)`: by the largest-remainder method.
    Allocate {
        seq: u64,
        file: String,
        line: u32,
        function: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        function_cut: Option<Cut>,
        currency: String,
        amount: String,
        weights: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weights_cut: Option<ListCut>,
        rule: String,
        result: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result_cut: Option<ListCut>,
    },
    /// A use of a capability: `read`, `write`, `env`, `args`, or
    /// `stdin`, with the path as the program wrote it or the variable's
    /// name (never its value), and whether the run allowed it.
    Capability {
        seq: u64,
        file: String,
        line: u32,
        function: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        function_cut: Option<Cut>,
        kind: String,
        target: Option<String>,
        /// Set when `target` was cut short (v0.79): its length in bytes
        /// and the SHA-256 of the whole. A field of its own, so no text
        /// of the program can look like a cut.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_cut: Option<Cut>,
        allowed: bool,
    },
    /// A statement sent to a database (v0.86): its SQL, which is a text of
    /// the source and holds no value, how many values went with it, never
    /// what they are, and what came of it. `rows` counts those returned or
    /// changed; it is `null` after an `error`, which is the `SQLSTATE` of the
    /// database or a word of SARFAR's (`connection`, `columns`, `rows`,
    /// `too_large`, `stopped`). `transaction` is whether it ran inside a
    /// `db_transaction`; else it was a transaction of its own.
    Database {
        seq: u64,
        file: String,
        line: u32,
        function: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        function_cut: Option<Cut>,
        database: String,
        statement: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        statement_cut: Option<Cut>,
        parameters: u64,
        rows: Option<u64>,
        error: Option<String>,
        transaction: bool,
    },
    /// The beginning or the end of a transaction (v0.86): `action` is
    /// `begin`, `commit`, or `rollback`. A `commit` is written before it is
    /// sent; one that was then refused is followed by `commit_failed`, and
    /// one that got no answer by `commit_unknown`, also for a statement in a
    /// transaction of its own, whose `begin` and `commit` are not written.
    /// `begin_failed` is a transaction that never was: its function did not
    /// run.
    Transaction {
        seq: u64,
        file: String,
        line: u32,
        function: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        function_cut: Option<Cut>,
        database: String,
        action: String,
        error: Option<String>,
    },
    /// A step that a person has to approve (v0.87): `action` is `approved`,
    /// written before the program goes on, or why it stopped there,
    /// `requested` (nobody answered yet), `denied`, `expired`, `used` (the
    /// answer was good for one time), or `invalid` (a file that is no answer).
    /// `request` is the digest of what was asked, which names the file that
    /// says it whole; no text and no value is here. `by` and `until` are who
    /// answered, as they called themselves, and how long the answer held.
    Approval {
        seq: u64,
        file: String,
        line: u32,
        function: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        function_cut: Option<Cut>,
        action: String,
        request: String,
        by: Option<String>,
        until: Option<String>,
    },
    /// A call of `reveal` or `mask` (secret values): where a secret was
    /// taken out of its `secret[T]`, or a part of it shown. Never the
    /// value, nor any part of it.
    Secret {
        seq: u64,
        file: String,
        line: u32,
        function: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        function_cut: Option<Cut>,
        builtin: String,
    },
    /// A contract clause that did not hold, which stopped the program.
    ContractFailed {
        seq: u64,
        file: String,
        line: u32,
        function: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        function_cut: Option<Cut>,
        kind: String,
        owner: String,
        clause: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clause_cut: Option<Cut>,
        clause_file: String,
        clause_line: u32,
    },
    /// How many times a clause held, one record per clause that was
    /// checked, after the events, in the order of the source.
    ContractPassed {
        seq: u64,
        kind: String,
        owner: String,
        clause: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        clause_cut: Option<Cut>,
        file: String,
        line: u32,
        passed: u64,
    },
    /// A cap on event records was reached: later events are counted in
    /// the `end` record's `dropped`, not written. `reason` is `records`
    /// or `bytes` (v0.79), the cap that was reached.
    Truncated {
        seq: u64,
        reason: String,
        max_records: u64,
        max_bytes: u64,
    },
    /// The last record: how the run ended and its totals. `records` is
    /// the number of records in the log, this one included.
    End {
        seq: u64,
        status: String,
        diagnostic: Option<String>,
        /// Steps taken, never more than the step limit (v0.79).
        steps: u64,
        /// What the operation that met the step limit would have charged
        /// past it; 0 when the run did not stop there (v0.79).
        #[serde(default)]
        steps_over: u64,
        memory_peak: u64,
        records: u64,
        dropped: u64,
        /// For a call that returned: the length and SHA-256 of the result's
        /// JSON text, never the result itself.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<TextHash>,
    },
    /// Written by the process that started the run's worker process, not
    /// by the interpreter: the worker was stopped by a hard limit or
    /// ended abnormally, so the log has no totals and may have no `end`.
    /// `reason` is `memory`, `cpu_time`, `wall_clock`, `output`,
    /// `crashed`, or `not_started`; `diagnostic` the id reported
    /// (`SFR-E0112` or `SFR-E0113`). It says how the run ended and holds
    /// nothing of the program's.
    Aborted {
        seq: u64,
        reason: String,
        diagnostic: String,
        /// As for the header, when this record is the whole log.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chain: Option<String>,
    },
}

/// What the header of a call's log records about the call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallHeader {
    pub function: String,
    pub arguments: TextHash,
    /// Whether decimals and amounts may be JSON numbers in the arguments,
    /// and are written as numbers in the result (`--numbers`).
    #[serde(default)]
    pub numbers: bool,
    /// The id `sarfar serve` gave the call, which the name of its log has
    /// too: a log cannot stand for that of another call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// What the client of `sarfar serve` called its request, when it named
    /// it with a short plain `X-Request-Id`. The client's word, nothing
    /// that was checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
}

/// The length in bytes and the SHA-256 of a text, without the text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextHash {
    pub bytes: u64,
    pub sha256: String,
}

impl TextHash {
    pub fn of(text: &str) -> TextHash {
        TextHash {
            bytes: text.len() as u64,
            sha256: crate::package::sha256_hex(text.as_bytes()),
        }
    }
}

/// A source file of the program, its length, and the SHA-256 of its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceHash {
    pub file: String,
    /// Absent in the logs of v0.79 and v0.80.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    pub sha256: String,
}

/// What a program may reach, as the header records it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditAccess {
    /// `null` for nothing, `"*"` for every path, or the directories,
    /// named as the log names files.
    pub read: Option<Granted>,
    pub write: Option<Granted>,
    /// `null`, `"*"`, or the names of the variables.
    pub env: Option<Granted>,
    /// The databases (v0.86), by the names the program calls them: never
    /// their address or user. Absent when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub databases: Vec<AuditDatabase>,
}

/// A database a program may use (v0.86), as the header records it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditDatabase {
    pub name: String,
    /// `read` or `write`.
    pub access: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Granted {
    /// `"*"`.
    All(String),
    These(Vec<String>),
}

/// The limits of a run, as the header records them; `null` for none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditLimits {
    pub max_steps: Option<u64>,
    pub max_memory: Option<u64>,
    pub max_output: Option<u64>,
    pub max_records: u64,
    pub max_bytes: u64,
    /// The most bytes of source the run takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_source: Option<u64>,
    /// The hard limits of the run's worker process, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hard: Option<AuditHardLimits>,
}

/// The hard limits of a run's worker process, as the header records them:
/// `null` for one that is off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditHardLimits {
    pub hard_memory: Option<u64>,
    pub hard_seconds: Option<u64>,
    pub hard_wall_seconds: Option<u64>,
    pub hard_output: Option<u64>,
}

/// The longest text of the program's own a record holds whole (v0.79):
/// a longer one keeps its first bytes, and the record says in a field of
/// its own ([`Cut`]) how long the whole was and its SHA-256, so a log
/// stays small and a reader can still tell two values apart and check one
/// they hold.
pub const RECORD_TEXT: usize = 256;

/// The most entries a list in a record holds whole (v0.79): a longer one
/// keeps its first ones, and a [`ListCut`] beside it counts them all and
/// gives the SHA-256 of all of them, one per line.
pub const RECORD_LIST: usize = 64;

/// How a text in a record was cut (v0.79): its whole length in bytes and
/// the SHA-256 of the whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cut {
    pub bytes: u64,
    pub sha256: String,
}

/// How a list in a record was cut (v0.79): how many entries it had and
/// the SHA-256 of all of them, joined by line breaks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListCut {
    pub entries: u64,
    pub sha256: String,
}

/// `text` as a record holds it: see [`RECORD_TEXT`].
pub fn cut_text(text: String) -> (String, Option<Cut>) {
    if text.len() <= RECORD_TEXT {
        return (text, None);
    }
    let mut end = RECORD_TEXT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let cut = Cut {
        bytes: text.len() as u64,
        sha256: crate::package::sha256_hex(text.as_bytes()),
    };
    (text[..end].to_string(), Some(cut))
}

/// `items` as a record holds them: see [`RECORD_LIST`].
pub fn cut_list(items: Vec<String>) -> (Vec<String>, Option<ListCut>) {
    if items.len() <= RECORD_LIST {
        return (items, None);
    }
    let cut = ListCut {
        entries: items.len() as u64,
        sha256: crate::package::sha256_hex(items.join("\n").as_bytes()),
    };
    (items.into_iter().take(RECORD_LIST).collect(), Some(cut))
}

/// The bytes the record of `event` will hash because they are cut: the
/// interpreter charges a step per 16 of them (v0.79), so writing the log
/// costs steps in proportion to its work.
pub(crate) fn hashed_bytes(event: &Event) -> u64 {
    let list = |items: &[String]| -> u64 {
        if items.len() <= RECORD_LIST {
            0
        } else {
            items.iter().map(|i| i.len() as u64 + 1).sum()
        }
    };
    match event {
        Event::Capability {
            target: Some(target),
            ..
        } if target.len() > RECORD_TEXT => target.len() as u64,
        Event::Unmeasured { input, .. } if input.len() > RECORD_TEXT => input.len() as u64,
        Event::Split { result, .. } => list(result),
        Event::Allocate {
            weights, result, ..
        } => list(weights) + list(result),
        _ => 0,
    }
}

/// An event as the interpreter reports it, before it gets its place.
pub(crate) enum Event {
    Rounding {
        builtin: &'static str,
        rule: &'static str,
        named: bool,
        currency: Option<&'static str>,
        exact: Ratio,
        result: Ratio,
        /// The result as `echo` writes its number: `3.80`, not `3.8`.
        shown: String,
    },
    /// A rounding whose exact value is a text too long to work out
    /// (`parse_float` of more than 1,024 bytes): its `difference` is
    /// `unknown` (v0.79).
    Unmeasured {
        builtin: &'static str,
        rule: &'static str,
        input: String,
        shown: String,
    },
    Conversion {
        builtin: &'static str,
        rule: &'static str,
        from: &'static str,
        to: &'static str,
        amount: String,
        rate: String,
        exact: Ratio,
        result: Ratio,
        shown: String,
    },
    Split {
        currency: &'static str,
        amount: String,
        parts: i64,
        rule: &'static str,
        result: Vec<String>,
    },
    Allocate {
        currency: &'static str,
        amount: String,
        weights: Vec<String>,
        result: Vec<String>,
    },
    Capability {
        kind: &'static str,
        target: Option<String>,
        allowed: bool,
    },
    /// See [`AuditRecord::Database`].
    Database {
        database: String,
        statement: String,
        parameters: u64,
        rows: Option<u64>,
        error: Option<String>,
        transaction: bool,
    },
    Transaction {
        database: String,
        action: &'static str,
        error: Option<String>,
    },
    /// See [`AuditRecord::Approval`].
    Approval {
        action: &'static str,
        request: String,
        by: Option<String>,
        until: Option<String>,
    },
    ContractFailed {
        kind: &'static str,
        owner: String,
        clause: String,
        clause_span: Span,
    },
    /// `reveal` or `mask` (secret values).
    Secret { builtin: &'static str },
}

/// Write the JSON object of a rounding or a conversion, the records a log
/// has most of, straight from the event: the bytes `serde_json` makes of
/// its [`AuditRecord`], as the tests check, without the texts that needs.
/// `false`, and nothing written, for an event that goes that way: every
/// other kind, and one in a function whose name is cut.
fn rounding_json(
    out: &mut Vec<u8>,
    seq: u64,
    file: &str,
    line: u32,
    function: &str,
    event: &Event,
) -> bool {
    let (kind, builtin, rule) = match event {
        Event::Rounding { builtin, rule, .. } => ("rounding", builtin, rule),
        Event::Conversion { builtin, rule, .. } => ("conversion", builtin, rule),
        _ => return false,
    };
    if function.len() > RECORD_TEXT {
        return false;
    }
    out.extend_from_slice(b"{\"record\":\"");
    out.extend_from_slice(kind.as_bytes());
    out.extend_from_slice(b"\",\"seq\":");
    push_u64(out, seq);
    text_field(out, b",\"file\":", file);
    out.extend_from_slice(b",\"line\":");
    push_u64(out, u64::from(line));
    text_field(out, b",\"function\":", function);
    text_field(out, b",\"builtin\":", builtin);
    text_field(out, b",\"rule\":", rule);
    let (exact, result, shown) = match event {
        Event::Rounding {
            named,
            currency,
            exact,
            result,
            shown,
            ..
        } => {
            out.extend_from_slice(if *named {
                b",\"named\":true"
            } else {
                b",\"named\":false"
            });
            match currency {
                Some(currency) => text_field(out, b",\"currency\":", currency),
                None => out.extend_from_slice(b",\"currency\":null"),
            }
            (exact, result, shown)
        }
        Event::Conversion {
            from,
            to,
            amount,
            rate,
            exact,
            result,
            shown,
            ..
        } => {
            text_field(out, b",\"from\":", from);
            text_field(out, b",\"to\":", to);
            text_field(out, b",\"amount\":", amount);
            text_field(out, b",\"rate\":", rate);
            (exact, result, shown)
        }
        _ => unreachable!("only a rounding or a conversion comes here"),
    };
    out.extend_from_slice(b",\"exact\":\"");
    exact.write_text(out);
    out.push(b'"');
    text_field(out, b",\"result\":", shown);
    out.extend_from_slice(b",\"difference\":\"");
    result.sub(exact).write_text(out);
    out.extend_from_slice(b"\"}");
    true
}

/// Write `name` (`,"file":`) and `text` as a JSON string.
fn text_field(out: &mut Vec<u8>, name: &[u8], text: &str) {
    out.extend_from_slice(name);
    let plain = |byte: u8| byte >= b' ' && byte != b'"' && byte != b'\\';
    if text.bytes().all(plain) {
        out.push(b'"');
        out.extend_from_slice(text.as_bytes());
        out.push(b'"');
    } else {
        // Something to escape, which is `serde_json`'s to say how.
        serde_json::to_writer(out, text).expect("a text in memory");
    }
}

/// Why recording stopped the program.
pub(crate) enum Refused {
    /// The log could not be written.
    Write(String),
    /// Under strict mode, a cap was reached: of records, or (`true`) of
    /// bytes, and its value.
    Full { bytes: bool, cap: u64 },
}

enum Sink {
    /// The file and how many bytes it holds.
    File(std::fs::File, u64),
    Report(Vec<ChainedRecord>),
}

/// What a recorder hands back at the end of the run.
pub(crate) struct Finished {
    /// The records of a log kept for the report.
    pub records: Vec<ChainedRecord>,
    /// The hash of the last record written.
    pub seal: Option<String>,
    /// The diagnostic of a log that could not be finished.
    pub failed: Option<Box<Diagnostic>>,
}

/// Writes the log of one run.
pub(crate) struct Recorder {
    sink: Sink,
    chain: Chain,
    /// The line being made, kept so that each record's reuses its memory.
    line: Vec<u8>,
    /// The program's files in load order, as diagnostics name them.
    files: Vec<String>,
    max_records: u64,
    max_bytes: u64,
    strict: bool,
    seq: u64,
    events: u64,
    /// Bytes of the event records written.
    bytes: u64,
    dropped: u64,
    /// Clauses that held, by the clause's span: kind, owner, text, count.
    passed: Vec<(Span, &'static str, String, String, u64)>,
    /// Where each clause's entry in `passed` is (v0.79): counting a pass
    /// costs the same however many clauses the program has.
    passed_at: std::collections::HashMap<Span, usize>,
}

impl Recorder {
    /// Open the log and write its header, before the program starts. A
    /// log that cannot be written is `SFR-E0024`, and nothing runs.
    pub(crate) fn start(
        path: &str,
        audit: &AuditOptions,
        options: &RunOptions,
        files: &[(String, String)],
        call: Option<(&str, bool)>,
    ) -> Result<Recorder, Box<Diagnostic>> {
        let sink = match &audit.to {
            AuditTo::Report => Sink::Report(Vec::new()),
            AuditTo::File(file) => {
                // A link is refused, not followed (v0.79): the log never
                // overwrites the file a link points to. (A link made
                // between this check and the open is not caught.)
                if std::fs::symlink_metadata(file).is_ok_and(|m| m.file_type().is_symlink()) {
                    return Err(Box::new(cannot_write(path, file, "it is a symbolic link")));
                }
                // Never one of the program's own files (limits: `--audit
                // prog.sfr prog.sfr` replaced the program with its log).
                if let Ok(log) = crate::paths::canonicalize(file) {
                    let source = files.iter().any(|(source, _)| {
                        crate::paths::canonicalize(std::path::Path::new(source))
                            .is_ok_and(|real| real == log)
                    });
                    if source {
                        return Err(Box::new(cannot_write(
                            path,
                            file,
                            "it is a source file of the program",
                        )));
                    }
                }
                // Nor the file that holds the log's key, or that of the
                // approvals, nor anything among those. (The directory of
                // a server's logs is where a call's own log goes.)
                let taken = match crate::paths::withheld(file) {
                    Some(Withheld::Key) => Some("it is the file with the key of the log"),
                    Some(Withheld::ApprovalKey) => {
                        Some("it is the file with the key approvals are made with")
                    }
                    Some(Withheld::Approvals) => Some("it is in the directory of approvals"),
                    _ => None,
                };
                if let Some(taken) = taken {
                    return Err(Box::new(cannot_write(path, file, taken)));
                }
                // The log of a server's call has a name of its own, so a
                // file that is there already is not this call's: it is
                // never written over, and nothing (a pipe) is waited for.
                let opened = if options.call_name.is_some() {
                    std::fs::File::create_new(file)
                } else {
                    std::fs::File::create(file)
                };
                match opened {
                    Ok(handle) => Sink::File(handle, 0),
                    Err(err) => return Err(Box::new(cannot_write(path, file, &err.to_string()))),
                }
            }
        };
        let shown = shown_files(path, files, &options.imports);
        let mut recorder = Recorder {
            sink,
            chain: Chain::after(None, options.audit_key.clone()),
            line: Vec::new(),
            files: shown.clone(),
            max_records: audit.max_records,
            max_bytes: audit.max_bytes,
            strict: options.strict,
            seq: 0,
            events: 0,
            bytes: 0,
            dropped: 0,
            passed: Vec::new(),
            passed_at: std::collections::HashMap::new(),
        };
        let hashes = files
            .iter()
            .zip(shown)
            .map(|((_, text), file)| SourceHash {
                file,
                bytes: Some(text.len() as u64),
                sha256: crate::package::sha256_hex(text.as_bytes()),
            })
            .collect();
        let header = AuditRecord::Header {
            seq: recorder.next_seq(),
            sarfar: crate::VERSION.to_string(),
            chain: Some(Chain::name(options.audit_key.as_ref())),
            files: hashes,
            limits: AuditLimits {
                max_steps: options.max_steps,
                max_memory: options.max_memory,
                max_output: options.max_output,
                max_records: audit.max_records,
                max_bytes: audit.max_bytes,
                max_source: Some(options.max_source.unwrap_or(crate::sources::DEFAULT_SOURCE)),
                hard: options.audit_hard.clone(),
            },
            strict: options.strict,
            access: Some(access_of(path, options)),
            call: call.map(|(function, numbers)| CallHeader {
                function: function.to_string(),
                arguments: TextHash::of(options.entry_arguments.as_deref().unwrap_or("")),
                numbers,
                id: options.call_name.as_ref().map(|name| name.id.clone()),
                request: options
                    .call_name
                    .as_ref()
                    .and_then(|name| name.request.clone()),
            }),
            sandbox: options
                .sandbox
                .filter(|sandbox| sandbox.required)
                .map(|_| "required".to_string()),
        };
        if let Err(err) = recorder.write(header) {
            let AuditTo::File(file) = &audit.to else {
                unreachable!("a report cannot fail to take a record")
            };
            // The empty file this call made (see above) is no log.
            drop(recorder);
            if options.call_name.is_some() {
                let _ = std::fs::remove_file(file);
            }
            return Err(Box::new(cannot_write(path, file, &err)));
        }
        Ok(recorder)
    }

    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    fn write(&mut self, record: AuditRecord) -> Result<(), String> {
        let digits = self.make_line(&record)?;
        self.write_line(Some(record), &digits)
    }

    /// Make `self.line` the chain's next, for `record`.
    fn make_line(&mut self, record: &AuditRecord) -> Result<Digits, String> {
        self.line.clear();
        serde_json::to_writer(&mut self.line, record).map_err(|err| err.to_string())?;
        Ok(self.chain.close(&mut self.line))
    }

    /// Write `self.line`, whose hash is `digits`. The chain goes on from it
    /// only when all of it was written. A log kept for the report needs the
    /// `record` too; a file's is made without one where that is quicker
    /// ([`rounding_json`]).
    fn write_line(&mut self, record: Option<AuditRecord>, digits: &Digits) -> Result<(), String> {
        let line = &self.line;
        match &mut self.sink {
            Sink::Report(records) => records.extend(record.map(|record| ChainedRecord {
                record,
                hash: text_of(digits).to_string(),
            })),
            Sink::File(file, len) => {
                // One write per record, so a run that is killed leaves
                // whole records behind. A write that fails part way is
                // cut back off (v0.79): the log never ends in half a line
                // that the process could remove, and the next record is
                // written where that one would have been.
                if let Err(err) = file.write_all(line) {
                    use std::io::Seek;
                    let _ = file.set_len(*len);
                    let _ = file.seek(std::io::SeekFrom::Start(*len));
                    return Err(err.to_string());
                }
                *len += line.len() as u64;
            }
        }
        self.chain.closed(digits);
        Ok(())
    }

    /// The file and line of a span of the loaded program.
    fn place(&self, span: Span) -> (&str, u32) {
        let line = span.start.line;
        let file = file_index(line)
            .and_then(|i| self.files.get(i))
            .map_or("<prelude>", String::as_str);
        (file, local_line(line))
    }

    /// Record `event`, which happened at `span` in `function`.
    pub(crate) fn event(
        &mut self,
        span: Span,
        function: &str,
        event: Event,
    ) -> Result<(), Refused> {
        if self.dropped > 0 || self.events >= self.max_records {
            return self.full(false);
        }
        let mut buffer = std::mem::take(&mut self.line);
        buffer.clear();
        let (file, line) = self.place(span);
        let made = matches!(self.sink, Sink::File(..))
            && rounding_json(&mut buffer, self.seq + 1, file, line, function, &event);
        self.line = buffer;
        let (record, digits) = if made {
            (None, self.chain.close(&mut self.line))
        } else {
            let record = self.record_of(span, function, event);
            let digits = self.make_line(&record).map_err(Refused::Write)?;
            (Some(record), digits)
        };
        let len = self.line.len() as u64;
        if self.bytes.saturating_add(len) > self.max_bytes {
            return self.full(true);
        }
        self.write_line(record, &digits).map_err(Refused::Write)?;
        self.seq += 1;
        self.events += 1;
        self.bytes += len;
        Ok(())
    }

    /// The record of `event`, the next of the log.
    fn record_of(&self, span: Span, function: &str, event: Event) -> AuditRecord {
        let (file, line) = self.place(span);
        let file = file.to_string();
        let (function, function_cut) = cut_text(function.to_string());
        let seq = self.seq + 1;
        match event {
            Event::Rounding {
                builtin,
                rule,
                named,
                currency,
                exact,
                result,
                shown,
            } => AuditRecord::Rounding {
                seq,
                file,
                line,
                function,
                function_cut,
                builtin: builtin.to_string(),
                rule: rule.to_string(),
                named,
                currency: currency.map(str::to_string),
                difference: result.sub(&exact).to_text(),
                exact: exact.to_text(),
                result: shown,
                exact_cut: None,
            },
            Event::Unmeasured {
                builtin,
                rule,
                input,
                shown,
            } => {
                let (exact, exact_cut) = cut_text(input);
                AuditRecord::Rounding {
                    seq,
                    file,
                    line,
                    function,
                    function_cut,
                    builtin: builtin.to_string(),
                    rule: rule.to_string(),
                    named: false,
                    currency: None,
                    exact,
                    exact_cut,
                    result: shown,
                    difference: "unknown".to_string(),
                }
            }
            Event::Conversion {
                builtin,
                rule,
                from,
                to,
                amount,
                rate,
                exact,
                result,
                shown,
            } => AuditRecord::Conversion {
                seq,
                file,
                line,
                function,
                function_cut,
                builtin: builtin.to_string(),
                rule: rule.to_string(),
                from: from.to_string(),
                to: to.to_string(),
                amount,
                rate,
                difference: result.sub(&exact).to_text(),
                exact: exact.to_text(),
                result: shown,
            },
            Event::Split {
                currency,
                amount,
                parts,
                rule,
                result,
            } => {
                let (result, result_cut) = cut_list(result);
                AuditRecord::Split {
                    seq,
                    file,
                    line,
                    function,
                    function_cut,
                    currency: currency.to_string(),
                    amount,
                    parts,
                    rule: rule.to_string(),
                    result,
                    result_cut,
                }
            }
            Event::Allocate {
                currency,
                amount,
                weights,
                result,
            } => {
                let (weights, weights_cut) = cut_list(weights);
                let (result, result_cut) = cut_list(result);
                AuditRecord::Allocate {
                    seq,
                    file,
                    line,
                    function,
                    function_cut,
                    currency: currency.to_string(),
                    amount,
                    weights,
                    weights_cut,
                    rule: "largest remainder".to_string(),
                    result,
                    result_cut,
                }
            }
            Event::Capability {
                kind,
                target,
                allowed,
            } => {
                let (target, target_cut) = match target.map(cut_text) {
                    Some((target, cut)) => (Some(target), cut),
                    None => (None, None),
                };
                AuditRecord::Capability {
                    seq,
                    file,
                    line,
                    function,
                    function_cut,
                    kind: kind.to_string(),
                    target,
                    target_cut,
                    allowed,
                }
            }
            Event::Database {
                database,
                statement,
                parameters,
                rows,
                error,
                transaction,
            } => {
                let (statement, statement_cut) = cut_text(statement);
                AuditRecord::Database {
                    seq,
                    file,
                    line,
                    function,
                    function_cut,
                    database,
                    statement,
                    statement_cut,
                    parameters,
                    rows,
                    error,
                    transaction,
                }
            }
            Event::Transaction {
                database,
                action,
                error,
            } => AuditRecord::Transaction {
                seq,
                file,
                line,
                function,
                function_cut,
                database,
                action: action.to_string(),
                error,
            },
            Event::Approval {
                action,
                request,
                by,
                until,
            } => AuditRecord::Approval {
                seq,
                file,
                line,
                function,
                function_cut,
                action: action.to_string(),
                request,
                by,
                until,
            },
            Event::Secret { builtin } => AuditRecord::Secret {
                seq,
                file,
                line,
                function,
                function_cut,
                builtin: builtin.to_string(),
            },
            Event::ContractFailed {
                kind,
                owner,
                clause,
                clause_span,
            } => {
                let (clause_file, clause_line) = self.place(clause_span);
                let (clause, clause_cut) = cut_text(clause);
                AuditRecord::ContractFailed {
                    seq,
                    file,
                    line,
                    function,
                    function_cut,
                    kind: kind.to_string(),
                    owner,
                    clause,
                    clause_cut,
                    clause_file: clause_file.to_string(),
                    clause_line,
                }
            }
        }
    }

    /// A cap was reached: the event is dropped and counted, after one
    /// `truncated` record. Under strict mode the program stops too
    /// (`SFR-E0111`); the record and the count say what was lost
    /// whichever way the run goes on (v0.79).
    fn full(&mut self, bytes: bool) -> Result<(), Refused> {
        if self.dropped == 0 {
            let record = AuditRecord::Truncated {
                seq: self.next_seq(),
                reason: if bytes { "bytes" } else { "records" }.to_string(),
                max_records: self.max_records,
                max_bytes: self.max_bytes,
            };
            self.write(record).map_err(Refused::Write)?;
        }
        self.dropped += 1;
        if self.strict {
            let cap = if bytes {
                self.max_bytes
            } else {
                self.max_records
            };
            return Err(Refused::Full { bytes, cap });
        }
        Ok(())
    }

    /// A clause held once more.
    pub(crate) fn passed(&mut self, span: Span, kind: &'static str, owner: &str, text: &str) {
        match self.passed_at.get(&span) {
            Some(&at) => self.passed[at].4 += 1,
            None => {
                self.passed_at.insert(span, self.passed.len());
                self.passed
                    .push((span, kind, owner.to_string(), text.to_string(), 1));
            }
        }
    }

    /// Write the pass counts and the `end` record, and hand back the
    /// records of a log kept for the report. A failure to write is the
    /// diagnostic to report. The pass counts are event records like any
    /// other (v0.79): they count against both caps, and past one they are
    /// dropped and counted, after a `truncated` record; under strict mode
    /// that is `SFR-E0111`, since the log is not whole. `steps_over` is
    /// what the operation that met the step limit would have charged past
    /// it.
    pub(crate) fn finish(
        mut self,
        path: &str,
        diagnostic: Option<&str>,
        steps: u64,
        steps_over: u64,
        memory_peak: u64,
        result: Option<&str>,
    ) -> Finished {
        let returned = result;
        let mut passed = std::mem::take(&mut self.passed);
        passed.sort_by_key(|p| (p.0.start.line, p.0.start.column));
        let mut result = Ok(());
        let mut full = None;
        for (span, kind, owner, clause, count) in passed {
            let (file, line) = self.place(span);
            let (clause, clause_cut) = cut_text(clause);
            let record = AuditRecord::ContractPassed {
                seq: self.seq + 1,
                kind: kind.to_string(),
                owner,
                clause,
                clause_cut,
                file: file.to_string(),
                line,
                passed: count,
            };
            match self.take(record) {
                Ok(()) => {}
                Err(Refused::Write(err)) => result = result.and(Err(err)),
                Err(Refused::Full { bytes, cap }) => {
                    full.get_or_insert((bytes, cap));
                }
            }
        }
        // A pass count that could not be written: the log says that it was
        // stopped by that, never that the run ended with a whole log.
        let diagnostic_of_end = match &result {
            Err(_) => Some(ErrorId::AuditLog.code()),
            Ok(()) => diagnostic,
        };
        let seq = self.next_seq();
        let end = AuditRecord::End {
            seq,
            status: if diagnostic_of_end.is_some() {
                "stopped"
            } else {
                "finished"
            }
            .to_string(),
            diagnostic: diagnostic_of_end.map(str::to_string),
            steps,
            steps_over,
            memory_peak,
            records: seq,
            dropped: self.dropped,
            result: returned.map(TextHash::of),
        };
        result = result.and(self.write(end));
        // The records written so far are handed back whatever happens
        // (limits: a strict run that stopped at a cap returned none of
        // them over MCP).
        let seal = Some(self.chain.seal().to_string());
        let finished = |records, failed| Finished {
            records,
            seal,
            failed,
        };
        let records = match &mut self.sink {
            Sink::Report(records) => std::mem::take(records),
            Sink::File(..) => Vec::new(),
        };
        if let Err(err) = result {
            return finished(records, Some(Box::new(Diagnostic::new(
                path,
                "",
                ErrorId::AuditLog,
                Span::point(1, 1),
                format!("the audit log could not be finished: {err}"),
                Some("Write the log where there is room and the process may write: `--audit FILE` with another FILE.".to_string()),
            ))));
        }
        // A run the cap already stopped says so once.
        if diagnostic == Some(ErrorId::AuditLog.code()) {
            full = None;
        }
        if let Some((bytes, cap)) = full {
            let (what, flag) = if bytes {
                (
                    format!("{cap} bytes of event records"),
                    format!("--audit-max-bytes {}", cap.saturating_mul(2)),
                )
            } else {
                (
                    format!("{cap} event records"),
                    format!("--audit-max-records {}", cap.saturating_mul(2)),
                )
            };
            return finished(
                records,
                Some(Box::new(Diagnostic::new(
                    path,
                    "",
                    ErrorId::AuditLog,
                    Span::point(1, 1),
                    format!("the audit log reached its cap of {what} while writing how often each contract clause held, so it is not whole"),
                    Some(format!("Raise the cap: `{flag}`.")),
                ))),
            );
        }
        finished(records, None)
    }

    /// Write an event record within the caps, as [`Recorder::event`]
    /// does; past one, a `truncated` record and a count instead.
    fn take(&mut self, record: AuditRecord) -> Result<(), Refused> {
        // After a `truncated` record nothing more is written but `end`
        // (limits: a pass count that fitted was written after it).
        if self.dropped > 0 {
            return self.full(false);
        }
        if self.events >= self.max_records {
            return self.full(false);
        }
        let digits = self.make_line(&record).map_err(Refused::Write)?;
        let len = self.line.len() as u64;
        if self.bytes.saturating_add(len) > self.max_bytes {
            return self.full(true);
        }
        self.write_line(Some(record), &digits)
            .map_err(Refused::Write)?;
        self.seq += 1;
        self.events += 1;
        self.bytes += len;
        Ok(())
    }
}

/// What the header says the program may reach. A directory is named as the
/// log names files, relative to the directory of the file that was run, so
/// a grant shows no path of the host above the program either.
fn access_of(path: &str, options: &RunOptions) -> AuditAccess {
    let base = base_of(path, &options.imports);
    let dirs = |access: &Access| match access {
        Access::Denied => None,
        Access::Everywhere => Some(Granted::All("*".to_string())),
        Access::Under(dirs) => Some(Granted::These(
            dirs.iter()
                .map(|dir| match shown_under(base.as_deref(), dir) {
                    Some(shown) if shown.is_empty() => ".".to_string(),
                    Some(shown) => shown,
                    None => name_of(dir),
                })
                .collect(),
        )),
    };
    AuditAccess {
        read: dirs(&options.read),
        write: dirs(&options.write),
        env: match &options.env {
            EnvAccess::Denied => None,
            EnvAccess::All => Some(Granted::All("*".to_string())),
            EnvAccess::Names(names) => Some(Granted::These(names.clone())),
        },
        databases: options
            .databases
            .granted
            .iter()
            .map(|database| AuditDatabase {
                name: database.name.clone(),
                access: if database.writes { "write" } else { "read" }.to_string(),
            })
            .collect(),
    }
}

/// The program's files as the log names them (v0.79): relative to the
/// directory of the file that was run (for `sarfar mcp`, the `root`
/// imports come from), the file run itself by its name alone, so a log
/// shows no path of the host above the program. A file outside that
/// directory is named with `..`. `path` is the file run as diagnostics
/// name it.
pub(crate) fn shown_files(
    path: &str,
    files: &[(String, String)],
    imports: &Imports,
) -> Vec<String> {
    let names: Vec<String> = files.iter().map(|(file, _)| file.clone()).collect();
    shown_paths(path, &names, imports)
}

/// The program's files as the review shows them (limits): the file run
/// as it was named, each imported file by its path relative to that
/// file's directory, as named too, never by its host path.
pub(crate) fn review_paths(path: &str, files: &[String], imports: &Imports) -> Vec<String> {
    let dir = Path::new(path).parent().unwrap_or(Path::new(""));
    shown_paths(path, files, imports)
        .into_iter()
        .enumerate()
        .map(|(i, shown)| match (i, imports) {
            (0, _) => path.to_string(),
            (_, Imports::Under(_)) => shown,
            _ => dir.join(&shown).to_string_lossy().replace('\\', "/"),
        })
        .collect()
}

fn shown_paths(path: &str, files: &[String], imports: &Imports) -> Vec<String> {
    let base = base_of(path, imports);
    files
        .iter()
        .enumerate()
        .map(|(i, file)| {
            let file = Path::new(file);
            if i == 0 {
                return name_of(file);
            }
            shown_under(base.as_deref(), file).unwrap_or_else(|| name_of(file))
        })
        .collect()
}

/// The directory the log names files from, resolved.
fn base_of(path: &str, imports: &Imports) -> Option<PathBuf> {
    let real = |p: &Path| crate::paths::canonicalize(p).ok();
    match imports {
        Imports::Under(root) => real(root),
        _ => real(Path::new(path)).and_then(|main| main.parent().map(Path::to_path_buf)),
    }
}

/// `file` relative to `base`; `None` when one cannot be resolved.
fn shown_under(base: Option<&Path>, file: &Path) -> Option<String> {
    relative(base?, &crate::paths::canonicalize(file).ok()?)
}

fn name_of(file: &Path) -> String {
    file.file_name()
        .unwrap_or(file.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// `path` relative to the directory `base`, both resolved, with `/`.
fn relative(base: &Path, path: &Path) -> Option<String> {
    let base: Vec<_> = base.components().collect();
    let path: Vec<_> = path.components().collect();
    let common = base.iter().zip(&path).take_while(|(a, b)| a == b).count();
    // Not even a root in common (another drive): no relative path.
    if common == 0 {
        return None;
    }
    let mut parts: Vec<String> = vec!["..".to_string(); base.len() - common];
    parts.extend(
        path[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    Some(parts.join("/"))
}

fn cannot_write(path: &str, file: &Path, detail: &str) -> Diagnostic {
    Diagnostic::new(
        path,
        "",
        ErrorId::Io,
        Span::point(1, 1),
        format!(
            "cannot write the audit log `{}`: {detail}, so the program did not start",
            file.display()
        ),
        Some("Name a file in a directory that exists and that you may write: `--audit FILE`. A run that asks for a log never runs without one.".to_string()),
    )
}

/// The resolved path of a run's audit log file, which the program may
/// never read or write.
pub(crate) fn guarded_path(options: &RunOptions) -> Option<PathBuf> {
    match &options.audit {
        Some(AuditOptions {
            to: AuditTo::File(file),
            ..
        }) => file.canonicalize().ok(),
        _ => None,
    }
}

// ---------------------------------------------------------------- summary

/// What `sarfar audit summarize` reports about a log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    /// Lines of the log.
    pub records: u64,
    /// Roundings and conversions.
    pub roundings: u64,
    pub conversions: u64,
    pub splits: u64,
    pub allocations: u64,
    pub capabilities: u64,
    pub contract_failures: u64,
    /// Per database, in name order (v0.86). Absent when the program used
    /// none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub databases: Vec<DatabaseTotal>,
    /// The steps a person had to approve (v0.87), by what became of them, in
    /// name order. Absent when the program met none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub approvals: Vec<ApprovalTotal>,
    /// Per rule, in name order.
    pub by_rule: Vec<RuleTotal>,
    /// Per currency, in code order, then `null` for roundings of a
    /// `decimal`, an `int`, or a text.
    pub by_currency: Vec<CurrencyTotal>,
    /// The rounding with the largest difference by size, the first of
    /// equal ones.
    pub largest: Option<Largest>,
    /// From the `end` record: `finished` or `stopped`, or `incomplete`
    /// when the log has no `end` record, or ends with an `aborted` record
    /// of the process that started the worker.
    pub status: String,
    pub diagnostic: Option<String>,
    /// Why the log is incomplete, from its `aborted` record: `memory`,
    /// `cpu_time`, `wall_clock`, `output`, `crashed`, `output_closed`,
    /// `lost`, or `not_started`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Event records the cap left out.
    pub dropped: u64,
    /// Roundings whose difference is `unknown` (v0.79): counted, not in
    /// the sums.
    pub unmeasured: u64,
    /// Whether the log's hash chain holds: `intact`, `not_chained` (a log
    /// of v0.79 or v0.80), or `not_checked` (its key was not given). An
    /// altered log has no summary.
    pub chain: ChainStatus,
    /// The hash the chain ends in, when it was checked.
    pub seal: Option<String>,
}

/// What a log says of one database (v0.86).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatabaseTotal {
    pub database: String,
    /// Statements, those that failed among them.
    pub statements: u64,
    pub failed: u64,
    /// Transactions of `db_transaction`, and how they ended.
    pub transactions: u64,
    pub commits: u64,
    pub rollbacks: u64,
    /// Commits, of transactions and of single statements, that were refused
    /// or got no answer.
    pub commits_failed: u64,
    /// Transactions that did not begin, for want of a connection or
    /// otherwise.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub not_begun: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// How often an approval ended in one way (v0.87).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalTotal {
    /// The `action` of the records.
    pub action: String,
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleTotal {
    pub rule: String,
    pub roundings: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurrencyTotal {
    pub currency: Option<String>,
    pub roundings: u64,
    /// The sum of `result - exact` over its roundings.
    pub sum_of_differences: String,
    /// The sum of their sizes, `|result - exact|`.
    pub sum_of_sizes: String,
    /// Whether both sums are exact. A difference whose decimal does not
    /// end (`1/3`) is added cut toward zero at 40 places, and makes this
    /// `false`: each sum is then within `roundings` times 10^-40 of the
    /// exact one (v0.79).
    pub exact: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Largest {
    pub difference: String,
    pub currency: Option<String>,
    pub file: String,
    pub line: u32,
    pub function: String,
    pub builtin: String,
    pub rule: String,
}

/// Read a log, one JSON record per line, and add up its roundings. A line
/// that is not a record is an error naming its line.
pub fn summarize(text: &str) -> Result<Summary, String> {
    summarize_from(text.as_bytes(), None)
}

/// [`summarize`] for a log read a line at a time, with the key of its
/// chain when it has one. The chain is checked along the way: an altered
/// log is an error naming its first line that does not hold, never a sum.
pub fn summarize_from(mut log: impl BufRead, key: Option<&AuditKey>) -> Result<Summary, String> {
    let mut summary = Summary {
        records: 0,
        roundings: 0,
        conversions: 0,
        splits: 0,
        allocations: 0,
        capabilities: 0,
        contract_failures: 0,
        databases: Vec::new(),
        approvals: Vec::new(),
        by_rule: Vec::new(),
        by_currency: Vec::new(),
        largest: None,
        status: "incomplete".to_string(),
        diagnostic: None,
        reason: None,
        dropped: 0,
        unmeasured: 0,
        chain: ChainStatus::NotChained,
        seal: None,
    };
    let mut sums: Vec<(Option<String>, u64, Sum, Sum)> = Vec::new();
    let mut largest: Option<(Scaled, Largest)> = None;
    let mut ended = false;
    // An `aborted` record (v0.80) is the last of its log: after the
    // worker's records, after its `end` too, or alone when the worker was
    // stopped before it wrote its header.
    let mut aborted = false;
    let mut checker = Checker::new(key, None);
    let mut buffer = Vec::new();
    for index in 0.. {
        let how = next_line(&mut log, &mut buffer).map_err(|err| err.to_string())?;
        if how == Line::None {
            break;
        }
        checker.feed(&buffer, &how);
        if let Some((line, why)) = checker.altered() {
            return Err(format!("line {line}: the log was altered: {why}"));
        }
        if checker.unfinished() {
            summary.reason = Some("unfinished_line".to_string());
            break;
        }
        if how == Line::TooLong {
            return Err(format!("line {}: longer than any audit record", index + 1));
        }
        let line = std::str::from_utf8(&buffer)
            .map_err(|_| format!("line {}: not an audit record: not UTF-8", index + 1))?;
        if line.trim().is_empty() {
            continue;
        }
        let record: AuditRecord = serde_json::from_str(line)
            .map_err(|err| format!("line {}: not an audit record: {err}", index + 1))?;
        // The log's shape (limits): a header first, records numbered one
        // after another, nothing after `end`. A log edited out of that
        // shape is refused, never summed.
        let malformed = |why: &str| format!("line {}: the log is malformed: {why}", index + 1);
        if aborted {
            return Err(malformed("a record follows the `aborted` record"));
        }
        aborted = matches!(record, AuditRecord::Aborted { .. });
        if ended && !aborted {
            return Err(malformed("a record follows the `end` record"));
        }
        match (&record, summary.records) {
            (AuditRecord::Header { .. } | AuditRecord::Aborted { .. }, 0) => {}
            (_, 0) => return Err(malformed("the first record is not the `header`")),
            (AuditRecord::Header { .. }, _) => return Err(malformed("a second `header`")),
            _ => {}
        }
        if record.seq() != summary.records + 1 {
            return Err(malformed(&format!(
                "`seq` is {}, where {} follows the record before: a record was removed, added, or moved",
                record.seq(),
                summary.records + 1
            )));
        }
        ended = matches!(record, AuditRecord::End { .. });
        summary.records += 1;
        let number = |text: &str| {
            Scaled::parse(text).ok_or_else(|| {
                // A hand-edited number can be any length: quote its start.
                let shown: String = text.chars().take(64).collect();
                let more = if shown.len() < text.len() {
                    format!("… ({} bytes)", text.len())
                } else {
                    String::new()
                };
                format!("line {}: `{shown}{more}` is not a number", index + 1)
            })
        };
        let rounding = match record {
            AuditRecord::Rounding {
                file,
                line,
                function,
                builtin,
                rule,
                currency,
                difference,
                ..
            } => Some((file, line, function, builtin, rule, currency, difference)),
            AuditRecord::Conversion {
                file,
                line,
                function,
                builtin,
                rule,
                to,
                difference,
                ..
            } => {
                summary.conversions += 1;
                Some((file, line, function, builtin, rule, Some(to), difference))
            }
            AuditRecord::Split { .. } => {
                summary.splits += 1;
                None
            }
            AuditRecord::Allocate { .. } => {
                summary.allocations += 1;
                None
            }
            AuditRecord::Capability { .. } => {
                summary.capabilities += 1;
                None
            }
            AuditRecord::Database {
                database, error, ..
            } => {
                let total = summary.database(database);
                total.statements += 1;
                total.failed += u64::from(error.is_some());
                None
            }
            AuditRecord::Transaction {
                database, action, ..
            } => {
                let total = summary.database(database);
                match action.as_str() {
                    "begin" => total.transactions += 1,
                    "commit" => total.commits += 1,
                    "rollback" => total.rollbacks += 1,
                    "begin_failed" => total.not_begun += 1,
                    _ => total.commits_failed += 1,
                }
                None
            }
            AuditRecord::Approval { action, .. } => {
                match summary.approvals.iter_mut().find(|t| t.action == action) {
                    Some(total) => total.count += 1,
                    None => summary.approvals.push(ApprovalTotal { action, count: 1 }),
                }
                None
            }
            AuditRecord::ContractFailed { .. } => {
                summary.contract_failures += 1;
                None
            }
            AuditRecord::End {
                status,
                diagnostic,
                dropped,
                ..
            } => {
                summary.status = status;
                summary.diagnostic = diagnostic;
                summary.dropped = dropped;
                None
            }
            // The worker was stopped or ended abnormally: whatever came
            // before, an `end` record too, the log is not whole.
            AuditRecord::Aborted {
                reason, diagnostic, ..
            } => {
                summary.status = "incomplete".to_string();
                summary.diagnostic = Some(diagnostic);
                summary.reason = Some(reason);
                None
            }
            AuditRecord::Header { .. }
            | AuditRecord::Secret { .. }
            | AuditRecord::ContractPassed { .. }
            | AuditRecord::Truncated { .. } => None,
        };
        let Some((file, line, function, builtin, rule, currency, difference)) = rounding else {
            continue;
        };
        summary.roundings += 1;
        match summary.by_rule.iter_mut().find(|r| r.rule == rule) {
            Some(total) => total.roundings += 1,
            None => summary.by_rule.push(RuleTotal {
                rule: rule.clone(),
                roundings: 1,
            }),
        }
        if difference == "unknown" {
            summary.unmeasured += 1;
            // Counted with its currency's roundings, not added (limits).
            match sums.iter_mut().find(|s| s.0 == currency) {
                Some(entry) => entry.1 += 1,
                None => sums.push((currency.clone(), 1, Sum::new(), Sum::new())),
            }
            continue;
        }
        let difference_text = difference;
        let difference = number(&difference_text)?;
        let size = difference.abs();
        match sums.iter_mut().find(|s| s.0 == currency) {
            Some(entry) => {
                entry.1 += 1;
                entry.2.add(&difference);
                entry.3.add(&size);
            }
            None => {
                let (mut sum, mut sizes) = (Sum::new(), Sum::new());
                sum.add(&difference);
                sizes.add(&size);
                sums.push((currency.clone(), 1, sum, sizes));
            }
        }
        let bigger = largest
            .as_ref()
            .is_none_or(|(best, _)| difference.cmp_abs(best).is_gt());
        if bigger {
            largest = Some((
                difference.clone(),
                Largest {
                    difference: difference_text,
                    currency,
                    file,
                    line,
                    function,
                    builtin,
                    rule,
                },
            ));
        }
    }
    let checked = checker.finish();
    summary.chain = match checked.status {
        // Whether the log is whole is `status`; this is about its chain.
        ChainStatus::Incomplete => ChainStatus::Intact,
        status => status,
    };
    summary.seal = checked.seal;
    summary
        .databases
        .sort_by(|a, b| a.database.cmp(&b.database));
    summary.approvals.sort_by(|a, b| a.action.cmp(&b.action));
    summary.by_rule.sort_by(|a, b| a.rule.cmp(&b.rule));
    sums.sort_by(|a, b| match (&a.0, &b.0) {
        (Some(x), Some(y)) => x.cmp(y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    summary.by_currency = sums
        .into_iter()
        .map(|(currency, roundings, sum, sizes)| CurrencyTotal {
            currency,
            roundings,
            exact: sum.exact() && sizes.exact(),
            sum_of_differences: sum.to_text(),
            sum_of_sizes: sizes.to_text(),
        })
        .collect();
    summary.largest = largest.map(|(_, largest)| largest);
    Ok(summary)
}

impl Summary {
    /// The totals of the database called `name`.
    fn database(&mut self, name: String) -> &mut DatabaseTotal {
        let at = self.databases.iter().position(|d| d.database == name);
        let at = at.unwrap_or_else(|| {
            self.databases.push(DatabaseTotal {
                database: name,
                ..DatabaseTotal::default()
            });
            self.databases.len() - 1
        });
        &mut self.databases[at]
    }

    /// The human view of the same struct.
    pub fn render_human(&self) -> String {
        let mut out = format!(
            "{}: {} ({} of them {}), {}, {}, {}, {}\n",
            plural(self.records, "record"),
            plural(self.roundings, "rounding"),
            self.conversions,
            if self.conversions == 1 {
                "a conversion"
            } else {
                "conversions"
            },
            plural(self.splits, "split"),
            plural(self.allocations, "allocation"),
            plural(self.capabilities, "capability use"),
            plural(self.contract_failures, "contract failure")
        );
        out.push_str(&format!("status: {}", self.status));
        if let Some(id) = &self.diagnostic {
            out.push_str(&format!(" ({id})"));
        }
        out.push('\n');
        if let Some(reason) = &self.reason {
            out.push_str(&format!(
                "INCOMPLETE: {}; the log ends where the run was stopped and has no totals\n",
                aborted_reason(reason)
            ));
        }
        if self.dropped > 0 {
            out.push_str(&format!(
                "INCOMPLETE: {} event records were dropped at the record cap\n",
                self.dropped
            ));
        }
        out.push_str(&match (self.chain, &self.seal) {
            (ChainStatus::Intact, Some(seal)) => format!("chain: intact, seal {seal}\n"),
            (ChainStatus::NotChecked, _) => {
                "chain: NOT CHECKED (`sarfar audit verify FILE` says why)\n".to_string()
            }
            _ => "chain: none: whether the log was changed cannot be told\n".to_string(),
        });
        if self.unmeasured > 0 {
            out.push_str(&format!(
                "{} not in the sums: the exact value was too long to record\n",
                plural(self.unmeasured, "rounding")
            ));
        }
        for total in &self.databases {
            out.push_str(&format!(
                "database {}: {} ({} failed), {} ({} committed, {} rolled back)\n",
                crate::db::shown(&total.database, 64),
                plural(total.statements, "statement"),
                total.failed,
                plural(total.transactions, "transaction"),
                total.commits,
                total.rollbacks,
            ));
            if total.not_begun > 0 {
                out.push_str(&format!(
                    "  {} did not begin: see the `transaction` records\n",
                    plural(total.not_begun, "transaction")
                ));
            }
            if total.commits_failed > 0 {
                out.push_str(&format!(
                    "  {} refused or not answered: see the `transaction` records\n",
                    plural(total.commits_failed, "commit")
                ));
            }
        }
        if !self.approvals.is_empty() {
            let totals: Vec<String> = self
                .approvals
                .iter()
                .map(|total| format!("{} {}", total.count, crate::db::shown(&total.action, 64)))
                .collect();
            out.push_str(&format!("approvals: {}\n", totals.join(", ")));
        }
        if !self.by_rule.is_empty() {
            out.push_str("roundings by rule:\n");
            for rule in &self.by_rule {
                out.push_str(&format!("  {}: {}\n", rule.rule, rule.roundings));
            }
        }
        if !self.by_currency.is_empty() {
            out.push_str("rounding differences by currency (result minus exact):\n");
            for total in &self.by_currency {
                let currency = total.currency.as_deref().unwrap_or("(no currency)");
                out.push_str(&format!(
                    "  {currency}: sum {} over {}; sum of sizes {}{}\n",
                    total.sum_of_differences,
                    plural(total.roundings, "rounding"),
                    total.sum_of_sizes,
                    if total.exact {
                        ""
                    } else {
                        " (not exact: fractions cut at 40 places)"
                    }
                ));
            }
        }
        if let Some(largest) = &self.largest {
            out.push_str(&format!(
                "largest single difference: {}{} at {}:{} in {} (`{}`, {})\n",
                largest.difference,
                largest
                    .currency
                    .as_deref()
                    .map(|c| format!(" {c}"))
                    .unwrap_or_default(),
                largest.file,
                largest.line,
                largest.function,
                largest.builtin,
                largest.rule
            ));
        }
        out
    }
}

/// What an `aborted` record's `reason` means, in words.
pub(crate) fn aborted_reason(reason: &str) -> String {
    match reason {
        "memory" => "the worker process passed its hard memory limit".to_string(),
        "cpu_time" => "the worker process passed its hard CPU time limit".to_string(),
        "wall_clock" => "the worker process passed its hard wall-clock limit".to_string(),
        "output" => "the worker process passed its hard output limit".to_string(),
        "crashed" => "the worker process ended abnormally".to_string(),
        "output_closed" => {
            "the output of the command could not be written on, so the run was stopped".to_string()
        }
        "lost" => "how the worker process ended is not known".to_string(),
        "not_started" => "the worker process could not be started".to_string(),
        // No `aborted` record: what a reader of the log found.
        "unfinished_line" => "the last line is not finished".to_string(),
        // A log is data: a reason this version does not know is named
        // by its letters, digits, and `_` only, and cut short.
        other => format!(
            "the worker process was stopped (`{}`)",
            other
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                .take(32)
                .collect::<String>()
        ),
    }
}

fn plural(n: u64, word: &str) -> String {
    if n == 1 {
        format!("1 {word}")
    } else {
        format!("{n} {word}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recorder(file: &str) -> Recorder {
        Recorder {
            sink: Sink::Report(Vec::new()),
            chain: Chain::after(None, None),
            line: Vec::new(),
            files: vec![file.to_string()],
            max_records: u64::MAX,
            max_bytes: u64::MAX,
            strict: false,
            seq: 0,
            events: 0,
            bytes: 0,
            dropped: 0,
            passed: Vec::new(),
            passed_at: std::collections::HashMap::new(),
        }
    }

    /// Texts with every byte JSON escapes, and some it does not.
    fn texts() -> Vec<String> {
        let mut out: Vec<String> = (0u8..=0x7f).map(|b| format!("a{}b", b as char)).collect();
        out.extend(
            [
                "",
                "\"",
                "\\",
                "test \"a \\ b\"",
                "/",
                "<closure>",
                "größe",
                "金額 \u{1f600}",
                "\u{80}\u{2028}\u{feff}",
            ]
            .map(str::to_string),
        );
        // At the length a function's name is cut, and past it.
        out.extend([255, 256, 257, 1000].map(|n| "f".repeat(n)));
        out
    }

    #[test]
    fn a_rounding_written_directly_is_the_one_serde_json_writes() {
        let ratios = [
            (Ratio::from_scaled(37981, 4), Ratio::from_scaled(380, 2)),
            (Ratio::from_scaled(-5, 3), Ratio::from_int(0)),
            (
                Ratio::from_int(10).div(&Ratio::from_int(-3)),
                Ratio::from_scaled(-333, 2),
            ),
            (
                Ratio::from_f64(5e-324).unwrap(),
                Ratio::from_f64(1e300).unwrap(),
            ),
            (Ratio::from_int(i128::MIN), Ratio::from_int(i128::MAX)),
        ];
        let make = |kind: usize, text: &str, which: usize| -> Event {
            let (exact, result) = ratios[which % ratios.len()].clone();
            if kind == 2 {
                return Event::Conversion {
                    builtin: "convert",
                    rule: "HalfEven",
                    from: "EUR",
                    to: "JPY",
                    amount: text.to_string(),
                    rate: "1.08".to_string(),
                    exact,
                    result,
                    shown: text.to_string(),
                };
            }
            Event::Rounding {
                builtin: "round_to",
                rule: "HalfUp",
                named: kind == 0,
                currency: (kind == 0).then_some("EUR"),
                exact,
                result,
                shown: text.to_string(),
            }
        };
        let span = Span::point(7, 1);
        let mut direct = 0;
        for (i, text) in texts().iter().enumerate() {
            for kind in 0..3 {
                let mut recorder = recorder(text);
                recorder.seq = [0, 8, 9, 99, u64::MAX - 1][i % 5];
                let (file, line) = recorder.place(span);
                let mut written = b"kept".to_vec();
                let made = rounding_json(
                    &mut written,
                    recorder.seq + 1,
                    file,
                    line,
                    text,
                    &make(kind, text, i),
                );
                let record = recorder.record_of(span, text, make(kind, text, i));
                let serde = serde_json::to_string(&record).unwrap();
                assert_eq!(made, text.len() <= RECORD_TEXT);
                if made {
                    direct += 1;
                    assert_eq!(
                        std::str::from_utf8(&written).unwrap(),
                        format!("kept{serde}")
                    );
                } else {
                    assert_eq!(written, b"kept");
                    assert!(serde.contains("\"function_cut\":{"));
                }
            }
        }
        assert!(direct > 300, "{direct}");
        // Every other kind goes by `serde_json`.
        let mut out = Vec::new();
        let secret = Event::Secret { builtin: "mask" };
        assert!(!rounding_json(&mut out, 1, "a.sfr", 1, "main", &secret) && out.is_empty());
    }
}
