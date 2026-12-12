//! `sarfar mcp` (v0.44): a Model Context Protocol server over stdio, so AI
//! agents can check, run, test, format, and look up SARFAR code.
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

use std::io::{self, BufRead, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use sarfarc::{
    check_source_with, format_source, report_exit_code, run_source_with, test_source_with, Access,
    Imports, Input, Interface, RunOptions, DEFAULT_MCP_STEPS, VERSION,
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
/// Program output returned per run or per test. More is cut, and the cut
/// is marked in the text.
const MAX_OUTPUT_BYTES: usize = 64 * 1024;
/// How long a client may cache `tools/list` and `server/discover`: the
/// tools change only with the binary.
const CACHE_TTL_MS: u64 = 3_600_000;

/// The diagnostics registry, for `sarfar_explain`.
const DIAGNOSTICS_MD: &str = include_str!("../../../docs/diagnostics.md");

/// What the server tells the model about itself.
const INSTRUCTIONS: &str = "Tools for SARFAR, a statically typed programming language (`.sfr` files). Pass the program text as `source`. sarfar_check parses, type-checks, and ownership-checks it; sarfar_run runs it with a step limit, no input, and no file access unless the call grants it; sarfar_test runs its `test` blocks; sarfar_fmt prints it in canonical form; sarfar_explain describes an SFR-E diagnostic id. Diagnostics are JSON with stable ids, spans, and suggested fixes. Imports are read only under `root`, a directory the call names.";

/// Serve until stdin ends. Returns the process exit code.
pub fn serve() -> i32 {
    eprintln!("sarfar mcp {VERSION}: serving the Model Context Protocol on stdin and stdout");
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut server = Server::default();
    let mut line = Vec::new();
    loop {
        line.clear();
        match input.read_until(b'\n', &mut line) {
            Ok(0) => return 0,
            Ok(_) => {}
            Err(err) => {
                eprintln!("sarfar mcp: cannot read stdin: {err}");
                return 1;
            }
        }
        if let Some(reply) = server.handle_line(&line) {
            send(&reply);
        }
    }
}

/// One message per line. `Value`'s `Display` is compact JSON, which never
/// contains a raw newline.
fn send(message: &Value) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{message}");
    let _ = out.flush();
}

#[derive(Default)]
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
        let message: Value = match serde_json::from_slice(text) {
            Ok(message) => message,
            Err(err) => {
                return Some(error_response(
                    Value::Null,
                    RpcError::new(PARSE_ERROR, format!("Parse error: {err}")),
                ))
            }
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
                    .filter_map(|item| self.handle_message(item))
                    .collect();
                (!replies.is_empty()).then_some(Value::Array(replies))
            }
            message => self.handle_message(&message),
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
        Ok(Outcome { structured, failed }) => json!({
            "content": [{"type": "text", "text": structured.to_string()}],
            "structuredContent": structured,
            "isError": failed
        }),
        Err(message) => json!({
            "content": [{"type": "text", "text": format!("Invalid arguments for `{name}`: {message}")}],
            "isError": true
        }),
    })
}

/// What a tool found. `failed` when the code has diagnostics, a test
/// failed, or the run stopped with an error.
struct Outcome {
    structured: Value,
    failed: bool,
}

fn tool_check(arguments: &Map<String, Value>) -> Result<Outcome, String> {
    let args = Args::read(arguments, &[])?;
    let report = check_source_with(&args.path, &args.source, &args.options);
    Ok(Outcome {
        failed: !report.ok,
        structured: json!(report),
    })
}

fn tool_run(arguments: &Map<String, Value>) -> Result<Outcome, String> {
    let args = Args::read(arguments, RUN_KEYS)?;
    let mut report = run_source_with(&args.path, &args.source, &args.options);
    let exit_code = report_exit_code(&report);
    report.stdout = cap_output(std::mem::take(&mut report.stdout));
    Ok(Outcome {
        failed: !report.ok,
        structured: json!({
            "ok": report.ok,
            "exit_code": exit_code,
            "stdout": report.stdout,
            "diagnostics": report.diagnostics
        }),
    })
}

fn tool_test(arguments: &Map<String, Value>) -> Result<Outcome, String> {
    let args = Args::read(arguments, TEST_KEYS)?;
    let mut report = test_source_with(
        &args.path,
        &args.source,
        &args.options,
        args.filter.as_deref(),
    );
    for test in &mut report.tests {
        test.stdout = cap_output(std::mem::take(&mut test.stdout));
    }
    Ok(Outcome {
        failed: !report.ok,
        structured: json!(report),
    })
}

