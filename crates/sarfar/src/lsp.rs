//! `sarfar lsp` (v0.21): a Language Server Protocol server over stdin and
//! stdout, so editors show SARFAR errors as you type, format documents, and
//! show the type under the cursor. Since v0.39 it also goes to definitions,
//! completes names and members, and lists a document's symbols; since v0.43
//! it finds references and renames.
//!
//! Positions: SARFAR spans are 1-based with columns in Unicode scalars; LSP
//! positions are 0-based with columns in UTF-16 code units. `utf16_column`
//! and `scalar_column` convert between them using the text of the line.
//!
//! The server never stops on bad input: a malformed message gets a parse
//! error (-32700) and the server reads the next one.

use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};

use sarfarc::{
    check_source, completions_at, definition_at, document_symbols, format_source,
    prepare_rename_at, references_at, rename_at, type_at, CompletionKind, Diagnostic, Pos, Span,
    Symbol, SymbolKind,
};
use serde_json::{json, Value};

/// JSON-RPC and LSP error codes.
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const SERVER_NOT_INITIALIZED: i64 = -32002;
/// A valid request that could not be carried out, such as a refused rename.
const REQUEST_FAILED: i64 = -32803;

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
            return reply(id, initialize_result(params));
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
            "textDocument/definition" => reply(id, self.definition(params)),
            "textDocument/completion" => reply(id, self.completion(params)),
            "textDocument/documentSymbol" => reply(id, self.symbols(params)),
            "textDocument/references" => reply(id, self.references(params)),
            "textDocument/prepareRename" => reply(id, self.prepare_rename(params)),
            "textDocument/rename" => match self.rename(params) {
                Ok(edit) => reply(id, edit),
                Err(why) => send_error(id, REQUEST_FAILED, &why),
            },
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

    /// The declaration of the name under the cursor, in this file or in a
    /// file it imports (v0.39).
    fn definition(&self, params: &Value) -> Value {
        let Some((uri, text, line, character)) = self.position(params) else {
            return Value::Null;
        };
        let column = scalar_column(text.lines().nth(line).unwrap_or_default(), character);
        let path = uri_to_path(uri);
        let Some(found) = definition_at(&path, text, line as u32 + 1, column + 1) else {
            return Value::Null;
        };
        // An imported file is read from disk, as the definition was found
        // there: its text gives the UTF-16 columns.
        let (target, target_text) = if found.file == path {
            (uri.to_string(), text.to_string())
        } else {
            let on_disk = std::fs::read_to_string(&found.file).unwrap_or_default();
            (path_to_uri(&found.file), on_disk)
        };
        json!({"uri": target, "range": Lines::new(&target_text).range(found.span)})
    }

    /// Names that fit at the cursor, or members after a `.` (v0.39).
    fn completion(&self, params: &Value) -> Value {
        let Some((uri, text, line, character)) = self.position(params) else {
            return Value::Null;
        };
        let column = scalar_column(text.lines().nth(line).unwrap_or_default(), character);
        let items: Vec<Value> =
            completions_at(&uri_to_path(uri), text, line as u32 + 1, column + 1)
                .into_iter()
                .map(|item| {
                    let mut out = json!({"label": item.label, "kind": completion_kind(item.kind)});
                    if !item.detail.is_empty() {
                        out["detail"] = json!(item.detail);
                    }
                    out
                })
                .collect();
        json!(items)
    }

    /// The document's declarations, nested (v0.39). `null` when it does
    /// not parse.
    fn symbols(&self, params: &Value) -> Value {
        let Some(uri) = params["textDocument"]["uri"].as_str() else {
            return Value::Null;
        };
        let Some(text) = self.docs.get(uri) else {
            return Value::Null;
        };
        match document_symbols(&uri_to_path(uri), text) {
            Some(symbols) => {
                let lines = Lines::new(text);
                json!(symbols
                    .iter()
                    .map(|s| symbol_json(s, &lines))
                    .collect::<Vec<_>>())
            }
            None => Value::Null,
        }
    }

    /// Every use of the symbol under the cursor (v0.43), in this file, the
    /// files it imports, and the open files whose programs hold the
    /// declaration's file.
    fn references(&self, params: &Value) -> Value {
        let Some((uri, text, line, character)) = self.position(params) else {
            return Value::Null;
        };
        let column = scalar_column(text.lines().nth(line).unwrap_or_default(), character);
        let include = params["context"]["includeDeclaration"]
            .as_bool()
            .unwrap_or(false);
        let found = references_at(
            &uri_to_path(uri),
            text,
            line as u32 + 1,
            column + 1,
            include,
            &self.others(uri),
        );
        let texts = self.texts(found.iter().map(|loc| loc.file.as_str()));
        let files = by_file(&texts);
        json!(found
            .iter()
            .map(|loc| {
                let (uri, lines) = &files[loc.file.as_str()];
                json!({"uri": uri, "range": lines.range(loc.span)})
            })
            .collect::<Vec<_>>())
    }

    /// The name under the cursor and its range, or `null` where nothing
    /// can be renamed (v0.43).
    fn prepare_rename(&self, params: &Value) -> Value {
        let Some((uri, text, line, character)) = self.position(params) else {
            return Value::Null;
        };
        let column = scalar_column(text.lines().nth(line).unwrap_or_default(), character);
        match prepare_rename_at(&uri_to_path(uri), text, line as u32 + 1, column + 1) {
            Ok((span, name)) => json!({
                "range": Lines::new(text).range(span),
                "placeholder": name
            }),
            Err(_) => Value::Null,
        }
    }

    /// A `WorkspaceEdit` that renames the symbol under the cursor in every
    /// file that uses it (v0.43), or why it cannot be renamed.
    fn rename(&self, params: &Value) -> Result<Value, String> {
        let (uri, text, line, character) = self
            .position(params)
            .ok_or("no open document at that position")?;
        let new_name = params["newName"].as_str().ok_or("no new name")?;
        let column = scalar_column(text.lines().nth(line).unwrap_or_default(), character);
        let edits = rename_at(
            &uri_to_path(uri),
            text,
            line as u32 + 1,
            column + 1,
            new_name,
            &self.others(uri),
        )?;
        let texts = self.texts(edits.iter().map(|edit| edit.file.as_str()));
        let files = by_file(&texts);
        let mut changes = serde_json::Map::new();
        for edit in &edits {
            let (target, lines) = &files[edit.file.as_str()];
            let list = changes
                .entry(target.to_string())
                .or_insert_with(|| json!([]));
            if let Some(list) = list.as_array_mut() {
                list.push(json!({"range": lines.range(edit.span), "newText": edit.new_text}));
            }
        }
        Ok(json!({"changes": changes}))
    }

    /// The open documents other than `uri`, as paths and texts.
    fn others(&self, uri: &str) -> Vec<(String, String)> {
        self.docs
            .iter()
            .filter(|(other, _)| *other != uri)
            .map(|(other, text)| (uri_to_path(other), text.clone()))
            .collect()
    }

    /// The URI and the text of each file: an open document's own text, or
    /// what is on disk, for UTF-16 columns.
    fn texts<'a>(&self, paths: impl Iterator<Item = &'a str>) -> HashMap<String, (String, String)> {
        let open: HashMap<PathBuf, (&String, &String)> = self
            .docs
            .iter()
            .map(|(uri, text)| (resolved(&uri_to_path(uri)), (uri, text)))
            .collect();
        let mut out = HashMap::new();
        for path in paths {
            if out.contains_key(path) {
                continue;
            }
            let (uri, text) = match open.get(&resolved(path)) {
                Some((uri, text)) => ((*uri).clone(), (*text).clone()),
                None => (
                    path_to_uri(path),
                    std::fs::read_to_string(path).unwrap_or_default(),
                ),
            };
            out.insert(path.to_string(), (uri, text));
        }
        out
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
        // Below `u32::MAX`, so the 1-based line SARFAR uses fits in a `u32`.
        let line = u32::try_from(params["position"]["line"].as_u64()?)
            .ok()
            .filter(|line| *line < u32::MAX)? as usize;
        let character = u32::try_from(params["position"]["character"].as_u64()?).ok()?;
        Some((uri.as_str(), text.as_str(), line, character))
    }
}

