//! `sarfar mcp` (v0.44): a Model Context Protocol server over stdio, so AI
//! agents can check, run, test, format, and look up SARFAR code. Since
//! v0.57 they can also list a file's symbols and ask for the type, the
//! definition, and the references of the name at a position.
//!
//! Transport: one JSON-RPC 2.0 message per line on stdin and stdout. Only
//! responses are written to stdout; logs go to stderr. Program output is
//! always collected, never streamed, so it cannot reach the protocol stream.
//! The server exits with 0 when stdin ends. It opens no network listener.
//!
//! Protocol revisions: the current one, 2026-07-28, has no handshake: every
//! request names its version in `_meta`. Older clients open with
//! `initialize` (2024-11-05 to 2025-11-25). This server speaks both, as the
//! 2026-07-28 revision allows ("dual-era"): a request with
//! `_meta["io.modelcontextprotocol/protocolVersion"]` is served on its own,
//! and `initialize` agrees on a handshake revision for the rest of the
//! process.
//!
//! Sandboxing: tools take the program as text. They read no file except
//! imports, and those only under the `root` the call names. A run gets no
//! standard input, no arguments, a step limit, and file access only when
//! the call grants it (the `--allow-read` / `--allow-write` model of v0.18).
//!
//! Workers (v0.80): the server itself reads no request. Every line it is
//! sent goes, as it came, to a worker process of its own ([`crate::hard`])
//! under hard limits on memory, CPU time, and elapsed time; the worker
//! reads the line (strictly first, [`crate::strict`]), does what it asks,
//! and writes the reply, which the server passes on after checking that
//! it is one whole JSON value within the result cap. The server keeps one
//! bit between requests, whether a client has opened with `initialize`.
//! When a worker is stopped or dies, the server answers in its place:
//! a tool call with a result in the tool's own shape that holds
//! `SFR-E0112` or `SFR-E0113`, anything else with a JSON-RPC error; the
//! little it needs for that (the `id`, the method, the tool's name) it
//! finds without building the request ([`crate::scan`]). A request line
//! longer than the request cap is dropped unread.

