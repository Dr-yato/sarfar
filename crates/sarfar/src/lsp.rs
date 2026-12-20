//! `sarfar lsp` (v0.21): a Language Server Protocol server over stdin and
//! stdout, so editors show SARFAR errors as you type, format documents, and
//! show the type under the cursor. Since v0.39 it also goes to definitions,
//! completes names and members, and lists a document's symbols; since v0.43
//! it finds references and renames. Since v0.47 an imported file that is
//! open is read from the editor's text, saved or not, and files are
//! compared by resolved path but named by the URIs the editor uses. Since
//! v0.55 a URI is a Windows path on Windows ([`crate::uri`]). Since v0.57
//! the outline gives each symbol its signature, workspace symbols search the
//! open files, their imports, and the `.sfr` files under the workspace
//! roots, and signature help shows the call being written.
//!
//! Positions: SARFAR spans are 1-based with columns in Unicode scalars; LSP
//! positions are 0-based with columns in UTF-16 code units.
//! [`LineIndex`] converts between them using the text of the line, with
//! `\n`, `\r\n`, and a lone `\r` as line breaks, as LSP and the lexer
//! have them (v0.47).
//!
//! The server never stops on bad input: a malformed message gets a parse
//! error (-32700) and the server reads the next one.

use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};

use crate::uri::{self, Style};
use sarfarc::lines::LineIndex;
use sarfarc::sources::resolve;
use sarfarc::{
    allow_at, check_source_open, completions_at_open, contracts_at, definition_at_open,
    file_symbols_open, format_source, import_hover_at, prepare_rename_at_open, references_at,
    rename_at, signature_help_at_open, type_at_open, workspace_symbols, CompletionKind, Diagnostic,
    FileSymbol, Pos, Span, SymbolKind,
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
    /// The resolved path of each open document (v0.47), the key files are
    /// compared by, so a file reached through a symbolic link is still the
    /// open one. Answers keep the URI the editor opened it by.
    keys: HashMap<String, PathBuf>,
    /// Other files that had diagnostics after checking each open document, so
    /// they can be cleared once fixed or closed.
    published: HashMap<String, HashSet<String>>,
    /// For each open document, the files of its program at its last check,
    /// by resolved path, and whether an import failed (v0.47). Opening,
    /// changing, or closing one of those files, or any file when an import
    /// failed, checks the document again.
    loaded: HashMap<String, (HashSet<PathBuf>, bool)>,
    /// The workspace's root directories, from `initialize` (v0.57):
    /// `workspaceFolders`, else `rootUri`, else `rootPath`.
    roots: Vec<PathBuf>,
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
            self.roots = workspace_roots(params);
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
            "textDocument/signatureHelp" => reply(id, self.signature_help(params)),
            "workspace/symbol" => reply(id, self.workspace_symbols(params)),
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
                    let key = self.keys.remove(uri);
                    self.loaded.remove(uri);
                    for other in self.published.remove(uri).unwrap_or_default() {
                        publish(&other, Vec::new());
                    }
                    publish(uri, Vec::new());
                    // Its importers read it from disk again, if it is there.
                    if let Some(key) = key {
                        self.check_importers(uri, &key);
                    }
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
        let key = resolve(Path::new(&uri_to_path(uri)));
        self.keys.insert(uri.to_string(), key.clone());
        self.check(uri);
        self.check_importers(uri, &key);
    }

    /// Check again each other open document whose program read the file
    /// `key`, or could not read an import (v0.47): what the editor holds
    /// for an open file is what the files that import it see.
    fn check_importers(&mut self, uri: &str, key: &Path) {
        let mut others: Vec<String> = self
            .loaded
            .iter()
            .filter(|(other, (files, failed))| *other != uri && (*failed || files.contains(key)))
            .map(|(other, _)| other.clone())
            .collect();
        others.sort();
        for other in others {
            self.check(&other);
        }
    }

    /// Check a document and publish diagnostics for it and for any imported
    /// file they point into that is not open: an open file shows the
    /// diagnostics of its own check (v0.47).
    fn check(&mut self, uri: &str) {
        let Some(text) = self.docs.get(uri) else {
            return;
        };
        let path = uri_to_path(uri);
        let (report, files) = check_source_open(&path, text, &self.others(uri));
        // An import that failed, or a package that could not be read
        // (v0.59), may work once another file is open or changed.
        let failed = report
            .diagnostics
            .iter()
            .any(|d| matches!(d.id.as_str(), "SFR-E0051" | "SFR-E0083" | "SFR-E0084"));
        let files = files.iter().map(|f| resolve(Path::new(f))).collect();
        let mut by_file: HashMap<String, Vec<Value>> = HashMap::new();
        by_file.insert(uri.to_string(), Vec::new());
        let mut disk: HashMap<String, Option<String>> = HashMap::new();
        for diag in &report.diagnostics {
            if diag.file == path {
                by_file
                    .entry(uri.to_string())
                    .or_default()
                    .push(to_lsp(diag, Some(text)));
                continue;
            }
            let (target, open) = self.locate(&diag.file, &path);
            if open.is_some() {
                continue;
            }
            let on_disk = disk
                .entry(diag.file.clone())
                .or_insert_with(|| std::fs::read_to_string(&diag.file).ok());
            by_file
                .entry(target)
                .or_default()
                .push(to_lsp(diag, on_disk.as_deref()));
        }
        let now: HashSet<String> = by_file.keys().filter(|u| *u != uri).cloned().collect();
        for stale in self.published.get(uri).cloned().unwrap_or_default() {
            // A file opened since shows its own check's diagnostics.
            if !now.contains(&stale) && !self.docs.contains_key(&stale) {
                publish(&stale, Vec::new());
            }
        }
        for (target, diags) in by_file {
            publish(&target, diags);
        }
        self.published.insert(uri.to_string(), now);
        self.loaded.insert(uri.to_string(), (files, failed));
    }

    /// The URI of the file at `path` and, when it is open, its text
    /// (v0.47). An open file is found by its resolved path and answered
    /// with the URI the editor opened it by. Another file inside the
    /// directory of `home`, the document whose program it is in, is spelled
    /// from that directory as the editor spelled it, so a workspace reached
    /// through a symbolic link keeps the linked path.
    fn locate(&self, path: &str, home: &str) -> (String, Option<&String>) {
        let key = resolve(Path::new(path));
        if let Some((uri, _)) = self.keys.iter().find(|(_, k)| **k == key) {
            if let Some(text) = self.docs.get(uri) {
                return (uri.clone(), Some(text));
            }
        }
        let spelled = Path::new(home)
            .parent()
            .and_then(|dir| {
                let rest = key.strip_prefix(resolve(dir)).ok()?;
                Some(dir.join(rest).display().to_string())
            })
            .unwrap_or_else(|| path.to_string());
        (path_to_uri(&spelled), None)
    }

    fn hover(&self, params: &Value) -> Value {
        let Some((uri, text, pos)) = self.position(params) else {
            return Value::Null;
        };
        let path = uri_to_path(uri);
        // An `@allow` declaration (v0.52) says what it allows.
        if let Some((span, markdown)) = allow_at(&path, text, pos.line, pos.column) {
            return json!({
                "contents": {"kind": "markdown", "value": markdown},
                "range": Lines::new(text).range(span)
            });
        }
        let open = self.others(uri);
        // A function, method, or struct with a contract (v0.74) shows its
        // clauses, after the type when the name is a value there.
        let typed = type_at_open(&path, text, pos.line, pos.column, &open);
        if let Some((span, clauses)) = contracts_at(&path, text, pos.line, pos.column, &open) {
            let head = match &typed {
                Some((_, ty)) => format!("```sarfar\n{ty}\n```\n"),
                None => String::new(),
            };
            return json!({
                "contents": {"kind": "markdown", "value": format!("{head}```sarfar\n{clauses}\n```")},
                "range": Lines::new(text).range(span)
            });
        }
        match typed {
            Some((_, ty)) => json!({
                "contents": {"kind": "markdown", "value": format!("```sarfar\n{ty}\n```")}
            }),
            // A name in an import list (v0.60): the head of what it imports.
            None => match import_hover_at(&path, text, pos.line, pos.column, &open) {
                Some((span, head)) => json!({
                    "contents": {"kind": "markdown", "value": format!("```sarfar\n{head}\n```")},
                    "range": Lines::new(text).range(span)
                }),
                None => Value::Null,
            },
        }
    }

    /// The declaration of the name under the cursor, in this file or in a
    /// file it imports (v0.39).
    fn definition(&self, params: &Value) -> Value {
        let Some((uri, text, pos)) = self.position(params) else {
            return Value::Null;
        };
        let path = uri_to_path(uri);
        let open = self.others(uri);
        let Some(found) = definition_at_open(&path, text, pos.line, pos.column, &open) else {
            return Value::Null;
        };
        // An imported file is read from the editor's text when it is open,
        // as the definition was found there, else from disk: its text gives
        // the UTF-16 columns.
        let (target, target_text) = if found.file == path {
            (uri.to_string(), text.to_string())
        } else {
            match self.locate(&found.file, &path) {
                (target, Some(open)) => (target, open.clone()),
                (target, None) => (
                    target,
                    std::fs::read_to_string(&found.file).unwrap_or_default(),
                ),
            }
        };
        json!({"uri": target, "range": Lines::new(&target_text).range(found.span)})
    }

    /// Names that fit at the cursor, or members after a `.` (v0.39).
    fn completion(&self, params: &Value) -> Value {
        let Some((uri, text, pos)) = self.position(params) else {
            return Value::Null;
        };
        let open = self.others(uri);
        let path = uri_to_path(uri);
        let items: Vec<Value> = completions_at_open(&path, text, pos.line, pos.column, &open)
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

    /// The document's declarations, nested (v0.39), each with its
    /// signature as its detail (v0.57). `null` when it does not parse.
    fn symbols(&self, params: &Value) -> Value {
        let Some(uri) = params["textDocument"]["uri"].as_str() else {
            return Value::Null;
        };
        let Some(text) = self.docs.get(uri) else {
            return Value::Null;
        };
        let path = uri_to_path(uri);
        match file_symbols_open(&path, text, &self.others(uri)) {
            Some(symbols) => {
                let lines = Lines::new(text);
                json!(symbols
                    .iter()
                    .map(|s| symbol_json(s, &path, &lines, None))
                    .collect::<Vec<_>>())
            }
            None => Value::Null,
        }
    }

    /// The symbols of the workspace that match the query (v0.57), as
    /// `SymbolInformation`, at their names.
    fn workspace_symbols(&self, params: &Value) -> Value {
        let query = params["query"].as_str().unwrap_or("");
        let open: Vec<(String, String)> = self
            .docs
            .iter()
            .map(|(uri, text)| (uri_to_path(uri), text.clone()))
            .collect();
        let uris: HashMap<String, &String> = self
            .docs
            .keys()
            .map(|uri| (uri_to_path(uri), uri))
            .collect();
        let found = workspace_symbols(query, &self.roots, &open);
        let mut texts: HashMap<&str, String> = HashMap::new();
        let mut out = Vec::new();
        for symbol in &found {
            let text = texts.entry(symbol.file.as_str()).or_insert_with(|| {
                match uris.get(&symbol.file).and_then(|uri| self.docs.get(*uri)) {
                    Some(text) => text.clone(),
                    None => std::fs::read_to_string(&symbol.file).unwrap_or_default(),
                }
            });
            let uri = match uris.get(&symbol.file) {
                Some(uri) => (*uri).clone(),
                None => path_to_uri(&symbol.file),
            };
            let mut info = json!({
                "name": symbol.name,
                "kind": symbol_kind(symbol.kind),
                "location": {"uri": uri, "range": Lines::new(text).range(symbol.name_span)}
            });
            if let Some(container) = &symbol.container {
                info["containerName"] = json!(container);
            }
            out.push(info);
        }
        json!(out)
    }

    /// The signature of the call at the cursor, and the parameter being
    /// written (v0.57). `null` outside a call.
    fn signature_help(&self, params: &Value) -> Value {
        let Some((uri, text, pos)) = self.position(params) else {
            return Value::Null;
        };
        let open = self.others(uri);
        let Some(help) =
            signature_help_at_open(&uri_to_path(uri), text, pos.line, pos.column, &open)
        else {
            return Value::Null;
        };
        // Offsets in the label, in UTF-16 units. A built-in with a form
        // for each type of its first argument has a signature for each
        // (v0.63).
        let signatures: Vec<Value> = help
            .signatures
            .iter()
            .map(|signature| {
                let units = |end: usize| signature.label[..end].encode_utf16().count();
                let parameters: Vec<Value> = signature
                    .parameters
                    .iter()
                    .map(|p| json!({"label": [units(p.start), units(p.end)]}))
                    .collect();
                json!({
                    "label": signature.label,
                    "parameters": parameters,
                    "activeParameter": help.active
                })
            })
            .collect();
        json!({
            "signatures": signatures,
            "activeSignature": help.active_signature,
            "activeParameter": help.active
        })
    }

    /// Every use of the symbol under the cursor (v0.43), in this file, the
    /// files it imports, and the open files whose programs hold the
    /// declaration's file.
    fn references(&self, params: &Value) -> Value {
        let Some((uri, text, pos)) = self.position(params) else {
            return Value::Null;
        };
        let include = params["context"]["includeDeclaration"]
            .as_bool()
            .unwrap_or(false);
        let found = references_at(
            &uri_to_path(uri),
            text,
            pos.line,
            pos.column,
            include,
            &self.others(uri),
        );
        let texts = self.texts(&uri_to_path(uri), found.iter().map(|loc| loc.file.as_str()));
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
        let Some((uri, text, pos)) = self.position(params) else {
            return Value::Null;
        };
        let open = self.others(uri);
        match prepare_rename_at_open(&uri_to_path(uri), text, pos.line, pos.column, &open) {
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
        let (uri, text, pos) = self
            .position(params)
            .ok_or("no open document at that position")?;
        let new_name = params["newName"].as_str().ok_or("no new name")?;
        let edits = rename_at(
            &uri_to_path(uri),
            text,
            pos.line,
            pos.column,
            new_name,
            &self.others(uri),
        )?;
        let texts = self.texts(
            &uri_to_path(uri),
            edits.iter().map(|edit| edit.file.as_str()),
        );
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
    /// what is on disk, for UTF-16 columns. `home` is the path of the
    /// document asked about, for [`Server::locate`].
    fn texts<'a>(
        &self,
        home: &str,
        paths: impl Iterator<Item = &'a str>,
    ) -> HashMap<String, (String, String)> {
        let mut out = HashMap::new();
        for path in paths {
            if out.contains_key(path) {
                continue;
            }
            let (uri, text) = match self.locate(path, home) {
                (uri, Some(text)) => (uri, text.clone()),
                (uri, None) => (uri, std::fs::read_to_string(path).unwrap_or_default()),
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

    /// The open document a request is about, and its position as a
    /// 1-based line and scalar column, by the lexer's line breaks.
    fn position<'a>(&'a self, params: &Value) -> Option<(&'a str, &'a str, Pos)> {
        let uri = params["textDocument"]["uri"].as_str()?;
        let (uri, text) = self.docs.get_key_value(uri)?;
        // Below `u32::MAX`, so the 1-based line SARFAR uses fits in a `u32`.
        let line = u32::try_from(params["position"]["line"].as_u64()?)
            .ok()
            .filter(|line| *line < u32::MAX)?;
        let character = u32::try_from(params["position"]["character"].as_u64()?).ok()?;
        let pos = LineIndex::new(text).from_utf16(line, character);
        Some((uri.as_str(), text.as_str(), pos))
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
            "signatureHelpProvider": {"triggerCharacters": ["(", ","]},
            "documentSymbolProvider": true,
            "workspaceSymbolProvider": true,
            "referencesProvider": true,
            "renameProvider": rename
        },
        "serverInfo": {"name": "sarfar", "version": sarfarc::VERSION}
    })
}

/// The workspace's roots, as paths: the `workspaceFolders` of `initialize`,
/// else its `rootUri`, else its `rootPath` (v0.57).
fn workspace_roots(params: &Value) -> Vec<PathBuf> {
    if let Some(folders) = params["workspaceFolders"].as_array() {
        let roots: Vec<PathBuf> = folders
            .iter()
            .filter_map(|folder| folder["uri"].as_str())
            .map(|uri| PathBuf::from(uri_to_path(uri)))
            .collect();
        if !roots.is_empty() {
            return roots;
        }
    }
    if let Some(uri) = params["rootUri"].as_str() {
        return vec![PathBuf::from(uri_to_path(uri))];
    }
    match params["rootPath"].as_str() {
        Some(path) if !path.is_empty() => vec![PathBuf::from(path)],
        _ => Vec::new(),
    }
}

/// The URI and the lines of each file in `texts`, by path.
fn by_file(texts: &HashMap<String, (String, String)>) -> HashMap<&str, (&str, Lines<'_>)> {
    texts
        .iter()
        .map(|(path, (uri, text))| (path.as_str(), (uri.as_str(), Lines::new(text))))
        .collect()
}

/// The position just after the last character of `text`.
fn end_of(text: &str) -> Value {
    let lines = LineIndex::new(text);
    let last = lines.len() as u32;
    let width = lines.line(last).unwrap_or_default().chars().count() as u32;
    utf16(&lines, Pos::new(last, width + 1))
}

/// A SARFAR diagnostic as an LSP diagnostic. `text` is the text of the
/// diagnostic's file when the server has it, for exact columns on any line;
/// without it, the snippet gives the first line's.
fn to_lsp(diag: &Diagnostic, text: Option<&str>) -> Value {
    let snippet = LineIndex::new(&diag.snippet);
    let range = match text {
        Some(text) => Lines::new(text).range(diag.span),
        None => {
            let (start, end) = (diag.span.start, diag.span.end);
            let on_snippet = |pos: Pos| {
                let (_, character) = snippet.to_utf16(Pos::new(1, pos.column));
                json!({"line": pos.line.saturating_sub(1), "character": character})
            };
            let end = if end.line == start.line {
                on_snippet(end)
            } else {
                json!({"line": end.line.saturating_sub(1), "character": end.column.saturating_sub(1)})
            };
            json!({"start": on_snippet(start), "end": end})
        }
    };
    let mut message = diag.message.clone();
    if let Some(fix) = &diag.suggested_fix {
        message.push_str("\nfix: ");
        message.push_str(fix);
    }
    json!({
        "range": range,
        "severity": 1,
        "code": diag.id,
        "source": "sarfar",
        "message": message
    })
}

/// The lines of a text, to turn spans into LSP ranges.
struct Lines<'a>(LineIndex<'a>);

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Lines<'a> {
        Lines(LineIndex::new(text))
    }

    fn position(&self, pos: Pos) -> Value {
        utf16(&self.0, pos)
    }

    fn range(&self, span: Span) -> Value {
        json!({"start": self.position(span.start), "end": self.position(span.end)})
    }
}

