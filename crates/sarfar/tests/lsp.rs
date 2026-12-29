//! v0.21: `sarfar lsp`, a Language Server Protocol server over stdio.
//! v0.39: go to definition, completion, and document symbols.
//! v0.43: find references and rename.
//! v0.57: signatures in the outline, workspace symbols, signature help, and
//! completion in a call opened on an earlier line.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdout, Command, Stdio};

use serde_json::{json, Value};

#[path = "../../sarfarc/tests/support/canary.rs"]
mod canary;

struct Client {
    child: Child,
    out: BufReader<ChildStdout>,
    next_id: i64,
}

impl Client {
    fn start() -> Client {
        let mut child = Command::new(env!("CARGO_BIN_EXE_sarfar"))
            .arg("lsp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Client {
            child,
            out,
            next_id: 1,
        }
    }

    fn send(&mut self, message: Value) {
        let body = message.to_string();
        let stdin = self.child.stdin.as_mut().unwrap();
        write!(stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        stdin.flush().unwrap();
    }

    fn send_raw(&mut self, frame: &str) {
        let stdin = self.child.stdin.as_mut().unwrap();
        stdin.write_all(frame.as_bytes()).unwrap();
        stdin.flush().unwrap();
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let message = self.read();
            if message["id"] == json!(id) {
                return message;
            }
        }
    }

    fn read(&mut self) -> Value {
        let mut length = 0;
        loop {
            let mut line = String::new();
            self.out.read_line(&mut line).unwrap();
            let line = line.trim_end();
            if line.is_empty() {
                break;
            }
            if let Some(n) = line.strip_prefix("Content-Length: ") {
                length = n.parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        self.out.read_exact(&mut body).unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    /// The next `publishDiagnostics` for `uri`.
    fn diagnostics_for(&mut self, uri: &str) -> Vec<Value> {
        loop {
            let message = self.read();
            if message["method"] == "textDocument/publishDiagnostics"
                && message["params"]["uri"] == uri
            {
                return message["params"]["diagnostics"].as_array().unwrap().clone();
            }
        }
    }

    /// Every `publishDiagnostics` the server sends before it answers one
    /// more request, by URI, the last one for each URI winning. The server
    /// handles messages in order, so these are all it sent for what came
    /// before (v0.47).
    fn settle(&mut self) -> std::collections::HashMap<String, Vec<Value>> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(
            json!({"jsonrpc": "2.0", "id": id, "method": "textDocument/documentSymbol",
            "params": {"textDocument": {"uri": "file:///settle"}}}),
        );
        let mut out = std::collections::HashMap::new();
        loop {
            let message = self.read();
            if message["id"] == json!(id) {
                return out;
            }
            if message["method"] == "textDocument/publishDiagnostics" {
                let params = &message["params"];
                out.insert(
                    params["uri"].as_str().unwrap().to_string(),
                    params["diagnostics"].as_array().unwrap().clone(),
                );
            }
        }
    }

    fn finish(mut self) {
        let reply = self.request("shutdown", Value::Null);
        assert!(reply.get("error").is_none(), "{reply}");
        self.notify("exit", Value::Null);
        let status = self.child.wait().unwrap();
        assert!(status.success());
    }
}

fn open(client: &mut Client, uri: &str, text: &str) {
    client.notify(
        "textDocument/didOpen",
        json!({"textDocument": {"uri": uri, "languageId": "sarfar", "version": 1, "text": text}}),
    );
}

fn initialized() -> Client {
    let mut client = Client::start();
    let reply = client.request(
        "initialize",
        json!({"processId": null, "rootUri": null, "capabilities": {}}),
    );
    let caps = &reply["result"]["capabilities"];
    assert_eq!(caps["textDocumentSync"], json!(1));
    assert_eq!(caps["hoverProvider"], json!(true));
    assert_eq!(caps["documentFormattingProvider"], json!(true));
    assert_eq!(caps["definitionProvider"], json!(true));
    assert_eq!(
        caps["completionProvider"]["triggerCharacters"],
        json!(["."])
    );
    assert_eq!(caps["documentSymbolProvider"], json!(true));
    assert_eq!(caps["referencesProvider"], json!(true));
    // v0.57.
    assert_eq!(caps["workspaceSymbolProvider"], json!(true));
    assert_eq!(
        caps["signatureHelpProvider"]["triggerCharacters"],
        json!(["(", ","])
    );
    // Without `prepareSupport`, rename is announced without prepare.
    assert_eq!(caps["renameProvider"], json!(true));
    client.notify("initialized", json!({}));
    client
}

#[test]
fn errors_are_published_as_you_type_and_cleared_when_fixed() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/main.sfr";
    open(&mut client, uri, "main {\n    x: int := \"no\"\n}\n");
    let diags = client.diagnostics_for(uri);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0]["code"], "SFR-E0008");
    assert_eq!(diags[0]["source"], "sarfar");
    assert_eq!(diags[0]["severity"], 1);
    // Zero-based positions: line 2, column 15 in SARFAR terms.
    assert_eq!(
        diags[0]["range"]["start"],
        json!({"line": 1, "character": 14})
    );

    client.notify(
        "textDocument/didChange",
        json!({
            "textDocument": {"uri": uri, "version": 2},
            "contentChanges": [{"text": "main {\n    x: int := 1\n    echo(x)\n}\n"}]
        }),
    );
    assert!(client.diagnostics_for(uri).is_empty());
    client.finish();
}

#[test]
fn columns_are_counted_in_utf16_units() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/emoji.sfr";
    // "😀" is one Unicode scalar but two UTF-16 units.
    open(&mut client, uri, "main {\n    echo(\"😀\" + 1)\n}\n");
    let diags = client.diagnostics_for(uri);
    assert_eq!(diags.len(), 1, "{diags:?}");
    // `1` is the 16th scalar on the line: 15 scalars before it, one of them
    // the emoji, which is 2 UTF-16 units. So 16 units.
    assert_eq!(
        diags[0]["range"]["start"],
        json!({"line": 1, "character": 16})
    );
    client.finish();
}

#[test]
fn hover_shows_the_type_under_the_cursor() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/hover.sfr";
    open(
        &mut client,
        uri,
        "main {\n    names := [\"a\", \"b\"]\n    echo(names)\n}\n",
    );
    let _ = client.diagnostics_for(uri);
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": {"line": 2, "character": 11}}),
    );
    let text = reply["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default();
    assert!(text.contains("[string]"), "{reply}");
    // Nothing under the cursor: no hover.
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": {"line": 0, "character": 0}}),
    );
    assert_eq!(reply["result"], Value::Null, "{reply}");
    client.finish();
}

#[test]
fn a_string_passed_on_publishes_no_error_and_hovers_as_string() {
    // v0.68: strings are copied, so using one after passing it on is not
    // SFR-E0028, and a string read out of a borrowed array hovers as
    // `string`.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/strings.sfr";
    open(
        &mut client,
        uri,
        "keep(s: string) -> string {\n    return s\n}\n\nmain {\n    words := [\"a\"]\n    w := words[0]\n    echo(keep(w))\n    echo(w)\n}\n",
    );
    assert!(client.diagnostics_for(uri).is_empty());
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": {"line": 8, "character": 9}}),
    );
    let text = reply["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default();
    assert!(
        text.contains("string") && !text.contains("[string]"),
        "{reply}"
    );
    client.notify(
        "textDocument/didChange",
        json!({
            "textDocument": {"uri": uri, "version": 2},
            "contentChanges": [{"text": "main {\n    words := [\"a\"]\n    other := words\n    echo(words)\n}\n"}]
        }),
    );
    let diags = client.diagnostics_for(uri);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0]["code"], "SFR-E0028");
    client.finish();
}

#[test]
fn hover_and_formatting_understand_if_and_match_expressions() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/expr.sfr";
    open(
        &mut client,
        uri,
        "main {\n    x := if true { 1 }   else { 2 }\n    y := match Option.Some(value: \"s\") {\n        Some(value: v) { v }\n        None { \"n\" }\n    }\n    echo(x)\n    echo(y)\n}\n",
    );
    // No diagnostics: both expressions are well formed.
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    // Over `if` (line 1, column 9) and `match` (line 2, column 9).
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": {"line": 1, "character": 9}}),
    );
    let text = reply["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default();
    assert!(text.contains("int"), "{reply}");
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": {"line": 2, "character": 9}}),
    );
    let text = reply["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default();
    assert!(text.contains("string"), "{reply}");
    // Formatting prints the expression canonically.
    let reply = client.request(
        "textDocument/formatting",
        json!({"textDocument": {"uri": uri}, "options": {"tabSize": 4, "insertSpaces": true}}),
    );
    let edits = reply["result"].as_array().unwrap();
    assert_eq!(edits.len(), 1, "{reply}");
    let new_text = edits[0]["newText"].as_str().unwrap();
    assert!(
        new_text.contains("x := if true { 1 } else { 2 }\n"),
        "{new_text}"
    );
    client.finish();
}

#[test]
fn hover_shows_inferred_closure_types_and_formatting_keeps_them_out() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/closures.sfr";
    open(
        &mut client,
        uri,
        "main {\n    nums := [1]\n    echo(map(&nums,   fn(x) { x > 0 }))\n}\n",
    );
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    let hover = |client: &mut Client, character: u64| {
        let reply = client.request(
            "textDocument/hover",
            json!({"textDocument": {"uri": uri}, "position": {"line": 2, "character": character}}),
        );
        reply["result"]["contents"]["value"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    // Over `fn` (zero-based column 22) and over the parameter `x` (25).
    let text = hover(&mut client, 22);
    assert!(text.contains("fn(int) -> bool"), "{text}");
    let text = hover(&mut client, 25);
    assert!(text.contains("int") && !text.contains("fn"), "{text}");
    // Formatting fixes the spacing and inserts no types.
    let reply = client.request(
        "textDocument/formatting",
        json!({"textDocument": {"uri": uri}, "options": {"tabSize": 4, "insertSpaces": true}}),
    );
    let edits = reply["result"].as_array().unwrap();
    assert_eq!(edits.len(), 1, "{reply}");
    let new_text = edits[0]["newText"].as_str().unwrap();
    assert!(
        new_text.contains("echo(map(&nums, fn(x) { x > 0 }))\n"),
        "{new_text}"
    );
    client.finish();
}

#[test]
fn hover_and_formatting_understand_traits() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/traits.sfr";
    open(
        &mut client,
        uri,
        "trait Named{\n    name(self:&Self)->string\n}\n\nstruct Pet{\n    id:int\n}\n\nimpl Named  for Pet{\n    name(self:&Pet)->string{\n        return \"pet\"\n    }\n}\n\nshow[T : Named](x:&T)->string{\n    return x.name()\n}\n\nmain {\n    p := Pet(id: 1)\n    echo(show(&p))\n}\n",
    );
    // A program with traits and a bound has no diagnostics.
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    // Over the `(` of `x.name()` (line 15, column 17): the call's type.
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": {"line": 15, "character": 17}}),
    );
    let text = reply["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default();
    assert!(text.contains("string"), "{reply}");
    // Formatting prints traits, trait impls, and bounds canonically.
    let reply = client.request(
        "textDocument/formatting",
        json!({"textDocument": {"uri": uri}, "options": {"tabSize": 4, "insertSpaces": true}}),
    );
    let edits = reply["result"].as_array().unwrap();
    assert_eq!(edits.len(), 1, "{reply}");
    let new_text = edits[0]["newText"].as_str().unwrap();
    for line in [
        "trait Named {\n    name(self: &Self) -> string\n}\n",
        "impl Named for Pet {\n",
        "show[T: Named](x: &T) -> string {\n",
    ] {
        assert!(new_text.contains(line), "{new_text}");
    }
    client.finish();
}

#[test]
fn hover_and_formatting_understand_tuple_patterns() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/tuples.sfr";
    open(
        &mut client,
        uri,
        "main {\n    people := [(\"ada\", 36)]\n    for (name,age) in &people {\n        echo(match (age,name) {\n            (36,_) { name }\n            _ { \"?\" }\n        })\n    }\n}\n",
    );
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    // Over `name` (line 2, column 9) and `age` (line 2, column 14) in the
    // `for` pattern: the types of the parts.
    let hover = |client: &mut Client, line: u32, character: u32| {
        let reply = client.request(
            "textDocument/hover",
            json!({"textDocument": {"uri": uri}, "position": {"line": line, "character": character}}),
        );
        reply["result"]["contents"]["value"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    assert_eq!(hover(&mut client, 2, 9), "```sarfar\nstring\n```");
    assert_eq!(hover(&mut client, 2, 14), "```sarfar\nint\n```");
    // Over the parentheses: the element the pattern takes apart.
    assert_eq!(hover(&mut client, 2, 8), "```sarfar\n&(string, int)\n```");
    let reply = client.request(
        "textDocument/formatting",
        json!({"textDocument": {"uri": uri}, "options": {"tabSize": 4, "insertSpaces": true}}),
    );
    let edits = reply["result"].as_array().unwrap();
    assert_eq!(edits.len(), 1, "{reply}");
    let new_text = edits[0]["newText"].as_str().unwrap();
    for line in [
        "    for (name, age) in &people {\n",
        "        echo(match (age, name) {\n",
        "            (36, _) { name }\n",
    ] {
        assert!(new_text.contains(line), "{new_text}");
    }
    client.finish();
}

#[test]
fn an_unsatisfied_bound_is_published_as_a_diagnostic() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/bound.sfr";
    open(
        &mut client,
        uri,
        "trait Named {\n    name(self: &Self) -> string\n}\n\nstruct Rock {\n    w: int\n}\n\nshow[T: Named](x: &T) -> string {\n    return x.name()\n}\n\nmain {\n    r := Rock(w: 1)\n    echo(show(&r))\n}\n",
    );
    let diags = client.diagnostics_for(uri);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0]["code"], "SFR-E0057", "{diags:?}");
    client.finish();
}

#[test]
fn a_value_returned_inside_an_if_is_not_reported_as_moved() {
    // v0.69: the editor shows what `sarfar check` reports, path by path.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/return_paths.sfr";
    let text = "f(flag: bool) -> [int] {\n    out: [int] := [1]\n    if flag {\n        return out\n    }\n    return out\n}\n\nmain {\n    echo(f(true))\n}\n";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    // Without the `return`, the move reaches the second `return`.
    let moved = text.replace("return out\n    }", "kept := out\n    }");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": moved}]}),
    );
    let diags = client.diagnostics_for(uri);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0]["code"], "SFR-E0028");
    assert_eq!(diags[0]["range"]["start"]["line"], 5);
    client.finish();
}

#[test]
fn formatting_returns_the_canonical_text() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/fmt.sfr";
    open(&mut client, uri, "main {\n  echo( 1+2 )\n}\n");
    let _ = client.diagnostics_for(uri);
    let reply = client.request(
        "textDocument/formatting",
        json!({"textDocument": {"uri": uri}, "options": {"tabSize": 4, "insertSpaces": true}}),
    );
    let edits = reply["result"].as_array().unwrap();
    assert_eq!(edits.len(), 1, "{reply}");
    assert_eq!(edits[0]["newText"], "main {\n    echo(1 + 2)\n}\n");
    client.finish();
}

#[test]
fn unknown_requests_get_a_method_not_found_error() {
    let mut client = initialized();
    let reply = client.request("textDocument/fancyNewThing", json!({}));
    assert_eq!(reply["error"]["code"], json!(-32601), "{reply}");
    client.finish();
}

#[test]
fn bad_input_never_stops_the_server() {
    // Found in review: a malformed frame ended the server, and a crafted URI
    // made it panic.
    let mut client = Client::start();
    client.send_raw("Content-Length: 4\r\n\r\n{bad");
    let reply = client.read();
    assert_eq!(reply["error"]["code"], json!(-32700), "{reply}");
    // Lower-case header names are valid.
    let body =
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"capabilities": {}}})
            .to_string();
    client.send_raw(&format!("content-length: {}\r\n\r\n{body}", body.len()));
    let reply = client.read();
    assert!(reply["result"]["capabilities"].is_object(), "{reply}");
    client.notify("initialized", json!({}));
    open(&mut client, "file:///tmp/a%aé%41.sfr", "main {\n}\n");
    let diags = client.diagnostics_for("file:///tmp/a%aé%41.sfr");
    assert!(diags.is_empty(), "{diags:?}");
    // A response from the client is not a request: no reply.
    client.send(json!({"jsonrpc": "2.0", "id": 99, "result": null}));
    let reply = client.request("textDocument/unknown", json!({}));
    assert_eq!(reply["error"]["code"], json!(-32601), "{reply}");
    client.finish();
}

#[test]
fn a_huge_content_length_does_not_crash_the_server() {
    // Found in review: the body buffer was allocated up front from the
    // header, so an absurd length aborted the server instead of reading
    // until input ends.
    let mut client = Client::start();
    client.send_raw("Content-Length: 18446744073709551615\r\n\r\n{}");
    drop(client.child.stdin.take());
    let status = client.child.wait().unwrap();
    // Input ended before `shutdown`: exit code 1, as for any early end.
    assert_eq!(status.code(), Some(1), "{status}");
}

#[test]
fn the_lifecycle_is_enforced() {
    let mut client = Client::start();
    let reply = client.request("textDocument/hover", json!({}));
    assert_eq!(reply["error"]["code"], json!(-32002), "{reply}");
    let _ = client.request("initialize", json!({"capabilities": {}}));
    let _ = client.request("shutdown", Value::Null);
    let reply = client.request("textDocument/hover", json!({}));
    assert_eq!(reply["error"]["code"], json!(-32600), "{reply}");
    client.notify("exit", Value::Null);
    assert!(client.child.wait().unwrap().success());
}

#[test]
fn formatting_replaces_exactly_the_document() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/range.sfr";
    let text = "main {\n  echo(1)\n}";
    open(&mut client, uri, text);
    let _ = client.diagnostics_for(uri);
    let reply = client.request(
        "textDocument/formatting",
        json!({"textDocument": {"uri": uri}, "options": {"tabSize": 4, "insertSpaces": true}}),
    );
    assert_eq!(
        reply["result"][0]["range"]["end"],
        json!({"line": 2, "character": 1}),
        "{reply}"
    );
    client.finish();
}

/// The LSP position of the `nth` occurrence of `needle` in `text`, moved
/// `offset` scalars into it: a 0-based line and a column in UTF-16 units.
fn lsp_pos(text: &str, needle: &str, nth: usize, offset: usize) -> Value {
    let index = text.match_indices(needle).nth(nth).expect(needle).0;
    let index = index
        + needle
            .chars()
            .take(offset)
            .map(char::len_utf8)
            .sum::<usize>();
    let before = &text[..index];
    let line = before.matches('\n').count();
    let character = before.rsplit('\n').next().unwrap().encode_utf16().count();
    json!({"line": line, "character": character})
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-lsp-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    // Not resolved: on macOS the temporary directory is behind a link (/var
    // is /private/var), as the editor names it there, and since v0.47 the
    // server answers with the editor's URIs. Linux has no link here, so
    // `a_workspace_behind_a_symbolic_link_keeps_the_editors_uris` makes one.
    dir
}

