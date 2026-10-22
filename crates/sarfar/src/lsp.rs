//! `sarfar lsp` (v0.21): a Language Server Protocol server over stdin and
//! stdout, so editors show SARFAR errors as you type, format documents, and
//! show the type under the cursor.
//!
//! Positions: SARFAR spans are 1-based with columns in Unicode scalars; LSP
//! positions are 0-based with columns in UTF-16 code units. `utf16_column`
//! and `scalar_column` convert between them using the text of the line.
//!
//! The server never stops on bad input: a malformed message gets a parse
//! error (-32700) and the server reads the next one.

use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, Write};

use sarfarc::{check_source, format_source, type_at, Diagnostic};
use serde_json::{json, Value};

/// JSON-RPC and LSP error codes.
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const SERVER_NOT_INITIALIZED: i64 = -32002;

/// Serve until the client sends `exit`, or input ends. Returns the process
/// exit code: 0 if `shutdown` came first, as the protocol asks, else 1.
pub fn serve() -> i32 {
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut server = Server::default();
    loop {
        match read_message(&mut input) {
            Frame::End => return 1,
            Frame::Bad => send_error(Value::Null, PARSE_ERROR, "could not parse the message"),
            Frame::Message(message) => {
                if let Some(code) = server.handle(&message) {
                    return code;
                }
            }
        }
    }
}

#[derive(Default)]
struct Server {
    initialized: bool,
    shutting_down: bool,
    /// Open documents by URI.
    docs: HashMap<String, String>,
    /// Other files that had diagnostics after checking each open document, so
    /// they can be cleared once fixed or closed.
    published: HashMap<String, HashSet<String>>,
}

impl Server {
    /// Handle one message. `Some(code)` means stop with that exit code.
    fn handle(&mut self, message: &Value) -> Option<i32> {
        // A message without a method is a response to something we sent; we
        // send no requests, so there is nothing to do.
        let method = message.get("method").and_then(Value::as_str)?;
        let id = message.get("id").cloned();
        let params = &message["params"];
        if method == "exit" {
            return Some(if self.shutting_down { 0 } else { 1 });
        }
        if let Some(id) = id {
            self.request(id, method, params);
        } else if self.initialized && !self.shutting_down {
            self.notification(method, params);
        }
        None
    }

    fn request(&mut self, id: Value, method: &str, params: &Value) {
        if method == "initialize" {
            self.initialized = true;
            return reply(id, initialize_result());
        }
        if !self.initialized {
            return send_error(id, SERVER_NOT_INITIALIZED, "initialize first");
        }
        if self.shutting_down {
            return send_error(id, INVALID_REQUEST, "the server is shutting down");
        }
        match method {
            "shutdown" => {
                self.shutting_down = true;
                reply(id, Value::Null);
            }
            "textDocument/hover" => reply(id, self.hover(params)),
            "textDocument/formatting" => reply(id, self.format(params)),
            _ => send_error(id, METHOD_NOT_FOUND, &format!("method not found: {method}")),
        }
    }

    /// Notifications get no reply, including unknown ones and `$/...`.
    fn notification(&mut self, method: &str, params: &Value) {
        match method {
            "textDocument/didOpen" => {
                let doc = &params["textDocument"];
                self.update(doc["uri"].as_str(), doc["text"].as_str());
            }
            "textDocument/didChange" => {
                let uri = params["textDocument"]["uri"].as_str();
                // Full sync: the last change holds the whole text.
                let text = params["contentChanges"]
                    .as_array()
                    .and_then(|changes| changes.last())
                    .and_then(|change| change["text"].as_str());
                self.update(uri, text);
            }
            "textDocument/didClose" => {
                if let Some(uri) = params["textDocument"]["uri"].as_str() {
                    self.docs.remove(uri);
                    for other in self.published.remove(uri).unwrap_or_default() {
                        publish(&other, Vec::new());
                    }
                    publish(uri, Vec::new());
                }
            }
            _ => {}
        }
    }

    fn update(&mut self, uri: Option<&str>, text: Option<&str>) {
        let (Some(uri), Some(text)) = (uri, text) else {
            return;
        };
        self.docs.insert(uri.to_string(), text.to_string());
        self.check(uri);
    }