/// `pos` as an LSP position, in UTF-16 units.
fn utf16(lines: &LineIndex<'_>, pos: Pos) -> Value {
    let (line, character) = lines.to_utf16(pos);
    json!({"line": line, "character": character})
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
        CompletionKind::Module => 9,
        CompletionKind::Struct => 22,
    }
}

/// An LSP `SymbolKind`. An `impl` block is an object; `main` and tests
/// are functions; an import alias is a module (v0.57).
fn symbol_kind(kind: SymbolKind) -> u32 {
    match kind {
        SymbolKind::Module => 2,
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

/// An LSP `DocumentSymbol` of the document at `path`, with the symbol's
/// signature as its detail (v0.57). A symbol declared in another file (an
/// item an import alias reaches) is shown at `within`, the ranges of the
/// alias, as a document symbol cannot point into another document.
fn symbol_json(
    symbol: &FileSymbol,
    path: &str,
    lines: &Lines<'_>,
    within: Option<(&Value, &Value)>,
) -> Value {
    let (range, selection) = match within {
        Some((range, selection)) if symbol.file != path => (range.clone(), selection.clone()),
        _ => (lines.range(symbol.span), lines.range(symbol.name_span)),
    };
    let children: Vec<Value> = symbol
        .children
        .iter()
        .map(|child| symbol_json(child, path, lines, Some((&range, &selection))))
        .collect();
    json!({
        "name": symbol.name,
        "detail": symbol.signature,
        "kind": symbol_kind(symbol.kind),
        "range": range,
        "selectionRange": selection,
        "children": children
    })
}

/// The path an editor's URI names, in the platform's spelling (v0.55).
fn uri_to_path(uri: &str) -> String {
    uri::uri_to_path(uri, Style::HOST)
}

/// The URI of a path in the platform's spelling (v0.55).
fn path_to_uri(path: &str) -> String {
    uri::path_to_uri(path, Style::HOST)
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