#[test]
fn definition_goes_to_the_declaration_in_utf16_columns() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/definition.sfr";
    // Two emoji before `k`: each is one scalar but two UTF-16 units, so
    // columns read as scalars would land two to the right, on `*`.
    let text = "double(n: int) -> int {\n    return n * 2\n}\n\nmain {\n    t := (\"😀😀\", fn(k: int) -> int { k * 2 })\n    echo(double(t.0))\n}\n";
    open(&mut client, uri, text);
    let _ = client.diagnostics_for(uri);
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "k * 2", 0, 0)}),
    );
    assert_eq!(reply["result"]["uri"], uri, "{reply}");
    assert_eq!(
        reply["result"]["range"],
        json!({"start": lsp_pos(text, "k: int", 0, 0), "end": lsp_pos(text, "k: int", 0, 1)}),
        "{reply}"
    );
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "double(t.0)", 0, 2)}),
    );
    assert_eq!(
        reply["result"]["range"]["start"],
        json!({"line": 0, "character": 0}),
        "{reply}"
    );
    // A keyword is not a name.
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "echo", 0, 1)}),
    );
    assert_eq!(reply["result"], Value::Null, "{reply}");
    client.finish();
}

#[test]
fn definition_in_an_imported_file_names_that_files_uri() {
    let dir = temp_dir("import");
    std::fs::write(
        dir.join("geo.sfr"),
        "struct Disk {\n    r: int\n}\n\nimpl Disk {\n    area(self: &Disk) -> int {\n        return 3 * self.r * self.r\n    }\n}\n",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    let text = "import \"geo.sfr\"\n\nmain {\n    d := Disk(r: 2)\n    echo(d.area())\n}\n";
    std::fs::write(&main, text).unwrap();
    let uri = file_uri(&main);
    let mut client = initialized();
    open(&mut client, &uri, text);
    let _ = client.diagnostics_for(&uri);
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "area()", 0, 0)}),
    );
    let target = reply["result"]["uri"].as_str().unwrap_or_default();
    assert!(
        target.starts_with("file://") && target.ends_with("/geo.sfr"),
        "{reply}"
    );
    assert_eq!(
        reply["result"]["range"],
        json!({"start": {"line": 5, "character": 4}, "end": {"line": 5, "character": 8}}),
        "{reply}"
    );
    client.finish();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn completion_after_a_dot_lists_fields_and_methods() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/complete.sfr";
    let text = "struct Point {\n    x: int,\n    y: int\n}\n\nimpl Point {\n    sum(self: &Point) -> int {\n        return self.x + self.y\n    }\n}\n\nmain {\n    p := Point(x: 1, y: 2)\n    echo(\"😀😀\" + to_string(p.))\n}\n";
    open(&mut client, uri, text);
    let _ = client.diagnostics_for(uri);
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "p.))", 0, 2)}),
    );
    let items = reply["result"].as_array().expect("a list of items");
    let mut got: Vec<(&str, i64)> = items
        .iter()
        .map(|item| {
            (
                item["label"].as_str().unwrap(),
                item["kind"].as_i64().unwrap(),
            )
        })
        .collect();
    got.sort_unstable();
    // Field = 5, Method = 2.
    assert_eq!(got, [("sum", 2), ("x", 5), ("y", 5)], "{reply}");
    let sum = items.iter().find(|item| item["label"] == "sum").unwrap();
    assert_eq!(sum["detail"], "sum(self: &Point) -> int");
    // Names: a keyword (14) and a function (3) by prefix.
    let text2 = "main {\n    wh\n}\n";
    open(
        &mut client,
        "file:///tmp/sarfar-lsp-demo/complete2.sfr",
        text2,
    );
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": "file:///tmp/sarfar-lsp-demo/complete2.sfr"}, "position": {"line": 1, "character": 6}}),
    );
    let items = reply["result"].as_array().expect("a list of items");
    assert!(
        items
            .iter()
            .any(|item| item["label"] == "while" && item["kind"] == 14),
        "{reply}"
    );
    assert!(items
        .iter()
        .all(|item| item["label"].as_str().unwrap().starts_with("wh")));
    client.finish();
}

#[test]
fn document_symbols_are_nested_with_utf16_ranges() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/symbols.sfr";
    let text = "struct Point {\n    x: int\n}\n\nenum Mood {\n    Happy,\n    Sad\n}\n\nimpl Point {\n    norm(self: &Point) -> int {\n        return self.x\n    }\n}\n\ntest \"😀 adds\" {\n    assert(true)\n}\n\nmain {\n    echo(1)\n}\n";
    open(&mut client, uri, text);
    let _ = client.diagnostics_for(uri);
    let reply = client.request(
        "textDocument/documentSymbol",
        json!({"textDocument": {"uri": uri}}),
    );
    let symbols = reply["result"].as_array().expect("symbols");
    let top: Vec<(&str, i64)> = symbols
        .iter()
        .map(|s| (s["name"].as_str().unwrap(), s["kind"].as_i64().unwrap()))
        .collect();
    // Struct = 23, Enum = 10, Object = 19 (an impl), Function = 12.
    assert_eq!(
        top,
        [
            ("Point", 23),
            ("Mood", 10),
            ("impl Point", 19),
            ("test \"😀 adds\"", 12),
            ("main", 12),
        ],
        "{reply}"
    );
    let point = &symbols[0];
    assert_eq!(
        point["range"],
        json!({"start": {"line": 0, "character": 0}, "end": {"line": 2, "character": 1}})
    );
    assert_eq!(
        point["selectionRange"],
        json!({"start": {"line": 0, "character": 7}, "end": {"line": 0, "character": 12}})
    );
    // Field = 8, EnumMember = 22, Method = 6. Since v0.57 the detail is
    // the declaration's signature.
    assert_eq!(point["children"][0]["name"], "x");
    assert_eq!(point["children"][0]["kind"], 8);
    assert_eq!(point["children"][0]["detail"], "x: int");
    assert_eq!(point["detail"], "struct Point");
    assert_eq!(
        symbols[2]["children"][0]["detail"],
        "norm(self: &Point) -> int"
    );
    assert_eq!(symbols[1]["children"][1]["name"], "Sad");
    assert_eq!(symbols[1]["children"][1]["kind"], 22);
    assert_eq!(symbols[2]["children"][0]["name"], "norm");
    assert_eq!(symbols[2]["children"][0]["kind"], 6);
    // The test's name holds an emoji: its end is counted in UTF-16 units.
    assert_eq!(
        symbols[3]["selectionRange"],
        json!({"start": lsp_pos(text, "\"😀 adds\"", 0, 0), "end": lsp_pos(text, "\"😀 adds\"", 0, 8)}),
        "{reply}"
    );
    // A document that does not parse has no symbols.
    let broken = "file:///tmp/sarfar-lsp-demo/broken.sfr";
    open(&mut client, broken, "main {\n    x := (\n}\n");
    let _ = client.diagnostics_for(broken);
    let reply = client.request(
        "textDocument/documentSymbol",
        json!({"textDocument": {"uri": broken}}),
    );
    assert_eq!(reply["result"], Value::Null, "{reply}");
    client.finish();
}

/// A `file://` URI for `path`, as editors send them: every byte outside
/// the unreserved set and `/` percent-encoded. On Windows (v0.55) `\` is
/// `/` and the drive comes after a `/`, with its colon: `C:\x\y.sfr` is
/// `file:///C:/x/y.sfr`.
fn file_uri(path: &std::path::Path) -> String {
    let text = path.to_str().unwrap();
    let mut out = String::from("file://");
    let rest = if cfg!(windows) {
        let slashed = text.replace('\\', "/");
        let (drive, rest) = slashed.split_at(2);
        assert!(drive.ends_with(':'), "not a drive path: {text}");
        out.push('/');
        out.push_str(drive);
        rest.to_string()
    } else {
        text.to_string()
    };
    for byte in rest.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

#[test]
fn constants_navigate_across_imports_in_paths_that_need_escaping() {
    // A space and a non-ASCII letter in the directory: both are escaped in
    // the URIs the editor sends and the server returns.
    let dir = sarfarc::paths::canonicalize(&temp_dir("const dir ä")).unwrap();
    let config = dir.join("config.sfr");
    std::fs::write(&config, "// settings\nconst PORT: int := 8080\n").unwrap();
    let main = dir.join("main.sfr");
    let text = "import \"config.sfr\"\n\nconst HOST := \"😀\"\n\nmain {\n    echo(\"{HOST}:{PORT}\")\n    echo(HO)\n}\n";
    std::fs::write(&main, text).unwrap();
    let uri = file_uri(&main);
    assert!(uri.contains("const%20dir%20%C3%A4"), "{uri}");
    let mut client = initialized();
    open(&mut client, &uri, text);
    let _ = client.diagnostics_for(&uri);
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "PORT}", 0, 1)}),
    );
    assert_eq!(
        reply["result"],
        json!({"uri": file_uri(&config), "range": {"start": {"line": 1, "character": 6}, "end": {"line": 1, "character": 10}}}),
        "{reply}"
    );
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "HOST}", 0, 0)}),
    );
    assert_eq!(
        reply["result"],
        json!({"uri": uri, "range": {"start": {"line": 2, "character": 6}, "end": {"line": 2, "character": 10}}}),
        "{reply}"
    );
    // Constant = 21 in completion, with the type as the detail.
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "HO)", 0, 2)}),
    );
    let items = reply["result"].as_array().expect("a list of items");
    let host = items.iter().find(|item| item["label"] == "HOST");
    assert_eq!(
        host,
        Some(&json!({"label": "HOST", "kind": 21, "detail": "string"})),
        "{reply}"
    );
    // Constant = 14 in document symbols.
    let reply = client.request(
        "textDocument/documentSymbol",
        json!({"textDocument": {"uri": uri}}),
    );
    let host = &reply["result"][0];
    assert_eq!(host["name"], "HOST", "{reply}");
    assert_eq!(host["kind"], 14, "{reply}");
    assert_eq!(
        host["range"],
        json!({"start": {"line": 2, "character": 0}, "end": {"line": 2, "character": 18}}),
        "{reply}"
    );
    client.finish();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn malformed_navigation_requests_get_null_and_the_server_goes_on() {
    // Found in review: a line past `u32::MAX - 1` overflowed (a panic that
    // stopped the server) or wrapped around to the first line.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/malformed.sfr";
    let text = "double(n: int) -> int {\n    return n * 2\n}\n\nmain {\n    echo(double(1))\n}\n";
    open(&mut client, uri, text);
    let _ = client.diagnostics_for(uri);
    let doc = json!({"uri": uri});
    for method in [
        "textDocument/definition",
        "textDocument/completion",
        "textDocument/hover",
        "textDocument/references",
        "textDocument/prepareRename",
    ] {
        for params in [
            json!({"textDocument": doc, "position": {"line": 4294967295u64, "character": 2}}),
            json!({"textDocument": doc, "position": {"line": 4294967296u64, "character": 2}}),
            json!({"textDocument": doc, "position": {"line": -1, "character": 2}}),
            json!({"textDocument": doc, "position": {"line": "0", "character": 2}}),
            json!({"textDocument": doc}),
            json!({"textDocument": {"uri": "file:///tmp/sarfar-lsp-demo/not-open.sfr"}, "position": {"line": 0, "character": 2}}),
            json!([1, 2]),
            Value::Null,
        ] {
            let reply = client.request(method, params.clone());
            assert_eq!(reply["result"], Value::Null, "{method} {params}: {reply}");
            assert!(reply.get("error").is_none(), "{method} {params}: {reply}");
        }
    }
    for params in [
        json!({}),
        json!({"textDocument": {"uri": 3}}),
        json!({"textDocument": {"uri": "file:///tmp/sarfar-lsp-demo/not-open.sfr"}}),
    ] {
        let reply = client.request("textDocument/documentSymbol", params.clone());
        assert_eq!(reply["result"], Value::Null, "{params}: {reply}");
    }
    // Still serving.
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": doc, "position": lsp_pos(text, "double(1)", 0, 0)}),
    );
    assert_eq!(
        reply["result"]["range"]["start"],
        json!({"line": 0, "character": 0}),
        "{reply}"
    );
    client.finish();
}

#[test]
fn windows_line_endings_keep_positions() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/crlf.sfr";
    let lf = "struct P {\n    v: int\n}\n\nmain {\n    x := P(v: 1)\n    t := (\"😀\", x.v)\n    echo(t.1)\n}\n";
    let text = lf.replace('\n', "\r\n");
    open(&mut client, uri, &text);
    let _ = client.diagnostics_for(uri);
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(lf, "x.v", 0, 2)}),
    );
    assert_eq!(
        reply["result"]["range"],
        json!({"start": {"line": 1, "character": 4}, "end": {"line": 1, "character": 5}}),
        "{reply}"
    );
    let reply = client.request(
        "textDocument/documentSymbol",
        json!({"textDocument": {"uri": uri}}),
    );
    assert_eq!(
        reply["result"][0]["range"],
        json!({"start": {"line": 0, "character": 0}, "end": {"line": 2, "character": 1}}),
        "{reply}"
    );
    // The end of the last line of `main`, not past a `\r`.
    assert_eq!(
        reply["result"][1]["range"]["end"],
        json!({"line": 8, "character": 1}),
        "{reply}"
    );
    client.finish();
}

#[test]
fn navigation_understands_tuple_patterns_and_sets() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/patterns.sfr";
    let text = "main {\n    pairs := [(1, \"a\")]\n    for (n, name) in &pairs {\n        match (n, name) {\n            (1, s) { echo(s) }\n            _ { echo(n) }\n        }\n    }\n    (q, _) := (2, 3)\n    tags := {\"red\", \"blue\"}\n    for t in &tags {\n        echo(t)\n    }\n    echo(tags.len() + q)\n}\n";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    let definition = |client: &mut Client, needle: &str, offset: usize| {
        let reply = client.request(
            "textDocument/definition",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, offset)}),
        );
        reply["result"]["range"]["start"].clone()
    };
    // Names bound by `for (n, name)`, a tuple arm, and `(q, _) :=`.
    assert_eq!(
        definition(&mut client, "n, name) {", 0),
        lsp_pos(text, "n, name) in", 0, 0)
    );
    assert_eq!(
        definition(&mut client, "echo(s)", 5),
        lsp_pos(text, "s) {", 0, 0)
    );
    assert_eq!(
        definition(&mut client, "echo(n)", 5),
        lsp_pos(text, "n, name) in", 0, 0)
    );
    assert_eq!(
        definition(&mut client, "+ q)", 2),
        lsp_pos(text, "q, _)", 0, 0)
    );
    assert_eq!(
        definition(&mut client, "echo(t)", 5),
        lsp_pos(text, "t in &tags", 0, 0)
    );
    // After `tags.`: the set methods (Method = 2).
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "tags.len", 0, 5)}),
    );
    let items = reply["result"].as_array().expect("a list of items");
    let mut got: Vec<&str> = items
        .iter()
        .map(|item| item["label"].as_str().unwrap())
        .collect();
    got.sort_unstable();
    assert_eq!(
        got,
        [
            "difference",
            "has",
            "insert",
            "intersection",
            "len",
            "remove",
            "union",
            "values"
        ],
        "{reply}"
    );
    assert!(items.iter().all(|item| item["kind"] == 2), "{reply}");
    let reply = client.request(
        "textDocument/documentSymbol",
        json!({"textDocument": {"uri": uri}}),
    );
    assert_eq!(reply["result"][0]["name"], "main", "{reply}");
    client.finish();
}

#[test]
fn navigation_understands_struct_patterns() {
    // v0.66: a struct `match`, `Seg(...) :=`, and `for Point(...) in`.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/struct-patterns.sfr";
    let text = "struct Point {\n    x: int,\n    y: int\n}\n\nstruct Seg {\n    from: Point,\n    to: Point\n}\n\nmain {\n    s := Seg(from: Point(x: 0, y: 0), to: Point(x: 3, y: 4))\n    Seg(from, to: Point(x: tx)) := s\n    echo(from.y + tx)\n    for Point(x, y: down) in [from] {\n        match Point(x: x, y: down) {\n            Point(x: 0, y) { echo(y) }\n            Point() { echo(x) }\n        }\n    }\n}\n";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    let definition = |client: &mut Client, needle: &str, offset: usize| {
        let reply = client.request(
            "textDocument/definition",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, offset)}),
        );
        reply["result"]["range"]["start"].clone()
    };
    // Fields in the patterns go to the struct's fields; names to where
    // the patterns bind them; `Seg` and `Point` to the structs.
    assert_eq!(
        definition(&mut client, "to: Point(x: tx)", 0),
        lsp_pos(text, "to: Point\n", 0, 0)
    );
    assert_eq!(
        definition(&mut client, "x: tx)", 0),
        lsp_pos(text, "x: int", 0, 0)
    );
    assert_eq!(
        definition(&mut client, "Seg(from, to", 0),
        lsp_pos(text, "Seg {", 0, 0)
    );
    assert_eq!(
        definition(&mut client, "+ tx)", 2),
        lsp_pos(text, "tx)) :=", 0, 0)
    );
    assert_eq!(
        definition(&mut client, "from.y", 0),
        lsp_pos(text, "from, to:", 0, 0)
    );
    assert_eq!(
        definition(&mut client, "down) {", 0),
        lsp_pos(text, "down) in", 0, 0)
    );
    assert_eq!(
        definition(&mut client, "Point() {", 0),
        lsp_pos(text, "Point {", 0, 0)
    );
    // Hover gives a bound name its type.
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "from, to:", 0, 0)}),
    );
    let shown = reply["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default();
    assert!(shown.contains("Point"), "{reply}");
    // After `from.`, a name the pattern bound: the struct's fields.
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "from.y", 0, 5)}),
    );
    let items = reply["result"].as_array().expect("a list of items");
    let mut got: Vec<&str> = items
        .iter()
        .map(|item| item["label"].as_str().unwrap())
        .collect();
    got.sort_unstable();
    assert_eq!(got, ["x", "y"], "{reply}");
    // Renaming the field `y` writes `y: down` and `y: y` where a pattern
    // binds a local of the field's name.
    let reply = client.request(
        "textDocument/rename",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "y: int", 0, 0),
            "newName": "up"
        }),
    );
    let edits = reply["result"]["changes"][uri].as_array().expect("edits");
    let mut got: Vec<(Value, String)> = edits
        .iter()
        .map(|e| {
            (
                e["range"]["start"].clone(),
                e["newText"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    got.sort_by_key(|(start, _)| start.to_string());
    let mut want = vec![
        (lsp_pos(text, "y: int", 0, 0), "up".to_string()),
        (lsp_pos(text, "y: 0)", 0, 0), "up".to_string()),
        (lsp_pos(text, "y: 4)", 0, 0), "up".to_string()),
        (lsp_pos(text, "from.y", 0, 5), "up".to_string()),
        (lsp_pos(text, "y: down) in", 0, 0), "up".to_string()),
        (lsp_pos(text, "y: down) {", 0, 0), "up".to_string()),
        (lsp_pos(text, "y) { echo", 0, 0), "up: y".to_string()),
    ];
    want.sort_by_key(|(start, _)| start.to_string());
    assert_eq!(got, want, "{reply}");
    client.finish();
}

#[test]
fn test_blocks_are_checked_but_never_run_by_the_server() {
    // v0.40 gave tests a step limit; the server never runs a test, so an
    // endless one is no trouble, and navigation inside tests still works.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/spins.sfr";
    let text = "main {\n    echo(1)\n}\n\ntest \"spins\" {\n    mut n := 0\n    while true {\n        n = n + 1\n    }\n}\n\ntest \"pairs\" {\n    (q, tags) := (2, {\"a\", \"b\"})\n    assert_eq(q + tags.len(), 4)\n}\n";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "q + tags", 0, 0)}),
    );
    assert_eq!(
        reply["result"]["range"]["start"],
        lsp_pos(text, "q, tags)", 0, 0),
        "{reply}"
    );
    let reply = client.request(
        "textDocument/documentSymbol",
        json!({"textDocument": {"uri": uri}}),
    );
    let names: Vec<&str> = reply["result"]
        .as_array()
        .expect("a list of symbols")
        .iter()
        .map(|symbol| symbol["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        ["main", "test \"spins\"", "test \"pairs\""],
        "{reply}"
    );
    // A step-limit id is never published: only `sarfar test` runs tests.
    let fixed = text.replace("while true", "while n < 3");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": fixed}]}),
    );
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    client.finish();
}

