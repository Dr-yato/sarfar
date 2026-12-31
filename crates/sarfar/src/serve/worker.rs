//! The workers of `sarfar serve`: the one that checks the program before
//! the server listens, and the one that makes a call. What they are told
//! comes on their standard input, never on their command line.

use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use sarfarc::approvals::{ApprovalKey, Approvals, Store};
use sarfarc::audit::AuditHardLimits;
use sarfarc::chain::AuditKey;
use sarfarc::db::Databases;
use sarfarc::diagnostics::ErrorId;
use sarfarc::entry::{CallReport, CallStatus, EntriesReport};
use sarfarc::paths::{withhold, withhold_bytes, Withheld};
use sarfarc::sources::Snapshot;
use sarfarc::{
    io_diagnostic, render_human, Access, Asked, AuditOptions, AuditTo, CallName, Diagnostic,
    EnvAccess, RunOptions, Span,
};

use super::mcp::{note, tools};
use super::openapi::openapi;
use crate::{hard, os, sandbox, scan};

/// What a file or directory grant is, on the way to a worker.
#[derive(Clone, Serialize, Deserialize)]
pub enum Grant {
    Denied,
    All,
    These(Vec<String>),
}

impl Grant {
    pub fn of(access: &Access) -> Grant {
        match access {
            Access::Denied => Grant::Denied,
            Access::Everywhere => Grant::All,
            // As the command line gave them: text.
            Access::Under(dirs) => Grant::These(
                dirs.iter()
                    .map(|dir| dir.to_string_lossy().into_owned())
                    .collect(),
            ),
        }
    }

    fn access(&self) -> Access {
        match self {
            Grant::Denied => Access::Denied,
            Grant::All => Access::Everywhere,
            Grant::These(dirs) => Access::Under(dirs.iter().map(PathBuf::from).collect()),
        }
    }
}

/// A file no program may see, and what it holds.
#[derive(Clone, Serialize, Deserialize)]
pub struct SecretFile {
    pub file: String,
    /// The key in hexadecimal digits, or the token.
    pub holds: String,
}

/// What every worker of a server is told first, on its standard input:
/// the command line of the server as data, and the program. The key and
/// the token are in it so that the worker can withhold them, and nowhere
/// else: not on its command line, not in its environment.
#[derive(Clone, Serialize, Deserialize)]
pub struct Terms {
    pub file: String,
    pub numbers: bool,
    pub private_errors: bool,
    pub strict: bool,
    pub max_steps: Option<u64>,
    pub max_memory: Option<u64>,
    pub max_output: Option<u64>,
    pub max_source: Option<u64>,
    pub read: Grant,
    pub write: Grant,
    pub env: Grant,
    /// Without their passwords, which the worker reads where the grants say.
    pub databases: Databases,
    pub hard: Option<AuditHardLimits>,
    pub audit_dir: Option<String>,
    pub audit_records: u64,
    pub audit_bytes: u64,
    pub audit_key: Option<SecretFile>,
    pub token: Option<SecretFile>,
    /// The directory of approvals and the key they are checked with.
    pub approvals: Option<(String, SecretFile)>,
    pub sandbox: sandbox::Mode,
    /// The program; absent for the worker that loads it.
    pub snapshot: Option<Snapshot>,
}

/// One call, as its worker is told it: a line, then the body.
#[derive(Serialize, Deserialize)]
pub struct Ask {
    pub entry: String,
    /// The server's id of the call.
    pub id: String,
    /// The file of the call's audit log.
    pub audit: Option<String>,
    /// The client's `X-Request-Id`.
    pub request: Option<String>,
    pub wall_seconds: u64,
    /// The call is one of a tool ([`super::mcp`]): the answer is written
    /// for a program that reads it to a model.
    pub tool: bool,
}