use std::io::{self, BufRead, Read, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use crate::hard::{self, Hard};
use crate::sandbox::Mode;
use crate::scan;
use sarfarc::approvals::{ApprovalKey, Approvals, Store};
use sarfarc::audit::AuditHardLimits;
use sarfarc::chain::{AuditKey, ChainedRecord};
use sarfarc::review::HardReviewLimits;

use sarfarc::package::{self, Graph, LockCheck, LockNote, LockStatus};
use sarfarc::{
    check_source_with, definition_at_with, file_symbols_with, format_source, references_at_with,
    report_exit_code, run_source_with, test_source_with, type_at_with, Access, AuditOptions,
    AuditTo, Diagnostic, EnvAccess, FileSymbol, Imports, Input, Interface, Location, Report,
    RunOptions, Sandbox, Span, TestReport, DEFAULT_AUDIT_RECORDS, DEFAULT_MCP_MEMORY,
    DEFAULT_MCP_OUTPUT, DEFAULT_MCP_STEPS, DEFAULT_STRICT_SOURCE, VERSION,
};
use serde_json::{json, Map, Value};

/// Every revision this server speaks, newest first. The first has no
/// handshake; the others open with `initialize`.
const SUPPORTED: [&str; 5] = [
    "2026-07-28",
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];
/// What `initialize` answers when the client asks for a revision this
/// server does not have: the newest one with a handshake.
const LATEST_HANDSHAKE: &str = "2025-11-25";

const PROTOCOL_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";

/// JSON-RPC error codes, and MCP's for an unsupported revision.
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const INTERNAL_ERROR: i64 = -32603;
const UNSUPPORTED_PROTOCOL_VERSION: i64 = -32022;

/// Steps a run, or each test, may take unless the call says otherwise.
const DEFAULT_MAX_STEPS: u64 = DEFAULT_MCP_STEPS;
/// The most a call may ask for, a hundred times the default, so one call
/// stays bounded.
const MAX_MAX_STEPS: u64 = 1_000_000_000;
/// The most memory or output a call may allow: 4 GiB.
const MAX_MAX_BYTES: u64 = 4 << 30;
/// The most audit records a call may ask for.
const MAX_AUDIT_RECORDS: u64 = 1_000_000;
/// Program output returned per run or per test. More is cut, and the cut
/// is marked in the text.
const MAX_OUTPUT_BYTES: usize = 64 * 1024;
/// How long a client may cache `tools/list` and `server/discover`: the
/// tools change only with the binary.
const CACHE_TTL_MS: u64 = 3_600_000;

/// The diagnostics registry, for `sarfar_explain`.
const DIAGNOSTICS_MD: &str = include_str!("../../../docs/diagnostics.md");

/// What the server tells the model about itself.
const INSTRUCTIONS: &str = "Tools for SARFAR, a statically typed programming language (`.sfr` files). Pass the program text as `source`. sarfar_check parses, type-checks, and ownership-checks it; sarfar_run runs it with a step limit, `input` as its standard input, and no file access unless the call grants it; sarfar_call calls one of its `@entry` functions with the arguments as a JSON object and returns the result as JSON, and sarfar_entries lists those functions with their parameter types, JSON Schemas, and contracts; sarfar_test runs its `test` blocks; sarfar_fmt prints it in canonical form; sarfar_explain describes an SFR-E diagnostic id; sarfar_symbols lists its declarations with their signatures; sarfar_type_at, sarfar_definition, and sarfar_references take a 1-based `line` and `column` (columns count Unicode scalars) and give the type, the declaration, and the uses of what is there. Diagnostics are JSON with stable ids, spans, and suggested fixes. Imports are read only under `root`, a directory the call names.";

/// The CPU seconds of the worker of one request unless the server was
/// started with `--hard-seconds`: [`hard::SECONDS_BASE`] for loading and
/// checking and as much again for running, where the default 10,000,000
/// steps of a run take about 10 seconds at the slowest documented step.
const DEFAULT_HARD_SECONDS: u64 = 2 * hard::SECONDS_BASE;
/// The longest request line the server takes (`--max-request`): 128 MiB.
/// One number for everything a request holds: the 64 MiB the arguments of
/// a `sarfar_call` may be, the 16 MiB of a source, an `input`, and what
/// writing them as JSON adds. The server holds a line once and builds
/// nothing from it.
const DEFAULT_MAX_REQUEST: u64 = 128 << 20;
/// The largest reply the server passes on (`--max-result`): 16 MiB.
const DEFAULT_MAX_RESULT: u64 = 16 << 20;
/// What the server keeps of a worker's standard error, for its own.
const WORKER_STDERR: u64 = 64 * 1024;
/// The longest `path` and function name a result the server writes
/// itself names.
const MAX_SHOWN_NAME: usize = 1024;
/// The most requests of a batch the server answers one by one when the
/// batch's worker was stopped; a longer batch gets one answer.
const MAX_STOPPED_BATCH: usize = 1000;

/// What the person who starts the server decides. No request changes it.
struct Config {
    hard_memory: u64,
    hard_seconds: u64,
    max_request: u64,
    max_result: u64,
    /// The file with the key of the audit logs the server returns.
    audit_key_file: Option<PathBuf>,
    /// Where a person's approvals are found: the server's to say, and no
    /// client's.
    approvals: crate::approve::Flags,
    sandbox: Mode,
}

impl Config {
    fn read(args: &[String]) -> Result<Config, String> {
        let mut config = Config {
            hard_memory: hard::default_memory(DEFAULT_MCP_MEMORY, DEFAULT_STRICT_SOURCE),
            hard_seconds: DEFAULT_HARD_SECONDS,
            max_request: DEFAULT_MAX_REQUEST,
            max_result: DEFAULT_MAX_RESULT,
            audit_key_file: None,
            approvals: crate::approve::Flags::default(),
            sandbox: Mode::On,
        };
        let mut given: Vec<&str> = Vec::new();
        let mut index = 0;
        while index < args.len() {
            let arg = &args[index];
            let mut found = config.approvals.flag(arg, args, &mut index)?;
            for flag in [
                "--hard-memory",
                "--hard-seconds",
                "--max-request",
                "--max-result",
                "--audit-key-file",
                "--sandbox",
            ] {
                let Some(value) = crate::flag_value(flag, arg, args, &mut index)? else {
                    continue;
                };
                crate::once(flag, given.contains(&flag))?;
                given.push(flag);
                found = true;
                if flag == "--audit-key-file" {
                    config.audit_key_file = Some(PathBuf::from(value));
                    break;
                }
                if flag == "--sandbox" {
                    config.sandbox = Mode::parse(&value)?;
                    break;
                }
                if flag == "--hard-seconds" {
                    config.hard_seconds = crate::positive(flag, &value, "seconds")?;
                    break;
                }
                let bytes = sarfarc::parse_bytes(&value).map_err(|e| format!("`{flag}`: {e}"))?;
                match flag {
                    "--hard-memory" => {
                        config.hard_memory = hard::at_least_min_memory(bytes, &value)?
                    }
                    "--max-request" => config.max_request = bytes,
                    _ => config.max_result = bytes,
                }
                break;
            }
            if !found {
                return Err(format!(
                    "unexpected argument `{arg}` (`sarfar mcp` takes `--hard-memory BYTES`, `--hard-seconds N`, `--max-request BYTES`, `--max-result BYTES`, `--audit-key-file FILE`, `--approvals DIR`, `--approval-key-file FILE`, and `--sandbox MODE`; see docs/mcp.md)"
                ));
            }
            index += 1;
        }
        Ok(config)
    }

    /// The hard limits of the worker of every request: the server's.
    /// Nothing in a request changes them.
    fn limits(&self) -> Hard {
        Hard {
            memory: Some(self.hard_memory),
            seconds: Some(self.hard_seconds),
            wall: Some(self.hard_seconds.saturating_mul(hard::WALL_FACTOR)),
            // The reply, and the line before it that says whether the
            // client has opened the session.
            output: Some(self.max_result.saturating_add(2)),
        }
    }
}

/// Serve until stdin ends. Returns the process exit code, or a usage
/// error for arguments that are not the server's.
pub fn serve(args: &[String]) -> Result<i32, String> {
    let config = Config::read(args)?;
    if let Some(file) = &config.audit_key_file {
        let key = AuditKey::read(file).map_err(|why| {
            format!(
                "`--audit-key-file`: cannot take a key from `{}`: {why}",
                file.display()
            )
        })?;
        let _ = AUDIT_KEY.set(key);
    }
    if let Some(store) = config.approvals.store()?.map_err(|d| d.message)? {
        let _ = STORE.set(store);
    }
    // What the sandbox of a call lacks here is said once. No tool call
    // grants a database; this is for one that grants files.
    if let Some(sandbox) = config.sandbox.sandbox(true) {
        let lacks = (sandbox.missing)(&RunOptions {
            read: Access::Everywhere,
            ..RunOptions::default()
        });
        if sandbox.required {
            if let Err(diagnostic) = sarfarc::sandbox_held("<sarfar mcp>", lacks) {
                eprint!("{}", sarfarc::render_human(&[*diagnostic]));
                return Ok(1);
            }
        } else if cfg!(target_os = "linux") && !lacks.is_empty() {
            eprintln!("{}", crate::sandbox::note(&lacks));
        }
    }
    eprintln!("sarfar mcp {VERSION}: serving the Model Context Protocol on stdin and stdout");
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut initialized = false;
    loop {
        let mut line = Vec::new();
        let reply = match read_line(&mut input, config.max_request, &mut line) {
            Ok(Line::End) => return Ok(0),
            Ok(Line::Message) if line.trim_ascii().is_empty() => None,
            Ok(Line::Message) => answer(&config, &mut initialized, Arc::new(line)),
            // Never read, so it has no id to answer by.
            Ok(Line::TooLong(bytes)) => Some(
                error_response(
                    Value::Null,
                    RpcError::new(
                        INVALID_REQUEST,
                        format!(
                            "Invalid Request: the message is {bytes} bytes long, over the limit of {} bytes of one request (`sarfar mcp --max-request`); it was not read",
                            config.max_request
                        ),
                    ),
                )
                .to_string(),
            ),
            Err(err) => {
                eprintln!("sarfar mcp: cannot read stdin: {err}");
                return Ok(1);
            }
        };
        if let Some(reply) = reply {
            let mut out = io::stdout().lock();
            let _ = writeln!(out, "{reply}");
            let _ = out.flush();
        }
    }
}

/// What [`read_line`] found.
enum Line {
    /// The input ended.
    End,
    /// A line, in the buffer.
    Message,
    /// A line of this many bytes, more than the cap: read to its end and
    /// dropped.
    TooLong(u64),
}

/// Read one line into `line`, holding at most `cap` bytes of it: a longer
/// line is read to its end in the reader's own blocks and not kept, so a
/// request of any length costs a fixed amount of memory.
fn read_line(input: &mut impl BufRead, cap: u64, line: &mut Vec<u8>) -> io::Result<Line> {
    line.clear();
    let mut total: u64 = 0;
    loop {
        let available = match input.fill_buf() {
            Ok(available) => available,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        };
        let (take, ended) = match available.iter().position(|byte| *byte == b'\n') {
            Some(at) => (at + 1, true),
            None => (available.len(), available.is_empty()),
        };
        total += take as u64;
        if total <= cap {
            line.extend_from_slice(&available[..take]);
        } else {
            // Give the kept part back at once: it is not needed.
            *line = Vec::new();
        }
        input.consume(take);
        if ended {
            return Ok(match total {
                0 => Line::End,
                total if total > cap => Line::TooLong(total),
                _ => Line::Message,
            });
        }
    }
}

/// Answer one request line from a worker of its own: what the worker
/// wrote, or, when it was stopped or died, an answer in its place.
/// `None` for a line that gets no reply (a notification).
fn answer(config: &Config, initialized: &mut bool, line: Arc<Vec<u8>>) -> Option<String> {
    let limits = config.limits();
    // What the worker is told besides the line: whether the session is
    // open, and the hard limits a strict review lists.
    let shown = Hard {
        output: Some(config.max_result),
        ..limits
    };
    // And the key of the audit logs, in the same pipe: never on its
    // command line or in its environment.
    let key = AUDIT_KEY
        .get()
        .map(|key| json!({"key": key.expose_hex(), "file": key.file().to_string_lossy()}));
    let approvals = STORE.get().map(|store| {
        let key = store.key();
        json!({"dir": store.dir().to_string_lossy(), "key": key.expose_hex(), "file": key.file().to_string_lossy()})
    });
    let head = json!({
        "initialized": *initialized,
        "review_hard": shown.review(),
        "audit_key": key,
        "approvals": approvals,
        "sandbox": config.sandbox,
    });
    let ended = hard::run(hard::Job {
        args: vec![hard::REQUEST_JOB.to_string()],
        hard: limits,
        input: hard::Input::Bytes(vec![
            Arc::new(format!("{head}\n").into_bytes()),
            Arc::clone(&line),
        ]),
        stdout: hard::Relay::Keep,
        stdout_cap: limits.output,
        stderr_cap: Some(WORKER_STDERR),
        stderr_stops: false,
    });
    // What a worker says on standard error (a panic's message) goes to
    // the server's log, never into the protocol stream.
    if !ended.stderr.is_empty() {
        let _ = io::stderr().lock().write_all(&ended.stderr);
    }
    let what = "this request";
    let stop = match &ended.end {
        hard::End::Exited(0) => match worker_reply(ended.stdout) {
            Some((opened, reply)) => {
                *initialized = opened;
                return reply;
            }
            None => hard::no_answer(what),
        },
        hard::End::Exited(code) => hard::exit_stop(what, *code),
        // The worker's standard output is the reply.
        hard::End::Output(hard::Stream::Stdout, _) => hard::Stop {
            id: sarfarc::diagnostics::ErrorId::HardLimit,
            reason: "output",
            message: format!(
                "the result of {what} is larger than {} bytes, the most `sarfar mcp` returns for one request, so none of it is returned",
                config.max_result
            ),
            fix: format!(
                "Ask for less in one request: a shorter `source`, fewer tests (`filter`), less output from the program, or fewer audit records (`audit_max_records`). The server's operator can raise the limit: `sarfar mcp --max-result {}`.",
                config.max_result.saturating_mul(2)
            ),
        },
        end => end
            .stop(what, &limits, hard::Reader::Mcp)
            .unwrap_or_else(|| hard::exit_stop(what, -1)),
    };
    stopped_reply(&line, &stop)
}

/// What a worker wrote, taken apart: a line that says whether the session
/// is open (`1` or `0`), then the reply, one whole JSON value on one
/// line, or nothing for a request that gets no reply. `None` when it is
/// anything else. The reply is checked without being built
/// ([`scan::whole_value`]), so the check costs no memory.
fn worker_reply(mut bytes: Vec<u8>) -> Option<(bool, Option<String>)> {
    let opened = match bytes.get(..2)? {
        b"1\n" => true,
        b"0\n" => false,
        _ => return None,
    };
    bytes.drain(..2);
    if bytes.is_empty() {
        return Some((opened, None));
    }
    if bytes.pop() != Some(b'\n') || bytes.contains(&b'\n') {
        return None;
    }
    if !matches!(bytes.first(), Some(b'{' | b'[')) || !scan::whole_value(&bytes) {
        return None;
    }
    Some((opened, Some(String::from_utf8(bytes).ok()?)))
}

/// The worker of one request line (`sarfar __worker ... __request`). On
/// standard input: one line of JSON about the session, `{"initialized",
/// "review_hard"}`, then the request line as the client sent it. On
/// standard output: `1` or `0` on a line (whether the session is open
/// afterwards), then the reply on a line, if the request gets one.
/// Returns the exit code: 0 when all of it was written.
pub fn work() -> i32 {
    let mut input = Vec::new();
    if io::stdin().lock().read_to_end(&mut input).is_err() {
        return 2;
    }
    let internal = || {
        eprintln!(
            "error: `{}` is internal: the `sarfar mcp` server starts its own workers",
            hard::REQUEST_JOB
        );
        2
    };
    let Some(end) = input.iter().position(|byte| *byte == b'\n') else {
        return internal();
    };
    let Ok(head) = serde_json::from_slice::<Value>(&input[..end]) else {
        return internal();
    };
    let Some(initialized) = head["initialized"].as_bool() else {
        return internal();
    };
    if let Ok(limits) = serde_json::from_value::<HardReviewLimits>(head["review_hard"].clone()) {
        let _ = REVIEW_HARD.set(limits);
    }
    // Before anything of the request is read: from here on no program and
    // no import can read the key's file.
    match (
        head["audit_key"]["key"].as_str(),
        head["audit_key"]["file"].as_str(),
    ) {
        (Some(key), Some(file)) => match AuditKey::from_hex(key, Path::new(file)) {
            Ok(key) => {
                let _ = AUDIT_KEY.set(key);
            }
            Err(_) => return internal(),
        },
        _ if head["audit_key"].is_null() => {}
        _ => return internal(),
    }
    // The same for the approvals, before a program or a grant names a file.
    let approvals = &head["approvals"];
    if !approvals.is_null() {
        let text = |name: &str| approvals[name].as_str().unwrap_or_default();
        let store = ApprovalKey::from_hex(text("key"), Path::new(text("file")))
            .and_then(|key| Store::open(Path::new(text("dir")), key));
        match store {
            Ok(store) => {
                let _ = STORE.set(store);
            }
            Err(_) => return internal(),
        }
    }
    // Around the whole worker, but for a batch, whose next call has a
    // program and grants of its own.
    let Ok(mode) = serde_json::from_value::<Mode>(head["sandbox"].clone()) else {
        return internal();
    };
    let batch = input[end + 1..].trim_ascii().first() == Some(&b'[');
    let _ = SANDBOX.set(mode.sandbox(!batch));
    crate::sandbox::quiet();
    let mut server = Server { initialized };
    let reply = server
        .handle_line(&input[end + 1..])
        .map(|reply| render(&reply));
    drop(input);
    let mut out = io::stdout().lock();
    let written = writeln!(out, "{}", u8::from(server.initialized)).and_then(|()| match &reply {
        Some(reply) => writeln!(out, "{reply}"),
        None => Ok(()),
    });
    match written.and_then(|()| out.flush()) {
        Ok(()) => 0,
        Err(_) => 2,
    }
}

/// The hard limits a strict review lists, in a worker: those of a run on
/// this server, which the server passes with the request.
static REVIEW_HARD: OnceLock<HardReviewLimits> = OnceLock::new();

/// The approvals of this server (`--approvals`), in the server and in its
/// workers. No request can name, change, or read them.
static STORE: OnceLock<Store> = OnceLock::new();

/// The key of the audit logs of this server (`--audit-key-file`), in the
/// server and in its workers. No request can name, change, or read it.
static AUDIT_KEY: OnceLock<AuditKey> = OnceLock::new();

/// The sandbox of the calls of this server (`--sandbox`), in its workers.
static SANDBOX: OnceLock<Option<Sandbox>> = OnceLock::new();

/// The answer to a request whose worker was stopped or died, written by
/// the server: for each request of the line that has an `id`, a tool
/// result in the tool's own shape with the one diagnostic (a
/// `tools/call`), or a JSON-RPC error. Nothing the worker wrote is in it,
/// and nothing of the request but its `id`, the tool's name, and a short
/// `path` and function name.
fn stopped_reply(line: &[u8], stop: &hard::Stop) -> Option<String> {
    let text = line.trim_ascii();
    if text.first() != Some(&b'[') {
        return stopped_message(text, stop).map(|reply| reply.to_string());
    }
    let unread = || {
        Some(
            error_response(
                Value::Null,
                RpcError::new(INTERNAL_ERROR, stop.message.clone()),
            )
            .to_string(),
        )
    };
    match scan::elements(text, MAX_STOPPED_BATCH) {
        Some((requests, false)) => {
            let replies: Vec<Value> = requests
                .iter()
                .filter_map(|request| stopped_message(request, stop))
                .collect();
            (!replies.is_empty()).then(|| Value::Array(replies).to_string())
        }
        _ => unread(),
    }
}

/// The longest `id`, as written, that the server puts into an answer of
/// its own; a request with a longer one is answered with `null`.
const MAX_SHOWN_ID: usize = 4096;

/// [`stopped_reply`] for one request. `None` for a notification.
fn stopped_message(request: &[u8], stop: &hard::Stop) -> Option<Value> {
    let error = |id: Value| {
        let mut error = RpcError::new(INTERNAL_ERROR, stop.message.clone());
        error.data = Some(json!({"diagnostic": stop.id.code(), "suggested_fix": stop.fix}));
        Some(error_response(id, error))
    };
    if !scan::whole_value(request) || request.first() != Some(&b'{') {
        // Not a request the worker could have answered by its id either.
        return error(Value::Null);
    }
    // No `id`: a notification, which gets no reply. An `id` is a string
    // or a number, as the worker would have required.
    let id = scan::member(request, "id")?;
    // An `id` of megabytes is not copied: the answer stays small.
    if id.len() > MAX_SHOWN_ID {
        return error(Value::Null);
    }
    let Some(id) = serde_json::from_slice::<Value>(id)
        .ok()
        .filter(|id| id.is_string() || id.is_number())
    else {
        return error(Value::Null);
    };
    let method = scan::member(request, "method").and_then(|m| scan::short_string(m, 64));
    if method.as_deref() != Some("tools/call") {
        return error(id);
    }
    let name = |path: &[&str]| {
        scan::member_at(request, path).and_then(|text| scan::short_string(text, MAX_SHOWN_NAME))
    };
    let tool = name(&["params", "name"]).unwrap_or_default();
    let shown = name(&["params", "arguments", "path"]).unwrap_or_else(|| "<source>".to_string());
    let function = name(&["params", "arguments", "function"]).unwrap_or_default();
    let audit = match scan::member_at(request, &["params", "arguments", "audit"]) {
        Some(b"true") => AuditShape::Records,
        Some(text) if scan::short_string(text, 16).as_deref() == Some("text") => AuditShape::Text,
        _ => AuditShape::None,
    };
    let modern = scan::member_at(request, &["params", "_meta", PROTOCOL_VERSION]).is_some();
    let result = finish(
        stopped_result(&tool, &shown, &function, audit, stop),
        modern,
    );
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// The result of a tool call whose worker was stopped or died: the tool's
/// own shape, its fields empty, with the one diagnostic.
fn stopped_result(
    tool: &str,
    path: &str,
    function: &str,
    audit: AuditShape,
    stop: &hard::Stop,
) -> Value {
    let diagnostic = stop.diagnostic(path);
    let exit_code = report_exit_code(&Report::failure("", vec![diagnostic.clone()]));
    // The records went with the worker: the log is the one record that
    // says how the run ended.
    let aborted = |result: &mut Value| {
        if audit == AuditShape::None {
            return;
        }
        if let Ok((record, line)) = hard::aborted_record(stop, AUDIT_KEY.get(), 0, None) {
            result["audit_seal"] = json!(record.hash);
            match audit {
                AuditShape::Text => result["audit_text"] = json!(line),
                _ => result["audit"] = json!([record]),
            }
        }
    };
    let structured = match tool {
        "sarfar_check" => json!(Report::failure("", vec![diagnostic])),
        "sarfar_run" => {
            let mut run = json!({
                "ok": false,
                "exit_code": exit_code,
                "stdout": "",
                "diagnostics": [diagnostic]
            });
            aborted(&mut run);
            run
        }
        "sarfar_call" => {
            let report = sarfarc::entry::CallReport::worker_ended(function, vec![diagnostic]);
            let text = crate::call_json(&report, Some(report.exit_code()), None, None, false);
            let mut call: Value = serde_json::from_str(&text).unwrap_or_default();
            aborted(&mut call);
            call
        }
        "sarfar_entries" => json!({"ok": false, "entries": [], "diagnostics": [diagnostic]}),
        "sarfar_test" => json!(TestReport::worker_ended(vec![diagnostic])),
        "sarfar_fmt" => json!({
            "ok": false,
            "changed": false,
            "formatted": null,
            "diagnostics": [diagnostic]
        }),
        "sarfar_symbols" => json!({"ok": false, "symbols": [], "diagnostics": [diagnostic]}),
        "sarfar_type_at" => {
            json!({"found": false, "type": null, "span": null, "diagnostics": [diagnostic]})
        }
        "sarfar_definition" => {
            json!({"found": false, "definition": null, "diagnostics": [diagnostic]})
        }
        "sarfar_references" => json!({"references": [], "diagnostics": [diagnostic]}),
        // A tool without a shape of its own here, or no tool of this
        // server: the fields every report has.
        _ => json!({"ok": false, "diagnostics": [diagnostic]}),
    };
    json!({
        "content": [{"type": "text", "text": structured.to_string()}],
        "structuredContent": structured,
        "isError": true
    })
}

/// A reply as the line it is sent as. `Value`'s `Display` is compact
/// JSON, which never contains a raw newline.
fn render(message: &Value) -> String {
    let mut text = message.to_string();
    // A result that must go out as the exact text it is (v0.78): the
    // value holds a marker string, replaced here by that text.
    for (marker, raw) in RAW.with(|raw| std::mem::take(&mut *raw.borrow_mut())) {
        if let Ok(quoted) = serde_json::to_string(&marker) {
            text = text.replacen(&quoted, &raw, 1);
        }
    }
    text
}

thread_local! {
    /// The texts to put in place of their markers when the reply is sent.
    static RAW: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The exact text of `params.arguments.arguments` of the `tools/call`
    /// being answered, as the client sent it (v0.78): the arguments of a
    /// `sarfar_call`.
    static RAW_ARGUMENTS: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// A marker no program and no client can write: random per process.
fn raw_marker(raw: String) -> Value {
    use std::hash::{BuildHasher, Hasher};
    static NONCE: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let nonce = *NONCE.get_or_init(|| {
        std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish()
    });
    RAW.with(|all| {
        let mut all = all.borrow_mut();
        let marker = format!("\u{1}sarfar-raw-{nonce:016x}-{}", all.len());
        all.push((marker.clone(), raw));
        Value::String(marker)
    })
}

struct Server {
    /// Whether a client has opened with `initialize`, which lets later
    /// requests leave out `_meta`.
    initialized: bool,
}

/// A JSON-RPC error.
struct RpcError {
    code: i64,
    message: String,
    data: Option<Value>,
}

impl RpcError {
    fn new(code: i64, message: impl Into<String>) -> Self {
        RpcError {
            code,
            message: message.into(),
            data: None,
        }
    }

    fn invalid_params(message: impl Into<String>) -> Self {
        RpcError::new(INVALID_PARAMS, message)
    }
}

fn error_response(id: Value, error: RpcError) -> Value {
    let mut body = json!({"code": error.code, "message": error.message});
    if let Some(data) = error.data {
        body["data"] = data;
    }
    json!({"jsonrpc": "2.0", "id": id, "error": body})
}

impl Server {
    /// One line of input: a message, a batch of them, or nothing. Returns
    /// what to write back, if anything.
    fn handle_line(&mut self, line: &[u8]) -> Option<Value> {
        let text = line.trim_ascii();
        if text.is_empty() {
            return None;
        }
        // A strict first reading (v0.78): a key written twice is refused,
        // and the text of each value is kept.
        let strict = crate::strict::parse(text);
        let id_of = |node: &crate::strict::Node| -> Value {
            node.get("id")
                .and_then(|id| {
                    let (from, to) = id.span();
                    serde_json::from_slice::<Value>(&text[from..to]).ok()
                })
                .filter(|id| id.is_string() || id.is_number())
                .unwrap_or(Value::Null)
        };
        if let Some(node) = &strict {
            if let Some((key, place)) = node.duplicate() {
                let id = match node {
                    crate::strict::Node::Object(..) => id_of(node),
                    _ => Value::Null,
                };
                let place = if place.is_empty() {
                    "the message".to_string()
                } else {
                    format!("`{place}`")
                };
                return Some(error_response(
                    id,
                    RpcError::new(
                        INVALID_REQUEST,
                        format!("Invalid Request: the key {} is written twice in {place}; write each key once, since readers disagree about which one counts", serde_json::to_string(&key).unwrap_or_default()),
                    ),
                ));
            }
        }
        let message: Value = match serde_json::from_slice(text) {
            Ok(message) => message,
            Err(err) => {
                // A request the strict reading read, which is deeper than
                // `serde_json` reads (128 levels), keeps its id.
                let id = match &strict {
                    Some(node @ crate::strict::Node::Object(..)) => id_of(node),
                    _ => Value::Null,
                };
                return Some(error_response(
                    id,
                    RpcError::new(PARSE_ERROR, format!("Parse error: {err}")),
                ));
            }
        };
        let raw_arguments = |node: Option<&crate::strict::Node>| {
            node.and_then(|n| n.get("params"))
                .and_then(|p| p.get("arguments"))
                .and_then(|a| a.get("arguments"))
                .and_then(|a| {
                    let (from, to) = a.span();
                    std::str::from_utf8(&text[from..to])
                        .ok()
                        .map(str::to_string)
                })
        };
        match message {
            // A JSON-RPC batch, which the 2025-03-26 revision allows.
            Value::Array(items) if items.is_empty() => Some(error_response(
                Value::Null,
                RpcError::new(INVALID_REQUEST, "Invalid Request: empty batch"),
            )),
            Value::Array(items) => {
                let replies: Vec<Value> = items
                    .iter()
                    .enumerate()
                    .filter_map(|(i, item)| {
                        let node = match &strict {
                            Some(crate::strict::Node::Array(nodes, _)) => nodes.get(i),
                            _ => None,
                        };
                        RAW_ARGUMENTS.with(|raw| *raw.borrow_mut() = raw_arguments(node));
                        self.handle_message(item)
                    })
                    .collect();
                (!replies.is_empty()).then_some(Value::Array(replies))
            }
            message => {
                RAW_ARGUMENTS.with(|raw| *raw.borrow_mut() = raw_arguments(strict.as_ref()));
                self.handle_message(&message)
            }
        }
    }

    fn handle_message(&mut self, message: &Value) -> Option<Value> {
        let invalid = |id: Value, why: &str| {
            Some(error_response(
                id,
                RpcError::new(INVALID_REQUEST, format!("Invalid Request: {why}")),
            ))
        };
        let Some(object) = message.as_object() else {
            return invalid(Value::Null, "a message must be a JSON object");
        };
        // A response from the client. This server sends no requests, so
        // there is nothing to match it with.
        if !object.contains_key("method")
            && (object.contains_key("result") || object.contains_key("error"))
        {
            return None;
        }
        let id = match object.get("id") {
            None => None,
            Some(id @ (Value::String(_) | Value::Number(_))) => Some(id.clone()),
            Some(_) => return invalid(Value::Null, "`id` must be a string or a number"),
        };
        let reply_id = id.clone().unwrap_or(Value::Null);
        if object.get("jsonrpc") != Some(&json!("2.0")) {
            return invalid(reply_id, "`jsonrpc` must be \"2.0\"");
        }
        let Some(method) = object.get("method").and_then(Value::as_str) else {
            return invalid(reply_id, "`method` must be a string");
        };
        let empty = Value::Object(Map::new());
        let params = match object.get("params") {
            None | Some(Value::Null) => &empty,
            Some(params @ Value::Object(_)) => params,
            Some(_) => {
                return id.map(|id| {
                    error_response(id, RpcError::invalid_params("`params` must be an object"))
                })
            }
        };
        // Notifications get no reply: `notifications/initialized`,
        // `notifications/cancelled` (requests are answered in order, so
        // there is never one to cancel), and any other.
        let id = id?;
        Some(match self.request(method, params) {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err(error) => error_response(id, error),
        })
    }

    fn request(&mut self, method: &str, params: &Value) -> Result<Value, RpcError> {
        match method {
            "initialize" => self.initialize(params),
            // Part of every handshake revision; harmless to answer always.
            "ping" => Ok(finish(json!({}), modern_version(params).is_some())),
            "server/discover" => {
                self.era(params)?;
                let mut result = json!({
                    "supportedVersions": SUPPORTED,
                    "capabilities": capabilities(),
                    "instructions": INSTRUCTIONS,
                    "ttlMs": CACHE_TTL_MS,
                    "cacheScope": "public"
                });
                result = finish(result, true);
                Ok(result)
            }
            "tools/list" => {
                let modern = self.era(params)?;
                if params.get("cursor").is_some_and(|c| !c.is_null()) {
                    return Err(RpcError::invalid_params(
                        "Invalid params: unknown cursor (the tool list has one page)",
                    ));
                }
                let mut result = json!({"tools": tools()});
                if modern {
                    result["ttlMs"] = json!(CACHE_TTL_MS);
                    result["cacheScope"] = json!("public");
                }
                Ok(finish(result, modern))
            }
            "tools/call" => {
                let modern = self.era(params)?;
                Ok(finish(call_tool(params)?, modern))
            }
            _ => Err(RpcError::new(
                METHOD_NOT_FOUND,
                format!("Method not found: {method}"),
            )),
        }
    }

    /// The handshake of the 2024-11-05 to 2025-11-25 revisions: answer
    /// with the client's revision when this server has it, else with the
    /// newest handshake revision, and let the client decide.
    fn initialize(&mut self, params: &Value) -> Result<Value, RpcError> {
        let Some(asked) = params.get("protocolVersion").and_then(Value::as_str) else {
            return Err(RpcError::invalid_params(
                "Invalid params: `protocolVersion` must be a string",
            ));
        };
        let agreed = if asked != SUPPORTED[0] && SUPPORTED.contains(&asked) {
            asked
        } else {
            LATEST_HANDSHAKE
        };
        self.initialized = true;
        Ok(json!({
            "protocolVersion": agreed,
            "capabilities": capabilities(),
            "serverInfo": server_info(),
            "instructions": INSTRUCTIONS
        }))
    }

    /// Whether a request is modern (its revision in `_meta`) or belongs to
    /// a handshake session. A modern request must name a revision this
    /// server has and declare its capabilities; any other request needs
    /// `initialize` first.
    fn era(&self, params: &Value) -> Result<bool, RpcError> {
        if let Some(version) = modern_version(params) {
            let Some(version) = version.as_str() else {
                return Err(RpcError::invalid_params(format!(
                    "Invalid params: `_meta.{PROTOCOL_VERSION}` must be a string"
                )));
            };
            if !SUPPORTED.contains(&version) {
                return Err(RpcError {
                    code: UNSUPPORTED_PROTOCOL_VERSION,
                    message: "Unsupported protocol version".to_string(),
                    data: Some(json!({"supported": SUPPORTED, "requested": version})),
                });
            }
            if !params["_meta"][CLIENT_CAPABILITIES].is_object() {
                return Err(RpcError::invalid_params(format!(
                    "Invalid params: `_meta.{CLIENT_CAPABILITIES}` is required"
                )));
            }
            return Ok(true);
        }
        if self.initialized {
            return Ok(false);
        }
        Err(RpcError {
            code: INVALID_PARAMS,
            message: format!(
                "Invalid params: send `initialize` first, or give the protocol version in `_meta.{PROTOCOL_VERSION}`"
            ),
            data: Some(json!({"supported": SUPPORTED})),
        })
    }
}

/// The revision a modern request names, if it names one.
fn modern_version(params: &Value) -> Option<&Value> {
    params.get("_meta")?.get(PROTOCOL_VERSION)
}

/// A modern result says it is complete and who answered.
fn finish(mut result: Value, modern: bool) -> Value {
    if modern {
        result["resultType"] = json!("complete");
        result["_meta"] = json!({ SERVER_INFO: server_info() });
    }
    result
}

fn capabilities() -> Value {
    json!({"tools": {"listChanged": false}})
}

fn server_info() -> Value {
    json!({"name": "sarfar", "title": "SARFAR", "version": VERSION})
}

/// `tools/call`. A missing or unknown tool, or `arguments` that is not an
/// object, is a protocol error; anything wrong inside the arguments is a
/// tool error the model can fix, as the protocol asks.
fn call_tool(params: &Value) -> Result<Value, RpcError> {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return Err(RpcError::invalid_params(
            "Invalid params: `name` must be a string",
        ));
    };
    let empty = Map::new();
    let arguments = match params.get("arguments") {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(arguments)) => arguments,
        Some(_) => {
            return Err(RpcError::invalid_params(
                "Invalid params: `arguments` must be an object",
            ))
        }
    };
    let run: fn(&Map<String, Value>) -> Result<Outcome, String> = match name {
        "sarfar_check" => tool_check,
        "sarfar_run" => tool_run,
        "sarfar_test" => tool_test,
        "sarfar_fmt" => tool_fmt,
        "sarfar_explain" => tool_explain,
        "sarfar_symbols" => tool_symbols,
        "sarfar_type_at" => tool_type_at,
        "sarfar_definition" => tool_definition,
        "sarfar_references" => tool_references,
        "sarfar_call" => tool_call,
        "sarfar_entries" => tool_entries,
        _ => return Err(RpcError::invalid_params(format!("Unknown tool: {name}"))),
    };
    // A bug in the compiler must not take the server down with it. The
    // panic message goes to stderr.
    let outcome = catch_unwind(AssertUnwindSafe(|| run(arguments))).map_err(|_| {
        RpcError::new(
            INTERNAL_ERROR,
            format!("Internal error: `{name}` failed inside sarfarc. This is a bug in SARFAR, not in the program."),
        )
    })?;
    Ok(match outcome {
        Ok(Outcome {
            structured,
            failed,
            raw: Some(raw),
        }) => {
            // A text of its own for the text block when the structured
            // content holds audit records (limits): they go once.
            let text = match structured {
                Value::String(text) => text,
                _ => raw.clone(),
            };
            json!({
                "content": [{"type": "text", "text": text}],
                "structuredContent": raw_marker(raw),
                "isError": failed
            })
        }
        Ok(Outcome {
            structured, failed, ..
        }) => {
            // The audit records go once, in `structuredContent` (limits:
            // they were also written out again in the text).
            let count = structured
                .get("audit")
                .and_then(Value::as_array)
                .map(|records| ("audit", records.len()))
                .or_else(|| {
                    let text = structured.get("audit_text")?.as_str()?;
                    Some(("audit_text", text.lines().count()))
                });
            let text = match count {
                Some((field, count)) => {
                    let mut short = structured.clone();
                    short[field] = json!(elsewhere(count));
                    short.to_string()
                }
                None => structured.to_string(),
            };
            json!({
                "content": [{"type": "text", "text": text}],
                "structuredContent": structured,
                "isError": failed
            })
        }
        Err(message) => json!({
            "content": [{"type": "text", "text": format!("Invalid arguments for `{name}`: {message}")}],
            "isError": true
        }),
    })
}

/// What the text block says of an audit log of so many records.
fn elsewhere(count: usize) -> String {
    format!("{count} records, in structuredContent")
}

/// How a call asked for its audit log.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AuditShape {
    None,
    /// `"audit": true`: an array of records, `audit`.
    Records,
    /// `"audit": "text"`: the bytes of the file `sarfar run --audit` would
    /// write, `audit_text`, which can be stored and verified as it is.
    Text,
}