    /// Check a document and publish diagnostics for it and for any imported
    /// file they point into.
    fn check(&mut self, uri: &str) {
        let Some(text) = self.docs.get(uri) else {
            return;
        };
        let path = uri_to_path(uri);
        let report = check_source(&path, text);
        let mut by_file: HashMap<String, Vec<Value>> = HashMap::new();
        by_file.insert(uri.to_string(), Vec::new());
        for diag in &report.diagnostics {
            let (target, doc) = if diag.file == path {
                (uri.to_string(), Some(text.as_str()))
            } else {
                (path_to_uri(&diag.file), None)
            };
            by_file.entry(target).or_default().push(to_lsp(diag, doc));
        }
        let now: HashSet<String> = by_file.keys().filter(|u| *u != uri).cloned().collect();
        for stale in self.published.get(uri).cloned().unwrap_or_default() {
            if !now.contains(&stale) {
                publish(&stale, Vec::new());
            }
        }
        for (target, diags) in by_file {
            publish(&target, diags);
        }
        self.published.insert(uri.to_string(), now);
    }

    fn hover(&self, params: &Value) -> Value {
        let Some((uri, text, line, character)) = self.position(params) else {
            return Value::Null;
        };
        let line_text = text.lines().nth(line).unwrap_or_default();
        let column = scalar_column(line_text, character);
        let path = uri_to_path(uri);
        match type_at(&path, text, line as u32 + 1, column + 1) {
            Some((_, ty)) => json!({
                "contents": {"kind": "markdown", "value": format!("```sarfar\n{ty}\n```")}
            }),
            None => Value::Null,
        }
    }

    fn format(&self, params: &Value) -> Value {
        let Some(uri) = params["textDocument"]["uri"].as_str() else {
            return Value::Null;
        };
        let Some(text) = self.docs.get(uri) else {
            return Value::Null;
        };
        match format_source(&uri_to_path(uri), text) {
            Ok(formatted) if formatted == *text => json!([]),
            Ok(formatted) => json!([{
                "range": {"start": {"line": 0, "character": 0}, "end": end_of(text)},
                "newText": formatted
            }]),
            // Code that does not parse is left alone; its errors are shown.
            Err(_) => Value::Null,
        }
    }

    fn position<'a>(&'a self, params: &Value) -> Option<(&'a str, &'a str, usize, u32)> {
        let uri = params["textDocument"]["uri"].as_str()?;
        let (uri, text) = self.docs.get_key_value(uri)?;
        let line = usize::try_from(params["position"]["line"].as_u64()?).ok()?;
        let character = u32::try_from(params["position"]["character"].as_u64()?).ok()?;
        Some((uri.as_str(), text.as_str(), line, character))
    }
}

fn initialize_result() -> Value {
    json!({
        "capabilities": {
            "textDocumentSync": 1,
            "hoverProvider": true,
            "documentFormattingProvider": true
        },
        "serverInfo": {"name": "sarfar", "version": sarfarc::VERSION}
    })
}

/// The position just after the last character of `text`.
fn end_of(text: &str) -> Value {
    let last = text.split('\n').count() - 1;
    let line = text.rsplit('\n').next().unwrap_or_default();
    let line = line.strip_suffix('\r').unwrap_or(line);
    let width: usize = line.chars().map(char::len_utf16).sum();
    json!({"line": last, "character": width})
}

/// A SARFAR diagnostic as an LSP diagnostic. `doc` is the document's text
/// when the diagnostic is in it, for exact columns on any line.
fn to_lsp(diag: &Diagnostic, doc: Option<&str>) -> Value {
    let start_line = diag.span.start.line.saturating_sub(1);
    let end_line = diag.span.end.line.saturating_sub(1);
    let line_text = |line: u32| -> Option<&str> {
        if line == start_line {
            return Some(diag.snippet.as_str());
        }
        doc?.lines().nth(line as usize)
    };
    let start = utf16_column(line_text(start_line).unwrap_or(""), diag.span.start.column);
    let end = match line_text(end_line) {
        Some(text) => utf16_column(text, diag.span.end.column),
        None => diag.span.end.column.saturating_sub(1),
    };
    let mut message = diag.message.clone();
    if let Some(fix) = &diag.suggested_fix {
        message.push_str("\nfix: ");
        message.push_str(fix);
    }
    json!({
        "range": {
            "start": {"line": start_line, "character": start},
            "end": {"line": end_line, "character": end}
        },
        "severity": 1,
        "code": diag.id,
        "source": "sarfar",
        "message": message
    })
}