impl Terms {
    /// The options of a call, and before anything of the program is read:
    /// from here on this process gives no program the key, the token, or
    /// the logs of other calls.
    fn enter(&self) -> Result<RunOptions, String> {
        let audit_key = match &self.audit_key {
            Some(key) => Some(AuditKey::from_hex(&key.holds, Path::new(&key.file))?),
            None => None,
        };
        if let Some(token) = &self.token {
            withhold(Path::new(&token.file), Withheld::Token);
            withhold_bytes(&Arc::from(token.holds.as_bytes()), Withheld::Token);
        }
        if let Some(dir) = &self.audit_dir {
            withhold(Path::new(dir), Withheld::Logs);
        }
        let store = match &self.approvals {
            Some((dir, key)) => {
                let key = ApprovalKey::from_hex(&key.holds, Path::new(&key.file))?;
                Some(
                    Store::open(Path::new(dir), key)
                        .map_err(|why| format!("the directory of approvals `{dir}`: {why}"))?,
                )
            }
            None => None,
        };
        // A password that is gone since the server started is an `Err` of the
        // call that needs it.
        let mut databases = self.databases.clone();
        // The server says what is missing, when it starts.
        sandbox::quiet();
        let _ = databases.prepare();
        Ok(RunOptions {
            databases,
            approvals: Approvals::from(store),
            read: self.read.access(),
            write: self.write.access(),
            env: match &self.env {
                Grant::Denied => EnvAccess::Denied,
                Grant::All => EnvAccess::All,
                Grant::These(names) => EnvAccess::Names(names.clone()),
            },
            max_steps: self.max_steps,
            max_memory: self.max_memory,
            max_output: self.max_output,
            max_source: self.max_source,
            strict: self.strict,
            audit_key,
            audit_hard: self.hard.clone(),
            sandbox: self.sandbox.sandbox(true),
            ..RunOptions::default()
        })
    }
}

/// `value` as one line of JSON.
pub fn line(value: &impl Serialize) -> Vec<u8> {
    let mut text = serde_json::to_vec(value).unwrap_or_default();
    text.push(b'\n');
    text
}

/// Read one line of JSON from standard input. `None` when there is none.
fn read_line<T: serde::de::DeserializeOwned>(input: &mut impl BufRead) -> Option<T> {
    let mut text = Vec::new();
    input.read_until(b'\n', &mut text).ok()?;
    serde_json::from_slice(&text).ok()
}

fn internal(job: &str) -> i32 {
    eprintln!("error: `{job}` is internal: `sarfar serve` starts its own workers");
    2
}

/// What the worker that checked the program answers.
#[derive(Serialize, Deserialize)]
pub struct Loaded {
    /// Not empty: the program is not served.
    pub diagnostics: Vec<Diagnostic>,
    pub names: Vec<String>,
    /// The body of `GET /entries`.
    pub entries: String,
    /// The body of `GET /openapi.json`.
    pub openapi: String,
    /// The tools of `tools/list`, as compact JSON.
    pub tools: String,
    pub snapshot: Option<Snapshot>,
}

/// `sarfar __worker ... __serve-load`: check the program named by the
/// [`Terms`] on standard input, and write a [`Loaded`].
pub fn work_load() -> i32 {
    let mut input = std::io::stdin().lock();
    let Some(terms) = read_line::<Terms>(&mut input) else {
        return internal(hard::SERVE_LOAD_JOB);
    };
    let Ok(options) = terms.enter() else {
        return internal(hard::SERVE_LOAD_JOB);
    };
    let service = sarfarc::paths::read_text(Path::new(&terms.file))
        .map_err(|err| vec![io_diagnostic(&terms.file, &err.to_string())])
        .and_then(|source| sarfarc::load_service(&terms.file, &source, &options, terms.numbers));
    let loaded = match service {
        Err(diagnostics) => Loaded {
            diagnostics,
            names: Vec::new(),
            entries: String::new(),
            openapi: String::new(),
            tools: String::new(),
            snapshot: None,
        },
        Ok(service) => {
            let openapi = openapi(
                &service.entries,
                &service.snapshot,
                terms.token.is_some(),
                terms.numbers,
            );
            Loaded {
                names: service.entries.iter().map(|e| e.name.clone()).collect(),
                openapi: format!("{openapi:#}\n"),
                tools: tools(&service.entries, service.read_only).to_string(),
                entries: serde_json::to_string_pretty(&EntriesReport {
                    ok: true,
                    entries: service.entries,
                    diagnostics: Vec::new(),
                })
                .map_or_else(|_| "null".to_string(), |text| text + "\n"),
                diagnostics: Vec::new(),
                snapshot: Some(service.snapshot),
            }
        }
    };
    let mut out = std::io::stdout().lock();
    match out.write_all(&line(&loaded)).and_then(|()| out.flush()) {
        Ok(()) => 0,
        Err(_) => 2,
    }
}