/// The log of `records` as the text of its file.
fn log_text(records: &[ChainedRecord]) -> String {
    records.iter().map(ChainedRecord::line).collect()
}

/// What a tool found. `failed` when the code has diagnostics, a test
/// failed, or the run stopped with an error.
struct Outcome {
    structured: Value,
    failed: bool,
    /// The structured content as exact JSON text, for a result that must
    /// not be read back and written again (v0.78: `sarfar_call`).
    raw: Option<String>,
}

fn tool_check(arguments: &Map<String, Value>) -> Result<Outcome, String> {
    let args = Args::read(arguments, CHECK_KEYS)?;
    let mut report = check_source_with(&args.path, &args.source, &args.options);
    // A strict review lists the hard limits of a run on this server.
    if let Some(review) = &mut report.review {
        review.limits.hard = REVIEW_HARD.get().cloned();
    }
    report.lock = lock_note(&args.options.imports).map(Box::new);
    Ok(Outcome {
        raw: None,
        failed: !report.ok,
        structured: json!(report),
    })
}

fn tool_run(arguments: &Map<String, Value>) -> Result<Outcome, String> {
    let mut args = Args::read(arguments, &[RUN_KEYS, &["input", "args"]].concat())?;
    // Standard input and arguments (v0.78): data the call passes,
    // as text, never source.
    if let Some(input) = string(arguments, "input")? {
        args.options.stdin = Input::Text(input);
    }
    if let Some(list) = arguments.get("args") {
        args.options.args = list
            .as_array()
            .and_then(|items| {
                items
                    .iter()
                    .map(|item| item.as_str().map(str::to_string))
                    .collect::<Option<Vec<String>>>()
            })
            .ok_or("`args` must be a list of strings, what `args()` returns")?;
    }
    // A bound on the data a call passes (limits): what the program reads
    // of it is counted against `max_memory` besides.
    let passed = match &args.options.stdin {
        Input::Text(text) => text.len(),
        Input::Inherit => 0,
    } + args.options.args.iter().map(String::len).sum::<usize>();
    if passed > sarfarc::MAX_ARGUMENT_BYTES {
        return Err(format!(
            "`input` and `args` take at most {} bytes together; this call passes {passed}",
            sarfarc::MAX_ARGUMENT_BYTES
        ));
    }
    // The lock is read before: from inside the sandbox it cannot be.
    let lock = lock_note(&args.options.imports);
    let mut report = run_source_with(&args.path, &args.source, &args.options);
    let exit_code = report_exit_code(&report);
    report.stdout = cap_output(std::mem::take(&mut report.stdout));
    let mut structured = json!({
        "ok": report.ok,
        "exit_code": exit_code,
        "stdout": report.stdout,
        "diagnostics": report.diagnostics
    });
    // `"audit": true` (v0.79): the log, in the result, record by record.
    match args.audit {
        AuditShape::None => {}
        AuditShape::Records => structured["audit"] = json!(report.audit),
        AuditShape::Text => structured["audit_text"] = json!(log_text(&report.audit)),
    }
    if let Some(seal) = &report.audit_seal {
        structured["audit_seal"] = json!(seal);
    }
    if let Some(approval) = &report.approval {
        structured["approval"] = json!(approval);
    }
    if let Some(lock) = lock {
        structured["lock"] = json!(lock);
    }
    Ok(Outcome {
        raw: None,
        failed: !report.ok,
        structured,
    })
}