#[test]
fn navigation_understands_defaults_and_base_literals() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/settings.sfr";
    let text = "const PORT := 8080\n\nstruct Settings {\n    name: string,\n    port: int := PORT,\n    tags: Set[string] := {\"web\"}\n}\n\nmain {\n    base := Settings(name: \"api\")\n    dev := Settings(port: 9000, ..base)\n    echo(dev.tags.len())\n}\n";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    let definition = |client: &mut Client, needle: &str, offset: usize| {
        let reply = client.request(
            "textDocument/definition",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, offset)}),
        );
        reply["result"]["range"]["start"].clone()
    };
    // A field written beside `..base`, the base, and a constant in a default.
    assert_eq!(
        definition(&mut client, "port: 9000", 0),
        lsp_pos(text, "port: int", 0, 0)
    );
    assert_eq!(
        definition(&mut client, "..base", 2),
        lsp_pos(text, "base :=", 0, 0)
    );
    assert_eq!(
        definition(&mut client, "PORT,", 0),
        lsp_pos(text, "PORT :=", 0, 0)
    );
    // After `..`, names; after `dev.tags.`, the set methods.
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "..base", 0, 3)}),
    );
    let items = reply["result"].as_array().expect("a list of items");
    assert!(items.iter().any(|item| item["label"] == "base"), "{reply}");
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "tags.len", 0, 5)}),
    );
    let items = reply["result"].as_array().expect("a list of items");
    assert!(items.iter().any(|item| item["label"] == "union"), "{reply}");
    client.finish();
}

#[test]
fn navigation_understands_or_patterns_and_at_bindings() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/or.sfr";
    let text = "enum Shape {\n    Circle(r: int),\n    Square(side: int)\n}\n\nmain {\n    s := Shape.Square(side: 2)\n    match s {\n        whole @ Circle(r: n) | Square(side: n) {\n            echo(\"{n} {whole}\")\n        }\n    }\n    match (1, 0) {\n        (x, 0) | (0, x) { echo(x) }\n        (_, _) { echo(0) }\n    }\n}\n";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    let definition = |client: &mut Client, needle: &str, offset: usize| {
        let reply = client.request(
            "textDocument/definition",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, offset)}),
        );
        reply["result"]["range"]["start"].clone()
    };
    // Every binding of an or-pattern, and every use, goes to the first
    // alternative's; `@` names go to themselves.
    let first_n = lsp_pos(text, "n) | Square", 0, 0);
    assert_eq!(definition(&mut client, "n} {whole}", 0), first_n);
    assert_eq!(definition(&mut client, "n) {\n", 0), first_n);
    assert_eq!(
        definition(&mut client, "whole}", 0),
        lsp_pos(text, "whole @", 0, 0)
    );
    assert_eq!(
        definition(&mut client, "Square(side: n)", 0),
        lsp_pos(text, "Square(side: int)", 0, 0)
    );
    assert_eq!(
        definition(&mut client, "echo(x)", 5),
        lsp_pos(text, "x, 0)", 0, 0)
    );
    assert_eq!(
        definition(&mut client, "0, x)", 3),
        lsp_pos(text, "x, 0)", 0, 0)
    );
    client.finish();
}

/// The `uri` of each location with its range's start, sorted.
fn location_starts(locations: &Value) -> Vec<(String, Value)> {
    let mut out: Vec<(String, Value)> = locations
        .as_array()
        .expect("a list of locations")
        .iter()
        .map(|loc| {
            (
                loc["uri"].as_str().unwrap().to_string(),
                loc["range"]["start"].clone(),
            )
        })
        .collect();
    out.sort_by_key(|(uri, start)| (uri.clone(), start.to_string()));
    out
}

#[test]
fn references_and_rename_reach_imported_files_in_utf16_columns() {
    let dir = temp_dir("refs");
    // An emoji before the use in each file: two UTF-16 units, one scalar.
    let geo_text =
        "struct Disk {\n    r: int\n}\n\nlabel(d: &Disk) -> string {\n    return \"😀 {d.r}\"\n}\n";
    std::fs::write(dir.join("geo.sfr"), geo_text).unwrap();
    let main = dir.join("main.sfr");
    let text = "import \"geo.sfr\"\n\nmain {\n    d := Disk(r: 2)\n    echo(\"😀\" + label(&d) + \"{d.r}\")\n}\n";
    std::fs::write(&main, text).unwrap();
    let uri = file_uri(&main);
    let geo_uri = file_uri(&dir.join("geo.sfr"));
    let mut client = initialized();
    open(&mut client, &uri, text);
    let _ = client.diagnostics_for(&uri);
    let reply = client.request(
        "textDocument/references",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "d.r}", 0, 2),
            "context": {"includeDeclaration": true}
        }),
    );
    let mut want = vec![
        (geo_uri.clone(), lsp_pos(geo_text, "r: int", 0, 0)),
        (geo_uri.clone(), lsp_pos(geo_text, "d.r}", 0, 2)),
        (uri.clone(), lsp_pos(text, "r: 2", 0, 0)),
        (uri.clone(), lsp_pos(text, "d.r}", 0, 2)),
    ];
    want.sort_by_key(|(uri, start)| (uri.clone(), start.to_string()));
    assert_eq!(location_starts(&reply["result"]), want, "{reply}");
    // `r` of `{d.r}` after the emoji: 17 scalars into the line, 18 UTF-16 units.
    assert_eq!(
        lsp_pos(geo_text, "d.r}", 0, 2),
        json!({"line": 5, "character": 18})
    );
    // Without the declaration.
    let reply = client.request(
        "textDocument/references",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "d.r}", 0, 2),
            "context": {"includeDeclaration": false}
        }),
    );
    assert_eq!(reply["result"].as_array().unwrap().len(), 3, "{reply}");
    // Rename: one edit list per file, by URI.
    let reply = client.request(
        "textDocument/rename",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "r: 2", 0, 0),
            "newName": "radius"
        }),
    );
    let changes = &reply["result"]["changes"];
    let edits = |u: &str| -> Vec<(Value, Value)> {
        let mut out: Vec<(Value, Value)> = changes[u]
            .as_array()
            .unwrap_or_else(|| panic!("edits for {u} in {reply}"))
            .iter()
            .map(|e| (e["range"].clone(), e["newText"].clone()))
            .collect();
        out.sort_by_key(|(range, _)| range.to_string());
        out
    };
    let range = |t: &str, needle: &str, offset: usize| -> Value {
        json!({"start": lsp_pos(t, needle, 0, offset), "end": lsp_pos(t, needle, 0, offset + 1)})
    };
    let mut want = vec![
        (range(geo_text, "r: int", 0), json!("radius")),
        (range(geo_text, "d.r}", 2), json!("radius")),
    ];
    want.sort_by_key(|(range, _)| range.to_string());
    assert_eq!(edits(&geo_uri), want);
    let mut want = vec![
        (range(text, "r: 2", 0), json!("radius")),
        (range(text, "d.r}", 2), json!("radius")),
    ];
    want.sort_by_key(|(range, _)| range.to_string());
    assert_eq!(edits(&uri), want);
    client.finish();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_closure_that_changes_a_local_is_navigated_like_any_use() {
    // v0.62: the write inside the closure is a reference, a rename changes
    // it, hover shows the local's type there, and keeping the closure is
    // published as SFR-E0088.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/counting.sfr";
    let text = "main {\n    xs := [1, 2]\n    mut total := 0\n    n := count(&xs, fn(x) {\n        total = total + x\n        true\n    })\n    echo(total)\n}\n";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    let reply = client.request(
        "textDocument/references",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "total :=", 0, 0),
            "context": {"includeDeclaration": true}
        }),
    );
    let mut want: Vec<(String, Value)> = vec![
        (uri.to_string(), lsp_pos(text, "total", 0, 0)),
        (uri.to_string(), lsp_pos(text, "total", 1, 0)),
        (uri.to_string(), lsp_pos(text, "total", 2, 0)),
        (uri.to_string(), lsp_pos(text, "total", 3, 0)),
    ];
    want.sort_by_key(|(uri, start)| (uri.clone(), start.to_string()));
    assert_eq!(location_starts(&reply["result"]), want, "{reply}");
    let reply = client.request(
        "textDocument/rename",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "total = ", 0, 0),
            "newName": "sum"
        }),
    );
    assert_eq!(
        reply["result"]["changes"][uri].as_array().map(Vec::len),
        Some(4),
        "{reply}"
    );
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "total = ", 0, 1)}),
    );
    let shown = reply["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default();
    assert!(shown.contains("int"), "{reply}");
    // Kept in a local, the closure is SFR-E0088 as the user types.
    let kept = "main {\n    mut total := 0\n    add := fn(x: int) -> int {\n        total = total + x\n        total\n    }\n    echo(add(1))\n}\n";
    let uri2 = "file:///tmp/sarfar-lsp-demo/kept.sfr";
    open(&mut client, uri2, kept);
    let diags = client.diagnostics_for(uri2);
    assert_eq!(diags[0]["code"], "SFR-E0088", "{diags:?}");
    client.finish();
}

#[test]
fn references_from_an_imported_file_include_the_open_files_that_import_it() {
    let dir = temp_dir("importers");
    let geo_text = "double(n: int) -> int {\n    return n * 2\n}\n";
    std::fs::write(dir.join("geo.sfr"), geo_text).unwrap();
    let main = dir.join("main.sfr");
    let text = "import \"geo.sfr\"\n\nmain {\n    echo(double(1))\n}\n";
    std::fs::write(&main, text).unwrap();
    let uri = file_uri(&main);
    let geo_uri = file_uri(&dir.join("geo.sfr"));
    let mut client = initialized();
    open(&mut client, &geo_uri, geo_text);
    let _ = client.diagnostics_for(&geo_uri);
    let request = json!({
        "textDocument": {"uri": geo_uri},
        "position": {"line": 0, "character": 1},
        "context": {"includeDeclaration": false}
    });
    // Only the open file knows nothing of `main.sfr` until it is open too.
    let reply = client.request("textDocument/references", request.clone());
    assert_eq!(reply["result"], json!([]), "{reply}");
    // Unsaved text of the importer is what is searched.
    let unsaved = format!("// not saved yet\n{text}");
    open(&mut client, &uri, &unsaved);
    let _ = client.diagnostics_for(&uri);
    let reply = client.request("textDocument/references", request);
    assert_eq!(
        location_starts(&reply["result"]),
        [(uri.clone(), lsp_pos(&unsaved, "double(1)", 0, 0))],
        "{reply}"
    );
    client.finish();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn prepare_rename_and_refused_renames() {
    let mut client = Client::start();
    let reply = client.request(
        "initialize",
        json!({"processId": null, "rootUri": null, "capabilities": {
            "textDocument": {"rename": {"prepareSupport": true}}
        }}),
    );
    assert_eq!(
        reply["result"]["capabilities"]["renameProvider"],
        json!({"prepareProvider": true}),
        "{reply}"
    );
    client.notify("initialized", json!({}));
    let uri = "file:///tmp/sarfar-lsp-demo/rename.sfr";
    let text = "main {\n    count := 2\n    // count stays\n    echo(\"😀 count {count}\")\n    echo(len([count]))\n}\n";
    open(&mut client, uri, text);
    let _ = client.diagnostics_for(uri);
    let prepare = |client: &mut Client, needle: &str, offset: usize| -> Value {
        client.request(
            "textDocument/prepareRename",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, offset)}),
        )
    };
    let reply = prepare(&mut client, "{count}", 3);
    assert_eq!(
        reply["result"],
        json!({
            "range": {"start": lsp_pos(text, "{count}", 0, 1), "end": lsp_pos(text, "{count}", 0, 6)},
            "placeholder": "count"
        }),
        "{reply}"
    );
    // A keyword, a comment, the text of a string, and a built-in.
    for (needle, offset) in [
        ("echo(\"", 1),
        ("count stays", 1),
        ("count {", 1),
        ("len(", 1),
    ] {
        let reply = prepare(&mut client, needle, offset);
        assert_eq!(reply["result"], Value::Null, "{needle}: {reply}");
    }
    let rename = |client: &mut Client, new_name: &str| -> Value {
        client.request(
            "textDocument/rename",
            json!({
                "textDocument": {"uri": uri},
                "position": lsp_pos(text, "count := 2", 0, 0),
                "newName": new_name
            }),
        )
    };
    let reply = rename(&mut client, "total");
    let mut got: Vec<Value> = reply["result"]["changes"][uri]
        .as_array()
        .expect("edits")
        .iter()
        .map(|e| e["range"]["start"].clone())
        .collect();
    got.sort_by_key(Value::to_string);
    let mut want = vec![
        lsp_pos(text, "count := 2", 0, 0),
        lsp_pos(text, "{count}", 0, 1),
        lsp_pos(text, "[count]", 0, 1),
    ];
    want.sort_by_key(Value::to_string);
    assert_eq!(got, want, "{reply}");
    // A refused rename is an error with the reason (RequestFailed).
    for (new_name, reason) in [("while", "keyword"), ("2x", "not a valid name")] {
        let reply = rename(&mut client, new_name);
        assert_eq!(reply["error"]["code"], json!(-32803), "{reply}");
        let message = reply["error"]["message"].as_str().unwrap();
        assert!(message.contains(reason), "{message}");
    }
    client.finish();
}

#[test]
fn references_and_rename_cover_every_alternative_of_an_or_pattern() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/or-rename.sfr";
    let text = "enum Shape {\n    Circle(r: int),\n    Ring(r: int, inner: int),\n    Square(side: int)\n}\n\nsize(s: &Shape) -> int {\n    return match s {\n        Circle(r) | Ring(r) { r }\n        whole @ Square(side) { side }\n    }\n}\n\nmain {\n    s := Shape.Ring(r: 3, inner: 1)\n    echo(size(&s))\n}\n";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    // The local `r`: `Circle(r)` declares it, `Ring(r)` binds it too.
    let reply = client.request(
        "textDocument/references",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "{ r }", 0, 2),
            "context": {"includeDeclaration": true}
        }),
    );
    let mut want: Vec<(String, Value)> = [("Circle(r)", 7), ("Ring(r)", 5), ("{ r }", 2)]
        .iter()
        .map(|(needle, offset)| (uri.to_string(), lsp_pos(text, needle, 0, *offset)))
        .collect();
    want.sort_by_key(|(uri, start)| (uri.clone(), start.to_string()));
    assert_eq!(location_starts(&reply["result"]), want, "{reply}");
    // From `Ring(r)` the cursor is on `Ring`'s field: only it is renamed,
    // and `Ring(size: r)` still binds `r`.
    let reply = client.request(
        "textDocument/rename",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "Ring(r)", 0, 5),
            "newName": "size"
        }),
    );
    let edits = reply["result"]["changes"][uri].as_array().expect("edits");
    let mut got: Vec<(Value, String)> = edits
        .iter()
        .map(|e| {
            (
                e["range"]["start"].clone(),
                e["newText"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    got.sort_by_key(|(start, _)| start.to_string());
    let mut want = vec![
        (lsp_pos(text, "r: int, inner", 0, 0), "size".to_string()),
        (lsp_pos(text, "Ring(r)", 0, 5), "size: r".to_string()),
        (lsp_pos(text, "r: 3", 0, 0), "size".to_string()),
    ];
    want.sort_by_key(|(start, _)| start.to_string());
    assert_eq!(got, want, "{reply}");
    // Renaming the local keeps each alternative's field and binds the new
    // name in both.
    let reply = client.request(
        "textDocument/rename",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "{ r }", 0, 2),
            "newName": "radius"
        }),
    );
    let edits = reply["result"]["changes"][uri].as_array().expect("edits");
    let mut got: Vec<String> = edits
        .iter()
        .map(|e| e["newText"].as_str().unwrap().to_string())
        .collect();
    got.sort();
    assert_eq!(got, ["r: radius", "r: radius", "radius"], "{reply}");
    // `whole` cannot take the name of the other binding of its arm.
    let reply = client.request(
        "textDocument/rename",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "whole @", 0, 0),
            "newName": "side"
        }),
    );
    assert_eq!(reply["error"]["code"], json!(-32803), "{reply}");
    client.finish();
}

/// `lf` with its lines ended in each way LSP allows: `\n`, `\r\n`, a lone
/// `\r`, and all three mixed.
fn line_endings(lf: &str) -> Vec<(&'static str, String)> {
    let mut mixed = String::new();
    for (i, line) in lf.split_inclusive('\n').enumerate() {
        mixed.push_str(line.strip_suffix('\n').unwrap_or(line));
        if line.ends_with('\n') {
            mixed.push_str(["\r", "\r\n", "\n"][i % 3]);
        }
    }
    vec![
        ("lf", lf.to_string()),
        ("crlf", lf.replace('\n', "\r\n")),
        ("cr", lf.replace('\n', "\r")),
        ("mixed", mixed),
    ]
}