/// The HTTP status of a call's report. 503 says that nothing ran, so the
/// call can be sent again; 500 that the program ran, or may have. 409 and
/// 403 are a call that ran up to a step a person has to approve: nobody did
/// yet, or they said no.
fn http_status(report: &CallReport, body_is_json: bool) -> u16 {
    match report.status {
        CallStatus::Returned | CallStatus::ReturnedErr => 200,
        CallStatus::Refused if report.diagnostics[0].id == ErrorId::NotAnEntry.code() => 404,
        CallStatus::Refused if body_is_json => 422,
        CallStatus::Refused => 400,
        CallStatus::Failed | CallStatus::Stopped => 500,
        CallStatus::NeedsApproval => 409,
        CallStatus::Denied => 403,
        // The program was checked, and its grants compared, when the server
        // started: what is missing now (the directory of the logs, a
        // granted directory) went away since.
        CallStatus::DoesNotCheck | CallStatus::DoesNotStart | CallStatus::CannotBeRead => 503,
    }
}

/// Every status [`http_status`] gives.
const CALL_STATUSES: [u16; 8] = [200, 400, 403, 404, 409, 422, 500, 503];

/// The most bytes of what a program printed that go into the server's log:
/// half of what the server takes of a worker's standard error.
const MAX_PRINTED: usize = super::WORKER_STDERR as usize / 2;

/// `report` for a client that is not to see how the program works
/// (`--private-errors`), and what the server's log says in its place: what
/// the program printed, and the diagnostics of a call that failed. What a
/// caller did wrong it is still told, but not in which file. Of a program
/// that prints a lot the log has the start and how much is left out, so
/// that there is room for why the call failed. `call` is the id of a call
/// whose client sees no header of the answer.
pub fn made_private(report: &mut CallReport, call: Option<&str>) -> String {
    let mut log = std::mem::take(&mut report.stdout);
    let cut = (0..=MAX_PRINTED.min(log.len()))
        .rev()
        .find(|at| log.is_char_boundary(*at))
        .unwrap_or(0);
    let left_out = log.len() - cut;
    log.truncate(cut);
    if !log.is_empty() && !log.ends_with('\n') {
        log.push('\n');
    }
    if left_out > 0 {
        log.push_str(&format!(
            "({left_out} more bytes of what the program printed are left out)\n"
        ));
    }
    report.capabilities.clear();
    // A call that waits for a person is no failure: the client learns that,
    // and the digest to ask about, and the question stays inside.
    if let Some(approval) = &mut report.approval {
        approval.request = None;
        let message = match report.status {
            CallStatus::Denied => "a person said no to a step of this call",
            _ => "the call stopped at a step that a person has to approve; make the same call again once it is approved",
        };
        log.push_str(&render_human(&report.diagnostics));
        for diagnostic in &mut report.diagnostics {
            diagnostic.message = message.to_string();
            diagnostic.suggested_fix = Some("Give the operator of the server the digest in `approval` of this answer: it names the question.".to_string());
            diagnostic.snippet = String::new();
            diagnostic.span = Span::point(1, 1);
        }
    } else if !report.ok && report.status != CallStatus::Refused {
        log.push_str(&render_human(&report.diagnostics));
        for diagnostic in &mut report.diagnostics {
            diagnostic.message =
                "the call failed; the log of the server says why, under the id of this call"
                    .to_string();
            diagnostic.suggested_fix = Some(match call {
                None => "Give the operator of the server the `Sarfar-Call` header of this answer."
                    .to_string(),
                Some(call) => {
                    format!("Give the operator of the server the id of this call: {call}")
                }
            });
            diagnostic.snippet = String::new();
            diagnostic.span = Span::point(1, 1);
            diagnostic.expected_type = None;
            diagnostic.actual_type = None;
            diagnostic.missing_case = None;
        }
    }
    for diagnostic in &mut report.diagnostics {
        diagnostic.file.clear();
    }
    log
}