/// `sarfar_call` (v0.78): call one `@entry` function of the source with
/// `arguments`, a JSON object passed on as data, never as source text.
/// An object reaches SARFAR's strict reader as the exact text the client
/// sent (`RAW_ARGUMENTS`); a string is that text itself. A key written
/// twice was refused before, for the whole request.
fn tool_call(arguments: &Map<String, Value>) -> Result<Outcome, String> {
    let args = Args::read(
        arguments,
        &[RUN_KEYS, &["function", "arguments", "numbers"]].concat(),
    )?;
    let function = string(arguments, "function")?
        .ok_or("`function` is required: the name of an `@entry` function of `source`")?;
    let text = match arguments.get("arguments") {
        None | Some(Value::Null) => "{}".to_string(),
        Some(Value::String(text)) => text.clone(),
        // The object as the client wrote it (v0.78), for SARFAR's strict
        // reader: every digit of every number, and no key settled twice.
        Some(value @ Value::Object(_)) => RAW_ARGUMENTS
            .with(|raw| raw.borrow().clone())
            .unwrap_or_else(|| value.to_string()),
        Some(_) => {
            return Err(
                "`arguments` must be an object with one key for each parameter, or the JSON text of one"
                    .to_string(),
            )
        }
    };
    let numbers = match arguments.get("numbers") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err("`numbers` must be true or false".to_string()),
    };
    let lock = lock_note(&args.options.imports);
    let mut report = sarfarc::call_source_with(
        &args.path,
        &args.source,
        &function,
        &text,
        &args.options,
        numbers,
    );
    report.stdout = cap_output(std::mem::take(&mut report.stdout));
    let log = (args.audit == AuditShape::Text).then(|| log_text(&report.audit));
    let code = Some(report.exit_code());
    let text = crate::call_json(&report, code, lock.as_ref(), log.as_deref(), false);
    // The audit records go once, in `structuredContent` (limits): the
    // text block says how many there are.
    let short = if report.audit.is_empty() {
        Value::Null
    } else {
        let count = elsewhere(report.audit.len());
        report.audit = Vec::new();
        let field = if log.is_some() { "audit_text" } else { "audit" };
        let mut short = crate::call_json(&report, code, lock.as_ref(), None, false);
        if let Some(stripped) = short.strip_suffix('}') {
            short = format!("{stripped},\"{field}\":\"{count}\"}}");
        }
        Value::String(short)
    };
    Ok(Outcome {
        failed: !report.ok,
        structured: short,
        raw: Some(text),
    })
}

/// `sarfar_entries` (v0.78): the `@entry` functions of the
/// source, with their parameters' and results' types and JSON Schemas
/// and their contracts.
fn tool_entries(arguments: &Map<String, Value>) -> Result<Outcome, String> {
    let args = Args::read(arguments, &[])?;
    let report = sarfarc::entries_source_with(&args.path, &args.source, &args.options);
    Ok(Outcome {
        raw: None,
        failed: !report.ok,
        structured: json!(report),
    })
}

/// What a tool says about `sarfar.lock` when `root` is a package (v0.59):
/// that it is missing, or that a dependency changed since it was written.
/// The server never writes it: writing a file needs a grant, and the lock
/// is not the program's to write. `None` when it is current, outside a
/// package, when the package does not load, which its diagnostics say,
/// and when it is missing in a package with no dependency (v0.63).
fn lock_note(imports: &Imports) -> Option<LockNote> {
    let Imports::Under(root) = imports else {
        return None;
    };
    let manifest = root.join(package::MANIFEST);
    if !manifest.is_file() {
        return None;
    }
    let graph = Graph::load(&manifest, package::MANIFEST, Some(root)).ok()?;
    let entries = package::lock_entries(&graph);
    let check = package::check_lock(&root.join(package::LOCK), &entries);
    // A package with no dependency has nothing to lock (v0.63), as for
    // the CLI.
    if check == LockCheck::Missing && entries.is_empty() {
        return None;
    }
    let how = match check {
        LockCheck::Missing => {
            "`sarfar mcp` writes no lockfile: run `sarfar lock` in the package to write it"
        }
        _ => {
            "`sarfar mcp` writes no lockfile: run `sarfar lock` in the package to accept the change"
        }
    };
    let mut note = LockNote::about(&check, package::LOCK, how)?;
    // The CLI writes a missing lock; here it stays missing.
    note.status = match check {
        LockCheck::Missing => LockStatus::Missing,
        _ => LockStatus::Stale,
    };
    Some(note)
}

fn tool_test(arguments: &Map<String, Value>) -> Result<Outcome, String> {
    let args = Args::read(arguments, TEST_KEYS)?;
    let lock = lock_note(&args.options.imports);
    let mut report = test_source_with(
        &args.path,
        &args.source,
        &args.options,
        args.filter.as_deref(),
    );
    report.lock = lock.map(Box::new);
    for test in &mut report.tests {
        test.stdout = cap_output(std::mem::take(&mut test.stdout));
    }
    Ok(Outcome {
        raw: None,
        failed: !report.ok,
        structured: json!(report),
    })
}