/// The server's capabilities. Rename offers `prepareRename` only to a
/// client that says it supports it, as the protocol asks.
fn initialize_result(params: &Value) -> Value {
    let prepare = params["capabilities"]["textDocument"]["rename"]["prepareSupport"] == true;
    let rename = if prepare {
        json!({"prepareProvider": true})
    } else {
        json!(true)
    };
    json!({
        "capabilities": {
            "textDocumentSync": 1,
            "hoverProvider": true,
            "documentFormattingProvider": true,
            "definitionProvider": true,
            "completionProvider": {"triggerCharacters": ["."]},
            "documentSymbolProvider": true,
            "referencesProvider": true,
            "renameProvider": rename
        },
        "serverInfo": {"name": "sarfar", "version": sarfarc::VERSION}
    })
}

/// The URI and the lines of each file in `texts`, by path.
fn by_file(texts: &HashMap<String, (String, String)>) -> HashMap<&str, (&str, Lines<'_>)> {
    texts
        .iter()
        .map(|(path, (uri, text))| (path.as_str(), (uri.as_str(), Lines::new(text))))
        .collect()
}

fn resolved(path: &str) -> PathBuf {
    Path::new(path)
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from(path))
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

/// The lines of a text, to turn spans into LSP ranges.
struct Lines<'a>(Vec<&'a str>);

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Lines<'a> {
        Lines(text.lines().collect())
    }

    fn position(&self, pos: Pos) -> Value {
        let line = pos.line.saturating_sub(1);
        let text = self.0.get(line as usize).copied().unwrap_or_default();
        json!({"line": line, "character": utf16_column(text, pos.column)})
    }

    fn range(&self, span: Span) -> Value {
        json!({"start": self.position(span.start), "end": self.position(span.end)})
    }
}