#[test]
fn every_line_ending_keeps_positions_in_every_request() {
    // v0.47: a lone `\r` ends a line, as the lexer and LSP say. Positions
    // are the same in all four files, in UTF-16 units after the emoji.
    let lf = "struct P {\n    v: int\n}\n\nmain {\n    x := P(v: 1)\n    t := (\"😀\", x.v)\n    echo(t.1 + \"😀\")\n}\n";
    let mut client = initialized();
    for (name, text) in line_endings(lf) {
        let uri = format!("file:///tmp/sarfar-lsp-demo/endings-{name}.sfr");
        let at = |needle: &str, offset: usize| -> Value {
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(lf, needle, 0, offset)})
        };
        open(&mut client, &uri, &text);
        let diags = client.diagnostics_for(&uri);
        assert_eq!(diags.len(), 1, "{name}: {diags:?}");
        assert_eq!(
            diags[0]["range"],
            json!({"start": lsp_pos(lf, "\"😀\")", 0, 0), "end": lsp_pos(lf, "\"😀\")", 0, 3)}),
            "{name}"
        );
        let reply = client.request("textDocument/definition", at("x.v", 2));
        assert_eq!(
            reply["result"]["range"],
            json!({"start": {"line": 1, "character": 4}, "end": {"line": 1, "character": 5}}),
            "{name}: {reply}"
        );
        let reply = client.request("textDocument/hover", at("t.1", 0));
        let hover = reply["result"]["contents"]["value"].as_str().unwrap_or("");
        assert!(hover.contains("(string, int)"), "{name}: {reply}");
        let reply = client.request("textDocument/completion", at("x.v", 2));
        assert_eq!(reply["result"][0]["label"], "v", "{name}: {reply}");
        let mut request = at("x.v", 2);
        request["context"] = json!({"includeDeclaration": true});
        let reply = client.request("textDocument/references", request);
        let mut want: Vec<(String, Value)> = [("v: int", 0), ("v: 1", 0), ("x.v", 2)]
            .iter()
            .map(|(needle, offset)| (uri.clone(), lsp_pos(lf, needle, 0, *offset)))
            .collect();
        want.sort_by_key(|(uri, start)| (uri.clone(), start.to_string()));
        assert_eq!(location_starts(&reply["result"]), want, "{name}: {reply}");
        let mut request = at("x.v", 2);
        request["newName"] = json!("value");
        let reply = client.request("textDocument/rename", request);
        let edits = reply["result"]["changes"][&uri]
            .as_array()
            .unwrap_or_else(|| panic!("{name}: {reply}"));
        let mut got: Vec<Value> = edits.iter().map(|e| e["range"].clone()).collect();
        got.sort_by_key(Value::to_string);
        let mut want: Vec<Value> = [("v: int", 0), ("v: 1", 0), ("x.v", 2)]
            .iter()
            .map(|(needle, offset)| {
                json!({"start": lsp_pos(lf, needle, 0, *offset), "end": lsp_pos(lf, needle, 0, offset + 1)})
            })
            .collect();
        want.sort_by_key(Value::to_string);
        assert_eq!(got, want, "{name}: {reply}");
        // Formatting replaces the whole document, to its last position.
        let reply = client.request(
            "textDocument/formatting",
            json!({"textDocument": {"uri": uri}, "options": {"tabSize": 4, "insertSpaces": true}}),
        );
        if name == "lf" {
            assert_eq!(reply["result"], json!([]), "{reply}");
        } else {
            assert_eq!(
                reply["result"][0]["range"]["end"],
                json!({"line": 9, "character": 0}),
                "{name}: {reply}"
            );
        }
    }
    client.finish();
}

#[test]
fn hover_on_a_closure_that_spans_lines_shows_its_own_type() {
    // v0.47: not the type of the call the closure is passed to.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/long-closure.sfr";
    let text = "main {\n    nums := [1]\n    out := map(&nums, fn(x) {\n        x > 0\n    })\n    echo(out)\n}\n";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    for (needle, offset, want) in [
        ("fn(x)", 0, "fn(int) -> bool"),
        ("fn(x)", 2, "fn(int) -> bool"),
        ("fn(x)", 3, "int"),
        ("map(", 0, "[bool]"),
    ] {
        let reply = client.request(
            "textDocument/hover",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, offset)}),
        );
        let hover = reply["result"]["contents"]["value"].as_str().unwrap_or("");
        assert_eq!(
            hover,
            format!("```sarfar\n{want}\n```"),
            "{needle} +{offset}"
        );
    }
    client.finish();
}

#[test]
fn a_test_file_has_no_missing_main_diagnostic() {
    // v0.47: `test` blocks and no `main` make a test file, as for `check`.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/tests-only.sfr";
    let text = "add(a: int, b: int) -> int {\n    return a + b\n}\n\ntest \"adds\" {\n    assert_eq(add(1, 2), 3)\n}\n";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    // With neither tests nor items, the file needs `main` again. (Without
    // the test it would be a library, v0.54.)
    let notes = "// to do\n";
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": notes}]}),
    );
    let diags = client.diagnostics_for(uri);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0]["code"], "SFR-E0013");
    client.finish();
}

#[test]
fn a_library_file_open_alone_has_no_missing_main_diagnostic() {
    // v0.54: in the editor, a file with no `main` that declares items is a
    // library. It is still checked; `sarfar check` still wants `main`.
    let dir = temp_dir("library");
    let lib = dir.join("shapes.sfr");
    let text = "struct Circle {\n    r: float\n}\n\narea(c: &Circle) -> float {\n    return 3.14 * c.r * c.r\n}\n";
    std::fs::write(&lib, text).unwrap();
    let uri = file_uri(&lib);
    let mut client = initialized();
    open(&mut client, &uri, text);
    let diags = client.diagnostics_for(&uri);
    assert!(diags.is_empty(), "{diags:?}");
    let broken = text.replace("return 3.14 * c.r * c.r", "return \"pi\"");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": broken}]}),
    );
    let diags = client.diagnostics_for(&uri);
    let codes: Vec<&str> = diags.iter().map(|d| d["code"].as_str().unwrap()).collect();
    assert_eq!(codes, ["SFR-E0008"], "{diags:?}");
    client.finish();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sarfar"))
        .arg("check")
        .arg(&lib)
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&output.stderr).contains("error[SFR-E0013]"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn completion_works_in_a_call_that_is_not_closed() {
    // v0.54: the line does not parse yet, so completion closes it in a copy.
    let mut client = initialized();
    let program = "struct Point {\n    x: int,\n    y: int\n}\n\nimpl Point {\n    norm(self: &Point) -> int {\n        return self.x + self.y\n    }\n}\n\nmain {\n    points := [Point(x: 1, y: 2)]\n    p := Point(x: 3, y: 4)\n    LINE\n}\n";
    for (n, (line, expected)) in [
        ("echo(map(&points, Point.", vec!["norm"]),
        ("echo(to_string(p.", vec!["norm", "x", "y"]),
    ]
    .into_iter()
    .enumerate()
    {
        let uri = format!("file:///tmp/sarfar-lsp-demo/unclosed{n}.sfr");
        let text = program.replace("LINE", line);
        open(&mut client, &uri, &text);
        let _ = client.diagnostics_for(&uri);
        let reply = client.request(
            "textDocument/completion",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(&text, line, 0, line.len())}),
        );
        let mut got: Vec<&str> = reply["result"]
            .as_array()
            .expect("a list of items")
            .iter()
            .map(|item| item["label"].as_str().unwrap())
            .collect();
        got.sort_unstable();
        assert_eq!(got, expected, "{line}: {reply}");
    }
    client.finish();
}

#[test]
fn an_unsaved_import_open_in_the_editor_is_used_everywhere() {
    // v0.47: the server reads an imported file from the editor's text, also
    // when it was never saved. `sarfar check` still reads the disk only.
    let dir = temp_dir("unsaved");
    let main = dir.join("main.sfr");
    let text = "import \"util.sfr\"\n\nmain {\n    echo(\"😀\" + to_string(double(2)))\n}\n";
    std::fs::write(&main, text).unwrap();
    let uri = file_uri(&main);
    let util_uri = file_uri(&dir.join("util.sfr"));
    let util = "double(n: int) -> int {\n    return n * 2\n}\n\ntest \"doubles\" {\n    assert_eq(double(2), 4)\n}\n";
    let mut client = initialized();
    open(&mut client, &uri, text);
    let diags = client.diagnostics_for(&uri);
    assert_eq!(diags[0]["code"], "SFR-E0051", "{diags:?}");
    // Opening the new file clears the importer's error.
    open(&mut client, &util_uri, util);
    let published = client.settle();
    assert!(published[&util_uri].is_empty(), "{published:?}");
    assert!(published[&uri].is_empty(), "{published:?}");
    let at = |needle: &str, offset: usize| json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, offset)});
    let reply = client.request("textDocument/definition", at("double(2)", 0));
    assert_eq!(reply["result"]["uri"], util_uri, "{reply}");
    assert_eq!(
        reply["result"]["range"],
        json!({"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 6}}),
        "{reply}"
    );
    let reply = client.request("textDocument/hover", at("(2)", 0));
    assert!(
        reply["result"]["contents"]["value"]
            .as_str()
            .unwrap_or("")
            .contains("int"),
        "{reply}"
    );
    let reply = client.request("textDocument/completion", at("double(2)", 3));
    let labels: Vec<&str> = reply["result"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["double"], "{reply}");
    let mut request = at("double(2)", 0);
    request["context"] = json!({"includeDeclaration": true});
    let reply = client.request("textDocument/references", request);
    let mut want = vec![
        (util_uri.clone(), json!({"line": 0, "character": 0})),
        (util_uri.clone(), lsp_pos(util, "double(2)", 0, 0)),
        (uri.clone(), lsp_pos(text, "double(2)", 0, 0)),
    ];
    want.sort_by_key(|(uri, start)| (uri.clone(), start.to_string()));
    assert_eq!(location_starts(&reply["result"]), want, "{reply}");
    let mut request = at("double(2)", 0);
    request["newName"] = json!("twice");
    let reply = client.request("textDocument/rename", request);
    assert_eq!(
        reply["result"]["changes"][&util_uri]
            .as_array()
            .map(Vec::len),
        Some(2),
        "{reply}"
    );
    assert_eq!(
        reply["result"]["changes"][&uri].as_array().map(Vec::len),
        Some(1),
        "{reply}"
    );
    let reply = client.request("textDocument/prepareRename", at("double(2)", 0));
    assert_eq!(reply["result"]["placeholder"], "double", "{reply}");
    // An error typed into the new file is shown there, by its own check,
    // in UTF-16 columns of its text; the importer checks again.
    let broken = "double(n: int) -> int {\n    return \"😀\" + 1\n}\n\ntest \"doubles\" {\n    assert_eq(double(2), 4)\n}\n";
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": util_uri, "version": 2}, "contentChanges": [{"text": broken}]}),
    );
    let published = client.settle();
    let diags = &published[&util_uri];
    assert_eq!(diags.len(), 1, "{published:?}");
    assert_eq!(
        diags[0]["range"]["start"],
        lsp_pos(broken, "1\n", 0, 0),
        "{diags:?}"
    );
    assert!(published.contains_key(&uri), "{published:?}");
    // `sarfar check` reads the disk, where the file is not.
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_sarfar"))
        .arg("check")
        .arg(&main)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("SFR-E0051"));
    // Closing the never-saved file takes it away again.
    client.notify(
        "textDocument/didClose",
        json!({"textDocument": {"uri": util_uri}}),
    );
    let published = client.settle();
    assert_eq!(published[&uri][0]["code"], "SFR-E0051", "{published:?}");
    client.finish();
    let _ = std::fs::remove_dir_all(dir);
}

// Unix only: making a symbolic link on Windows needs administrator
// rights or Developer Mode, and a link there is a file link or a
// directory link, so `std` has no one call for it.
#[cfg(unix)]
#[test]
fn a_workspace_behind_a_symbolic_link_keeps_the_editors_uris() {
    // v0.47: on macOS `/var` is a link to `/private/var`. The editor opens
    // files by the linked path; the server compares files by their real
    // path but answers with the URIs the editor uses.
    let real = sarfarc::paths::canonicalize(&temp_dir("real")).unwrap();
    let link = real.with_file_name(format!(
        "{}-link",
        real.file_name().unwrap().to_str().unwrap()
    ));
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let lib_text = "struct Disk {\n    r: int\n}\n\nbroken() -> int {\n    return \"x\"\n}\n";
    std::fs::write(real.join("lib.sfr"), lib_text).unwrap();
    let text = "import \"lib.sfr\"\n\nmain {\n    d := Disk(r: 2)\n    echo(d.r)\n}\n";
    std::fs::write(real.join("main.sfr"), text).unwrap();
    let uri = file_uri(&link.join("main.sfr"));
    let lib_uri = file_uri(&link.join("lib.sfr"));
    let real_prefix = file_uri(&real);
    let mut client = initialized();
    open(&mut client, &uri, text);
    let published = client.settle();
    assert!(
        published
            .keys()
            .all(|u| !u.starts_with(&format!("{real_prefix}/"))),
        "{published:?}"
    );
    // The error in the imported file is shown under the linked URI.
    assert_eq!(published[&lib_uri][0]["code"], "SFR-E0008", "{published:?}");
    let at = |needle: &str, offset: usize| json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, offset)});
    let reply = client.request("textDocument/definition", at("Disk(", 0));
    assert_eq!(reply["result"]["uri"], lib_uri, "{reply}");
    // With the library open under the linked path, unsaved, its text is
    // what is read: the declaration moved down a line.
    let edited = format!("// unsaved\n{lib_text}");
    open(&mut client, &lib_uri, &edited);
    let published = client.settle();
    assert!(
        published
            .keys()
            .all(|u| !u.starts_with(&format!("{real_prefix}/"))),
        "{published:?}"
    );
    // Its own check is what it shows: checking the importer again does not
    // clear it.
    let codes: Vec<&Value> = published[&lib_uri].iter().map(|d| &d["code"]).collect();
    assert!(codes.contains(&&json!("SFR-E0008")), "{published:?}");
    let reply = client.request("textDocument/definition", at("Disk(", 0));
    assert_eq!(reply["result"]["uri"], lib_uri, "{reply}");
    assert_eq!(
        reply["result"]["range"]["start"],
        json!({"line": 1, "character": 7}),
        "{reply}"
    );
    let mut request = at("d.r", 2);
    request["context"] = json!({"includeDeclaration": true});
    let reply = client.request("textDocument/references", request);
    let mut want = vec![
        (lib_uri.clone(), lsp_pos(&edited, "r: int", 0, 0)),
        (uri.clone(), lsp_pos(text, "r: 2", 0, 0)),
        (uri.clone(), lsp_pos(text, "d.r", 0, 2)),
    ];
    want.sort_by_key(|(uri, start)| (uri.clone(), start.to_string()));
    assert_eq!(location_starts(&reply["result"]), want, "{reply}");
    // From the library: the open importer is found by its real path too.
    let reply = client.request(
        "textDocument/references",
        json!({
            "textDocument": {"uri": lib_uri},
            "position": lsp_pos(&edited, "Disk {", 0, 0),
            "context": {"includeDeclaration": false}
        }),
    );
    assert_eq!(
        location_starts(&reply["result"]),
        [(uri.clone(), lsp_pos(text, "Disk(", 0, 0))],
        "{reply}"
    );
    client.finish();
    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_dir_all(real);
}

#[test]
fn method_values_hover_navigate_complete_and_rename() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/method_values.sfr";
    let text = "struct Point {\n    x: int,\n    y: int\n}\n\nimpl Point {\n    norm(self: &Point) -> int {\n        return self.x * self.x + self.y * self.y\n    }\n}\n\nmain {\n    p := Point(x: 3, y: 4)\n    echo(p.norm())\n    points := [p]\n    echo(map(&points, Point.norm))\n}\n";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    let at = lsp_pos(text, "Point.norm)", 0, 7);
    // Hover: the method's own type.
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": at}),
    );
    let shown = reply["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default();
    assert!(shown.contains("fn(&Point) -> int"), "{reply}");
    // Definition: the method.
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": at}),
    );
    assert_eq!(
        reply["result"]["range"]["start"],
        lsp_pos(text, "norm(self", 0, 0),
        "{reply}"
    );
    // References: the declaration, the call, and the value.
    let reply = client.request(
        "textDocument/references",
        json!({"textDocument": {"uri": uri}, "position": at, "context": {"includeDeclaration": true}}),
    );
    let mut got: Vec<String> = reply["result"]
        .as_array()
        .expect("locations")
        .iter()
        .map(|loc| loc["range"]["start"].to_string())
        .collect();
    got.sort();
    let mut want: Vec<String> = [
        lsp_pos(text, "norm(self", 0, 0),
        lsp_pos(text, "p.norm()", 0, 2),
        lsp_pos(text, "Point.norm)", 0, 6),
    ]
    .iter()
    .map(Value::to_string)
    .collect();
    want.sort();
    assert_eq!(got, want, "{reply}");
    // Rename edits the value too.
    let reply = client.request(
        "textDocument/rename",
        json!({"textDocument": {"uri": uri}, "position": at, "newName": "length"}),
    );
    let edits = reply["result"]["changes"][uri].as_array().expect("edits");
    assert_eq!(edits.len(), 3, "{reply}");
    assert!(edits.iter().all(|e| e["newText"] == "length"), "{reply}");
    // Completion after `Point.` lists the method.
    let typed = text.replace("Point.norm))", "Point.no))");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": typed}]}),
    );
    let _ = client.diagnostics_for(uri);
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(&typed, "Point.no)", 0, 8)}),
    );
    let labels: Vec<&str> = reply["result"]
        .as_array()
        .expect("items")
        .iter()
        .filter_map(|item| item["label"].as_str())
        .collect();
    assert_eq!(labels, ["norm"], "{reply}");
    client.finish();
}

#[test]
fn trait_objects_hover_navigate_complete_and_rename() {
    // v0.56: `dyn Shape` is a type; its methods are the trait's.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/dyn.sfr";
    let text = "trait Shape {\n    area(self: &Self) -> int\n}\n\nstruct Square {\n    side: int\n}\n\nimpl Shape for Square {\n    area(self: &Square) -> int {\n        return self.side * self.side\n    }\n}\n\nmain {\n    s: dyn Shape := Square(side: 2)\n    echo(s.area())\n}\n";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    // Hover over the local: its type is the `dyn`.
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "s.area", 0, 0)}),
    );
    let shown = reply["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default();
    assert!(shown.contains("dyn Shape"), "{reply}");
    // Definition on `Shape` after `dyn`: the trait.
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "dyn Shape", 0, 5)}),
    );
    assert_eq!(
        reply["result"]["range"]["start"],
        lsp_pos(text, "Shape {", 0, 0),
        "{reply}"
    );
    // Definition on the method called through the `dyn`: the trait's.
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "s.area", 0, 3)}),
    );
    assert_eq!(
        reply["result"]["range"]["start"],
        lsp_pos(text, "area(self: &Self)", 0, 0),
        "{reply}"
    );
    // Rename the trait: its declaration, the `impl`, and the `dyn`.
    let reply = client.request(
        "textDocument/rename",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "dyn Shape", 0, 5), "newName": "Figure"}),
    );
    let edits = reply["result"]["changes"][uri].as_array().expect("edits");
    assert_eq!(edits.len(), 3, "{reply}");
    // Completion after `s.` lists the trait's method.
    let typed = text.replace("echo(s.area())", "echo(s.ar)");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": typed}]}),
    );
    let _ = client.diagnostics_for(uri);
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(&typed, "s.ar)", 0, 4)}),
    );
    let labels: Vec<&str> = reply["result"]
        .as_array()
        .expect("items")
        .iter()
        .filter_map(|item| item["label"].as_str())
        .collect();
    assert_eq!(labels, ["area"], "{reply}");
    client.finish();
}