fn tool_fmt(arguments: &Map<String, Value>) -> Result<Outcome, String> {
    let args = Args::read(arguments, &[])?;
    Ok(match format_source(&args.path, &args.source) {
        Ok(formatted) => Outcome {
            raw: None,
            failed: false,
            structured: json!({
                "ok": true,
                "changed": formatted != args.source,
                "formatted": formatted,
                "diagnostics": []
            }),
        },
        Err(report) => Outcome {
            raw: None,
            failed: true,
            structured: json!({
                "ok": false,
                "changed": false,
                "formatted": null,
                "diagnostics": report.diagnostics
            }),
        },
    })
}

fn tool_explain(arguments: &Map<String, Value>) -> Result<Outcome, String> {
    reject_unknown(arguments, &["id"])?;
    let Some(asked) = arguments.get("id").and_then(Value::as_str) else {
        return Err("`id` must be a string, a diagnostic id such as SFR-E0008".to_string());
    };
    let id = asked.trim().to_ascii_uppercase();
    let Some((title, markdown)) = explain(&id) else {
        return Err(format!(
            "`{asked}` is not a diagnostic id in the registry. Ids look like SFR-E0008; every diagnostic carries one in its `id` field."
        ));
    };
    Ok(Outcome {
        raw: None,
        failed: false,
        structured: json!({
            "id": id,
            "title": title,
            "markdown": markdown,
            "docs": format!("docs/diagnostics.md#{}", id.to_ascii_lowercase())
        }),
    })
}

/// `sarfar_symbols` (v0.57): the source's symbols, as the language
/// server's outline has them. Only parsing has to succeed; since v0.64 a
/// mistake the parser reports in code it read whole, such as an open range
/// as a value (`SFR-E0082`), still lists them, with that diagnostic. When an import
/// cannot be loaded, such as a dependency outside `root` (`SFR-E0084`),
/// the file's own symbols are still listed, with that diagnostic (v0.63),
/// as the position tools give it.
fn tool_symbols(arguments: &Map<String, Value>) -> Result<Outcome, String> {
    let nav = Nav::read(arguments, &[], false)?;
    Ok(
        match file_symbols_with(&nav.path, &nav.source, &nav.open, &nav.imports) {
            Some(symbols) => Outcome {
                raw: None,
                failed: false,
                structured: json!({
                    "ok": true,
                    "symbols": symbols.iter().map(|s| nav.symbol(s)).collect::<Vec<_>>(),
                    "diagnostics": nav.load_problems(false)
                }),
            },
            None => Outcome {
                raw: None,
                failed: true,
                structured: json!({
                    "ok": false,
                    "symbols": [],
                    "diagnostics": format_source(&nav.path, &nav.source)
                        .err()
                        .map(|report| report.diagnostics)
                        .unwrap_or_default()
                }),
            },
        },
    )
}

/// `sarfar_type_at` (v0.57): the type of the innermost expression at the
/// position, as the language server's hover has it.
fn tool_type_at(arguments: &Map<String, Value>) -> Result<Outcome, String> {
    let nav = Nav::read(arguments, &[], true)?;
    let found = type_at_with(
        &nav.path,
        &nav.source,
        nav.line,
        nav.column,
        &nav.open,
        &nav.imports,
    );
    let diagnostics = nav.load_problems(found.is_some());
    Ok(Outcome {
        raw: None,
        failed: !diagnostics.is_empty(),
        structured: match found {
            Some((span, ty)) => {
                json!({"found": true, "type": ty, "span": span, "diagnostics": diagnostics})
            }
            None => json!({"found": false, "type": null, "span": null, "diagnostics": diagnostics}),
        },
    })
}

/// `sarfar_definition` (v0.57): where the name at the position is declared.
fn tool_definition(arguments: &Map<String, Value>) -> Result<Outcome, String> {
    let nav = Nav::read(arguments, &[], true)?;
    let found = definition_at_with(
        &nav.path,
        &nav.source,
        nav.line,
        nav.column,
        &nav.open,
        &nav.imports,
    );
    let diagnostics = nav.load_problems(found.is_some());
    Ok(Outcome {
        raw: None,
        failed: !diagnostics.is_empty(),
        structured: json!({
            "found": found.is_some(),
            "definition": found.map(|loc| nav.location(&loc)),
            "diagnostics": diagnostics
        }),
    })
}

/// `sarfar_references` (v0.57): every use of what the name at the
/// position declares, with the declaration unless the call says not to.
fn tool_references(arguments: &Map<String, Value>) -> Result<Outcome, String> {
    let nav = Nav::read(arguments, &["include_declaration"], true)?;
    let include = match arguments.get("include_declaration") {
        None => true,
        Some(Value::Bool(include)) => *include,
        Some(_) => return Err("`include_declaration` must be `true` or `false`".to_string()),
    };
    let found = references_at_with(
        &nav.path,
        &nav.source,
        nav.line,
        nav.column,
        include,
        &nav.open,
        &nav.imports,
    );
    let diagnostics = nav.load_problems(!found.is_empty());
    Ok(Outcome {
        raw: None,
        failed: !diagnostics.is_empty(),
        structured: json!({
            "references": found.iter().map(|loc| nav.location(loc)).collect::<Vec<_>>(),
            "diagnostics": diagnostics
        }),
    })
}

/// The arguments of the navigation tools (v0.57): the source, as for
/// `sarfar_check`, the texts of other files under `root`, and a position.
struct Nav {
    source: String,
    path: String,
    imports: Imports,
    /// `root`, resolved, when the call names it.
    root: Option<PathBuf>,
    /// `files`: (absolute path under `root`, text).
    open: Vec<(String, String)>,
    line: u32,
    column: u32,
}

impl Nav {
    fn read(arguments: &Map<String, Value>, extra: &[&str], position: bool) -> Result<Nav, String> {
        let mut allowed: Vec<&str> = SOURCE_KEYS.to_vec();
        allowed.push("files");
        if position {
            allowed.extend(["line", "column"]);
        }
        allowed.extend(extra);
        reject_unknown(arguments, &allowed)?;
        let source = string(arguments, "source")?
            .ok_or("`source` is required: the program's text, as a string")?;
        let path = string(arguments, "path")?.unwrap_or_else(|| "<source>".to_string());
        let root = match string(arguments, "root")? {
            None => None,
            Some(root) => Some(directory(&root)?),
        };
        let imports = match &root {
            None => Imports::Denied,
            Some(root) => Imports::Under(root.clone()),
        };
        let open = match arguments.get("files") {
            None => Vec::new(),
            Some(Value::Object(files)) => {
                let Some(root) = &root else {
                    return Err("`files` needs `root`: its paths are relative to `root`, and imports are only read under it".to_string());
                };
                files
                    .iter()
                    .map(|(name, text)| {
                        let Value::String(text) = text else {
                            return Err(format!("`files` maps a path to its text, a string; `{name}` is not"));
                        };
                        // Inside `root` after `..` and links, as far as
                        // the path exists, like an import.
                        let path = sarfarc::sources::resolve(&root.join(name));
                        if name.is_empty() || !path.starts_with(root) {
                            return Err(format!("`files` path `{name}` is outside `root`; give paths relative to `root` and inside it"));
                        }
                        Ok((path.display().to_string(), text.clone()))
                    })
                    .collect::<Result<Vec<_>, String>>()?
            }
            Some(_) => {
                return Err(
                    "`files` must be an object that maps paths relative to `root` to their text"
                        .to_string(),
                )
            }
        };
        let (line, column) = if position {
            (number(arguments, "line")?, number(arguments, "column")?)
        } else {
            (0, 0)
        };
        Ok(Nav {
            source,
            path,
            imports,
            root,
            open,
            line,
            column,
        })
    }

    /// A file as the result names it: the source by `path`, another file
    /// relative to `root`, as v0.54 writes paths under `root`.
    fn file(&self, file: &str) -> String {
        if file == self.path {
            return file.to_string();
        }
        match &self.root {
            Some(root) => Path::new(file)
                .strip_prefix(root)
                .map_or_else(|_| file.to_string(), |rest| rest.display().to_string()),
            None => file.to_string(),
        }
    }

    fn location(&self, loc: &Location) -> Value {
        json!({"file": self.file(&loc.file), "span": span_json(loc.span)})
    }

    fn symbol(&self, symbol: &FileSymbol) -> Value {
        let mut out = json!({
            "name": symbol.name,
            "kind": symbol.kind,
            "signature": symbol.signature,
            "file": self.file(&symbol.file),
            "span": span_json(symbol.span),
            "name_span": span_json(symbol.name_span),
            "children": symbol.children.iter().map(|c| self.symbol(c)).collect::<Vec<_>>()
        });
        // The clauses of its contract (v0.74), when it has one.
        if !symbol.contracts.is_empty() {
            out["contracts"] = json!(symbol.contracts);
        }
        out
    }

    /// Why nothing could be found: the diagnostics that stop the program
    /// from loading (it does not parse, or an import fails). None when
    /// something was found or the program loads.
    fn load_problems(&self, found: bool) -> Vec<Diagnostic> {
        if found {
            return Vec::new();
        }
        let texts: Vec<(PathBuf, &String)> = self
            .open
            .iter()
            .map(|(path, text)| (sarfarc::sources::resolve(Path::new(path)), text))
            .collect();
        let open = |path: &Path| {
            texts
                .iter()
                .find(|(key, _)| key == path)
                .map(|(_, text)| (*text).clone())
        };
        let (loaded, _) =
            sarfarc::sources::load_with(&self.path, &self.source, &self.imports, &open);
        loaded.err().unwrap_or_default()
    }
}

fn span_json(span: Span) -> Value {
    json!(span)
}

/// A 1-based line or column.
fn number(arguments: &Map<String, Value>, key: &str) -> Result<u32, String> {
    arguments
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n >= 1)
        .ok_or(format!(
            "`{key}` is required: a {key} number from 1, as in diagnostic spans (columns count Unicode scalars)"
        ))
}

/// The registry entry for `id` (upper case) in `docs/diagnostics.md`: its
/// title, and the section from its `###` heading to the next entry or
/// section.
fn explain(id: &str) -> Option<(String, String)> {
    let anchor = format!("<a id=\"{}\"></a>", id.to_ascii_lowercase());
    let start = DIAGNOSTICS_MD.find(&anchor)? + anchor.len();
    let rest = &DIAGNOSTICS_MD[start..];
    let end = [rest.find("\n<a id="), rest.find("\n## ")]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(rest.len());
    let section = rest[..end].trim();
    let title = section
        .lines()
        .next()?
        .strip_prefix(&format!("### {id} — "))?
        .to_string();
    Some((title, section.to_string()))
}

/// At most [`MAX_OUTPUT_BYTES`] of program output, cut on a character
/// boundary, with a line that says so.
fn cap_output(text: String) -> String {
    if text.len() <= MAX_OUTPUT_BYTES {
        return text;
    }
    let mut cut = MAX_OUTPUT_BYTES;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!(
        "{}\n[sarfar mcp: output cut after {cut} of {} bytes]\n",
        &text[..cut],
        text.len()
    )
}

/// The arguments every source tool takes, besides its own.
const SOURCE_KEYS: [&str; 3] = ["source", "path", "root"];
const CHECK_KEYS: &[&str] = &["strict", "max_source"];
const RUN_KEYS: &[&str] = &[
    "max_steps",
    "max_memory",
    "max_output",
    "strict",
    "max_source",
    "allow_read",
    "allow_write",
    "allow_env",
    "audit",
    "audit_max_records",
    "audit_max_bytes",
];
const TEST_KEYS: &[&str] = &[
    "max_steps",
    "max_memory",
    "max_output",
    "strict",
    "max_source",
    "allow_read",
    "allow_write",
    "allow_env",
    "filter",
];

/// A source tool's arguments, checked.
struct Args {
    source: String,
    path: String,
    filter: Option<String>,
    options: RunOptions,
    audit: AuditShape,
}