/// An LSP `CompletionItemKind`.
fn completion_kind(kind: CompletionKind) -> u32 {
    match kind {
        CompletionKind::Method => 2,
        CompletionKind::Function => 3,
        CompletionKind::Field => 5,
        CompletionKind::Variable => 6,
        CompletionKind::Trait => 8,
        CompletionKind::Enum => 13,
        CompletionKind::Keyword => 14,
        CompletionKind::Variant => 20,
        CompletionKind::Constant => 21,
        CompletionKind::Struct => 22,
    }
}

/// An LSP `SymbolKind`. An `impl` block is an object; `main` and tests
/// are functions.
fn symbol_kind(kind: SymbolKind) -> u32 {
    match kind {
        SymbolKind::Method => 6,
        SymbolKind::Field => 8,
        SymbolKind::Enum => 10,
        SymbolKind::Trait => 11,
        SymbolKind::Function | SymbolKind::Main | SymbolKind::Test => 12,
        SymbolKind::Constant => 14,
        SymbolKind::Impl => 19,
        SymbolKind::Variant => 22,
        SymbolKind::Struct => 23,
    }
}

/// An LSP `DocumentSymbol`.
fn symbol_json(symbol: &Symbol, lines: &Lines<'_>) -> Value {
    let mut out = json!({
        "name": symbol.name,
        "kind": symbol_kind(symbol.kind),
        "range": lines.range(symbol.span),
        "selectionRange": lines.range(symbol.name_span),
        "children": symbol
            .children
            .iter()
            .map(|child| symbol_json(child, lines))
            .collect::<Vec<_>>()
    });
    if let Some(detail) = &symbol.detail {
        out["detail"] = json!(detail);
    }
    out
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
    // Read what arrives rather than allocating `length` bytes up front, so a
    // huge length cannot abort the server.
    let mut body = Vec::new();
    match input.take(length as u64).read_to_end(&mut body) {
        Ok(read) if read == length => {}
        _ => return Frame::End,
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
