//! The Model Context Protocol as SARFAR's two servers of it share it: `sarfar
//! mcp` ([`crate::mcp`]), whose tools work on source text, and `sarfar
//! serve` ([`crate::serve`]), whose tools are the entries of one program.
//!
//! Here is what does not depend on the tools: the revisions and how a
//! request says which one it speaks, the strict reading of a message, the
//! methods, the shape of results and errors, and a line of standard input
//! read within a cap. What a server offers it says through [`Tools`].

use std::io::{self, BufRead};

use serde_json::{json, Map, Value};

use crate::strict::Node;

/// Every revision this server speaks, newest first. The first has no
/// handshake; the others open with `initialize`.
pub const SUPPORTED: [&str; 5] = [
    "2026-07-28",
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];
/// What `initialize` answers when the client asks for a revision this
/// server does not have: the newest one with a handshake.
const LATEST_HANDSHAKE: &str = "2025-11-25";

pub const PROTOCOL_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";

/// JSON-RPC error codes, and MCP's for an unsupported revision.
pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;
pub const UNSUPPORTED_PROTOCOL_VERSION: i64 = -32022;

/// What [`read_line`] found.
pub enum Line {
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
pub fn read_line(input: &mut impl BufRead, cap: u64, line: &mut Vec<u8>) -> io::Result<Line> {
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

/// What a server offers over the protocol.
pub trait Tools {
    /// What it says about itself: `serverInfo`.
    fn server_info(&self) -> Value;
    /// What it tells the model about its tools.
    fn instructions(&self) -> String;
    /// `tools/list`: the tools, always in the same order.
    fn list(&self) -> Value;
    /// How long, in milliseconds, a client may keep `tools/list` and
    /// `server/discover`, and for whom (`public` or `private`).
    fn cache(&self) -> (u64, &'static str);
    /// `tools/call`. The error is one of the protocol; a tool that fails
    /// is a result.
    fn call(&mut self, params: &Value) -> Result<Value, RpcError>;
    /// Each message before it is handled, with its text and its strict
    /// reading, for a server that needs a value as the client wrote it.
    fn sent(&mut self, _message: Option<&Node>, _text: &[u8]) {}
    /// Each request before it is answered: an error refuses it.
    fn admit(&mut self, _method: &str, _params: &Value) -> Result<(), RpcError> {
        Ok(())
    }
}

/// What a server keeps of a client between its messages.
#[derive(Clone, Copy, Default)]
pub struct Session {
    /// Whether a client has opened with `initialize`, which lets later
    /// requests leave out `_meta`.
    pub initialized: bool,
}

/// A JSON-RPC error.
pub struct RpcError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

impl RpcError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        RpcError {
            code,
            message: message.into(),
            data: None,
        }
    }

    pub fn invalid_params(message: impl Into<String>) -> Self {
        RpcError::new(INVALID_PARAMS, message)
    }
}

pub fn error_response(id: Value, error: RpcError) -> Value {
    let mut body = json!({"code": error.code, "message": error.message});
    if let Some(data) = error.data {
        body["data"] = data;
    }
    json!({"jsonrpc": "2.0", "id": id, "error": body})
}

impl Session {
    /// One line of input: a message, a batch of them, or nothing. Returns
    /// what to write back, if anything.
    pub fn handle_line(&mut self, line: &[u8], tools: &mut dyn Tools) -> Option<Value> {
        let text = line.trim_ascii();
        if text.is_empty() {
            return None;
        }
        // A strict first reading (v0.78): a key written twice is refused,
        // and the text of each value is kept.
        let strict = crate::strict::parse(text);
        let id_of = |node: &Node| -> Value {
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
                    Node::Object(..) => id_of(node),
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
                    Some(node @ Node::Object(..)) => id_of(node),
                    _ => Value::Null,
                };
                return Some(error_response(
                    id,
                    RpcError::new(PARSE_ERROR, format!("Parse error: {err}")),
                ));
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
                    .enumerate()
                    .filter_map(|(i, item)| {
                        let node = match &strict {
                            Some(Node::Array(nodes, _)) => nodes.get(i),
                            _ => None,
                        };
                        tools.sent(node, text);
                        self.handle_message(item, tools)
                    })
                    .collect();
                (!replies.is_empty()).then_some(Value::Array(replies))
            }
            message => {
                tools.sent(strict.as_ref(), text);
                self.handle_message(&message, tools)
            }
        }
    }

    fn handle_message(&mut self, message: &Value, tools: &mut dyn Tools) -> Option<Value> {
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
        // Notifications get no reply, and nothing is done for one:
        // `notifications/initialized`, `notifications/cancelled`, and any
        // other, a `tools/call` without an `id` included.
        let id = id?;
        Some(match self.request(method, params, tools) {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err(error) => error_response(id, error),
        })
    }

    fn request(
        &mut self,
        method: &str,
        params: &Value,
        tools: &mut dyn Tools,
    ) -> Result<Value, RpcError> {
        tools.admit(method, params)?;
        match method {
            "initialize" => self.initialize(params, tools),
            // Part of every handshake revision; harmless to answer always.
            "ping" => Ok(finish(json!({}), modern_version(params).is_some(), tools)),
            "server/discover" => {
                self.era(params)?;
                let (ttl, scope) = tools.cache();
                let result = json!({
                    "supportedVersions": SUPPORTED,
                    "capabilities": capabilities(),
                    "instructions": tools.instructions(),
                    "ttlMs": ttl,
                    "cacheScope": scope
                });
                Ok(finish(result, true, tools))
            }
            "tools/list" => {
                let modern = self.era(params)?;
                if params.get("cursor").is_some_and(|c| !c.is_null()) {
                    return Err(RpcError::invalid_params(
                        "Invalid params: unknown cursor (the tool list has one page)",
                    ));
                }
                let mut result = json!({"tools": tools.list()});
                if modern {
                    let (ttl, scope) = tools.cache();
                    result["ttlMs"] = json!(ttl);
                    result["cacheScope"] = json!(scope);
                }
                Ok(finish(result, modern, tools))
            }
            "tools/call" => {
                let modern = self.era(params)?;
                Ok(finish(tools.call(params)?, modern, tools))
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
    fn initialize(&mut self, params: &Value, tools: &dyn Tools) -> Result<Value, RpcError> {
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
            "serverInfo": tools.server_info(),
            "instructions": tools.instructions()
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
pub fn modern_version(params: &Value) -> Option<&Value> {
    params.get("_meta")?.get(PROTOCOL_VERSION)
}

/// A modern result says it is complete and who answered.
pub fn finish(mut result: Value, modern: bool, tools: &dyn Tools) -> Value {
    if modern {
        result["resultType"] = json!("complete");
        result["_meta"][SERVER_INFO] = tools.server_info();
    }
    result
}

fn capabilities() -> Value {
    json!({"tools": {"listChanged": false}})
}

/// A reply as the line it is sent as. `Value`'s `Display` is compact
/// JSON, which never contains a raw newline.
pub fn render(message: &Value) -> String {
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
}

/// A marker no program and no client can write: random per process.
pub fn raw_marker(raw: String) -> Value {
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