/// UTF-16 offset of the 1-based scalar column `column` in `line`.
fn utf16_column(line: &str, column: u32) -> u32 {
    let scalars = column.saturating_sub(1) as usize;
    let before: usize = line.chars().take(scalars).map(char::len_utf16).sum();
    // Past the end of the line (an end column after the last character).
    let extra = scalars.saturating_sub(line.chars().count());
    u32::try_from(before + extra).unwrap_or(u32::MAX)
}

/// 0-based scalar column of the UTF-16 offset `units` in `line`.
fn scalar_column(line: &str, units: u32) -> u32 {
    let mut seen = 0u32;
    let mut column = 0u32;
    for ch in line.chars() {
        if seen >= units {
            break;
        }
        seen += ch.len_utf16() as u32;
        column += 1;
    }
    column
}

fn uri_to_path(uri: &str) -> String {
    let raw = uri.strip_prefix("file://").unwrap_or(uri);
    percent_decode(raw)
}

fn path_to_uri(path: &str) -> String {
    let mut out = String::from("file://");
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// `%XX` escapes to bytes. Works on bytes, so malformed escapes next to
/// multi-byte characters are kept as they are rather than split.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let hex = |b: u8| (b as char).to_digit(16);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if let (Some(&hi), Some(&lo)) = (bytes.get(i + 1), bytes.get(i + 2)) {
                if let (Some(hi), Some(lo)) = (hex(hi), hex(lo)) {
                    out.push((hi * 16 + lo) as u8);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn reply(id: Value, result: Value) {
    send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn send_error(id: Value, code: i64, message: &str) {
    send(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}));
}

fn publish(uri: &str, diagnostics: Vec<Value>) {
    send(&json!({
        "jsonrpc": "2.0",
        "method": "textDocument/publishDiagnostics",
        "params": {"uri": uri, "diagnostics": diagnostics}
    }));
}

fn send(message: &Value) {
    let body = message.to_string();
    let mut out = io::stdout().lock();
    let _ = write!(out, "Content-Length: {}\r\n\r\n{body}", body.len());
    let _ = out.flush();
}

enum Frame {
    Message(Value),
    /// A frame that could not be read: answered with a parse error.
    Bad,
    End,
}

/// One message: headers, a blank line, then `Content-Length` bytes of JSON.
fn read_message(input: &mut impl BufRead) -> Frame {
    let mut length = None;
    loop {
        let mut raw = Vec::new();
        match input.read_until(b'\n', &mut raw) {
            Ok(0) | Err(_) => return Frame::End,
            Ok(_) => {}
        }
        let line = String::from_utf8_lossy(&raw);
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                length = value.trim().parse::<usize>().ok();
            }
        }
    }
    let Some(length) = length else {
        return Frame::Bad;
    };
    let mut body = vec![0; length];
    if input.read_exact(&mut body).is_err() {
        return Frame::End;
    }
    match serde_json::from_slice(&body) {
        Ok(message) => Frame::Message(message),
        Err(_) => Frame::Bad,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_convert_between_scalars_and_utf16() {
        let line = "a😀b";
        assert_eq!(utf16_column(line, 1), 0);
        assert_eq!(utf16_column(line, 3), 3);
        assert_eq!(utf16_column(line, 4), 4);
        assert_eq!(scalar_column(line, 3), 2);
        assert_eq!(scalar_column(line, 0), 0);
    }

    #[test]
    fn uris_round_trip_and_bad_escapes_are_kept() {
        let path = "/tmp/my dir/ä.sfr";
        assert_eq!(uri_to_path(&path_to_uri(path)), path);
        assert_eq!(percent_decode("a%aé%41"), "a%aéA");
        assert_eq!(percent_decode("%4"), "%4");
    }
}