#[test]
fn navigation_understands_loops_over_mut_maps() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/map_update.sfr";
    let text = "main {\n    mut prices := {\"tea\": 2.80d}\n    for name, price in &mut prices {\n        price = price + 1d\n        echo(\"{name}: {price}\")\n    }\n}\n";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    let at = |needle: &str, offset: usize| json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, offset)});
    // Definition: the uses go to the loop's names.
    let reply = client.request("textDocument/definition", at("price + 1d", 0));
    assert_eq!(
        reply["result"]["range"]["start"],
        lsp_pos(text, "price in", 0, 0),
        "{reply}"
    );
    let reply = client.request("textDocument/definition", at("{name}", 1));
    assert_eq!(
        reply["result"]["range"]["start"],
        lsp_pos(text, "name, price", 0, 0),
        "{reply}"
    );
    // Hover: the value is a `&mut` loan of the entry; the key a copy.
    let reply = client.request("textDocument/hover", at("price in", 0));
    assert_eq!(
        reply["result"]["contents"]["value"], "```sarfar\n&mut decimal\n```",
        "{reply}"
    );
    let reply = client.request("textDocument/hover", at("name, price", 0));
    assert_eq!(
        reply["result"]["contents"]["value"], "```sarfar\nstring\n```",
        "{reply}"
    );
    // References and rename of the value.
    let reply = client.request(
        "textDocument/references",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "price = ", 0, 0),
            "context": {"includeDeclaration": true}
        }),
    );
    assert_eq!(reply["result"].as_array().unwrap().len(), 4, "{reply}");
    let reply = client.request(
        "textDocument/rename",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "price in", 0, 0),
            "newName": "cost"
        }),
    );
    assert_eq!(
        reply["result"]["changes"][uri].as_array().unwrap().len(),
        4,
        "{reply}"
    );
    // One name over `&mut` is published as SFR-E0011.
    let broken = text.replace("for name, price in", "for name in");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": broken}]}),
    );
    let diags = client.diagnostics_for(uri);
    assert!(diags.iter().any(|d| d["code"] == "SFR-E0011"), "{diags:?}");
    client.finish();
}

#[test]
fn allow_declarations_hover_complete_and_report_like_check() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/allow.sfr";
    let text = "@allow(read: \"data/\")\n\nmain {\n    echo(read_file(\"data/a\"))\n    echo(write_file(\"b\", \"c\"))\n}\n";
    open(&mut client, uri, text);
    // An undeclared call is published as SFR-E0075, at the call.
    let diags = client.diagnostics_for(uri);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0]["code"], "SFR-E0075");
    assert_eq!(
        diags[0]["range"]["start"],
        json!({"line": 4, "character": 9})
    );
    assert_eq!(
        diags[0]["range"]["end"],
        json!({"line": 4, "character": 19})
    );
    // Hover on the declaration says what it allows.
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": {"line": 0, "character": 2}}),
    );
    let value = reply["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default();
    assert!(value.contains("`@allow(read: \"data/\")`"), "{reply}");
    assert!(value.contains("`read_file`"), "{reply}");
    assert!(value.contains("--allow-read"), "{reply}");
    assert_eq!(
        reply["result"]["range"],
        json!({"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 21}})
    );
    // Types still hover inside the program.
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "read_file(", 0, 0)}),
    );
    assert!(
        reply["result"]["contents"]["value"]
            .as_str()
            .unwrap_or_default()
            .contains("Result[string, string]"),
        "{reply}"
    );
    // Completion: `allow` after `@`, then the capabilities.
    let fixed = "@allow(read: \"data/\")\n@allow(wr\n\nmain {\n    echo(read_file(\"data/a\"))\n    echo(write_file(\"b\", \"c\"))\n}\n";
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": fixed}]}),
    );
    let _ = client.diagnostics_for(uri);
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": {"line": 1, "character": 9}}),
    );
    let labels: Vec<&str> = reply["result"]
        .as_array()
        .expect("a list of items")
        .iter()
        .map(|item| item["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["write"], "{reply}");
    // Once declared, the program checks.
    let done = fixed.replace("@allow(wr\n", "@allow(write)\n");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 3}, "contentChanges": [{"text": done}]}),
    );
    assert_eq!(client.diagnostics_for(uri), Vec::<Value>::new());
    client.finish();
}

#[test]
fn import_aliases_navigate_complete_and_rename_through_the_server() {
    let dir = temp_dir("alias");
    std::fs::create_dir_all(dir.join("geo")).unwrap();
    let shapes_text = "pub struct Disk {\n    r: int\n}\n\npub area(d: &Disk) -> int {\n    return 3 * d.r * d.r\n}\n\nhelper() -> int {\n    return area(&Disk(r: 1))\n}\n";
    std::fs::write(dir.join("geo/shapes.sfr"), shapes_text).unwrap();
    let main = dir.join("main.sfr");
    let broken = "import \"geo/shapes.sfr\" as shapes\n\nmain {\n    echo(shapes.helper())\n}\n";
    std::fs::write(&main, broken).unwrap();
    let uri = file_uri(&main);
    let shapes_uri = file_uri(&dir.join("geo").join("shapes.sfr"));
    let mut client = initialized();
    // An item that is not `pub`, through the alias: SFR-E0077, published.
    open(&mut client, &uri, broken);
    let diags = client.diagnostics_for(&uri);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0]["code"], "SFR-E0077");
    assert_eq!(diags[0]["range"]["start"], lsp_pos(broken, "helper", 0, 0));

    let text = "import \"geo/shapes.sfr\" as shapes\n\nmain {\n    d := shapes.Disk(r: 2)\n    echo(\"😀 {shapes.area(&d)}\")\n}\n";
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": text}]}),
    );
    assert_eq!(client.diagnostics_for(&uri), Vec::<Value>::new());
    // Definition: of the item, in its file; of the alias, its `import`.
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "area(&d)", 0, 1)}),
    );
    assert_eq!(reply["result"]["uri"], shapes_uri, "{reply}");
    assert_eq!(
        reply["result"]["range"]["start"],
        lsp_pos(shapes_text, "area(d", 0, 0)
    );
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "shapes.area", 0, 1)}),
    );
    assert_eq!(reply["result"]["uri"], uri, "{reply}");
    assert_eq!(
        reply["result"]["range"]["start"],
        lsp_pos(text, "as shapes", 0, 3)
    );
    // Completion after `shapes.`: the `pub` items only.
    let typing = text.replace("    d := ", "    x := shapes.\n    d := ");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 3}, "contentChanges": [{"text": typing}]}),
    );
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(&typing, "x := shapes.", 0, 12)}),
    );
    let mut got: Vec<(&str, i64)> = reply["result"]
        .as_array()
        .expect("a list of items")
        .iter()
        .map(|item| {
            (
                item["label"].as_str().unwrap(),
                item["kind"].as_i64().unwrap(),
            )
        })
        .collect();
    got.sort_unstable();
    // Struct = 22, Function = 3.
    assert_eq!(got, [("Disk", 22), ("area", 3)], "{reply}");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 4}, "contentChanges": [{"text": text}]}),
    );
    // The alias itself completes as a module (9).
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "shapes.Disk", 0, 3)}),
    );
    let items = reply["result"].as_array().expect("a list of items");
    assert!(
        items
            .iter()
            .any(|i| i["label"] == "shapes" && i["kind"] == 9),
        "{reply}"
    );
    // Renaming the item edits the library and the path after the alias,
    // in UTF-16 columns.
    let reply = client.request(
        "textDocument/rename",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "area(&d)", 0, 0),
            "newName": "surface"
        }),
    );
    let changes = &reply["result"]["changes"];
    assert_eq!(changes[&uri].as_array().unwrap().len(), 1, "{reply}");
    assert_eq!(
        changes[&uri][0]["range"]["start"],
        lsp_pos(text, "area(&d)", 0, 0)
    );
    assert_eq!(changes[&shapes_uri].as_array().unwrap().len(), 2, "{reply}");
    // Renaming the alias edits this file only.
    let reply = client.request(
        "textDocument/rename",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "shapes.Disk", 0, 0),
            "newName": "geo"
        }),
    );
    let changes = reply["result"]["changes"].as_object().expect("changes");
    assert_eq!(changes.len(), 1, "{reply}");
    assert_eq!(changes[&uri].as_array().unwrap().len(), 3, "{reply}");
    client.finish();
    let _ = std::fs::remove_dir_all(dir);
}

// Unix only: making a symbolic link on Windows needs administrator
// rights or Developer Mode, and a link there is a file link or a
// directory link, so `std` has no one call for it.
#[cfg(unix)]
#[test]
fn an_unsaved_library_imported_with_an_alias_behind_a_link() {
    // v0.47's editor buffers and linked paths with v0.53's aliases: the
    // library was never saved, and the editor names both files through a
    // link to the workspace.
    let real = sarfarc::paths::canonicalize(&temp_dir("alias-unsaved")).unwrap();
    let link = real.with_file_name(format!(
        "{}-link",
        real.file_name().unwrap().to_str().unwrap()
    ));
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let text = "import \"geo.sfr\" as geo\n\nmain {\n    echo(geo.area(3))\n}\n";
    std::fs::write(real.join("main.sfr"), text).unwrap();
    let uri = file_uri(&link.join("main.sfr"));
    let lib_uri = file_uri(&link.join("geo.sfr"));
    let mut client = initialized();
    open(&mut client, &uri, text);
    assert_eq!(client.settle()[&uri][0]["code"], "SFR-E0051");
    let lib =
        "pub area(n: int) -> int {\n    return n * n\n}\n\nhelper() -> int {\n    return 1\n}\n";
    open(&mut client, &lib_uri, lib);
    let published = client.settle();
    assert_eq!(published[&uri], Vec::<Value>::new(), "{published:?}");
    let at = |text: &str, needle: &str, offset: usize| json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, offset)});
    let reply = client.request("textDocument/definition", at(text, "area(3)", 0));
    assert_eq!(reply["result"]["uri"], lib_uri, "{reply}");
    assert_eq!(
        reply["result"]["range"]["start"],
        json!({"line": 0, "character": 4}),
        "{reply}"
    );
    // After `geo.`, the buffer's `pub` items only.
    let typing = text.replace("geo.area(3)", "geo.");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": typing}]}),
    );
    let _ = client.settle();
    let reply = client.request("textDocument/completion", at(&typing, "geo.)", 4));
    let labels: Vec<&str> = reply["result"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|item| item["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["area"], "{reply}");
    // An item that is not `pub`, reached through the alias.
    let private = text.replace("geo.area(3)", "geo.helper()");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 3}, "contentChanges": [{"text": private}]}),
    );
    let published = client.settle();
    assert_eq!(published[&uri][0]["code"], "SFR-E0077", "{published:?}");
    client.finish();
    let _ = std::fs::remove_file(&link);
    let _ = std::fs::remove_dir_all(real);
}

// ---------------------------------------------------------------- v0.57

/// A client initialized with `params` merged into a plain `initialize`.
fn initialized_with(extra: Value) -> Client {
    let mut client = Client::start();
    let mut params = json!({"processId": null, "rootUri": null, "capabilities": {}});
    for (key, value) in extra.as_object().unwrap() {
        params[key] = value.clone();
    }
    let reply = client.request("initialize", params);
    assert_eq!(
        reply["result"]["capabilities"]["workspaceSymbolProvider"],
        json!(true),
        "{reply}"
    );
    client.notify("initialized", json!({}));
    client
}

/// Write `text` to `dir` joined with the parts of `name`.
fn write_file(dir: &std::path::Path, name: &str, text: &str) -> std::path::PathBuf {
    let path = name
        .split('/')
        .fold(dir.to_path_buf(), |p, part| p.join(part));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}

/// `workspace/symbol` for `query`: each symbol's name, container, URI, and
/// the start of its range.
fn workspace(client: &mut Client, query: &str) -> Vec<(String, Value, String, Value)> {
    let reply = client.request("workspace/symbol", json!({"query": query}));
    reply["result"]
        .as_array()
        .unwrap_or_else(|| panic!("a list: {reply}"))
        .iter()
        .map(|s| {
            (
                s["name"].as_str().unwrap().to_string(),
                s["containerName"].clone(),
                s["location"]["uri"].as_str().unwrap().to_string(),
                s["location"]["range"]["start"].clone(),
            )
        })
        .collect()
}

#[test]
fn the_outline_shows_signatures_and_what_an_import_alias_reaches() {
    let dir = temp_dir("outline");
    let shapes = "pub const PI := 3\n\npub area(side: int) -> int {\n    return side * side\n}\n\nhelper() -> int {\n    return 1\n}\n";
    write_file(&dir, "geo/shapes.sfr", shapes);
    let text = "import \"geo/shapes.sfr\" as shapes\n\nconst SIDES := 4\n\npub largest[T](xs: &[T], fallback: T) -> T {\n    return fallback\n}\n\nmain {\n    echo(shapes.area(SIDES))\n}\n";
    let uri = file_uri(&write_file(&dir, "main.sfr", text));
    let mut client = initialized();
    open(&mut client, &uri, text);
    let _ = client.settle();
    let reply = client.request(
        "textDocument/documentSymbol",
        json!({"textDocument": {"uri": uri}}),
    );
    let symbols = reply["result"].as_array().expect("symbols");
    let top: Vec<(&str, i64, &str)> = symbols
        .iter()
        .map(|s| {
            (
                s["name"].as_str().unwrap(),
                s["kind"].as_i64().unwrap(),
                s["detail"].as_str().unwrap(),
            )
        })
        .collect();
    // Module = 2, Constant = 14, Function = 12. The constant's type is the
    // one the checker gave it.
    assert_eq!(
        top,
        [
            ("shapes", 2, "import \"geo/shapes.sfr\" as shapes"),
            ("SIDES", 14, "const SIDES: int"),
            ("largest", 12, "pub largest[T](xs: &[T], fallback: T) -> T"),
            ("main", 12, "main"),
        ],
        "{reply}"
    );
    // The alias lists the `pub` items it reaches. They are declared in
    // another file, so they are shown at the `import` line.
    let alias = &symbols[0];
    assert_eq!(
        alias["selectionRange"]["start"],
        lsp_pos(text, "shapes\n", 0, 0)
    );
    let reached: Vec<(&str, &str)> = alias["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["name"].as_str().unwrap(), s["detail"].as_str().unwrap()))
        .collect();
    assert_eq!(
        reached,
        [
            ("shapes.PI", "pub const PI: int"),
            ("shapes.area", "pub area(side: int) -> int")
        ]
    );
    for child in alias["children"].as_array().unwrap() {
        assert_eq!(child["range"], alias["range"]);
        assert_eq!(child["selectionRange"], alias["selectionRange"]);
    }
    client.finish();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn workspace_symbols_search_the_roots_the_open_files_and_their_imports() {
    let dir = temp_dir("workspace");
    let root = dir.join("proj");
    let main_text =
        "import \"lib/geo.sfr\"\n\nstruct Point {\n    x: int\n}\n\nmain {\n    echo(area(2))\n}\n";
    write_file(&root, "main.sfr", main_text);
    let geo = write_file(
        &root,
        "lib/geo.sfr",
        "area(side: int) -> int {\n    return side * side\n}\n",
    );
    // Not searched: a hidden directory, a file outside the root, and one
    // that does not parse.
    write_file(
        &root,
        ".cache/hidden.sfr",
        "area_hidden() -> int {\n    return 1\n}\n",
    );
    write_file(
        &dir,
        "outside.sfr",
        "area_outside() -> int {\n    return 1\n}\n",
    );
    write_file(&root, "broken.sfr", "area_broken( -> int {\n");
    let mut client = initialized_with(json!({"rootUri": file_uri(&root)}));
    let geo_uri = file_uri(&geo);
    assert_eq!(
        workspace(&mut client, "area"),
        [(
            "area".to_string(),
            Value::Null,
            geo_uri.clone(),
            json!({"line": 0, "character": 0})
        )]
    );
    // By container and by letters in order; kinds are LSP's.
    let reply = client.request("workspace/symbol", json!({"query": "point.x"}));
    let found = &reply["result"][0];
    assert_eq!(found["name"], "x", "{reply}");
    assert_eq!(found["containerName"], "Point");
    assert_eq!(found["kind"], 8);
    assert_eq!(
        found["location"]["range"],
        json!({"start": {"line": 3, "character": 4}, "end": {"line": 3, "character": 5}})
    );
    assert_eq!(workspace(&mut client, "pnt")[0].0, "Point");
    // An open file outside the root, and the file it imports; an unsaved
    // file in the root, whose test name holds an emoji (UTF-16 columns).
    let app = write_file(
        &dir,
        "other/app.sfr",
        "import \"dep.sfr\"\n\nmain {\n    echo(area_dep())\n}\n",
    );
    write_file(
        &dir,
        "other/dep.sfr",
        "area_dep() -> int {\n    return 3\n}\n",
    );
    let app_uri = file_uri(&app);
    open(
        &mut client,
        &app_uri,
        "import \"dep.sfr\"\n\nmain {\n    echo(area_dep())\n}\n",
    );
    let unsaved = file_uri(&root.join("new.sfr"));
    let unsaved_text = "test \"😀 area\" {\n    assert(true)\n}\n";
    open(&mut client, &unsaved, unsaved_text);
    let _ = client.settle();
    let mut got = workspace(&mut client, "area");
    got.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        got,
        [
            (
                "area".to_string(),
                Value::Null,
                geo_uri,
                json!({"line": 0, "character": 0})
            ),
            (
                "area_dep".to_string(),
                Value::Null,
                file_uri(&dir.join("other").join("dep.sfr")),
                json!({"line": 0, "character": 0})
            ),
            (
                "test \"😀 area\"".to_string(),
                Value::Null,
                unsaved.clone(),
                json!({"line": 0, "character": 5})
            ),
        ]
    );
    let reply = client.request("workspace/symbol", json!({"query": "😀"}));
    assert_eq!(
        reply["result"][0]["location"]["range"]["end"],
        lsp_pos(unsaved_text, " {", 0, 0),
        "{reply}"
    );
    // Root rule through links (Unix only: making a symbolic link on
    // Windows needs administrator rights or Developer Mode): a link that
    // leads out of the root is not followed.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("outside.sfr"), root.join("out.sfr")).unwrap();
        std::os::unix::fs::symlink(dir.join("other"), root.join("other")).unwrap();
        assert!(workspace(&mut client, "area_outside").is_empty());
    }
    client.finish();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn workspace_roots_come_from_the_folders_or_the_root_path() {
    let dir = temp_dir("roots");
    write_file(&dir, "a/one.sfr", "one() -> int {\n    return 1\n}\n");
    write_file(&dir, "b/two.sfr", "two() -> int {\n    return 2\n}\n");
    let names = |client: &mut Client| -> Vec<String> {
        let mut names: Vec<String> = workspace(client, "")
            .into_iter()
            .map(|(name, ..)| name)
            .collect();
        names.sort();
        names
    };
    let folders = json!([
        {"uri": file_uri(&dir.join("a")), "name": "a"},
        {"uri": file_uri(&dir.join("b")), "name": "b"}
    ]);
    // `workspaceFolders` win over `rootUri`.
    let mut client =
        initialized_with(json!({"workspaceFolders": folders, "rootUri": file_uri(&dir.join("a"))}));
    assert_eq!(names(&mut client), ["one", "two"]);
    client.finish();
    let mut client = initialized_with(json!({"rootPath": dir.join("b").display().to_string()}));
    assert_eq!(names(&mut client), ["two"]);
    client.finish();
    // No root: the open files only.
    let mut client = initialized();
    assert!(names(&mut client).is_empty());
    let uri = file_uri(&dir.join("a").join("one.sfr"));
    open(&mut client, &uri, "uno() -> int {\n    return 1\n}\n");
    let _ = client.settle();
    assert_eq!(names(&mut client), ["uno"]);
    client.finish();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn signature_help_shows_the_call_being_written() {
    let dir = temp_dir("signature");
    let lib_text = "pub struct Point {\n    x: int,\n    y: int\n}\n\nimpl Point {\n    dist(self: &Point, other: &Point) -> int {\n        return abs(self.x - other.x)\n    }\n}\n\nadd(a: int, b: int) -> int {\n    return a + b\n}\n";
    write_file(&dir, "lib.sfr", lib_text);
    let program = "import \"lib.sfr\"\n\nmain {\n    p := Point(x: 1, y: 2)\n    LINE\n}\n";
    let uri = file_uri(&write_file(&dir, "main.sfr", &program.replace("LINE", "")));
    let mut client = initialized();
    // The signature help at the end of `lines`, typed in place of `LINE`.
    let mut version = 0;
    let mut help = |client: &mut Client, lines: &str| {
        let text = program.replace("LINE", lines);
        version += 1;
        if version == 1 {
            open(client, &uri, &text);
        } else {
            client.notify(
                "textDocument/didChange",
                json!({"textDocument": {"uri": uri, "version": version}, "contentChanges": [{"text": text}]}),
            );
        }
        let _ = client.settle();
        let last = lines.rsplit('\n').next().unwrap();
        let reply = client.request(
            "textDocument/signatureHelp",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(&text, last, 0, last.chars().count())}),
        );
        reply["result"].clone()
    };
    // After an emoji on the line: the position is in UTF-16 units.
    let got = help(&mut client, "s := \"😀\" + to_string(add(1, ");
    assert_eq!(
        got,
        json!({
            "signatures": [{
                "label": "add(a: int, b: int) -> int",
                "parameters": [{"label": [4, 10]}, {"label": [12, 18]}],
                "activeParameter": 1
            }],
            "activeSignature": 0,
            "activeParameter": 1
        })
    );
    // A method of a type from the imported file, on a value, in a call
    // opened on an earlier line: `self` comes from `p`.
    let got = help(&mut client, "d := p.dist(\n        &p");
    assert_eq!(
        got["signatures"][0]["label"], "dist(self: &Point, other: &Point) -> int",
        "{got}"
    );
    assert_eq!(got["activeParameter"], 1);
    // The prelude's generic `map`.
    let got = help(&mut client, "xs := map(&[1, 2], ");
    assert_eq!(
        got["signatures"][0]["label"], "map[T, U](xs: &[T], f: fn(T) -> U) -> [U]",
        "{got}"
    );
    assert_eq!(got["activeParameter"], 1);
    // v0.63: a built-in with several forms lists them all, and its first
    // argument picks the active one.
    let got = help(&mut client, "n := len(");
    let labels: Vec<&str> = got["signatures"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["label"].as_str().unwrap())
        .collect();
    assert_eq!(
        labels,
        [
            "len(s: string) -> int",
            "len(xs: [T]) -> int",
            "len(r: range) -> int"
        ],
        "{got}"
    );
    assert_eq!(got["activeSignature"], 0);
    let got = help(&mut client, "ok := contains([1], ");
    assert_eq!(got["activeSignature"], 1, "{got}");
    assert_eq!(
        got["signatures"][1],
        json!({
            "label": "contains(xs: [int], value: int) -> bool",
            "parameters": [{"label": [9, 18]}, {"label": [20, 30]}],
            "activeParameter": 1
        })
    );
    assert_eq!(got["activeParameter"], 1);
    // Outside a call: nothing.
    assert_eq!(help(&mut client, "x := add(1, 2)"), Value::Null);
    client.finish();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn completion_works_in_a_call_opened_on_an_earlier_line() {
    // v0.54 closed only the cursor's line, so a call opened on an earlier
    // line got no completion. v0.57 reads the brackets from the start.
    let mut client = initialized();
    let program = "struct Point {\n    x: int,\n    y: int\n}\n\nimpl Point {\n    norm(self: &Point) -> int {\n        return self.x + self.y\n    }\n}\n\nmain {\n    points := [Point(x: 1, y: 2)]\n    p := Point(x: 3, y: 4)\n    LINE\n}\n";
    for (n, (lines, last, expected)) in [
        (
            "total := max(\n        1,\n        p.",
            "        p.",
            vec!["norm", "x", "y"],
        ),
        (
            "echo(map(\n        &points,\n        Point.",
            "        Point.",
            vec!["norm"],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let uri = format!("file:///tmp/sarfar-lsp-demo/multiline{n}.sfr");
        let text = program.replace("LINE", lines);
        open(&mut client, &uri, &text);
        let _ = client.diagnostics_for(&uri);
        let reply = client.request(
            "textDocument/completion",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(&text, last, 0, last.len())}),
        );
        let mut got: Vec<&str> = reply["result"]
            .as_array()
            .expect("a list of items")
            .iter()
            .map(|item| item["label"].as_str().unwrap())
            .collect();
        got.sort_unstable();
        assert_eq!(got, expected, "{lines}: {reply}");
    }
    client.finish();
}