impl Args {
    /// Read `source`, `path`, and `root`, plus whichever of `extra` the
    /// tool takes. A program gets no input, no arguments, and, unless the
    /// call grants it, no files.
    fn read(arguments: &Map<String, Value>, extra: &[&str]) -> Result<Args, String> {
        let allowed: Vec<&str> = SOURCE_KEYS.iter().chain(extra).copied().collect();
        reject_unknown(arguments, &allowed)?;
        let source = string(arguments, "source")?
            .ok_or("`source` is required: the program's text, as a string")?;
        let path = string(arguments, "path")?.unwrap_or_else(|| "<source>".to_string());
        let imports = match string(arguments, "root")? {
            None => Imports::Denied,
            Some(root) => Imports::Under(directory(&root)?),
        };
        let max_steps = match arguments.get("max_steps") {
            None => DEFAULT_MAX_STEPS,
            Some(value) => value
                .as_u64()
                .filter(|n| (1..=MAX_MAX_STEPS).contains(n))
                .ok_or(format!(
                    "`max_steps` must be an integer from 1 to {MAX_MAX_STEPS} (default {DEFAULT_MAX_STEPS})"
                ))?,
        };
        // A relative directory in a grant is relative to `root`, as the
        // directories a program declares are (v0.54), and so is a relative
        // path in the program's `read_file` and `write_file`.
        let read = under_root(access(arguments, "allow_read")?, &imports);
        let write = under_root(access(arguments, "allow_write")?, &imports);
        // The server's own environment reaches a program only through
        // `allow_env` (v0.67).
        let env = env_access(arguments)?;
        // Limits for memory and output (v0.79): always some, as for steps.
        let bytes = |key: &str, default: u64| {
            match arguments.get(key) {
            None => Ok(default),
            Some(value) => value
                .as_u64()
                .filter(|n| (1..=MAX_MAX_BYTES).contains(n))
                .ok_or(format!(
                    "`{key}` must be an integer number of bytes from 1 to {MAX_MAX_BYTES} (default {default})"
                )),
        }
        };
        let max_memory = bytes("max_memory", DEFAULT_MCP_MEMORY)?;
        let max_output = bytes("max_output", DEFAULT_MCP_OUTPUT)?;
        let strict = match arguments.get("strict") {
            None => false,
            Some(Value::Bool(strict)) => *strict,
            Some(_) => return Err("`strict` must be `true` or `false`".to_string()),
        };
        // The source limit: 1 MiB by default under `strict`, 16 MiB
        // without (limits).
        let max_source = match arguments.get("max_source") {
            None => None,
            Some(_) => Some(bytes("max_source", DEFAULT_STRICT_SOURCE)?),
        };
        let shape = match arguments.get("audit") {
            None | Some(Value::Bool(false)) => AuditShape::None,
            Some(Value::Bool(true)) => AuditShape::Records,
            Some(Value::String(text)) if text == "text" => AuditShape::Text,
            Some(_) => return Err("`audit` must be `true`, `false`, or `\"text\"`".to_string()),
        };
        let audit = (shape != AuditShape::None).then_some(AuditOptions {
            to: AuditTo::Report,
            max_records: DEFAULT_AUDIT_RECORDS,
            max_bytes: DEFAULT_MCP_AUDIT_BYTES,
        });
        let audit = match (audit, arguments.get("audit_max_records")) {
            (audit, None) => audit,
            (None, Some(_)) => {
                return Err(
                    "`audit_max_records` caps the log `\"audit\": true` returns: pass `\"audit\": true` too"
                        .to_string(),
                )
            }
            (Some(audit), Some(value)) => Some(AuditOptions {
                max_records: value
                    .as_u64()
                    .filter(|n| (1..=MAX_AUDIT_RECORDS).contains(n))
                    .ok_or(format!(
                        "`audit_max_records` must be an integer from 1 to {MAX_AUDIT_RECORDS} (default {DEFAULT_AUDIT_RECORDS})"
                    ))?,
                ..audit
            }),
        };
        // The bytes of the records the result returns (v0.79): kept in
        // memory, they count as a file would.
        let audit = match (audit, arguments.get("audit_max_bytes")) {
            (audit, None) => audit,
            (None, Some(_)) => {
                return Err(
                    "`audit_max_bytes` caps the log `\"audit\": true` returns: pass `\"audit\": true` too"
                        .to_string(),
                )
            }
            (Some(audit), Some(value)) => Some(AuditOptions {
                max_bytes: value
                    .as_u64()
                    .filter(|n| (1..=MAX_MAX_BYTES).contains(n))
                    .ok_or(format!(
                        "`audit_max_bytes` must be an integer number of bytes from 1 to {MAX_MAX_BYTES} (default {DEFAULT_MCP_AUDIT_BYTES})"
                    ))?,
                ..audit
            }),
        };
        let files_dir = match &imports {
            Imports::Under(root) => Some(root.clone()),
            _ => None,
        };
        Ok(Args {
            source,
            path,
            filter: string(arguments, "filter")?,
            audit: shape,
            options: RunOptions {
                // Which server a name stands for is for a person to say, not
                // for the caller of a tool (docs/databases.md).
                databases: Default::default(),
                approvals: Approvals::from(STORE.get().cloned()),
                args: Vec::new(),
                stdin: Input::Text(String::new()),
                stream: false,
                read,
                write,
                env,
                max_steps: Some(max_steps),
                max_memory: Some(max_memory),
                max_output: Some(max_output),
                strict,
                max_source,
                audit,
                audit_key: AUDIT_KEY.get().cloned(),
                audit_hard: REVIEW_HARD.get().map(|hard| AuditHardLimits {
                    hard_memory: Some(hard.hard_memory),
                    hard_seconds: Some(hard.hard_seconds),
                    hard_wall_seconds: Some(hard.hard_wall_seconds),
                    hard_output: Some(hard.hard_output),
                }),
                imports,
                // Advice names `allow_read` and `sarfar_test`, not the
                // CLI's `--allow-read` and `sarfar test` (v0.47).
                interface: Interface::Mcp,
                declared: Vec::new(),
                files_dir,
                entry_arguments: None,
                call_name: None,
                sandbox: SANDBOX.get().copied().flatten(),
            },
        })
    }
}

fn reject_unknown(arguments: &Map<String, Value>, allowed: &[&str]) -> Result<(), String> {
    match arguments
        .keys()
        .find(|key| !allowed.contains(&key.as_str()))
    {
        Some(key) => Err(format!(
            "unknown argument `{key}`; this tool takes {}",
            allowed
                .iter()
                .map(|k| format!("`{k}`"))
                .collect::<Vec<_>>()
                .join(", ")
        )),
        None => Ok(()),
    }
}

fn string(arguments: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match arguments.get(key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("`{key}` must be a string")),
    }
}

/// `root`: an existing directory, resolved, relative to the server's
/// working directory. Paths shown under it have no `\\?\` prefix on
/// Windows (v0.55).
fn directory(root: &str) -> Result<PathBuf, String> {
    match sarfarc::paths::canonicalize(Path::new(root)) {
        Ok(dir) if dir.is_dir() => Ok(dir),
        _ => Err(format!(
            "`root` must be an existing directory, not `{root}`"
        )),
    }
}

/// `allow_read` / `allow_write`: `true` is `--allow-read`, a list of
/// directories is `--allow-read=DIR` for each, and `false`, `[]`, or no
/// argument grants nothing.
fn access(arguments: &Map<String, Value>, key: &str) -> Result<Access, String> {
    let bad =
        || format!("`{key}` must be `true` (any path) or a list of directories (paths under them)");
    match arguments.get(key) {
        None | Some(Value::Bool(false)) => Ok(Access::Denied),
        Some(Value::Bool(true)) => Ok(Access::Everywhere),
        Some(Value::Array(items)) if items.is_empty() => Ok(Access::Denied),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::String(dir) if !dir.is_empty() => Ok(PathBuf::from(dir)),
                _ => Err(bad()),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Access::Under),
        Some(_) => Err(bad()),
    }
}

/// `allow_env` (v0.67): `true` is `--allow-env`, a list of names is
/// `--allow-env=NAME,...`, and `false`, `[]`, or no argument grants nothing.
fn env_access(arguments: &Map<String, Value>) -> Result<EnvAccess, String> {
    let bad = || {
        "`allow_env` must be `true` (every variable of the server's environment) or a list of variable names, none empty or with `=` in it".to_string()
    };
    match arguments.get("allow_env") {
        None | Some(Value::Bool(false)) => Ok(EnvAccess::Denied),
        Some(Value::Bool(true)) => Ok(EnvAccess::All),
        Some(Value::Array(items)) if items.is_empty() => Ok(EnvAccess::Denied),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::String(name)
                    if !name.is_empty() && !name.contains('=') && !name.contains('\0') =>
                {
                    Ok(name.clone())
                }
                _ => Err(bad()),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(EnvAccess::Names),
        Some(_) => Err(bad()),
    }
}

/// `access` with each relative directory joined to `root`, when the call
/// names one (v0.54). Without `root`, relative directories stay relative to
/// the server's directory.
fn under_root(access: Access, imports: &Imports) -> Access {
    match (access, imports) {
        (Access::Under(dirs), Imports::Under(root)) => Access::Under(
            dirs.into_iter()
                .map(|dir| {
                    if dir.is_relative() {
                        root.join(dir)
                    } else {
                        dir
                    }
                })
                .collect(),
        ),
        (access, _) => access,
    }
}

/// The `strict` argument (v0.79).
fn strict_prop() -> Value {
    json!({
        "type": "boolean",
        "default": false,
        "description": "Strict mode, like `--strict`: every capability the code uses, `args()` and `read_line()` included, must be declared with `@allow(...)` (SFR-E0075 otherwise), and when `root` is a package, its dependencies must be the ones its sarfar.lock records (SFR-E0123 otherwise). In sarfar_check, a program that checks also gets a `review`: every contract, every Rounding, Leftover, MonthEnd, and DayCount chosen, every `amount` call, and the limits of a strict run."
    })
}

/// The bytes of audit records a `sarfar_run` result holds when the call
/// names no cap (limits): 4 MiB, where a file's log takes 64 MiB.
const DEFAULT_MCP_AUDIT_BYTES: u64 = 4 << 20;

/// The `max_source` argument (v0.79, second review).
fn max_source_prop() -> Value {
    json!({
        "type": "integer",
        "minimum": 1,
        "maximum": MAX_MAX_BYTES,
        "description": "The most bytes of source, the program and its imports together, tested before any of it is read: 1048576 (1 MiB) by default with `strict`, 16777216 (16 MiB) without. More is SFR-E0046."
    })
}