/// `sarfar __worker ... __serve-call`: on standard input the [`Terms`], a
/// line with the entry that is likely to be called, and, whenever it
/// comes, an [`Ask`] with the body of the request after it. On standard
/// output a line with the HTTP status, the call's own status, and the seal
/// of its log or `-`; for a tool's call a line with what the model is told
/// first; then the report. A worker whose input ends without
/// an `Ask` ends too, so none outlives its server for long.
pub fn work_call() -> i32 {
    let mut input = std::io::stdin().lock();
    let Some(terms) = read_line::<Terms>(&mut input) else {
        return internal(hard::SERVE_JOB);
    };
    let Some(snapshot) = terms.snapshot.clone() else {
        return internal(hard::SERVE_JOB);
    };
    let options = match terms.enter() {
        Ok(options) => options,
        // For the server's log, which is where it is looked for.
        Err(why) => {
            eprintln!("error: a call cannot be made: {why}");
            return 2;
        }
    };
    let likely: Option<String> = read_line(&mut input).unwrap_or_default();
    drop(input);
    let mut body_is_json = false;
    let mut tool = None;
    let report = sarfarc::call_when_asked(
        Arc::new(snapshot),
        likely.as_deref(),
        &options,
        terms.numbers,
        || {
            let mut input = std::io::stdin().lock();
            let ask: Ask = read_line(&mut input)?;
            // Its time runs from now on.
            os::wall_alarm(ask.wall_seconds);
            // The server has made sure that it is text. A worker that cannot
            // read it ends without an answer, and the server says so.
            let mut arguments = String::new();
            input.read_to_string(&mut arguments).ok()?;
            body_is_json = serde_json::from_str::<serde::de::IgnoredAny>(&arguments).is_ok();
            tool = ask.tool.then(|| ask.id.clone());
            Some(Asked {
                arguments,
                audit: ask.audit.map(|file| AuditOptions {
                    to: AuditTo::File(PathBuf::from(file)),
                    max_records: terms.audit_records,
                    max_bytes: terms.audit_bytes,
                }),
                name: Some(CallName {
                    id: ask.id,
                    request: ask.request,
                }),
                function: ask.entry,
            })
        },
    );
    let Some(mut report) = report else {
        return 0;
    };
    let http = http_status(&report, body_is_json);
    // What went away on the server's machine is no matter of a model's, and
    // would name a path of it.
    if terms.private_errors || (tool.is_some() && http == 503) {
        eprint!("{}", made_private(&mut report, tool.as_deref()));
    }
    let answer = if tool.is_some() {
        let note = note(&mut report, terms.approvals.is_some());
        let note = serde_json::Value::from(note);
        format!("{note}\n{}", report_line(&report))
    } else {
        report_body(&report)
    };
    let head = format!(
        "{http} {} {}\n",
        status_word(report.status),
        report.audit_seal.as_deref().unwrap_or("-")
    );
    let mut out = std::io::stdout().lock();
    let written = out
        .write_all(head.as_bytes())
        .and_then(|()| out.write_all(answer.as_bytes()))
        .and_then(|()| out.flush());
    match written {
        Ok(()) => 0,
        Err(_) => 2,
    }
}

/// The body of a call's answer: byte for byte what `sarfar call --output
/// json` prints.
pub fn report_body(report: &CallReport) -> String {
    crate::call_json(report, None, None, None, true) + "\n"
}

/// The same report on one line, for a message of the Model Context
/// Protocol.
pub fn report_line(report: &CallReport) -> String {
    crate::call_json(report, None, None, None, false)
}

/// A call's status as its report writes it.
pub fn status_word(status: CallStatus) -> String {
    serde_json::to_value(status)
        .ok()
        .and_then(|word| word.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// What a worker answered.
pub struct Answered {
    pub http: u16,
    pub status: String,
    pub seal: Option<String>,
    /// For a tool's call: what the model is told before the report.
    pub note: String,
    pub body: Vec<u8>,
}

/// What a worker wrote, taken apart; `tool` when the call was one of a
/// tool. `None` when it is anything but a whole answer.
pub fn worker_answer(mut bytes: Vec<u8>, tool: bool) -> Option<Answered> {
    let end = bytes.iter().take(256).position(|byte| *byte == b'\n')?;
    let head = std::str::from_utf8(&bytes[..end]).ok()?.to_string();
    let mut words = head.split(' ');
    let (http, status, seal) = (words.next()?, words.next()?, words.next()?);
    let http = http.parse().ok().filter(|n| CALL_STATUSES.contains(n))?;
    let seal = match seal {
        "-" => None,
        seal => Some(sarfarc::chain::parse_seal(seal)?),
    };
    bytes.drain(..=end);
    let mut note = String::new();
    if tool {
        let end = bytes.iter().position(|byte| *byte == b'\n')?;
        note = serde_json::from_slice(&bytes[..end]).ok()?;
        bytes.drain(..=end);
        // One message is one line.
        if bytes.contains(&b'\n') {
            return None;
        }
    }
    let whole = bytes.first() == Some(&b'{') && scan::whole_value(&bytes);
    whole.then(|| Answered {
        http,
        status: status.to_string(),
        seal,
        note,
        body: bytes,
    })
}