fn tool_fmt(arguments: &Map<String, Value>) -> Result<Outcome, String> {
    let args = Args::read(arguments, &[])?;
    Ok(match format_source(&args.path, &args.source) {
        Ok(formatted) => Outcome {
            failed: false,
            structured: json!({
                "ok": true,
                "changed": formatted != args.source,
                "formatted": formatted,
                "diagnostics": []
            }),
        },
        Err(report) => Outcome {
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
        failed: false,
        structured: json!({
            "id": id,
            "title": title,
            "markdown": markdown,
            "docs": format!("docs/diagnostics.md#{}", id.to_ascii_lowercase())
        }),
    })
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
const RUN_KEYS: &[&str] = &["max_steps", "allow_read", "allow_write"];
const TEST_KEYS: &[&str] = &["max_steps", "allow_read", "allow_write", "filter"];

/// A source tool's arguments, checked.
struct Args {
    source: String,
    path: String,
    filter: Option<String>,
    options: RunOptions,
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
        let files_dir = match &imports {
            Imports::Under(root) => Some(root.clone()),
            _ => None,
        };
        Ok(Args {
            source,
            path,
            filter: string(arguments, "filter")?,
            options: RunOptions {
                args: Vec::new(),
                stdin: Input::Text(String::new()),
                stream: false,
                read,
                write,
                max_steps: Some(max_steps),
                imports,
                // Advice names `allow_read` and `sarfar_test`, not the
                // CLI's `--allow-read` and `sarfar test` (v0.47).
                interface: Interface::Mcp,
                declared: Vec::new(),
                files_dir,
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
                "description": "Directory that `import`s are resolved against; imports must stay inside it. Without it, any import is an error (SFR-E0051). A relative path is relative to the directory the server was started in."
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
        props["allow_read"] = grant("read", "read_file", "--allow-read");
        props["allow_write"] = grant("create or replace", "write_file", "--allow-write");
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
    // `@allow` declarations (v0.52): listed only when the program has some,
    // so the field is not required.
    let mut check_output = output(json!({
        "ok": {"type": "boolean"},
        "stdout": {"type": "string"},
        "diagnostics": diagnostics
    }));
    check_output["properties"]["capabilities"] = json!({
        "type": "array",
        "description": "The program's `@allow(...)` declarations, present only when it has some: the file access it expects. A run must grant each one (`allow_read` / `allow_write` covering `path`), or the program does not start (SFR-E0076); a wider grant is narrowed to them.",
        "items": {
            "type": "object",
            "properties": {
                "kind": {"type": "string", "enum": ["read", "write"]},
                "dir": {"type": ["string", "null"], "description": "The directory as written; null for a bare declaration, which takes whatever directories the run grants."},
                "path": {"type": ["string", "null"], "description": "The directory a grant must cover: `dir` inside `root`, written relative to `root`, as `allow_read` and `allow_write` directories are. Null for a bare declaration or without `root`."},
                "file": {"type": "string"},
                "span": {"type": "object"}
            },
            "required": ["kind", "dir", "path", "file", "span"]
        }
    });
    let reads_only = |title: &str| json!({"title": title, "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false});
    let runs_code = |title: &str| json!({"title": title, "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": false});
    let mut test_props = run_props("each test");
    test_props["filter"] = json!({
        "type": "string",
        "description": "Only run the tests whose name contains this text (like `sarfar test --filter`)."
    });
    json!([
        {
            "name": "sarfar_check",
            "title": "Check SARFAR code",
            "description": "Parse, type-check, and ownership-check a SARFAR program without running it, and check its `@allow(...)` declarations against its file calls. Returns its diagnostics, and the file access it declares as `capabilities`, as `sarfar check --output json` does. isError is true when there are any diagnostics.",
            "inputSchema": object(source_props(), &["source"]),
            "outputSchema": check_output,
            "annotations": reads_only("Check SARFAR code")
        },
        {
            "name": "sarfar_run",
            "title": "Run a SARFAR program",
            "description": "Check and run a SARFAR program's `main` in the interpreter and return its output, exit code (0 success, 1 diagnostics), and diagnostics. The program gets no standard input and no arguments, stops after `max_steps` interpreter steps, and cannot read or write files unless `allow_read` or `allow_write` grants it. A program that declares `@allow(...)` gets only what it declares, and does not start (SFR-E0076) when the grant does not cover a declaration. Output past 64 KiB is cut. isError is true when the program did not check or stopped with an error.",
            "inputSchema": object(run_props("the program"), &["source"]),
            "outputSchema": output(json!({
                "ok": {"type": "boolean"},
                "exit_code": {"type": "integer"},
                "stdout": {"type": "string"},
                "diagnostics": diagnostics
            })),
            "annotations": runs_code("Run a SARFAR program")
        },
        {
            "name": "sarfar_test",
            "title": "Run SARFAR tests",
            "description": "Check a SARFAR program (`main` is optional) and run each of its `test \"name\" { ... }` blocks on its own, returning the report of `sarfar test --output json`: whether the tests ran (`status`), each test's verdict, output, and the diagnostic that stopped it. Each test gets `max_steps` steps; file access as for sarfar_run. isError is true when the program did not check, did not start (SFR-E0076), or a test failed.",
            "inputSchema": object(test_props, &["source"]),
            "outputSchema": output(json!({
                "ok": {"type": "boolean"},
                "status": {
                    "type": "string",
                    "enum": ["ran", "cannot_be_read", "does_not_check", "does_not_start"],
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
            })),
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