#[test]
fn hover_completion_and_diagnostics_know_range_values() {
    // v0.58: a range is a value of type `range`.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/ranges.sfr";
    let text = "main {\n    r := step(0..10, 2)\n    echo(r)\n}\n";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "r)", 0, 0)}),
    );
    let shown = reply["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default();
    assert!(shown.contains("range"), "{reply}");
    let uri = "file:///tmp/sarfar-lsp-demo/ranges-dot.sfr";
    let text = "main {\n    r := step(0..10, 2)\n    echo(r.)\n}\n";
    open(&mut client, uri, text);
    let _ = client.diagnostics_for(uri);
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "r.)", 0, 2)}),
    );
    let items = reply["result"].as_array().expect("a list of items");
    let got: Vec<(&str, i64, &str)> = items
        .iter()
        .map(|item| {
            (
                item["label"].as_str().unwrap(),
                item["kind"].as_i64().unwrap(),
                item["detail"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    // Field = 5.
    assert_eq!(
        got,
        [("start", 5, "int"), ("end", 5, "int"), ("step", 5, "int")],
        "{reply}"
    );
    let uri = "file:///tmp/sarfar-lsp-demo/ranges-name.sfr";
    let text = "main {\n    r := 0..3\n    echo(to_)\n}\n";
    open(&mut client, uri, text);
    let _ = client.diagnostics_for(uri);
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "to_)", 0, 3)}),
    );
    let items = reply["result"].as_array().expect("a list of items");
    // Function = 3.
    assert!(
        items
            .iter()
            .any(|item| item["label"] == "to_array" && item["kind"] == 3),
        "{reply}"
    );
    // An open range is published as SFR-E0082.
    let bad = "file:///tmp/sarfar-lsp-demo/open-range.sfr";
    open(&mut client, bad, "main {\n    r := 10..\n    echo(r)\n}\n");
    let diags = client.diagnostics_for(bad);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0]["code"], "SFR-E0082");
    client.finish();
}

#[test]
fn hover_completion_and_diagnostics_know_the_formatting_functions() {
    // v0.61: `group_digits`, `to_base`, `pad_center`, and the prelude's
    // `hex` are completed, hovered, and their literal arguments checked.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/formatting.sfr";
    let text =
        "main {\n    s := group_digits(1234567, \",\")\n    echo(s)\n    echo(hex(255))\n}\n";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    assert!(diags.is_empty(), "{diags:?}");
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "s)", 0, 0)}),
    );
    let shown = reply["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default();
    assert!(shown.contains("string"), "{reply}");
    let reply = client.request(
        "textDocument/signatureHelp",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "1234567", 0, 0)}),
    );
    assert_eq!(
        reply["result"]["signatures"][0]["label"], "group_digits(n: int, sep: string) -> string",
        "{reply}"
    );
    let uri = "file:///tmp/sarfar-lsp-demo/formatting-name.sfr";
    let text = "main {\n    echo(pad_)\n}\n";
    open(&mut client, uri, text);
    let _ = client.diagnostics_for(uri);
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "pad_)", 0, 4)}),
    );
    let items = reply["result"].as_array().expect("a list of items");
    // Function = 3.
    assert!(
        items
            .iter()
            .any(|item| item["label"] == "pad_center" && item["kind"] == 3),
        "{reply}"
    );
    // A literal base out of range is published as SFR-E0087.
    let bad = "file:///tmp/sarfar-lsp-demo/bad-base.sfr";
    open(&mut client, bad, "main {\n    echo(to_base(5, 1))\n}\n");
    let diags = client.diagnostics_for(bad);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0]["code"], "SFR-E0087");
    client.finish();
}

#[test]
fn dependency_imports_resolve_for_definition_hover_and_completion() {
    // v0.59: in a package, `import "geo:shapes.sfr"` reads the dependency
    // `geo` that sarfar.toml declares, beside the package. Resolved, so the
    // URIs of the dependency's files, outside the package, are exact.
    let dir = sarfarc::paths::canonicalize(&temp_dir("package")).unwrap();
    let geo = dir.join("geo");
    let app = dir.join("app");
    std::fs::create_dir_all(&geo).unwrap();
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(
        geo.join("sarfar.toml"),
        "[package]\nname = \"geo\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    let shapes_text = "pub struct Disk {\n    r: int\n}\n\npub area(d: &Disk) -> int {\n    return 3 * d.r * d.r\n}\n\nhelper() -> int {\n    return 1\n}\n";
    std::fs::write(geo.join("shapes.sfr"), shapes_text).unwrap();
    std::fs::write(
        app.join("sarfar.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\ngeo = { path = \"../geo\" }\n",
    )
    .unwrap();
    let main = app.join("main.sfr");
    let text = "import \"geo:shapes.sfr\" as shapes\n\nmain {\n    d := shapes.Disk(r: 2)\n    total := shapes.area(&d)\n    echo(total)\n}\n";
    std::fs::write(&main, text).unwrap();
    let uri = file_uri(&main);
    let shapes_uri = file_uri(&geo.join("shapes.sfr"));
    let mut client = initialized();
    open(&mut client, &uri, text);
    assert_eq!(client.diagnostics_for(&uri), Vec::<Value>::new());
    // Definition: into the dependency's file.
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "area(&d)", 0, 1)}),
    );
    assert_eq!(reply["result"]["uri"], shapes_uri, "{reply}");
    assert_eq!(
        reply["result"]["range"]["start"],
        lsp_pos(shapes_text, "area(d", 0, 0)
    );
    // Hover: types from the dependency, named through the alias.
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "echo(total)", 0, 6)}),
    );
    let hover = reply["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default();
    assert_eq!(hover, "```sarfar\nint\n```", "{reply}");
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "(&d)", 0, 2)}),
    );
    let hover = reply["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default();
    assert!(hover.contains("shapes.Disk"), "{reply}");
    // Completion after `shapes.`: the `pub` items of the dependency.
    let typing = text.replace("    d := ", "    x := shapes.\n    d := ");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": typing}]}),
    );
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(&typing, "x := shapes.", 0, 12)}),
    );
    let mut got: Vec<&str> = reply["result"]
        .as_array()
        .expect("a list of items")
        .iter()
        .map(|item| item["label"].as_str().unwrap())
        .collect();
    got.sort_unstable();
    assert_eq!(got, ["Disk", "area"], "{reply}");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 3}, "contentChanges": [{"text": text}]}),
    );
    // References and rename reach the dependency's file.
    let reply = client.request(
        "textDocument/references",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "area(&d)", 0, 0),
            "context": {"includeDeclaration": true}
        }),
    );
    let mut files: Vec<&str> = reply["result"]
        .as_array()
        .expect("locations")
        .iter()
        .map(|l| l["uri"].as_str().unwrap())
        .collect();
    files.sort_unstable();
    let mut expected = [shapes_uri.as_str(), uri.as_str()];
    expected.sort_unstable();
    assert_eq!(files, expected, "{reply}");
    let reply = client.request(
        "textDocument/rename",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "area(&d)", 0, 0),
            "newName": "surface"
        }),
    );
    let changes = &reply["result"]["changes"];
    assert_eq!(changes[&uri].as_array().unwrap().len(), 1, "{reply}");
    assert_eq!(changes[&shapes_uri].as_array().unwrap().len(), 1, "{reply}");
    // An unknown dependency is published as SFR-E0084 at its import.
    let broken = text.replace("geo:", "geom:");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 4}, "contentChanges": [{"text": broken}]}),
    );
    let diags = client.diagnostics_for(&uri);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0]["code"], "SFR-E0084");
    assert_eq!(
        diags[0]["range"]["start"],
        json!({"line": 0, "character": 0})
    );
    client.finish();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn import_lists_hover_complete_navigate_and_rename_through_the_server() {
    // v0.60: `import "geo/shapes.sfr" (area, Disk)`.
    let dir = temp_dir("import-list");
    std::fs::create_dir_all(dir.join("geo")).unwrap();
    let shapes_text = "pub struct Disk {\n    r: int\n}\n\npub area(d: &Disk) -> int {\n    return 3 * d.r * d.r\n}\n\nhelper() -> int {\n    return 1\n}\n";
    std::fs::write(dir.join("geo").join("shapes.sfr"), shapes_text).unwrap();
    let main = dir.join("main.sfr");
    let clash =
        "import \"geo/shapes.sfr\" (area)\n\narea() -> int {\n    return 1\n}\n\nmain {\n}\n";
    std::fs::write(&main, clash).unwrap();
    let uri = file_uri(&main);
    let shapes_uri = file_uri(&dir.join("geo").join("shapes.sfr"));
    let mut client = initialized();
    // A name that clashes: SFR-E0085, published at the name in the list.
    open(&mut client, &uri, clash);
    let diags = client.diagnostics_for(&uri);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0]["code"], "SFR-E0085");
    assert_eq!(diags[0]["range"]["start"], lsp_pos(clash, "area)", 0, 0));

    let text = "import \"geo/shapes.sfr\" (area, Disk)\n\nmain {\n    d := Disk(r: 2)\n    echo(\"😀 {area(&d)}\")\n}\n";
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": text}]}),
    );
    assert_eq!(client.diagnostics_for(&uri), Vec::<Value>::new());
    // Hover on a name in the list: the head of the item.
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "area,", 0, 1)}),
    );
    assert_eq!(
        reply["result"]["contents"]["value"], "```sarfar\npub area(d: &Disk) -> int\n```",
        "{reply}"
    );
    // Definition from a use, in UTF-16 columns after the emoji.
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "area(&d)", 0, 1)}),
    );
    assert_eq!(reply["result"]["uri"], shapes_uri, "{reply}");
    assert_eq!(
        reply["result"]["range"]["start"],
        lsp_pos(shapes_text, "area(d", 0, 0)
    );
    // Completion inside the list: the file's `pub` items.
    let typing = text.replace("(area, Disk)", "(area, ");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 3}, "contentChanges": [{"text": typing}]}),
    );
    let _ = client.diagnostics_for(&uri);
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(&typing, "(area, ", 0, 7)}),
    );
    let mut got: Vec<(&str, i64)> = reply["result"]
        .as_array()
        .expect("a list of items")
        .iter()
        .map(|item| {
            (
                item["label"].as_str().unwrap(),
                item["kind"].as_i64().unwrap(),
            )
        })
        .collect();
    got.sort_unstable();
    assert_eq!(got, [("Disk", 22), ("area", 3)], "{reply}");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 4}, "contentChanges": [{"text": text}]}),
    );
    let _ = client.diagnostics_for(&uri);
    // Renaming the item edits the list, the use, and the library.
    let reply = client.request(
        "textDocument/rename",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "area(&d)", 0, 0),
            "newName": "surface"
        }),
    );
    let changes = &reply["result"]["changes"];
    let starts: Vec<&Value> = changes[&uri]
        .as_array()
        .expect("edits here")
        .iter()
        .map(|edit| &edit["range"]["start"])
        .collect();
    assert_eq!(
        starts,
        [
            &lsp_pos(text, "area,", 0, 0),
            &lsp_pos(text, "area(&d)", 0, 0)
        ],
        "{reply}"
    );
    assert_eq!(changes[&shapes_uri].as_array().unwrap().len(), 1, "{reply}");
    client.finish();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_v0_64_gap_fixes_reach_the_server() {
    let dir = temp_dir("gaps64");
    let inner =
        "pub struct Point {\n    x: int\n}\n\npub count(n: int) -> int {\n    return n\n}\n";
    write_file(&dir, "inner.sfr", inner);
    // A listed type is named as the file names it, in diagnostics and
    // hover.
    let text = "import \"inner.sfr\" (Point as P)\n\nmain {\n    p: P := 1\n    q := P(x: 2)\n    echo(q.x)\n}\n";
    let main = write_file(&dir, "main.sfr", text);
    let uri = file_uri(&main);
    let mut client = initialized();
    open(&mut client, &uri, text);
    let diags = client.diagnostics_for(&uri);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(
        diags[0]["message"],
        "type mismatch: expected `P`, found `int`\nfix: Change the value so it has type `P`.",
        "{diags:?}"
    );
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "q.x", 0, 0)}),
    );
    assert_eq!(
        reply["result"]["contents"]["value"], "```sarfar\nP\n```",
        "{reply}"
    );
    // A listed name that is a built-in: SFR-E0085 alone.
    let clash = "import \"inner.sfr\" (count as len)\n\nmain {\n    echo(len(3))\n}\n";
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": clash}]}),
    );
    let diags = client.diagnostics_for(&uri);
    let codes: Vec<&str> = diags.iter().map(|d| d["code"].as_str().unwrap()).collect();
    assert_eq!(codes, ["SFR-E0085"], "{diags:?}");
    // A file with an open range as a value still has an outline and
    // workspace symbols.
    let range_text =
        "pub add(a: int) -> int {\n    return a\n}\n\nmain {\n    r := 1..\n    echo(r)\n}\n";
    let range = write_file(&dir, "range.sfr", range_text);
    let range_uri = file_uri(&range);
    open(&mut client, &range_uri, range_text);
    let diags = client.diagnostics_for(&range_uri);
    assert_eq!(diags[0]["code"], "SFR-E0082", "{diags:?}");
    let reply = client.request(
        "textDocument/documentSymbol",
        json!({"textDocument": {"uri": range_uri}}),
    );
    let names: Vec<&str> = reply["result"]
        .as_array()
        .unwrap_or_else(|| panic!("an outline: {reply}"))
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["add", "main"], "{reply}");
    let found = workspace(&mut client, "add");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].2, range_uri);
    client.finish();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn bound_methods_and_variant_values_hover_navigate_and_report() {
    // v0.65: `p.norm` is a value whose type hover shows, definition goes to
    // the method, and a receiver that is not a local is SFR-E0091.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/bound.sfr";
    let text = "struct Point {\n    x: int\n}\n\nimpl Point {\n    norm(self: &Point) -> int {\n        return self.x\n    }\n}\n\nenum Shape {\n    Circle(r: int)\n}\n\nmain {\n    p := Point(x: 3)\n    f := p.norm\n    make := Shape.Circle\n    g := Point(x: 1).norm\n    echo(f())\n}\n";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0]["code"], "SFR-E0091", "{diags:?}");
    let hover = |client: &mut Client, needle: &str, offset: usize| {
        let reply = client.request(
            "textDocument/hover",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, offset)}),
        );
        reply["result"]["contents"]["value"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    let shown = hover(&mut client, "p.norm", 3);
    assert!(shown.contains("fn() -> int"), "{shown}");
    let shown = hover(&mut client, "Shape.Circle", 7);
    assert!(shown.contains("fn(int) -> Shape"), "{shown}");
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "p.norm", 0, 3)}),
    );
    assert_eq!(
        reply["result"]["range"]["start"],
        lsp_pos(text, "norm(self", 0, 0),
        "{reply}"
    );
    client.finish();
}

