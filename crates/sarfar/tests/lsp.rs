//! v0.21: `sarfar lsp`, a Language Server Protocol server over stdio.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdout, Command, Stdio};

use serde_json::{json, Value};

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