/// `tools/list`: every tool, in a fixed order.
fn tools() -> Value {
    let source_props = || {
        json!({
            "source": {
                "type": "string",
                "description": "The SARFAR program: the whole text of a .sfr file."
            },
            "path": {
                "type": "string",
                "description": "A file name for diagnostics to show (default `<source>`). Only shown: nothing is read from it."
            },
            "root": {
                "type": "string",
                "description": "Directory that `import`s are resolved against; imports must stay inside it. Without it, any import is an error (SFR-E0051). A relative path is relative to the directory the server was started in. When it holds a sarfar.toml, it is a package: `import \"geo:shapes.sfr\"` reads the dependency `geo`, which must be inside `root` (SFR-E0084 otherwise), and the result says when sarfar.lock is missing or stale; it is never written."
            }
        })
    };
    let run_props = |what: &str| {
        let mut props = source_props();
        let grant = |verb: &str, function: &str, flag: &str| {
            json!({
                "anyOf": [
                    {"type": "boolean"},
                    {"type": "array", "items": {"type": "string", "minLength": 1}}
                ],
                "description": format!("Let `{function}` {verb} files: `true` for any path (like `{flag}`), or a list of directories for paths under them after resolving `..` and links (like `{flag}=DIR`); a relative directory, like a relative path given to `{function}`, is relative to `root` when the call names one. Default: no file access, and `{function}` returns an error value.")
            })
        };
        props["max_steps"] = json!({
            "type": "integer",
            "minimum": 1,
            "maximum": MAX_MAX_STEPS,
            "default": DEFAULT_MAX_STEPS,
            "description": format!("Interpreter steps {what} may take. Past them, the next loop turn or call stops it with SFR-E0064.")
        });
        props["max_memory"] = json!({
            "type": "integer",
            "minimum": 1,
            "maximum": MAX_MAX_BYTES,
            "default": DEFAULT_MCP_MEMORY,
            "description": format!("Bytes the values of {what} may take, as the interpreter counts them (docs/security.md). Past them it stops with SFR-E0109.")
        });
        props["max_output"] = json!({
            "type": "integer",
            "minimum": 1,
            "maximum": MAX_MAX_BYTES,
            "default": DEFAULT_MCP_OUTPUT,
            "description": format!("Bytes {what} may write with echo, print, and write_file. A write that would pass them stops it with SFR-E0110 and is not made.")
        });
        props["strict"] = strict_prop();
        props["max_source"] = max_source_prop();
        props["allow_read"] = grant("read", "read_file", "--allow-read");
        props["allow_write"] = grant("create or replace", "write_file", "--allow-write");
        props["allow_env"] = json!({
            "anyOf": [
                {"type": "boolean"},
                {"type": "array", "items": {"type": "string", "minLength": 1}}
            ],
            "description": "Let `env` read the server's environment variables: `true` for every variable (like `--allow-env`), or a list of names for those variables (like `--allow-env=HOME,PATH`; on Windows names match without regard to case). Default: none, and a call of `env` stops the program with SFR-E0094, so the server's environment never reaches the program."
        });
        props
    };
    let object = |props: Value, required: &[&str]| {
        json!({
            "type": "object",
            "properties": props,
            "required": required,
            "additionalProperties": false
        })
    };
    let diagnostics = json!({
        "type": "array",
        "description": "Diagnostics in the shape of `sarfar check --output json`, with stable `id`s (see sarfar_explain).",
        "items": {
            "type": "object",
            "properties": {
                "id": {"type": "string"},
                "severity": {"type": "string"},
                "category": {"type": "string"},
                "message": {"type": "string"},
                "file": {"type": "string"},
                "span": {"type": "object"},
                "snippet": {"type": "string"},
                "expected_type": {"type": ["string", "null"]},
                "actual_type": {"type": ["string", "null"]},
                "missing_case": {"type": "string", "description": "SFR-E0044 on a tuple only (v0.64): one value no arm matches, as a pattern; also in actual_type."},
                "suggested_fix": {"type": ["string", "null"]},
                "docs": {"type": "string"}
            },
            "required": ["id", "severity", "category", "message", "file", "span", "docs"]
        }
    });
    let output = |props: Value| {
        let required: Vec<String> = props.as_object().unwrap().keys().cloned().collect();
        json!({"type": "object", "properties": props, "required": required})
    };
    // v0.59: present only when `root` is a package whose lock is missing
    // or stale, so not required.
    let lock = json!({
        "type": "object",
        "description": "Present only when `root` holds a sarfar.toml and its sarfar.lock is missing or no longer matches a dependency. The server never writes the lock; `sarfar lock` in the package does.",
        "properties": {
            "status": {"type": "string", "enum": ["missing", "stale"]},
            "file": {"type": "string"},
            "message": {"type": "string"}
        },
        "required": ["status", "file", "message"]
    });
    let with_lock = |mut schema: Value| {
        schema["properties"]["lock"] = lock.clone();
        schema
    };
    // `@allow` declarations (v0.52): listed only when the program has some,
    // so the field is not required.
    let mut check_output = output(json!({
        "ok": {"type": "boolean"},
        "stdout": {"type": "string"},
        "diagnostics": diagnostics
    }));
    check_output = with_lock(check_output);
    check_output["properties"]["capabilities"] = json!({
        "type": "array",
        "description": "The program's `@allow(...)` declarations, present only when it has some: the file access and environment variables it expects. A run must grant each one (`allow_read` / `allow_write` covering `path`, `allow_env` listing `name`), or the program does not start (SFR-E0076); a wider grant is narrowed to them. No tool grants a database (`db_read`, `db_write`, v0.86): a person runs such a program with `sarfar run`. `reveal` (v0.76) is no grant: it says that the file may take secret values out with `reveal(s)` and show them.",
        "items": {
            "type": "object",
            "properties": {
                "kind": {"type": "string", "enum": ["read", "write", "env", "args", "stdin", "reveal", "db_read", "db_write"]},
                "dir": {"type": ["string", "null"], "description": "The directory as written; null for a bare declaration, which takes whatever directories the run grants."},
                "path": {"type": ["string", "null"], "description": "The directory a grant must cover: `dir` inside `root`, written relative to `root`, as `allow_read` and `allow_write` directories are. Null for a bare declaration or without `root`."},
                "name": {"type": "string", "description": "For `@allow(env: \"NAME\")` only: the environment variable, which `allow_env` must list; for `db_read` and `db_write`, the database. Absent for a bare `@allow(env)` and for `read` and `write`; `dir` and `path` are null for `env`."},
                "file": {"type": "string"},
                "span": {"type": "object"}
            },
            "required": ["kind", "dir", "path", "file", "span"]
        }
    });
    let reads_only = |title: &str| json!({"title": title, "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false});
    // The navigation tools (v0.57): the source tools' arguments, the texts
    // of other files under `root`, and a position.
    let nav_props = |position: bool| {
        let mut props = source_props();
        props["files"] = json!({
            "type": "object",
            "additionalProperties": {"type": "string"},
            "description": "Other files of the program, read from this text instead of the disk, like an editor's unsaved buffers: each key a path relative to `root` (it must stay inside `root`, after `..` and links), each value the file's text. Needs `root`."
        });
        if position {
            props["line"] = json!({
                "type": "integer",
                "minimum": 1,
                "description": "The line in `source`, from 1, as in diagnostic spans."
            });
            props["column"] = json!({
                "type": "integer",
                "minimum": 1,
                "description": "The column in that line, from 1, counting Unicode scalars, as in diagnostic spans."
            });
        }
        props
    };
    let span = json!({
        "type": "object",
        "description": "1-based lines and columns (Unicode scalars); `end` is exclusive.",
        "properties": {
            "start": {"type": "object", "properties": {"line": {"type": "integer"}, "column": {"type": "integer"}}},
            "end": {"type": "object", "properties": {"line": {"type": "integer"}, "column": {"type": "integer"}}}
        },
        "required": ["start", "end"]
    });
    let location = json!({
        "type": "object",
        "properties": {
            "file": {"type": "string", "description": "`path` for the source, or a file relative to `root`."},
            "span": span
        },
        "required": ["file", "span"]
    });
    let symbol = json!({
        "type": "object",
        "properties": {
            "name": {"type": "string"},
            "kind": {"type": "string", "enum": ["function", "method", "struct", "field", "enum", "variant", "trait", "impl", "main", "test", "constant", "module"]},
            "signature": {"type": "string", "description": "The head of the declaration as SARFAR writes it, such as `area(s: &Shape) -> float` or `x: int`."},
            "file": {"type": "string", "description": "`path` for the source, or, for an item an import alias reaches, its file relative to `root`."},
            "span": span,
            "name_span": span,
            "contracts": {"type": "array", "items": {"type": "string"}, "description": "The clauses of its contract, when it has one: `requires n > 0` and `ensures sum(result) == total` of a function or method, `invariant debit >= 0` of a struct. A broken clause stops the program (SFR-E0105)."},
            "children": {"type": "array", "items": {"$ref": "#/$defs/symbol"}}
        },
        "required": ["name", "kind", "signature", "file", "span", "name_span", "children"]
    });
    let load_problems = json!({
        "type": "array",
        "description": "When nothing was found because the program could not be read (a syntax error, or an import that failed), those diagnostics; otherwise empty.",
        "items": diagnostics["items"].clone()
    });
    let runs_code = |title: &str| json!({"title": title, "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": false});
    let mut check_props = source_props();
    check_props["strict"] = strict_prop();
    check_props["max_source"] = max_source_prop();
    let mut test_props = run_props("each test");
    test_props["filter"] = json!({
        "type": "string",
        "description": "Only run the tests whose name contains this text (like `sarfar test --filter`)."
    });
    let mut run_input = run_props("the program");
    run_input["audit"] = json!({
        "enum": [true, false, "text"],
        "default": false,
        "description": "`true` returns the run's audit log as `audit`, an array of records; `\"text\"` returns it as `audit_text`, the exact text of the file `sarfar run --audit` would write, which `sarfar audit verify` can check once it is stored. one record per rounding (with its exact unrounded value), split, allocation, conversion, capability use, and failed contract, then a pass count per contract clause and the totals (docs/audit.md). Each record holds the hash that chains it to the one before, and `audit_seal` is the last one: keep it away from the log. The interpreter writes the log; the program cannot reach it."
    });
    run_input["audit_max_records"] = json!({
        "type": "integer",
        "minimum": 1,
        "maximum": MAX_AUDIT_RECORDS,
        "default": DEFAULT_AUDIT_RECORDS,
        "description": "Cap on the log's event records. Past it a `truncated` record is written and the rest are counted in the `end` record; under `strict` the program stops instead (SFR-E0111)."
    });
    run_input["audit_max_bytes"] = json!({
        "type": "integer",
        "minimum": 1,
        "maximum": MAX_MAX_BYTES,
        "default": DEFAULT_MCP_AUDIT_BYTES,
        "description": "Cap on the bytes of the log's event records, counted as JSON Lines would hold them. Past it, as past `audit_max_records`."
    });
    let audit_item = json!({"type": "object", "properties": {"record": {"type": "string"}, "seq": {"type": "integer"}, "hash": {"type": "string"}}, "required": ["record", "seq", "hash"]});
    let audit_text = json!({
        "type": "string",
        "description": "Present only with `\"audit\": \"text\"`: the audit log as the text of its file, one record a line. Store it as it is: any change breaks its hash chain."
    });
    let audit_seal = json!({
        "type": "string",
        "description": "The hash of the audit log's last record, when a log was asked for and begun. Stored away from the log, it shows later that the log is this run's (`sarfar audit verify FILE --seal HASH`)."
    });
    let mut run_output = with_lock(output(json!({
        "ok": {"type": "boolean"},
        "exit_code": {"type": "integer"},
        "stdout": {"type": "string"},
        "diagnostics": diagnostics
    })));
    run_output["properties"]["audit"] = json!({
        "type": "array",
        "description": "Present only with `\"audit\": true`: the records of the audit log, each an object with `record` (its kind), `seq`, and `hash`.",
        "items": audit_item
    });
    let approval = json!({
        "type": "object",
        "description": "Present only when the program stopped at a step that a person has to approve (`require_approval`, SFR-E0128) or that a person denied (SFR-E0129). Show `request` to the person as it is. No tool call can approve: the person answers with `sarfar approve`, and then the same call goes on past the step, one time.",
        "properties": {
            "digest": {"type": "string", "description": "The SHA-256 of `request`, which names the question."},
            "request": {"type": "string", "description": "The question, as exact JSON text: the text, every value, the place, the program's hashes, and how it was started."}
        },
        "required": ["digest"]
    });
    let with_seal = |mut schema: Value| {
        schema["properties"]["approval"] = approval.clone();
        schema["properties"]["audit_text"] = audit_text.clone();
        schema["properties"]["audit_seal"] = audit_seal.clone();
        // All three are there only when a log was asked for.
        if let Some(required) = schema["required"].as_array_mut() {
            required.retain(|name| name != "audit");
        }
        schema
    };
    run_output = with_seal(run_output);
    check_output["properties"]["review"] = json!({
        "type": "object",
        "description": "Present only with `\"strict\": true` for a program that checks (docs/audit.md): `strict`, `capabilities`, `contracts`, `choices`, `unwraps`, and `limits`.",
        "properties": {
            "strict": {"type": "boolean"},
            "capabilities": {"type": "array"},
            "contracts": {"type": "array"},
            "choices": {"type": "array"},
            "unwraps": {"type": "array"},
            "statements": {"type": "array"},
            "limits": {"type": "object"}
        },
        "required": ["strict", "capabilities", "contracts", "choices", "unwraps", "limits"]
    });
    json!([
        {
            "name": "sarfar_check",
            "title": "Check SARFAR code",
            "description": "Parse, type-check, and ownership-check a SARFAR program without running it, and check its `@allow(...)` declarations against its file calls. Returns its diagnostics, and the file access it declares as `capabilities`, as `sarfar check --output json` does. isError is true when there are any diagnostics.",
            "inputSchema": object(check_props, &["source"]),
            "outputSchema": check_output,
            "annotations": reads_only("Check SARFAR code")
        },
        {
            "name": "sarfar_run",
            "title": "Run a SARFAR program",
            "description": "Check and run a SARFAR program's `main` in the interpreter and return its output, exit code (0 success, 1 diagnostics, 7 when it stopped at a step that a person has to approve, SFR-E0128, with the question in `approval`, and 8 when a person said no, SFR-E0129; no tool call can approve; 6 when the request's worker process was stopped by a hard limit or ended abnormally: SFR-E0112, SFR-E0113), and diagnostics. The program's standard input is `input` (none by default) and its `args()` are `args`, both data, never source; it stops after `max_steps` interpreter steps or past `max_memory` bytes of values or `max_output` bytes of output, and cannot read or write files unless `allow_read` or `allow_write` grants it. A program that declares `@allow(...)` gets only what it declares, and does not start (SFR-E0076) when the grant does not cover a declaration. Output past 64 KiB is cut. isError is true when the program did not check or stopped with an error.",
            "inputSchema": object({
                let mut props = run_input.clone();
                props["input"] = json!({
                    "type": "string",
                    "description": "The program's standard input, read with `read_line()` and `read_input()`. Default: none."
                });
                props["args"] = json!({
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "What `args()` returns. Default: none."
                });
                props
            }, &["source"]),
            "outputSchema": run_output,
            "annotations": runs_code("Run a SARFAR program")
        },
        {
            "name": "sarfar_test",
            "title": "Run SARFAR tests",
            "description": "Check a SARFAR program (`main` is optional) and run each of its `test \"name\" { ... }` blocks on its own, returning the report of `sarfar test --output json`: whether the tests ran (`status`), each test's verdict, output, and the diagnostic that stopped it. Each test gets `max_steps` steps; file access as for sarfar_run. isError is true when the program did not check, did not start (SFR-E0076), or a test failed.",
            "inputSchema": object(test_props, &["source"]),
            "outputSchema": with_lock(output(json!({
                "ok": {"type": "boolean"},
                "status": {
                    "type": "string",
                    "enum": ["ran", "cannot_be_read", "does_not_check", "does_not_start", "stopped"],
                    "description": "`ran` when the program checked and started; `does_not_check` after a static diagnostic, and `does_not_start` when it checked but a capability it declares was not granted (SFR-E0076). No test ran in either."
                },
                "diagnostics": diagnostics,
                "tests": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {"type": "string"},
                            "ok": {"type": "boolean"},
                            "stdout": {"type": "string"},
                            "diagnostics": diagnostics
                        },
                        "required": ["name", "ok", "stdout", "diagnostics"]
                    }
                },
                "passed": {"type": "integer"},
                "failed": {"type": "integer"},
                "filtered_out": {"type": "integer"},
                "skipped": {"type": "integer"}
            }))),
            "annotations": runs_code("Run SARFAR tests")
        },
        {
            "name": "sarfar_fmt",
            "title": "Format SARFAR code",
            "description": "Print a SARFAR program in canonical form, as `sarfar fmt` does, keeping comments. Only parsing has to succeed; type errors do not block formatting. Nothing is written: the formatted text is returned, with `changed` when it differs. isError is true when the source does not parse.",
            "inputSchema": object(source_props(), &["source"]),
            "outputSchema": output(json!({
                "ok": {"type": "boolean"},
                "changed": {"type": "boolean"},
                "formatted": {"type": ["string", "null"]},
                "diagnostics": diagnostics
            })),
            "annotations": reads_only("Format SARFAR code")
        },
        {
            "name": "sarfar_explain",
            "title": "Explain a SARFAR diagnostic",
            "description": "Return the registry entry for a SARFAR diagnostic id such as SFR-E0008 from docs/diagnostics.md: what it means, when it is reported, and how to fix it.",
            "inputSchema": object(json!({
                "id": {
                    "type": "string",
                    "description": "A diagnostic id such as SFR-E0008, as in a diagnostic's `id` field."
                }
            }), &["id"]),
            "outputSchema": output(json!({
                "id": {"type": "string"},
                "title": {"type": "string"},
                "markdown": {"type": "string"},
                "docs": {"type": "string"}
            })),
            "annotations": reads_only("Explain a SARFAR diagnostic")
        },
        {
            "name": "sarfar_symbols",
            "title": "List SARFAR symbols",
            "description": "List the declarations of a SARFAR source, as an editor's outline: functions, structs, enums, traits, impl blocks, constants, main, and tests, with their fields, variants, and methods, each with its kind, its signature, and the spans of the declaration and of its name. An import with an alias is a `module` symbol that lists the `pub` items it reaches (when the program loads). Only parsing has to succeed: when an import cannot be loaded (such as a dependency outside `root`, SFR-E0084), the source's own declarations are still listed and `diagnostics` says why. isError is true when the source does not parse.",
            "inputSchema": object(nav_props(false), &["source"]),
            "outputSchema": {
                "type": "object",
                "$defs": {"symbol": symbol},
                "properties": {
                    "ok": {"type": "boolean"},
                    "symbols": {"type": "array", "items": {"$ref": "#/$defs/symbol"}},
                    "diagnostics": diagnostics
                },
                "required": ["ok", "symbols", "diagnostics"]
            },
            "annotations": reads_only("List SARFAR symbols")
        },
        {
            "name": "sarfar_type_at",
            "title": "Type at a position",
            "description": "The type of the innermost expression at `line` and `column` (1-based; columns count Unicode scalars, as diagnostic spans do), with that expression's span, as an editor's hover shows it. Works in a program with type errors, as long as every file parses. isError is true when the program could not be read.",
            "inputSchema": object(nav_props(true), &["source", "line", "column"]),
            "outputSchema": output(json!({
                "found": {"type": "boolean"},
                "type": {"type": ["string", "null"]},
                "span": {"anyOf": [span.clone(), {"type": "null"}]},
                "diagnostics": load_problems.clone()
            })),
            "annotations": reads_only("Type at a position")
        },
        {
            "name": "sarfar_definition",
            "title": "Go to a SARFAR definition",
            "description": "Where the name at `line` and `column` (1-based; columns count Unicode scalars) is declared: a function, type, field, variant, method, constant, local, or parameter, in the source or in a file it imports. Built-ins and the prelude have no file, so they are not found. isError is true when the program could not be read.",
            "inputSchema": object(nav_props(true), &["source", "line", "column"]),
            "outputSchema": output(json!({
                "found": {"type": "boolean"},
                "definition": {"anyOf": [location.clone(), {"type": "null"}]},
                "diagnostics": load_problems.clone()
            })),
            "annotations": reads_only("Go to a SARFAR definition")
        },
        {
            "name": "sarfar_references",
            "title": "Find SARFAR references",
            "description": "Every use of what the name at `line` and `column` (1-based; columns count Unicode scalars) declares, in the source, the files it imports, and the programs of the `files` that hold the declaration, with the declaration itself unless `include_declaration` is false. Comments and the text of strings are never matches. isError is true when the program could not be read.",
            "inputSchema": object({
                let mut props = nav_props(true);
                props["include_declaration"] = json!({
                    "type": "boolean",
                    "default": true,
                    "description": "List the declaration too (default true)."
                });
                props
            }, &["source", "line", "column"]),
            "outputSchema": output(json!({
                "references": {"type": "array", "items": location},
                "diagnostics": load_problems
            })),
            "annotations": reads_only("Find SARFAR references")
        },
        {
            "name": "sarfar_call",
            "title": "Call a SARFAR entry",
            "description": "Call one `@entry` function of a SARFAR program with its arguments as a JSON object, one key for each parameter, and return its result as JSON. The arguments are data: they are decoded strictly into the parameters' declared types (an unknown, missing, or repeated key, a wrong currency, an amount finer than its currency, a broken invariant are refused, SFR-E0122), then the function's `requires` clauses are checked (one that does not hold is the caller's fault, SFR-E0122), and only then does its body run; its `ensures` are checked on the result. `status` is `returned`, `returned_err` (the function returned the `Err` of its `Result`), `refused` (SFR-E0121 or SFR-E0122: fix the call), `failed` (the program stopped: fix the program), `does_not_check`, or `does_not_start`. Permissions, the limits (`max_steps`, `max_memory`, `max_output`, `max_source`), `strict`, and `audit` are those of sarfar_run, and decoding the arguments and encoding the result count against them: a limit met there is `failed`, not `refused`. The audit log of a call records the function and the length and SHA-256 of the arguments and of the result, never their text. The program gets no standard input. List what may be called with sarfar_entries.",
            "inputSchema": object({
                let mut props = run_input.clone();
                props["function"] = json!({
                    "type": "string",
                    "description": "The name of an `@entry` function of `source` (not of a file it imports)."
                });
                props["arguments"] = json!({
                    "anyOf": [{"type": "object"}, {"type": "string"}],
                    "description": "One key for each parameter, each value as `from_json` reads the parameter's type (docs/json.md): an amount is {\"amount\": \"19.99\", \"currency\": \"EUR\"}, a decimal \"19.99\" or 19.99, a date \"2026-12-15\". An `Option` parameter may be left out. A string is read as the JSON text of the object, by SARFAR's strict reader, which also refuses a key written twice. Default {}."
                });
                props["numbers"] = json!({
                    "type": "boolean",
                    "default": false,
                    "description": "Write decimals and amounts of the result as JSON numbers (to_json_numbers) instead of strings."
                });
                props
            }, &["source", "function"]),
            "outputSchema": with_seal(with_lock(output(json!({
                "ok": {"type": "boolean"},
                "status": {"type": "string", "enum": ["returned", "returned_err", "refused", "failed", "needs_approval", "denied", "does_not_check", "does_not_start", "stopped"]},
                "exit_code": {"type": "integer", "description": "What `sarfar call` exits with: 0 returned, 4 returned_err, 5 refused, 7 needs_approval, 8 denied, 1 otherwise."},
                "function": {"type": "string"},
                "result": {"description": "The result as JSON, as `to_json` writes it, every digit of a number kept; null for a function that returns nothing, and null when the call did not return. A `Result` is {\"Ok\": {\"value\": ...}} or {\"Err\": {\"error\": ...}}."},
                "stdout": {"type": "string", "description": "What the program wrote with `echo` and `print` during the call."},
                "diagnostics": diagnostics,
                "audit": {
                    "type": "array",
                    "description": "Present only with `\"audit\": true`: the records of the call's audit log.",
                    "items": audit_item
                }
            })))),
            "annotations": runs_code("Call a SARFAR entry")
        },
        {
            "name": "sarfar_entries",
            "title": "List SARFAR entries",
            "description": "List the `@entry` functions of a SARFAR program, the functions sarfar_call may call: each with its signature, its parameters with their types, whether each is required, and a JSON Schema of the value each takes, its result's type and schema, and its `requires` and `ensures` clauses as text: the rules a call must meet and the function keeps. isError is true when the program does not check; then `entries` is empty.",
            "inputSchema": object(source_props(), &["source"]),
            "outputSchema": output(json!({
                "ok": {"type": "boolean"},
                "entries": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {"type": "string"},
                            "signature": {"type": "string"},
                            "file": {"type": "string"},
                            "span": span.clone(),
                            "parameters": {"type": "array", "items": {"type": "object", "properties": {
                                "name": {"type": "string"},
                                "type": {"type": "string"},
                                "required": {"type": "boolean"},
                                "lent": {"type": "boolean"},
                                "schema": {"type": "object"}
                            }, "required": ["name", "type", "required", "lent", "schema"]}},
                            "result": {"anyOf": [{"type": "null"}, {"type": "object", "properties": {"type": {"type": "string"}, "schema": {"type": "object"}}, "required": ["type", "schema"]}]},
                            "returns_result": {"type": "boolean"},
                            "contracts": {"type": "array", "items": {"type": "string"}}
                        },
                        "required": ["name", "signature", "file", "span", "parameters", "result", "returns_result", "contracts"]
                    }
                },
                "diagnostics": diagnostics
            })),
            "annotations": reads_only("List SARFAR entries")
        }
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use sarfarc::diagnostics::ErrorId;

    #[test]
    fn every_diagnostic_id_has_an_explanation() {
        for id in ErrorId::ALL {
            let (title, markdown) =
                explain(id.code()).unwrap_or_else(|| panic!("no entry for {}", id.code()));
            assert!(!title.is_empty(), "{}", id.code());
            assert!(markdown.contains("Category `"), "{}", id.code());
        }
        assert!(explain("SFR-E9999").is_none());
    }

    #[test]
    fn output_is_cut_on_a_character_boundary() {
        assert_eq!(cap_output("short".to_string()), "short");
        let exact = "x".repeat(MAX_OUTPUT_BYTES);
        assert_eq!(cap_output(exact.clone()), exact);
        // Three bytes each, and 65536 is not a multiple of three.
        let long = "€".repeat(MAX_OUTPUT_BYTES);
        let cut = cap_output(long);
        let (kept, note) = cut.split_once('\n').unwrap();
        assert_eq!(kept.len(), MAX_OUTPUT_BYTES - 1);
        assert!(kept.chars().all(|c| c == '€'));
        assert_eq!(
            note,
            format!(
                "[sarfar mcp: output cut after {} of {} bytes]\n",
                MAX_OUTPUT_BYTES - 1,
                3 * MAX_OUTPUT_BYTES
            )
        );
    }
}