#[test]
fn env_declarations_and_calls_hover_complete_and_report_like_check() {
    // v0.67: `@allow(env...)` and the `env` built-in in the editor.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/env.sfr";
    let text = "@allow(env: \"SARFAR_V067_A\")\n\nmain {\n    home := env(\"SARFAR_V067_A\")\n    echo(home)\n    echo(env(\"SARFAR_V067_B\"))\n}\n";
    open(&mut client, uri, text);
    // Both calls are declared by the same kind; the second name is not
    // checked statically (names are compared when the program runs).
    assert_eq!(client.diagnostics_for(uri), Vec::<Value>::new());
    // Hover on the declaration says what it allows.
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": {"line": 0, "character": 2}}),
    );
    let value = reply["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default();
    assert!(
        value.contains("`@allow(env: \"SARFAR_V067_A\")`"),
        "{reply}"
    );
    assert!(value.contains("--allow-env"), "{reply}");
    // The binding of the call's result hovers as `Option[string]`.
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "home)", 0, 1)}),
    );
    assert!(
        reply["result"]["contents"]["value"]
            .as_str()
            .unwrap_or_default()
            .contains("Option[string]"),
        "{reply}"
    );
    // References and rename of that binding work as for any local.
    let reply = client.request(
        "textDocument/references",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "home)", 0, 1), "context": {"includeDeclaration": true}}),
    );
    assert_eq!(reply["result"].as_array().map(Vec::len), Some(2), "{reply}");
    let reply = client.request(
        "textDocument/rename",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "home)", 0, 1), "newName": "greeting"}),
    );
    assert_eq!(
        reply["result"]["changes"][uri].as_array().map(Vec::len),
        Some(2),
        "{reply}"
    );
    // Completion inside `@allow(` offers `env`.
    let partial = text.replace("@allow(env: \"SARFAR_V067_A\")", "@allow(e");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": partial}]}),
    );
    let _ = client.diagnostics_for(uri);
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": {"line": 0, "character": 8}}),
    );
    let labels: Vec<&str> = reply["result"]
        .as_array()
        .expect("a list of items")
        .iter()
        .map(|item| item["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["env"], "{reply}");
    // Without the declaration's kind, the calls are SFR-E0075.
    let undeclared = text.replace("@allow(env: \"SARFAR_V067_A\")", "@allow(read)");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 3}, "contentChanges": [{"text": undeclared}]}),
    );
    let diags = client.diagnostics_for(uri);
    let codes: Vec<&str> = diags.iter().map(|d| d["code"].as_str().unwrap()).collect();
    assert_eq!(codes, ["SFR-E0075", "SFR-E0075", "SFR-E0075"], "{diags:?}");
    client.finish();
}

#[test]
fn currency_types_hover_complete_help_and_report_like_check() {
    // v0.75: `money[EUR]` in the editor.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/currency.sfr";
    let text = "fee(net: money[EUR], rate: decimal) -> money[EUR] {\n    return mul(net, rate, Rounding.HalfUp)\n}\n\nmain {\n    net := money(100d, \"EUR\")\n    part := fee(net, 0.02d)\n    echo(part)\n}\n";
    open(&mut client, uri, text);
    assert_eq!(client.diagnostics_for(uri), Vec::<Value>::new());
    let mut hover = |needle: &str, offset: usize| {
        let reply = client.request(
            "textDocument/hover",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, offset)}),
        );
        reply["result"]["contents"]["value"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    assert!(hover("part)", 1).contains("money[EUR]"));
    assert!(hover("net, 0.02d", 1).contains("money[EUR]"));
    assert!(hover("fee(net, 0.02d", 1).contains("money[EUR]"));
    // Signature help shows the declaration, and completion inside
    // `money[` offers the codes of the currency table and nothing else.
    let help = client.request(
        "textDocument/signatureHelp",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "fee(net, 0.02d", 0, 4)}),
    );
    assert_eq!(
        help["result"]["signatures"][0]["label"],
        "fee(net: money[EUR], rate: decimal) -> money[EUR]"
    );
    let typing = text.replace("fee(net: money[EUR], rate", "fee(net: money[E");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": typing}]}),
    );
    let _ = client.diagnostics_for(uri);
    let reply = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": {"line": 0, "character": 16}}),
    );
    let labels: Vec<&str> = reply["result"]
        .as_array()
        .expect("a list of items")
        .iter()
        .map(|item| item["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, ["EGP", "EUR"]);
    // A dollar amount passed to it is published as `check` reports it.
    let mixed = text.replace("money(100d, \"EUR\")", "money(100d, \"USD\")");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 3}, "contentChanges": [{"text": mixed}]}),
    );
    let diags = client.diagnostics_for(uri);
    let codes: Vec<&str> = diags.iter().map(|d| d["code"].as_str().unwrap()).collect();
    assert_eq!(codes, ["SFR-E0107"], "{diags:?}");
    assert_eq!(
        diags[0]["message"]
            .as_str()
            .unwrap()
            .lines()
            .next()
            .unwrap(),
        "wrong currency: parameter `net` of `fee` is `money[EUR]`, found `money[USD]`"
    );
    client.finish();
}

#[test]
fn money_rounding_hovers_completes_helps_and_reports_like_check() {
    // v0.70: `mul`, `split` with a `Leftover`, and the prelude's enums in
    // the editor.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/rounding.sfr";
    let text = "main {\n    net := money(100d, \"EUR\")\n    vat := mul(net, 0.19d, Rounding.HalfUp)\n    parts := split(net, 3, Leftover.First)\n    echo(vat)\n    echo(parts)\n}\n";
    open(&mut client, uri, text);
    assert_eq!(client.diagnostics_for(uri), Vec::<Value>::new());
    let mut hover = |needle: &str, offset: usize| {
        let reply = client.request(
            "textDocument/hover",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, offset)}),
        );
        reply["result"]["contents"]["value"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    assert!(hover("mul(", 1).contains("money"));
    assert!(hover("vat)", 1).contains("money"));
    // v0.75: the parts keep the currency of the amount that was split.
    assert!(hover("parts)", 1).contains("[money[EUR]]"));
    assert!(hover("vat)", 1).contains("money[EUR]"));
    assert!(hover("HalfUp", 1).contains("Rounding"));
    assert!(hover("First)", 1).contains("Leftover"));
    // After `Rounding.` and `Leftover.`, the variants; by name, the new
    // built-ins and the enums.
    let mut complete = |line: &str| {
        let partial = text.replace("    vat := mul(net, 0.19d, Rounding.HalfUp)", line);
        assert!(partial != text);
        client.notify(
            "textDocument/didChange",
            json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": partial}]}),
        );
        let _ = client.diagnostics_for(uri);
        let position = json!({"line": 2, "character": line.encode_utf16().count()});
        let reply = client.request(
            "textDocument/completion",
            json!({"textDocument": {"uri": uri}, "position": position}),
        );
        let labels: Vec<String> = reply["result"]
            .as_array()
            .expect("a list of items")
            .iter()
            .map(|item| item["label"].as_str().unwrap().to_string())
            .collect();
        let help = client.request(
            "textDocument/signatureHelp",
            json!({"textDocument": {"uri": uri}, "position": position}),
        );
        (labels, help["result"].clone())
    };
    let (labels, help) = complete("    vat := mul(net, 0.19d, Rounding.");
    assert_eq!(
        labels,
        ["HalfUp", "HalfEven", "HalfDown", "Up", "Down", "Floor", "Ceiling"]
    );
    assert_eq!(
        help["signatures"][0]["label"],
        "mul(m: money, by: decimal, r: Rounding) -> money"
    );
    assert_eq!(help["activeParameter"], 2);
    let (labels, help) = complete("    vat := split(net, 3, Leftover.");
    assert_eq!(labels, ["Spread", "First", "Last"]);
    assert_eq!(
        help["signatures"][help["activeSignature"].as_u64().unwrap() as usize]["label"],
        "split(m: money, parts: int, leftover: Leftover) -> [money]"
    );
    let (labels, _) = complete("    vat := ");
    for name in [
        "mul",
        "div",
        "prorate",
        "ratio",
        "sign",
        "convert_div",
        "Rounding",
        "Leftover",
    ] {
        assert!(labels.iter().any(|l| l == name), "{name}: {labels:?}");
    }
    // `round_to(d, places, ` is the form that ends in a `Rounding`.
    let (_, help) = complete("    vat := round_to(1.5d, 0, ");
    assert_eq!(
        help["signatures"][help["activeSignature"].as_u64().unwrap() as usize]["label"],
        "round_to(d: decimal, places: int, r: Rounding) -> decimal"
    );
    assert_eq!(help["signatures"].as_array().map(Vec::len), Some(3));
    // The old forms are published as `check` reports them.
    let old = text
        .replace("mul(net, 0.19d, Rounding.HalfUp)", "net * 0.19d")
        .replace("split(net, 3, Leftover.First)", "split(net, 3)");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 3}, "contentChanges": [{"text": old}]}),
    );
    let diags = client.diagnostics_for(uri);
    let codes: Vec<&str> = diags.iter().map(|d| d["code"].as_str().unwrap()).collect();
    assert_eq!(codes, ["SFR-E0097", "SFR-E0098"], "{diags:?}");
    assert!(
        diags[0]["message"]
            .as_str()
            .unwrap()
            .contains("mul(net, 0.19d, Rounding.HalfUp)"),
        "{diags:?}"
    );
    client.finish();
}

#[test]
fn decimal_division_hovers_helps_and_reports_like_check() {
    // v0.71: `div` of two decimals in the editor, and a decimal `/` that
    // would have to round published as `sarfar check` reports it.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/division.sfr";
    let text = "main {\n    rate := 4d\n    monthly := div(rate, 1200d, 6, Rounding.HalfUp)\n    pct := rate / 100d\n    echo(monthly)\n    echo(pct)\n}\n";
    open(&mut client, uri, text);
    assert_eq!(client.diagnostics_for(uri), Vec::<Value>::new());
    let reply = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "monthly)", 0, 1)}),
    );
    assert!(reply["result"]["contents"]["value"]
        .as_str()
        .unwrap_or_default()
        .contains("decimal"));
    let help = client.request(
        "textDocument/signatureHelp",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "6, Rounding", 0, 3)}),
    );
    let result = &help["result"];
    assert_eq!(
        result["signatures"][result["activeSignature"].as_u64().unwrap() as usize]["label"],
        "div(a: decimal, b: decimal, places: int, r: Rounding) -> decimal"
    );
    assert_eq!(result["activeParameter"], 3);
    // The old form is published with the `prorate` and `div` calls in its fix.
    let old = text.replace("div(rate, 1200d, 6, Rounding.HalfUp)", "rate / 1200d");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": old}]}),
    );
    let diags = client.diagnostics_for(uri);
    let codes: Vec<&str> = diags.iter().map(|d| d["code"].as_str().unwrap()).collect();
    assert_eq!(codes, ["SFR-E0099"], "{diags:?}");
    let message = diags[0]["message"].as_str().unwrap();
    assert!(
        message.contains("div(rate, 1200d, 18, Rounding.HalfUp)")
            && message.contains("prorate(<amount of money>, rate, 1200d, Rounding.HalfUp)"),
        "{message}"
    );
    client.finish();
}

#[test]
fn a_name_alone_in_a_variant_pattern_is_a_local_in_the_editor() {
    // v0.81: `Circle(r)` for `Circle(radius: r)`.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/lone.sfr";
    let text = "enum Shape {\n    Circle(radius: int),\n    Empty\n}\n\nmain {\n    match Shape.Circle(radius: 2) {\n        Circle(r) { echo(r + 1) }\n        Empty { }\n    }\n}\n";
    open(&mut client, uri, text);
    assert_eq!(client.diagnostics_for(uri), Vec::<Value>::new());
    for (needle, offset) in [("Circle(r)", 7), ("echo(r", 5)] {
        let position = lsp_pos(text, needle, 0, offset);
        let reply = client.request(
            "textDocument/hover",
            json!({"textDocument": {"uri": uri}, "position": position}),
        );
        let shown = reply["result"]["contents"]["value"].as_str().unwrap_or("");
        assert!(shown.contains("int"), "{reply}");
        let reply = client.request(
            "textDocument/definition",
            json!({"textDocument": {"uri": uri}, "position": position}),
        );
        assert_eq!(
            reply["result"]["range"]["start"],
            lsp_pos(text, "Circle(r)", 0, 7),
            "{reply}"
        );
    }
    // A name that would match everything is reported as `sarfar check` does.
    let wrong = text.replace("Circle(r)", "Circle(Big)");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": wrong}]}),
    );
    let diagnostics = client.diagnostics_for(uri);
    assert_eq!(diagnostics[0]["code"], "SFR-E0043");
    client.finish();
}

#[test]
fn the_shapes_of_v0_72_hover_complete_help_and_report_like_check() {
    // v0.72: a function without a result, built-ins as methods, lent
    // places, and a loop over a borrow, in the editor.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/friction.sfr";
    let text = "post(xs: &mut [int], n: int) {\n    xs.push(n)\n}\n\ntotal(xs: &[int]) -> int {\n    mut sum := 0\n    for x in xs {\n        sum = sum + x\n    }\n    return sum\n}\n\nmain {\n    mut nums := [1]\n    post(&mut nums, 2)\n    size := nums.len()\n    echo(total(nums) + size)\n}\n";
    open(&mut client, uri, text);
    assert_eq!(client.diagnostics_for(uri), Vec::<Value>::new());
    let mut hover = |needle: &str, offset: usize| {
        let reply = client.request(
            "textDocument/hover",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, offset)}),
        );
        reply["result"]["contents"]["value"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    // The call of a function without a result, a built-in called as a
    // method, the variable of a loop over a borrow, and a lent place.
    assert!(hover("post(&mut nums", 1).contains("nothing"));
    assert!(hover("nums.len()", 6).contains("int"));
    assert!(hover("x in xs", 0).contains("&int"));
    assert!(hover("total(nums)", 7).contains("[int]"));
    // The outline shows the declaration without `->`.
    let reply = client.request(
        "textDocument/documentSymbol",
        json!({"textDocument": {"uri": uri}}),
    );
    let details: Vec<&str> = reply["result"]
        .as_array()
        .expect("symbols")
        .iter()
        .filter_map(|s| s["detail"].as_str())
        .collect();
    assert_eq!(
        details,
        [
            "post(xs: &mut [int], n: int)",
            "total(xs: &[int]) -> int",
            "main"
        ]
    );
    // After `nums.`, the built-ins that take an array first; inside
    // `nums.push(`, the built-in's parameters, the first of which is the
    // value before the dot.
    let mut complete = |line: &str| {
        let partial = text.replace("    size := nums.len()", line);
        assert!(partial != text);
        client.notify(
            "textDocument/didChange",
            json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": partial}]}),
        );
        let _ = client.diagnostics_for(uri);
        let position = json!({"line": 15, "character": line.encode_utf16().count()});
        let reply = client.request(
            "textDocument/completion",
            json!({"textDocument": {"uri": uri}, "position": position}),
        );
        let labels: Vec<String> = reply["result"]
            .as_array()
            .expect("a list of items")
            .iter()
            .map(|item| item["label"].as_str().unwrap().to_string())
            .collect();
        let help = client.request(
            "textDocument/signatureHelp",
            json!({"textDocument": {"uri": uri}, "position": position}),
        );
        (labels, help["result"].clone())
    };
    // Since v0.74 also `sum`, of an `[int]`, a `[decimal]`, or a `[money]`.
    let (labels, _) = complete("    size := nums.");
    assert_eq!(
        labels,
        [
            "len",
            "push",
            "pop",
            "contains",
            "slice",
            "to_string",
            "sort",
            "reverse",
            "sum",
            // Since v0.77 a value of any type that is data is written
            // with `value.to_json()`.
            "to_json",
            "to_json_numbers"
        ]
    );
    let (_, help) = complete("    nums.push(");
    assert_eq!(
        help["signatures"][0]["label"],
        "push(xs: &mut [int], value: int) -> int"
    );
    assert_eq!(help["activeParameter"], 1);
    let (_, help) = complete("    post(&mut nums, ");
    assert_eq!(
        help["signatures"][0]["label"],
        "post(xs: &mut [int], n: int)"
    );
    assert_eq!(help["activeParameter"], 1);
    // A built-in called as a method cannot be renamed, like any built-in.
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 3}, "contentChanges": [{"text": text}]}),
    );
    let _ = client.diagnostics_for(uri);
    let reply = client.request(
        "textDocument/prepareRename",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "push(n)", 0, 1)}),
    );
    assert_eq!(reply["result"], Value::Null, "{reply}");
    let reply = client.request(
        "textDocument/rename",
        json!({
            "textDocument": {"uri": uri},
            "position": lsp_pos(text, "push(n)", 0, 1),
            "newName": "append"
        }),
    );
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("built-in"),
        "{reply}"
    );
    // Using the value of `post` is published as `check` reports it.
    let wrong = text.replace("    post(&mut nums, 2)", "    echo(post(&mut nums, 2))");
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 4}, "contentChanges": [{"text": wrong}]}),
    );
    let diags = client.diagnostics_for(uri);
    let codes: Vec<&str> = diags.iter().map(|d| d["code"].as_str().unwrap()).collect();
    assert_eq!(codes, ["SFR-E0101"], "{diags:?}");
    assert!(
        diags[0]["message"]
            .as_str()
            .unwrap()
            .contains("post(xs: &mut [int], n: int) -> int"),
        "{diags:?}"
    );
    client.finish();
}

#[test]
fn dates_hover_complete_help_and_report_like_check() {
    // v0.73: the `date` type, its built-ins, and the prelude's `MonthEnd`
    // and `DayCount` in the editor.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/dates.sfr";
    let text = "main {\n    due := date(2026, 1, 31)\n    next := add_months(due, 1, MonthEnd.Clamp)\n    days := day_count(due, next, DayCount.Thirty360US)\n    echo(next)\n    echo(days)\n}\n";
    open(&mut client, uri, text);
    assert_eq!(client.diagnostics_for(uri), Vec::<Value>::new());
    let mut hover = |needle: &str, offset: usize| {
        let reply = client.request(
            "textDocument/hover",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, offset)}),
        );
        reply["result"]["contents"]["value"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    assert!(hover("due, next", 1).contains("date"));
    let shown = hover("date(2026", 1);
    assert!(shown.contains("date"), "{shown}");
    assert!(hover("next)", 1).contains("date"));
    assert!(hover("days)", 1).contains("int"));
    assert!(hover("Clamp", 1).contains("MonthEnd"));
    assert!(hover("Thirty360US", 1).contains("DayCount"));
    let mut complete = |line: &str| {
        let partial = text.replace("    next := add_months(due, 1, MonthEnd.Clamp)", line);
        assert!(partial != text);
        client.notify(
            "textDocument/didChange",
            json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": partial}]}),
        );
        let _ = client.diagnostics_for(uri);
        let position = json!({"line": 2, "character": line.encode_utf16().count()});
        let reply = client.request(
            "textDocument/completion",
            json!({"textDocument": {"uri": uri}, "position": position}),
        );
        let labels: Vec<String> = reply["result"]
            .as_array()
            .expect("a list of items")
            .iter()
            .map(|item| item["label"].as_str().unwrap().to_string())
            .collect();
        let help = client.request(
            "textDocument/signatureHelp",
            json!({"textDocument": {"uri": uri}, "position": position}),
        );
        (labels, help["result"].clone())
    };
    let (labels, help) = complete("    next := add_months(due, 1, MonthEnd.");
    assert_eq!(labels, ["Clamp", "Reject"]);
    assert_eq!(
        help["signatures"][0]["label"],
        "add_months(d: date, months: int, rule: MonthEnd) -> date"
    );
    assert_eq!(help["activeParameter"], 2);
    let (labels, help) = complete("    next := day_count(due, due, DayCount.");
    assert_eq!(
        labels,
        [
            "Actual",
            "Thirty360European",
            "Thirty360BondBasis",
            "Thirty360US"
        ]
    );
    assert_eq!(
        help["signatures"][0]["label"],
        "day_count(start: date, end: date, convention: DayCount) -> int"
    );
    let (_, help) = complete("    next := date(2026, ");
    assert_eq!(
        help["signatures"][0]["label"],
        "date(year: int, month: int, day: int) -> date"
    );
    assert_eq!(help["activeParameter"], 1);
    let (labels, _) = complete("    next := ");
    for name in [
        "date",
        "parse_date",
        "days_between",
        "add_days",
        "add_months",
        "add_years",
        "months_between",
        "day_count",
        "weekday",
        "end_of_month",
        "MonthEnd",
        "DayCount",
    ] {
        assert!(labels.iter().any(|l| l == name), "{name}: {labels:?}");
    }
    // Date arithmetic with an operator, and a rule left out, are published
    // as `check` reports them.
    let old = text
        .replace("add_months(due, 1, MonthEnd.Clamp)", "due + 31")
        .replace(
            "day_count(due, next, DayCount.Thirty360US)",
            "day_count(due, next)",
        );
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 3}, "contentChanges": [{"text": old}]}),
    );
    let diags = client.diagnostics_for(uri);
    let codes: Vec<&str> = diags.iter().map(|d| d["code"].as_str().unwrap()).collect();
    assert_eq!(codes, ["SFR-E0104", "SFR-E0098"], "{diags:?}");
    assert!(
        diags[0]["message"]
            .as_str()
            .unwrap()
            .contains("add_days(due, 31)"),
        "{diags:?}"
    );
    client.finish();
}

#[test]
fn contracts_hover_complete_rename_and_report_like_check() {
    // v0.74: `requires`, `ensures`, and `invariant` in the editor.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/contracts.sfr";
    let text = "struct Line {\n    debit: int,\n    credit: int\n    invariant debit >= 0 && credit >= 0\n}\n\nplan(total: int, parts: int) -> [int]\n    requires parts > 0\n    ensures len(result) == parts\n{\n    mut out: [int] := []\n    for i in 0..parts {\n        push(&mut out, total / parts)\n    }\n    return out\n}\n\nmain {\n    echo(plan(9, 3))\n    echo(Line(debit: 1, credit: 0))\n}\n";
    open(&mut client, uri, text);
    assert_eq!(client.diagnostics_for(uri), Vec::<Value>::new());
    let mut hover = |needle: &str, nth: usize, offset: usize| {
        let reply = client.request(
            "textDocument/hover",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, nth, offset)}),
        );
        reply["result"]["contents"]["value"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    // A call shows the function's clauses; so does its declaration.
    let clauses = "```sarfar\nplan(total: int, parts: int) -> [int]\n    requires parts > 0\n    ensures len(result) == parts\n```";
    assert_eq!(
        hover("plan(9", 0, 1),
        format!("```sarfar\n[int]\n```\n{clauses}")
    );
    assert_eq!(hover("plan(total", 0, 1), clauses);
    assert_eq!(
        hover("Line(debit", 0, 1),
        "```sarfar\nLine\n```\n```sarfar\nstruct Line\n    invariant debit >= 0 && credit >= 0\n```"
    );
    // Inside a clause, names have their types: `result` is what returns.
    assert_eq!(hover("result", 0, 1), "```sarfar\n[int]\n```");
    assert_eq!(hover("parts > 0", 0, 1), "```sarfar\nint\n```");
    // `result` goes to its `ensures`; a parameter renames in its clauses.
    let reply = client.request(
        "textDocument/definition",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "result", 0, 1)}),
    );
    assert_eq!(
        reply["result"]["range"]["start"],
        json!({"line": 8, "character": 4})
    );
    let reply = client.request(
        "textDocument/rename",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "parts > 0", 0, 1), "newName": "count"}),
    );
    let edits = reply["result"]["changes"][uri].as_array().expect("edits");
    let lines: Vec<u64> = edits
        .iter()
        .map(|e| e["range"]["start"]["line"].as_u64().unwrap())
        .collect();
    assert_eq!(lines, [6, 7, 8, 11, 12]);
    let refused = client.request(
        "textDocument/prepareRename",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "result", 0, 1)}),
    );
    assert_eq!(refused["result"], Value::Null);
    let refused = client.request(
        "textDocument/rename",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, "result", 0, 1), "newName": "out"}),
    );
    assert!(
        refused["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("it cannot be renamed")),
        "{refused}"
    );
    // Where a clause may start, its words.
    let mut complete = |from: &str, to: &str, line: u64, character: u64| {
        let partial = text.replace(from, to);
        assert!(partial != text);
        client.notify(
            "textDocument/didChange",
            json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": partial}]}),
        );
        let _ = client.diagnostics_for(uri);
        let reply = client.request(
            "textDocument/completion",
            json!({"textDocument": {"uri": uri}, "position": {"line": line, "character": character}}),
        );
        reply["result"]
            .as_array()
            .expect("a list of items")
            .iter()
            .map(|item| item["label"].as_str().unwrap().to_string())
            .collect::<Vec<String>>()
    };
    assert_eq!(
        complete("    ensures len(result) == parts\n", "    \n", 8, 4),
        ["requires", "ensures"]
    );
    assert_eq!(
        complete(
            "    invariant debit >= 0 && credit >= 0\n",
            "    inv\n",
            3,
            7
        ),
        ["invariant"]
    );
    let names = complete(
        "    ensures len(result) == parts\n",
        "    ensures \n",
        8,
        12,
    );
    assert_eq!(&names[..3], ["result", "parts", "total"]);
    // A clause that changes something is published as `check` reports it.
    let lent = text.replace(
        "plan(total: int, parts: int) -> [int]\n    requires parts > 0",
        "plan(total: int, parts: int, log: &mut [int]) -> [int]\n    requires push(&mut log, 1) > 0",
    );
    let lent = lent.replace(
        "echo(plan(9, 3))",
        "mut log: [int] := []\n    echo(plan(9, 3, &mut log))",
    );
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 3}, "contentChanges": [{"text": lent}]}),
    );
    let diags = client.diagnostics_for(uri);
    let codes: Vec<&str> = diags.iter().map(|d| d["code"].as_str().unwrap()).collect();
    assert_eq!(codes, ["SFR-E0106"], "{diags:?}");
    assert_eq!(
        diags[0]["message"]
            .as_str()
            .unwrap()
            .lines()
            .next()
            .unwrap(),
        "a contract only reads: `requires` cannot lend `log` as `&mut`"
    );
    assert_eq!(
        diags[0]["range"]["start"],
        json!({"line": 7, "character": 23})
    );
    client.finish();
}

// ------------------------------------------------ v0.76: secret values

#[test]
fn the_editor_shows_types_and_marks_never_a_secrets_content() {
    // A secret written in the source, to see that no answer copies it
    // anywhere the cursor is not on the literal itself.
    const LITERAL: &str = "LSP-CANARY-0b1e9d";
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/secrets.sfr";
    let text = format!(
        "@allow(reveal)\n\nstruct Payment {{\n    customer: string,\n    account: secret[string]\n}}\n\nmain {{\n    s := secret(\"{LITERAL}\")\n    p := Payment(customer: \"ACME\", account: s)\n    echo(mask(p.account, 4))\n    echo(len(reveal(s)))\n}}\n"
    );
    open(&mut client, uri, &text);
    assert!(client.diagnostics_for(uri).is_empty());
    let mut seen = String::new();
    let hover = |client: &mut Client, needle: &str, nth: usize, offset: usize| -> Value {
        client.request(
            "textDocument/hover",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(&text, needle, nth, offset)}),
        )
    };
    let on_s = hover(&mut client, "account: s)", 0, 9);
    assert!(on_s.to_string().contains("secret[string]"), "{on_s}");
    seen.push_str(&on_s.to_string());
    let on_field = hover(&mut client, "p.account", 0, 3);
    assert!(
        on_field.to_string().contains("secret[string]"),
        "{on_field}"
    );
    seen.push_str(&on_field.to_string());
    let on_p = hover(&mut client, "p := ", 0, 0);
    seen.push_str(&on_p.to_string());
    let on_reveal = hover(&mut client, "reveal(s)", 0, 9);
    seen.push_str(&on_reveal.to_string());
    let on_allow = hover(&mut client, "@allow(reveal)", 0, 8);
    assert!(
        on_allow.to_string().contains("may call `reveal`"),
        "{on_allow}"
    );
    seen.push_str(&on_allow.to_string());
    let completion = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(&text, "p.account", 0, 2)}),
    );
    assert!(
        completion.to_string().contains("\"account\""),
        "{completion}"
    );
    seen.push_str(&completion.to_string());
    let help = client.request(
        "textDocument/signatureHelp",
        json!({"textDocument": {"uri": uri}, "position": lsp_pos(&text, "mask(p", 0, 5)}),
    );
    assert!(
        help.to_string()
            .contains("mask(s: secret[string], keep: int) -> string"),
        "{help}"
    );
    seen.push_str(&help.to_string());
    assert!(!seen.contains(LITERAL), "{seen}");
    // A secret shown is published as SFR-E0117, quoting the expression.
    let broken = "file:///tmp/sarfar-lsp-demo/secret-shown.sfr";
    open(
        &mut client,
        broken,
        &format!("main {{\n    s := secret(\"{LITERAL}\")\n    echo(s)\n}}\n"),
    );
    let diags = client.diagnostics_for(broken);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0]["code"], "SFR-E0117");
    assert!(!Value::Array(diags).to_string().contains(LITERAL));
    // The corpus, opened from disk: nothing to report, nothing of the
    // canary, which is in none of its files.
    for program in canary::corpus() {
        let uri = file_uri(&program.path);
        open(&mut client, &uri, &program.source);
        let diags = client.diagnostics_for(&uri);
        assert!(diags.is_empty(), "{}: {diags:?}", program.name);
        let mut seen = Value::Array(diags).to_string();
        for (line, row) in program.source.lines().enumerate() {
            if let Some(column) = row.find("key()") {
                let reply = client.request(
                    "textDocument/hover",
                    json!({"textDocument": {"uri": uri}, "position": {"line": line, "character": column + 1}}),
                );
                seen.push_str(&reply.to_string());
            }
        }
        canary::assert_absent(&seen, &program.name);
    }
    client.finish();
}

#[test]
fn typed_json_of_v0_77_hovers_completes_helps_and_reports_like_check() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/json.sfr";
    let text = "struct Line {\n    account: string,\n    amount: money[EUR]\n}\n\nmain {\n    line := Line.from_json(\"x\")\n    lines: [Line] := from_json(\"[]\")?\n    text := to_json(lines)\n    echo(line)\n    echo(text)\n}\n";
    open(&mut client, uri, text);
    assert_eq!(client.diagnostics_for(uri), Vec::<Value>::new());
    let mut hover = |needle: &str, offset: usize| {
        let reply = client.request(
            "textDocument/hover",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, offset)}),
        );
        reply["result"]["contents"]["value"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    // The locals a decode and an encode give.
    assert!(hover("echo(line)", 5).contains("Result[Line, string]"));
    assert!(hover("echo(text)", 5).contains("string"));
    assert!(hover("lines)", 0).contains("[Line]"));
    // Completion of the names, and of the methods after a dot.
    let mut complete = |line: &str| -> (Vec<String>, Value) {
        let partial = text.replace("    echo(text)\n", &format!("{line}\n"));
        assert!(partial != text);
        client.notify(
            "textDocument/didChange",
            json!({"textDocument": {"uri": uri, "version": 2}, "contentChanges": [{"text": partial}]}),
        );
        let _ = client.diagnostics_for(uri);
        let position = json!({"line": 10, "character": line.encode_utf16().count()});
        let reply = client.request(
            "textDocument/completion",
            json!({"textDocument": {"uri": uri}, "position": position}),
        );
        let labels: Vec<String> = reply["result"]
            .as_array()
            .expect("a list of items")
            .iter()
            .map(|item| item["label"].as_str().unwrap().to_string())
            .collect();
        let help = client.request(
            "textDocument/signatureHelp",
            json!({"textDocument": {"uri": uri}, "position": position}),
        );
        (labels, help["result"].clone())
    };
    let (labels, _) = complete("    x := to_j");
    assert_eq!(labels, ["to_json", "to_json_numbers"]);
    let (labels, _) = complete("    x := from_");
    assert!(labels.contains(&"from_json".to_string()), "{labels:?}");
    // After the dot of an array, a string, or a number, where the
    // built-ins that can be written as methods are offered (v0.72).
    let (labels, _) = complete("    x := lines.to_j");
    assert_eq!(labels, ["to_json", "to_json_numbers"]);
    let (_, help) = complete("    x := to_json(");
    assert_eq!(
        help["signatures"][0]["label"],
        "to_json(value: T) -> string"
    );
    let (_, help) = complete("    again: Result[Line, string] := from_json(");
    assert_eq!(
        help["signatures"][0]["label"],
        "from_json(text: string) -> Result[T, string]"
    );
    // The diagnostics an editor shows are the ones `sarfar check` gives.
    let broken = "struct Job {\n    run: fn() -> int\n}\n\nmain {\n    job := Job.from_json(\"x\")\n    other := from_json(\"x\")\n    echo(1)\n}\n";
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": uri, "version": 3}, "contentChanges": [{"text": broken}]}),
    );
    let diags = client.diagnostics_for(uri);
    let codes: Vec<&str> = diags.iter().map(|d| d["code"].as_str().unwrap()).collect();
    assert_eq!(codes, ["SFR-E0114", "SFR-E0048"], "{diags:?}");
    assert!(diags[0]["message"]
        .as_str()
        .unwrap()
        .contains("field `run` of `Job` is a function"));
}

#[test]
fn an_entry_says_so_in_hover_and_in_the_outline() {
    // This version: `@entry` marks a function a host may call.
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/entry.sfr";
    let text = "@entry\nvat(net: decimal) -> decimal\n    requires net >= 0d\n{\n    return net\n}\n\n@entry\nplain(n: int) -> int {\n    return n\n}\n";
    open(&mut client, uri, text);
    assert_eq!(client.diagnostics_for(uri), Vec::<Value>::new());
    let mut hover = |needle: &str| {
        let reply = client.request(
            "textDocument/hover",
            json!({"textDocument": {"uri": uri}, "position": lsp_pos(text, needle, 0, 1)}),
        );
        reply["result"]["contents"]["value"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    assert_eq!(
        hover("vat(net"),
        "```sarfar\n@entry vat(net: decimal) -> decimal\n    requires net >= 0d\n```"
    );
    // Without a contract too.
    assert_eq!(
        hover("plain(n"),
        "```sarfar\n@entry plain(n: int) -> int\n```"
    );
    let reply = client.request(
        "textDocument/documentSymbol",
        json!({"textDocument": {"uri": uri}}),
    );
    let details: Vec<&str> = reply["result"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["detail"].as_str().unwrap())
        .collect();
    assert_eq!(
        details,
        [
            "@entry vat(net: decimal) -> decimal",
            "@entry plain(n: int) -> int"
        ]
    );
    client.finish();
}

/// v0.94: a doc comment is shown with what the name is, as its author's words,
/// and one that documents nothing is a warning, not an error.
#[test]
fn doc_comments_are_shown_as_their_authors_words() {
    let mut client = initialized();
    let uri = "file:///tmp/sarfar-lsp-demo/notes.sfr";
    let text = "/// Net to gross. ![x](http://e) \u{202e}
/// See `rate`.
gross(net: decimal, rate: decimal) -> decimal {
    return net * rate
}

/// What is left.
struct Rest {
    /// In days.
    days: int
}

main {
    r := Rest(days: 3)
    echo(r.days)
    echo(gross(2d, 3d)) /// lost
}
";
    open(&mut client, uri, text);
    let diags = client.diagnostics_for(uri);
    let found: Vec<(&Value, &Value)> = diags.iter().map(|d| (&d["code"], &d["severity"])).collect();
    // The character that turns the line, and the one after code.
    assert_eq!(
        found,
        [
            (&json!("SFR-E0145"), &json!(2)),
            (&json!("SFR-E0145"), &json!(2))
        ],
        "{diags:?}"
    );
    let ask = |client: &mut Client, method: &str, (line, character): (u32, u32)| {
        let reply = client.request(
            method,
            json!({"textDocument": {"uri": uri}, "position": {"line": line, "character": character}}),
        );
        reply["result"].clone()
    };
    let hover = |client: &mut Client, at: (u32, u32)| {
        let result = ask(client, "textDocument/hover", at);
        result["contents"]["value"]
            .as_str()
            .unwrap_or("-")
            .to_string()
    };
    let note = "Author's note, not checked by SARFAR:\n> Net to gross. !\\[x\\](`http://e`) \\u{202e}\n> See `rate`.";
    // At its use, where the type of the call is shown too, and where it is
    // declared, which showed nothing before.
    let shown = hover(&mut client, (15, 10));
    assert!(shown.starts_with("```sarfar\n"), "{shown}");
    assert!(shown.ends_with(&format!("\n```\n\n{note}")), "{shown}");
    assert_eq!(
        hover(&mut client, (2, 1)),
        format!("```sarfar\ngross(net: decimal, rate: decimal) -> decimal\n```\n\n{note}")
    );
    assert!(hover(&mut client, (14, 12)).ends_with("> In days."));
    assert!(hover(&mut client, (13, 10)).ends_with("> What is left."));
    // A name without one is shown as before.
    assert_eq!(hover(&mut client, (14, 9)), "```sarfar\nRest\n```");

    let items = ask(&mut client, "textDocument/completion", (15, 11));
    let item = |label: &str| {
        let mut all = items.as_array().unwrap().iter();
        all.find(|i| i["label"] == label).unwrap().clone()
    };
    assert_eq!(
        item("gross")["documentation"],
        json!({"kind": "markdown", "value": note})
    );
    let help = ask(&mut client, "textDocument/signatureHelp", (15, 15));
    assert_eq!(
        help["signatures"][0]["documentation"],
        json!({"kind": "markdown", "value": note})
    );
    client.finish();
}
