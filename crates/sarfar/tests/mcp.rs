//! v0.44: `sarfar mcp`, a Model Context Protocol server over stdio. These
//! tests drive the real binary with newline-delimited JSON-RPC on stdin and
//! read its stdout line by line. Every line the server writes, in every
//! test, is checked to be a JSON-RPC 2.0 response, and every test ends by
//! closing stdin and checking that the server exits cleanly on its own.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

#[path = "../../sarfarc/tests/support/canary.rs"]
mod canary;

/// The newest revision with the `initialize` handshake.
const LATEST_LEGACY: &str = "2025-11-25";
/// The current revision, which has no handshake.
const MODERN: &str = "2026-07-28";
const TOOLS: [&str; 11] = [
    "sarfar_check",
    "sarfar_run",
    "sarfar_test",
    "sarfar_fmt",
    "sarfar_explain",
    // v0.57.
    "sarfar_symbols",
    "sarfar_type_at",
    "sarfar_definition",
    "sarfar_references",
    // Calling a function (v0.78).
    "sarfar_call",
    "sarfar_entries",
];

struct Server {
    child: Child,
    out: BufReader<ChildStdout>,
    next_id: i64,
}

impl Server {
    fn start() -> Server {
        Server::start_in(&std::env::current_dir().unwrap())
    }

    /// A server started in the directory `cwd`.
    fn start_in(cwd: &Path) -> Server {
        Server::start_with(cwd, &[])
    }

    /// A server started in `cwd` with `vars` added to its environment
    /// (v0.67).
    fn start_with(cwd: &Path, vars: &[(&str, &str)]) -> Server {
        let mut child = Command::new(env!("CARGO_BIN_EXE_sarfar"))
            .arg("mcp")
            .current_dir(cwd)
            .envs(vars.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Server {
            child,
            out,
            next_id: 1,
        }
    }

    /// A server after the `initialize` handshake.
    fn ready() -> Server {
        Server::ready_in(&std::env::current_dir().unwrap())
    }

    /// [`Server::ready`], started in the directory `cwd`.
    fn ready_in(cwd: &Path) -> Server {
        let mut server = Server::start_in(cwd);
        let reply = server.request(
            "initialize",
            json!({
                "protocolVersion": LATEST_LEGACY,
                "capabilities": {},
                "clientInfo": {"name": "sarfar-tests", "version": "1"}
            }),
        );
        assert_eq!(reply["result"]["protocolVersion"], LATEST_LEGACY, "{reply}");
        server.notify("notifications/initialized", json!({}));
        server
    }

    fn send_line(&mut self, line: &str) {
        let stdin = self.child.stdin.as_mut().unwrap();
        stdin.write_all(line.as_bytes()).unwrap();
        stdin.write_all(b"\n").unwrap();
        stdin.flush().unwrap();
    }

    fn send(&mut self, message: &Value) {
        self.send_line(&message.to_string());
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// Send a request and return the response, which must carry its id.
    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let reply = self.read();
        assert_eq!(reply["id"], json!(id), "{reply}");
        reply
    }

    /// The next line from the server as text, exactly (v0.78).
    fn read_text(&mut self) -> String {
        let mut line = String::new();
        let read = self.out.read_line(&mut line).unwrap();
        assert!(read > 0, "the server closed stdout");
        line
    }

    /// The next line from the server, which must be one JSON-RPC message.
    fn read(&mut self) -> Value {
        let mut line = String::new();
        let read = self.out.read_line(&mut line).unwrap();
        assert!(read > 0, "the server closed stdout");
        assert!(
            line.ends_with('\n'),
            "a message must end its line: {line:?}"
        );
        jsonrpc_line(&line)
    }

    /// `tools/call` through the handshake session. The result must be a
    /// result, not a JSON-RPC error, with text content, and when it has
    /// structured content, the text is that content serialized.
    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let reply = self.request("tools/call", json!({"name": tool, "arguments": arguments}));
        assert!(reply.get("error").is_none(), "{reply}");
        let result = reply["result"].clone();
        assert!(result["isError"].is_boolean(), "{result}");
        let content = result["content"].as_array().expect("content");
        assert_eq!(content[0]["type"], "text", "{result}");
        if let Some(structured) = result.get("structuredContent") {
            let text: Value = serde_json::from_str(content[0]["text"].as_str().unwrap())
                .expect("the text content is the structured content as JSON");
            // Audit records go once, in the structured content; the text
            // counts them (third review).
            let mut expected = structured.clone();
            if let Some(records) = structured.get("audit").and_then(Value::as_array) {
                expected["audit"] =
                    json!(format!("{} records, in structuredContent", records.len()));
            }
            assert_eq!(text, expected);
        }
        result
    }

    /// Close stdin, as a client does to shut the server down. The server
    /// must exit by itself, with status 0, having written nothing but
    /// JSON-RPC lines. Returns what it wrote to stderr.
    fn finish(mut self) -> String {
        drop(self.child.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(60);
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() > deadline {
                let _ = self.child.kill();
                panic!("the server did not exit after its input ended");
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let mut rest = String::new();
        self.out.read_to_string(&mut rest).unwrap();
        for line in rest.lines() {
            jsonrpc_line(line);
        }
        assert!(status.success(), "{status:?}");
        let mut stderr = String::new();
        self.child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        stderr
    }
}

/// Parse one line of server output: a JSON-RPC 2.0 response, or a batch of
/// them. The server sends no requests and no notifications.
fn jsonrpc_line(line: &str) -> Value {
    let value: Value = serde_json::from_str(line.trim_end_matches('\n'))
        .unwrap_or_else(|err| panic!("not JSON-RPC on stdout: {line:?} ({err})"));
    let messages = match &value {
        Value::Array(items) => items.clone(),
        other => vec![other.clone()],
    };
    for message in messages {
        assert_eq!(message["jsonrpc"], "2.0", "{line}");
        assert!(message.get("id").is_some(), "{line}");
        assert!(
            message.get("result").is_some() != message.get("error").is_some(),
            "{line}"
        );
    }
    value
}

fn error_code(reply: &Value) -> i64 {
    reply["error"]["code"]
        .as_i64()
        .unwrap_or_else(|| panic!("expected an error: {reply}"))
}

fn modern_meta() -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": MODERN,
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": {"name": "sarfar-tests", "version": "1"}
    })
}

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "sarfar-mcp-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    sarfarc::paths::canonicalize(&path).unwrap()
}

fn cli_json(args: &[&str]) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_sarfar"))
        .args(args)
        .output()
        .unwrap();
    serde_json::from_slice(&output.stdout).unwrap()
}

fn structured(result: &Value) -> &Value {
    result
        .get("structuredContent")
        .unwrap_or_else(|| panic!("no structured content: {result}"))
}

fn first_diagnostic(result: &Value) -> &Value {
    &structured(result)["diagnostics"][0]
}

/// The text of a tool error that has no structured content: a bad argument.
fn argument_error(result: &Value) -> String {
    assert_eq!(result["isError"], true, "{result}");
    assert!(result.get("structuredContent").is_none(), "{result}");
    result["content"][0]["text"].as_str().unwrap().to_string()
}

fn lit(path: &Path) -> String {
    path.display().to_string()
}

/// `path` inside a SARFAR string literal: a Windows path's `\` escaped.
fn quoted(path: &Path) -> String {
    lit(path).replace('\\', "\\\\")
}

#[test]
fn the_handshake_answers_with_the_latest_revision_that_has_one() {
    let mut server = Server::start();
    let reply = server.request(
        "initialize",
        json!({"protocolVersion": LATEST_LEGACY, "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}),
    );
    let result = &reply["result"];
    assert_eq!(result["protocolVersion"], LATEST_LEGACY);
    assert!(result["capabilities"]["tools"].is_object(), "{reply}");
    assert_eq!(result["serverInfo"]["name"], "sarfar");
    assert_eq!(result["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
    let instructions = result["instructions"].as_str().unwrap();
    assert!(instructions.contains("sarfar_run"), "{instructions}");
    // The notification gets no reply: the next line answers the ping.
    server.notify("notifications/initialized", json!({}));
    let pong = server.request("ping", json!({}));
    assert_eq!(pong["result"], json!({}));
    let stderr = server.finish();
    assert!(stderr.contains("sarfar mcp"), "{stderr}");
}

#[test]
fn an_older_revision_is_kept_and_an_unknown_one_gets_the_latest() {
    for (asked, answered) in [
        ("2025-06-18", "2025-06-18"),
        ("2025-03-26", "2025-03-26"),
        ("2024-11-05", "2024-11-05"),
        ("1999-01-01", LATEST_LEGACY),
        ("2099-12-31", LATEST_LEGACY),
        // The current revision has no handshake, so `initialize` cannot
        // agree to it.
        (MODERN, LATEST_LEGACY),
    ] {
        let mut server = Server::start();
        let reply = server.request(
            "initialize",
            json!({"protocolVersion": asked, "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}),
        );
        assert_eq!(
            reply["result"]["protocolVersion"], answered,
            "{asked}: {reply}"
        );
        // The session works in the agreed revision.
        server.notify("notifications/initialized", json!({}));
        let list = server.request("tools/list", json!({}));
        assert_eq!(
            list["result"]["tools"].as_array().unwrap().len(),
            TOOLS.len()
        );
        server.finish();
    }
    let mut server = Server::start();
    let reply = server.request("initialize", json!({"capabilities": {}}));
    assert_eq!(error_code(&reply), -32602, "{reply}");
    server.finish();
}

#[test]
fn modern_requests_carry_their_version_and_need_no_handshake() {
    let mut server = Server::start();
    let reply = server.request("server/discover", json!({"_meta": modern_meta()}));
    let result = &reply["result"];
    assert_eq!(result["resultType"], "complete", "{reply}");
    assert_eq!(
        result["supportedVersions"],
        json!([
            MODERN,
            "2025-11-25",
            "2025-06-18",
            "2025-03-26",
            "2024-11-05"
        ])
    );
    assert!(result["capabilities"]["tools"].is_object());
    assert!(result["ttlMs"].as_u64().is_some(), "{reply}");
    assert_eq!(result["cacheScope"], "public");
    assert_eq!(
        result["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "sarfar"
    );

    let list = server.request("tools/list", json!({"_meta": modern_meta()}));
    assert_eq!(list["result"]["resultType"], "complete");
    assert!(list["result"]["ttlMs"].as_u64().is_some(), "{list}");
    assert_eq!(list["result"]["cacheScope"], "public");
    assert_eq!(
        list["result"]["tools"].as_array().unwrap().len(),
        TOOLS.len()
    );

    let call = server.request(
        "tools/call",
        json!({
            "_meta": modern_meta(),
            "name": "sarfar_run",
            "arguments": {"source": "main {\n    echo(\"hi\")\n}\n"}
        }),
    );
    assert_eq!(call["result"]["resultType"], "complete", "{call}");
    assert_eq!(call["result"]["isError"], false);
    assert_eq!(call["result"]["structuredContent"]["stdout"], "hi\n");

    // A version the server does not speak: the modern error, which lists
    // the ones it does.
    let mut meta = modern_meta();
    meta["io.modelcontextprotocol/protocolVersion"] = json!("2099-01-01");
    let reply = server.request("tools/list", json!({"_meta": meta}));
    assert_eq!(error_code(&reply), -32022, "{reply}");
    assert_eq!(reply["error"]["data"]["requested"], "2099-01-01");
    assert_eq!(reply["error"]["data"]["supported"][0], MODERN);

    // Client capabilities are required on every modern request.
    let mut meta = modern_meta();
    meta.as_object_mut()
        .unwrap()
        .remove("io.modelcontextprotocol/clientCapabilities");
    let reply = server.request("tools/list", json!({"_meta": meta}));
    assert_eq!(error_code(&reply), -32602, "{reply}");
    server.finish();
}

#[test]
fn requests_without_a_version_wait_for_the_handshake() {
    let mut server = Server::start();
    // `ping` is allowed at any time.
    assert_eq!(server.request("ping", json!({}))["result"], json!({}));
    for method in ["tools/list", "tools/call", "server/discover"] {
        let reply = server.request(method, json!({}));
        assert_eq!(error_code(&reply), -32602, "{method}: {reply}");
    }
    server.finish();
}

#[test]
fn tools_list_gives_every_tool_its_schemas() {
    let mut server = Server::ready();
    let reply = server.request("tools/list", json!({}));
    let tools = reply["result"]["tools"].as_array().unwrap().clone();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, TOOLS);
    for tool in &tools {
        let name = tool["name"].as_str().unwrap();
        assert!(tool["description"].as_str().unwrap().len() > 40, "{name}");
        assert!(tool["title"].is_string(), "{name}");
        let input = &tool["inputSchema"];
        assert_eq!(input["type"], "object", "{name}");
        assert_eq!(input["additionalProperties"], false, "{name}");
        let props = input["properties"].as_object().unwrap();
        let output = &tool["outputSchema"];
        assert_eq!(output["type"], "object", "{name}");
        assert!(!output["required"].as_array().unwrap().is_empty(), "{name}");
        assert_eq!(tool["annotations"]["openWorldHint"], false, "{name}");
        if name == "sarfar_explain" {
            assert_eq!(input["required"], json!(["id"]));
            assert_eq!(tool["annotations"]["readOnlyHint"], true);
            continue;
        }
        for key in ["source", "path", "root"] {
            assert_eq!(props[key]["type"], "string", "{name}.{key}");
        }
        // The navigation tools (v0.57) also take other files' texts, and
        // all but `sarfar_symbols` a position.
        let navigates = TOOLS[5..9].contains(&name);
        assert_eq!(props.contains_key("files"), navigates, "{name}");
        if navigates {
            assert_eq!(props["files"]["type"], "object", "{name}");
            assert_eq!(tool["annotations"]["readOnlyHint"], true, "{name}");
            let required = if name == "sarfar_symbols" {
                json!(["source"])
            } else {
                assert_eq!(props["line"]["minimum"], 1, "{name}");
                assert_eq!(props["column"]["minimum"], 1, "{name}");
                json!(["source", "line", "column"])
            };
            assert_eq!(input["required"], required, "{name}");
            assert_eq!(
                props.contains_key("include_declaration"),
                name == "sarfar_references"
            );
            continue;
        }
        // `sarfar_call` (v0.78) also names the function.
        let required = if name == "sarfar_call" {
            json!(["source", "function"])
        } else {
            json!(["source"])
        };
        assert_eq!(input["required"], required, "{name}");
        let runs = name == "sarfar_run" || name == "sarfar_test" || name == "sarfar_call";
        for key in [
            "max_steps",
            "max_memory",
            "max_output",
            "allow_read",
            "allow_write",
            "allow_env",
        ] {
            assert_eq!(props.contains_key(key), runs, "{name}.{key}");
        }
        // v0.79: strict mode on every tool that checks or runs, the audit
        // log on a run.
        assert_eq!(
            props.contains_key("strict"),
            runs || name == "sarfar_check",
            "{name}.strict"
        );
        // v0.79: and on a call.
        for key in ["audit", "audit_max_records"] {
            assert_eq!(
                props.contains_key(key),
                name == "sarfar_run" || name == "sarfar_call",
                "{name}.{key}"
            );
        }
        if runs {
            assert_eq!(props["max_steps"]["type"], "integer");
            assert_eq!(props["max_steps"]["default"], 10_000_000);
            assert_eq!(props["max_steps"]["minimum"], 1);
            assert!(props["allow_read"]["anyOf"].is_array());
            assert!(props["allow_env"]["anyOf"].is_array());
            assert_eq!(tool["annotations"]["readOnlyHint"], false);
        } else {
            assert_eq!(tool["annotations"]["readOnlyHint"], true, "{name}");
        }
        assert_eq!(props.contains_key("filter"), name == "sarfar_test");
    }
    // No cursor was ever handed out, so any cursor is invalid.
    let reply = server.request("tools/list", json!({"cursor": "next"}));
    assert_eq!(error_code(&reply), -32602, "{reply}");
    server.finish();
}

#[test]
fn check_reports_what_sarfar_check_reports() {
    let dir = temp_dir("check");
    let file = dir.join("broken.sfr");
    let source = "main {\n    x: int := \"no\"\n    echo(x)\n}\n";
    fs::write(&file, source).unwrap();
    let cli = cli_json(&["check", &lit(&file), "--output", "json"]);

    let mut server = Server::ready();
    let result = server.call(
        "sarfar_check",
        json!({"source": source, "path": lit(&file)}),
    );
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result), &cli);
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0008");

    // Without `path`, diagnostics name the source `<source>`.
    let result = server.call("sarfar_check", json!({"source": source}));
    assert_eq!(first_diagnostic(&result)["file"], "<source>");

    let result = server.call(
        "sarfar_check",
        json!({"source": "main {\n    echo(1)\n}\n"}),
    );
    assert_eq!(result["isError"], false);
    assert_eq!(
        structured(&result),
        &json!({"ok": true, "stdout": "", "diagnostics": []})
    );
    server.finish();
}

#[test]
fn check_names_one_edit_for_the_errors_agents_make() {
    // v0.81: the fix an agent reads is the text to write.
    let mut server = Server::ready();
    for (source, id, fix) in [
        (
            "size(xs: [int]) -> int {\n    return len(xs)\n}\n\nmain {\n    a := [1]\n    echo(size(a))\n    echo(size(a))\n}\n",
            "SFR-E0028",
            "on line 1 write `size(xs: &[int]) -> int`",
        ),
        (
            "main {\n    m: Map[int, int] := {}\n    mut m = m\n    echo(m)\n}\n",
            "SFR-E0005",
            "write `mut m: Map[int, int] := {}`. Then remove this line",
        ),
        (
            "const LIMIT := 1\n\nmain {\n    match Option.Some(value: 1) {\n        Some(LIMIT) { echo(1) }\n        else { }\n    }\n}\n",
            "SFR-E0043",
            "`Some(value) if value == LIMIT`",
        ),
    ] {
        let result = server.call("sarfar_check", json!({"source": source}));
        assert_eq!(result["isError"], true);
        let diagnostic = first_diagnostic(&result);
        assert_eq!(diagnostic["id"], id);
        let text = diagnostic["suggested_fix"].as_str().unwrap();
        assert!(text.contains(fix), "{text}");
    }
    let accepted = "f(xs: &mut [int], o: &Option[int]) -> int {\n    push(xs, o.unwrap_or(0))\n    return match o {\n        Some(n) { n }\n        None { 0 }\n    }\n}\n\nmain {\n    mut xs := [1]\n    o := Option.Some(value: 4)\n    echo(f(&mut xs, o))\n    echo(xs)\n}\n";
    let result = server.call("sarfar_run", json!({"source": accepted}));
    assert_eq!(structured(&result)["stdout"], "4\n[1, 4]\n");
    server.finish();
}

#[test]
fn check_follows_a_return_to_the_end_of_its_path() {
    // v0.69: a value returned inside a loop is not moved for the paths that
    // go on, and a move that reaches the next iteration is still SFR-E0030.
    let mut server = Server::ready();
    let accepted = "f(xs: [int], flag: bool) -> [int] {\n    mut out: [int] := []\n    for x in &xs {\n        if flag {\n            return out\n        }\n        push(&mut out, x)\n    }\n    return out\n}\n\nmain {\n    echo(f([1, 2], false))\n}\n";
    let result = server.call("sarfar_check", json!({"source": accepted}));
    assert_eq!(result["isError"], false, "{result}");
    let result = server.call("sarfar_run", json!({"source": accepted}));
    assert_eq!(structured(&result)["stdout"], "[1, 2]\n");
    let refused = "f(xs: [int]) -> [int] {\n    mut out: [int] := []\n    mut kept: [int] := []\n    for x in &xs {\n        kept = out\n        continue\n    }\n    return kept\n}\n\nmain {\n    echo(f([1]))\n}\n";
    let result = server.call("sarfar_check", json!({"source": refused}));
    assert_eq!(result["isError"], true);
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0030");
    assert_eq!(first_diagnostic(&result)["span"]["start"]["line"], 5);
    server.finish();
}

#[test]
fn check_reports_closures_that_change_captures() {
    // v0.62: SFR-E0088 and SFR-E0089 come back from `sarfar_check`, and
    // `sarfar_explain` knows them.
    let mut server = Server::ready();
    let kept = "main {\n    mut n := 0\n    add := fn(x: int) -> int {\n        n = n + x\n        n\n    }\n    echo(add(1))\n}\n";
    let result = server.call("sarfar_check", json!({"source": kept}));
    assert_eq!(result["isError"], true);
    let d = first_diagnostic(&result);
    assert_eq!(d["id"], "SFR-E0088", "{result}");
    assert_eq!(d["category"], "ownership");
    let both = "both(f: fn(int) -> int, g: fn(int) -> int) -> int {\n    return f(1) + g(2)\n}\n\nmain {\n    mut n := 0\n    r := both(fn(x) {\n        n = n + x\n        n\n    }, fn(x) {\n        n = n * x\n        n\n    })\n    echo(r)\n}\n";
    let result = server.call("sarfar_check", json!({"source": both}));
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0089", "{result}");
    // Passed straight to a call, the closure runs and changes `n`.
    let fine = "main {\n    xs := [1, 2, 3]\n    mut n := 0\n    big := count(&xs, fn(x) {\n        n = n + x\n        x > 1\n    })\n    echo(\"{big} {n}\")\n}\n";
    let result = server.call("sarfar_run", json!({"source": fine}));
    assert_eq!(structured(&result)["stdout"], "2 6\n", "{result}");
    for (id, title) in [
        ("SFR-E0088", "a closure that changes a capture is kept"),
        (
            "SFR-E0089",
            "two closures in one call change the same local",
        ),
    ] {
        let result = server.call("sarfar_explain", json!({"id": id}));
        assert_eq!(structured(&result)["title"], title, "{result}");
    }
    server.finish();
}

#[test]
fn check_reports_refutable_struct_patterns() {
    // v0.66: SFR-E0092 comes back from `sarfar_check`, and `sarfar_explain`
    // knows it; a struct `match` and `:=` run.
    let mut server = Server::ready();
    let types = "struct Point {\n    x: int,\n    y: int\n}\n\n";
    let refutable = format!("{types}main {{\n    o := Option.Some(value: 1)\n    Some(value) := o\n    echo(value)\n}}\n");
    let result = server.call("sarfar_check", json!({"source": refutable}));
    assert_eq!(result["isError"], true);
    let d = first_diagnostic(&result);
    assert_eq!(d["id"], "SFR-E0092", "{result}");
    assert_eq!(d["category"], "type");
    assert_eq!(d["actual_type"], "Some(value)");
    let fine = format!("{types}main {{\n    p := Point(x: 0, y: 2)\n    match p {{\n        Point(x: 0, y) {{\n            echo(y)\n        }}\n        Point(x) {{\n            echo(x)\n        }}\n    }}\n    Point(x, y) := p\n    echo(x + y)\n}}\n");
    let result = server.call("sarfar_check", json!({"source": fine}));
    assert_eq!(result["isError"], false, "{result}");
    let result = server.call("sarfar_run", json!({"source": fine}));
    assert_eq!(structured(&result)["stdout"], "2\n2\n", "{result}");
    let result = server.call("sarfar_explain", json!({"id": "SFR-E0092"}));
    assert_eq!(
        structured(&result)["title"],
        "a pattern in `for` or `:=` that does not match every value",
        "{result}"
    );
    server.finish();
}

#[test]
fn check_treats_strings_as_copied_values() {
    // v0.68: a string passed on and read out of a borrowed struct is copied,
    // so `sarfar_check` reports nothing; an array moved the same way is
    // still SFR-E0028, and a `[string]` field still SFR-E0029.
    let mut server = Server::ready();
    let types = "struct Invoice {\n    due: string,\n    lines: [string]\n}\n\nkeep(s: string) -> string {\n    return s\n}\n\n";
    let fine = format!("{types}main {{\n    cur := \"EUR\"\n    k := keep(cur)\n    inv := Invoice(due: cur, lines: [])\n    d := inv.due\n    echo(\"{{k}} {{d}} {{cur}}\")\n}}\n");
    let result = server.call("sarfar_check", json!({"source": fine}));
    assert_eq!(result["isError"], false, "{result}");
    let result = server.call("sarfar_run", json!({"source": fine}));
    assert_eq!(structured(&result)["stdout"], "EUR EUR EUR\n", "{result}");
    let moved = "main {\n    xs := [\"a\"]\n    ys := xs\n    echo(xs)\n}\n";
    let result = server.call("sarfar_check", json!({"source": moved}));
    assert_eq!(result["isError"], true);
    let d = first_diagnostic(&result);
    assert_eq!(d["id"], "SFR-E0028", "{result}");
    assert_eq!(d["expected_type"], "[string]");
    let field = format!(
        "{types}main {{\n    inv := Invoice(due: \"x\", lines: [])\n    ls := inv.lines\n}}\n"
    );
    let result = server.call("sarfar_check", json!({"source": field}));
    let d = first_diagnostic(&result);
    assert_eq!(d["id"], "SFR-E0029", "{result}");
    assert_eq!(d["expected_type"], "a copied type");
    server.finish();
}

#[test]
fn run_returns_the_output_exit_status_and_diagnostics() {
    let mut server = Server::ready();
    let result = server.call(
        "sarfar_run",
        json!({"source": "main {\n    echo(\"hello\")\n    print(42)\n}\n"}),
    );
    assert_eq!(result["isError"], false);
    assert_eq!(
        structured(&result),
        &json!({"ok": true, "exit_code": 0, "stdout": "hello\n42", "diagnostics": []})
    );

    // A run-time error keeps the output written before it.
    let result = server.call(
        "sarfar_run",
        json!({"source": "main {\n    echo(\"before\")\n    zero := 0\n    echo(1 / zero)\n}\n", "path": "div.sfr"}),
    );
    assert_eq!(result["isError"], true);
    let out = structured(&result);
    assert_eq!(out["ok"], false);
    assert_eq!(out["exit_code"], 1);
    assert_eq!(out["stdout"], "before\n");
    assert_eq!(out["diagnostics"][0]["id"], "SFR-E0019");
    assert_eq!(out["diagnostics"][0]["file"], "div.sfr");

    // A static error: the program never starts.
    let result = server.call(
        "sarfar_run",
        json!({"source": "main {\n    echo(\"never\")\n    echo(nope)\n}\n"}),
    );
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result)["stdout"], "");
    assert_eq!(structured(&result)["exit_code"], 1);
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0006");
    server.finish();
}

#[test]
fn program_output_never_reaches_the_protocol_stream() {
    let mut server = Server::ready();
    // About 45 KB of output in 1500 lines that look like JSON-RPC.
    let source = "main {\n    for i in 0..1500 {\n        echo(\"\\{\\\"jsonrpc\\\": \\\"2.0\\\", \\\"id\\\": {i}\\}\")\n    }\n    print(\"no newline at the end\")\n}\n";
    let result = server.call("sarfar_run", json!({"source": source}));
    assert_eq!(result["isError"], false, "{result}");
    let stdout = structured(&result)["stdout"].as_str().unwrap();
    assert_eq!(stdout.lines().count(), 1501);
    assert!(
        stdout.starts_with("{\"jsonrpc\": \"2.0\", \"id\": 0}\n"),
        "{}",
        &stdout[..80]
    );
    assert!(stdout.ends_with("no newline at the end"));
    // Still in step: the next reply is the next answer.
    assert_eq!(server.request("ping", json!({}))["result"], json!({}));

    // Past 64 KiB the returned output is cut, and says so.
    let source = "main {\n    line := repeated(\"x\", 99)\n    for i in 0..2000 {\n        echo(line)\n    }\n}\n";
    let result = server.call("sarfar_run", json!({"source": source}));
    assert_eq!(result["isError"], false);
    let stdout = structured(&result)["stdout"].as_str().unwrap();
    assert!(stdout.starts_with(&"x".repeat(99)));
    assert!(
        stdout.ends_with("\n[sarfar mcp: output cut after 65536 of 200000 bytes]\n"),
        "{}",
        &stdout[stdout.len() - 80..]
    );
    assert!(stdout.len() < 65536 + 100);
    server.finish();
}

#[test]
fn programs_get_no_standard_input() {
    let mut server = Server::ready();
    let source = "main {\n    match read_line() {\n        Some(value: line) { echo(\"got {line}\") }\n        None { echo(\"no input\") }\n    }\n    echo(len(args()))\n}\n";
    let result = server.call("sarfar_run", json!({"source": source}));
    assert_eq!(structured(&result)["stdout"], "no input\n0\n", "{result}");
    // The protocol stream was not read by the program.
    assert_eq!(server.request("ping", json!({}))["result"], json!({}));
    server.finish();
}

#[test]
fn file_access_is_denied_unless_the_call_grants_it() {
    let dir = temp_dir("files");
    let other = temp_dir("other");
    fs::write(dir.join("data.txt"), "hello").unwrap();
    let source = format!(
        "main {{\n    echo(read_file(\"{}\"))\n    echo(write_file(\"{}\", \"x\"))\n}}\n",
        quoted(&dir.join("data.txt")),
        quoted(&dir.join("out.txt"))
    );
    let mut server = Server::ready();

    let result = server.call("sarfar_run", json!({"source": source}));
    // The program ran; its file calls failed as values.
    assert_eq!(result["isError"], false);
    let stdout = structured(&result)["stdout"].as_str().unwrap().to_string();
    assert_eq!(stdout.matches("permission denied").count(), 2, "{stdout}");
    assert!(!dir.join("out.txt").exists());

    for grants in [
        json!({"allow_read": [lit(&dir)], "allow_write": [lit(&dir)]}),
        json!({"allow_read": true, "allow_write": [lit(&other), lit(&dir)]}),
    ] {
        let mut arguments = grants.clone();
        arguments["source"] = json!(source);
        let result = server.call("sarfar_run", arguments);
        assert_eq!(
            structured(&result)["stdout"],
            "Result.Ok(value: \"hello\")\nResult.Ok(value: 1)\n",
            "{grants}"
        );
        assert_eq!(fs::read_to_string(dir.join("out.txt")).unwrap(), "x");
        fs::remove_file(dir.join("out.txt")).unwrap();
    }

    // A grant for another directory, or `false`, is no grant here.
    let result = server.call(
        "sarfar_run",
        json!({"source": source, "allow_read": [lit(&other)], "allow_write": false}),
    );
    let stdout = structured(&result)["stdout"].as_str().unwrap().to_string();
    assert_eq!(stdout.matches("permission denied").count(), 2, "{stdout}");
    assert!(!dir.join("out.txt").exists());

    // Tests get the same rules.
    let tests = format!(
        "test \"reads\" {{\n    assert(read_file(\"{}\").is_ok())\n}}\n",
        quoted(&dir.join("data.txt"))
    );
    let denied = server.call("sarfar_test", json!({"source": tests}));
    assert_eq!(structured(&denied)["failed"], 1, "{denied}");
    let granted = server.call(
        "sarfar_test",
        json!({"source": tests, "allow_read": [lit(&dir)]}),
    );
    assert_eq!(structured(&granted)["passed"], 1, "{granted}");

    for bad in [json!("yes"), json!([1]), json!([""]), json!({"dir": "x"})] {
        let result = server.call("sarfar_run", json!({"source": source, "allow_read": bad}));
        let text = argument_error(&result);
        assert!(text.contains("allow_read"), "{text}");
    }
    server.finish();
}

#[test]
fn imports_need_a_root_and_stay_inside_it() {
    let dir = temp_dir("imports");
    fs::write(
        dir.join("util.sfr"),
        "double(n: int) -> int {\n    return n * 2\n}\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("app")).unwrap();
    let source = "import \"util.sfr\"\n\nmain {\n    echo(double(21))\n}\n";
    let mut server = Server::ready();

    // Without `root`, the import is refused, even though the file exists.
    let result = server.call("sarfar_run", json!({"source": source}));
    assert_eq!(result["isError"], true);
    let diag = first_diagnostic(&result);
    assert_eq!(diag["id"], "SFR-E0051");
    assert_eq!(diag["file"], "<source>");
    assert!(
        diag["suggested_fix"].as_str().unwrap().contains("root"),
        "{diag}"
    );

    let result = server.call("sarfar_run", json!({"source": source, "root": lit(&dir)}));
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(structured(&result)["stdout"], "42\n");
    let result = server.call("sarfar_check", json!({"source": source, "root": lit(&dir)}));
    assert_eq!(result["isError"], false, "{result}");
    let tests = "import \"util.sfr\"\n\ntest \"doubles\" {\n    assert_eq(double(2), 4)\n}\n";
    let result = server.call("sarfar_test", json!({"source": tests, "root": lit(&dir)}));
    assert_eq!(structured(&result)["passed"], 1, "{result}");

    // Imports cannot leave the root.
    let escape = "import \"../util.sfr\"\n\nmain {\n    echo(double(1))\n}\n";
    let result = server.call(
        "sarfar_check",
        json!({"source": escape, "root": lit(&dir.join("app"))}),
    );
    let diag = first_diagnostic(&result);
    assert_eq!(diag["id"], "SFR-E0051");
    assert!(
        diag["message"].as_str().unwrap().contains("outside"),
        "{diag}"
    );

    // A root that is not a directory is a bad argument.
    for root in [lit(&dir.join("util.sfr")), lit(&dir.join("missing"))] {
        let result = server.call("sarfar_check", json!({"source": source, "root": root}));
        let text = argument_error(&result);
        assert!(text.contains("root"), "{text}");
    }
    server.finish();
}

#[test]
fn import_aliases_need_the_same_root_and_report_items_that_are_not_pub() {
    let dir = temp_dir("aliases");
    fs::write(
        dir.join("land.sfr"),
        "pub area(w: int) -> int {\n    return w * w\n}\n\nhelper() -> int {\n    return 1\n}\n",
    )
    .unwrap();
    let mut server = Server::ready();
    let source = "import \"land.sfr\" as land\n\nmain {\n    echo(land.helper())\n}\n";
    // Without `root`, an aliased import is refused like any other.
    let result = server.call("sarfar_check", json!({"source": source}));
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0051");
    // With it, the item that is not `pub` is SFR-E0077.
    let result = server.call("sarfar_check", json!({"source": source, "root": lit(&dir)}));
    assert_eq!(result["isError"], true, "{result}");
    let diag = first_diagnostic(&result);
    assert_eq!(diag["id"], "SFR-E0077");
    assert_eq!(diag["file"], "<source>");
    assert_eq!(diag["span"]["start"]["line"], 4);
    let ok = source.replace("land.helper()", "land.area(6)");
    let result = server.call("sarfar_run", json!({"source": ok, "root": lit(&dir)}));
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(structured(&result)["stdout"], "36\n");
    let result = server.call("sarfar_explain", json!({"id": "SFR-E0078"}));
    assert_eq!(result["isError"], false, "{result}");
    server.finish();
}

#[test]
fn import_lists_and_re_exports_report_their_ids_under_root() {
    // v0.60: SFR-E0085 and SFR-E0086 through `sarfar_check`.
    let dir = temp_dir("lists");
    fs::write(
        dir.join("land.sfr"),
        "pub area(w: int) -> int {\n    return w * w\n}\n",
    )
    .unwrap();
    fs::write(dir.join("a.sfr"), "pub import \"b.sfr\" (x)\n").unwrap();
    fs::write(dir.join("b.sfr"), "pub import \"a.sfr\" (x)\n").unwrap();
    fs::write(
        dir.join("lib.sfr"),
        "pub import \"land.sfr\" (area as size)\n",
    )
    .unwrap();
    let mut server = Server::ready();
    let clash = "import \"land.sfr\" (area)\n\narea() -> int {\n    return 1\n}\n\nmain {\n}\n";
    let result = server.call("sarfar_check", json!({"source": clash, "root": lit(&dir)}));
    assert_eq!(result["isError"], true, "{result}");
    let diag = first_diagnostic(&result);
    assert_eq!(diag["id"], "SFR-E0085");
    assert_eq!(diag["file"], "<source>");
    assert_eq!(diag["span"]["start"]["line"], 1);
    let cycle = "import \"a.sfr\" (x)\n\nmain {\n}\n";
    let result = server.call("sarfar_check", json!({"source": cycle, "root": lit(&dir)}));
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0086", "{result}");
    // A re-export runs through `sarfar_run`.
    let ok = "import \"lib.sfr\" as lib\nimport \"lib.sfr\" (size)\n\nmain {\n    echo(lib.size(3) + size(1))\n}\n";
    let result = server.call("sarfar_run", json!({"source": ok, "root": lit(&dir)}));
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(structured(&result)["stdout"], "10\n");
    for id in ["SFR-E0085", "SFR-E0086"] {
        let result = server.call("sarfar_explain", json!({"id": id}));
        assert_eq!(result["isError"], false, "{result}");
    }
    server.finish();
}

#[test]
fn aliased_imports_stay_under_root_and_keep_their_declarations() {
    // v0.44's `root` rule, v0.52's declarations, and v0.53's aliases
    // together: an aliased import cannot leave `root`, by `..` or by a
    // link, and a library imported with an alias keeps its `@allow` line,
    // which the program covers and the call's argument grants.
    let dir = temp_dir("alias-root");
    let root = dir.join("app");
    fs::create_dir_all(root.join("data")).unwrap();
    fs::write(root.join("data/in.txt"), "inside\n").unwrap();
    fs::write(dir.join("out.sfr"), "pub one() -> int {\n    return 1\n}\n").unwrap();
    fs::write(
        root.join("reader.sfr"),
        "@allow(read: \"data/\")\n\npub first(path: string) -> string {\n    return trim(read_file(path).unwrap_or(\"refused\"))\n}\n",
    )
    .unwrap();
    let mut server = Server::ready();
    // The link only on Unix: making a symbolic link on Windows needs
    // administrator rights or Developer Mode, and a link there is a file
    // link or a directory link, so `std` has no one call for it.
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.join("out.sfr"), root.join("link.sfr")).unwrap();
    let escapes: &[&str] = if cfg!(unix) {
        &["../out.sfr", "link.sfr"]
    } else {
        &["../out.sfr"]
    };
    for path in escapes {
        let source = format!("import \"{path}\" as out\n\nmain {{\n    echo(out.one())\n}}\n");
        let result = server.call(
            "sarfar_check",
            json!({"source": source, "root": lit(&root)}),
        );
        let diag = first_diagnostic(&result);
        assert_eq!(diag["id"], "SFR-E0051", "{path}: {result}");
        assert!(
            diag["message"].as_str().unwrap().contains("outside"),
            "{path}: {diag}"
        );
    }
    let source = format!(
        "import \"reader.sfr\" as reader\n\n@allow(read: \"data/\")\n\nmain {{\n    echo(reader.first(\"{}\"))\n}}\n",
        quoted(&root.join("data/in.txt"))
    );
    let result = server.call(
        "sarfar_check",
        json!({"source": source, "root": lit(&root)}),
    );
    assert_eq!(result["isError"], false, "{result}");
    let listed = &structured(&result)["capabilities"];
    assert_eq!(listed[0]["path"], "data", "{listed}");
    // Not granted: the fix names the argument, and nothing runs.
    let result = server.call("sarfar_run", json!({"source": source, "root": lit(&root)}));
    let diag = first_diagnostic(&result);
    assert_eq!(diag["id"], "SFR-E0076");
    let fix = diag["suggested_fix"].as_str().unwrap();
    assert!(fix.contains("\"allow_read\""), "{fix}");
    assert!(!fix.contains("--allow"), "{fix}");
    let result = server.call(
        "sarfar_run",
        json!({"source": source, "root": lit(&root), "allow_read": true}),
    );
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(structured(&result)["stdout"], "inside\n");
    // Without the program's declaration, the library's is not covered.
    let bare = source.replace("@allow(read: \"data/\")\n\n", "");
    let result = server.call("sarfar_check", json!({"source": bare, "root": lit(&root)}));
    let diag = first_diagnostic(&result);
    assert_eq!(diag["id"], "SFR-E0075");
    assert!(
        diag["file"].as_str().unwrap().ends_with("reader.sfr"),
        "{diag}"
    );
    server.finish();
}

#[test]
fn file_calls_start_from_root_wherever_the_server_runs() {
    // v0.54 made relative grants relative to `root`, as declared directories
    // are. The program's own relative paths must start there too, or a
    // pasted fix would grant `root/data` while the program reads
    // `<server's directory>/data`. Here the server runs in another
    // directory with files of the same names.
    let cwd = temp_dir("files-cwd");
    let root = temp_dir("files-root");
    for (dir, text) in [(&cwd, "from cwd\n"), (&root, "from root\n")] {
        fs::create_dir_all(dir.join("data")).unwrap();
        fs::create_dir_all(dir.join("out")).unwrap();
        fs::write(dir.join("data/in.txt"), text).unwrap();
    }
    let mut server = Server::ready_in(&cwd);
    let run = |server: &mut Server, source: &str, extra: Value| {
        let mut arguments = json!({"source": source, "root": lit(&root)});
        for (key, value) in extra.as_object().unwrap() {
            arguments[key] = value.clone();
        }
        let result = server.call("sarfar_run", arguments);
        assert_eq!(result["isError"], false, "{result}");
        structured(&result)["stdout"].as_str().unwrap().to_string()
    };
    let declared = "@allow(read: \"data/\")\n\nmain {\n    echo(read_file(\"data/in.txt\"))\n}\n";
    // The fix SFR-E0076 gives, pasted: it grants `root/data`, and the
    // program reads there.
    let result = server.call(
        "sarfar_run",
        json!({"source": declared, "root": lit(&root)}),
    );
    let fix = first_diagnostic(&result)["suggested_fix"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(fix.contains("\"allow_read\": [\"data\"]"), "{fix}");
    for grant in [json!(["data"]), json!(true)] {
        assert_eq!(
            run(&mut server, declared, json!({"allow_read": grant})),
            "Result.Ok(value: \"from root\\n\")\n"
        );
    }
    // Without declarations: the grant is checked on the resolved path, so
    // starting from `root` never reaches past what was granted.
    let cwd_file = quoted(&cwd.join("data/in.txt"));
    let plain = format!(
        "main {{\n    echo(read_file(\"data/in.txt\"))\n    echo(read_file(\"../{}/data/in.txt\").is_ok())\n    echo(read_file(\"{cwd_file}\").is_ok())\n}}\n",
        cwd.file_name().unwrap().to_str().unwrap()
    );
    assert_eq!(
        run(&mut server, &plain, json!({"allow_read": ["data"]})),
        "Result.Ok(value: \"from root\\n\")\nfalse\nfalse\n"
    );
    // The link only on Unix: making a symbolic link on Windows needs
    // administrator rights or Developer Mode.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(cwd.join("data"), root.join("data/link")).unwrap();
        let linked = "main {\n    echo(read_file(\"data/link/in.txt\").is_ok())\n}\n";
        assert_eq!(
            run(&mut server, linked, json!({"allow_read": ["data"]})),
            "false\n"
        );
    }
    // Writes start from `root` too.
    let writes = "main {\n    echo(write_file(\"out/x.txt\", \"hi\"))\n}\n";
    assert_eq!(
        run(&mut server, writes, json!({"allow_write": ["out"]})),
        "Result.Ok(value: 2)\n"
    );
    assert_eq!(fs::read_to_string(root.join("out/x.txt")).unwrap(), "hi");
    assert!(!cwd.join("out/x.txt").exists());
    // Tests too.
    let tests = "@allow(read: \"data/\")\n\ntest \"reads\" {\n    assert_eq(read_file(\"data/in.txt\").unwrap_or(\"\"), \"from root\\n\")\n}\n";
    let result = server.call(
        "sarfar_test",
        json!({"source": tests, "root": lit(&root), "allow_read": ["data"]}),
    );
    assert_eq!(structured(&result)["passed"], 1, "{result}");
    // Without `root`, paths start from the server's directory, as before.
    let result = server.call(
        "sarfar_run",
        json!({"source": "main {\n    echo(read_file(\"data/in.txt\"))\n}\n", "allow_read": ["data"]}),
    );
    assert_eq!(
        structured(&result)["stdout"],
        "Result.Ok(value: \"from cwd\\n\")\n",
        "{result}"
    );
    server.finish();
    let _ = fs::remove_dir_all(cwd);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn the_step_limit_stops_endless_programs() {
    let endless = "main {\n    echo(\"spinning\")\n    mut i := 0\n    while true {\n        i = i + 1\n    }\n}\n";
    let mut server = Server::ready();
    let result = server.call("sarfar_run", json!({"source": endless, "max_steps": 1000}));
    assert_eq!(result["isError"], true);
    let out = structured(&result);
    assert_eq!(out["stdout"], "spinning\n");
    assert_eq!(out["exit_code"], 1);
    let diag = &out["diagnostics"][0];
    assert_eq!(diag["id"], "SFR-E0064");
    assert_eq!(
        diag["message"],
        "stopped after 1000 interpreter steps; this loop or call may never end"
    );

    // The default leaves room for real work.
    let busy = "main {\n    mut total := 0\n    for i in 0..10000 {\n        total = total + i\n    }\n    echo(total)\n}\n";
    let result = server.call("sarfar_run", json!({"source": busy}));
    assert_eq!(structured(&result)["stdout"], "49995000\n", "{result}");
    // ... and a limit can be too small for it.
    let result = server.call("sarfar_run", json!({"source": busy, "max_steps": 100}));
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0064");

    // The limit is per test.
    let tests = "test \"fine\" {\n    assert_eq(1 + 1, 2)\n}\n\ntest \"endless\" {\n    while true {\n    }\n}\n";
    let result = server.call("sarfar_test", json!({"source": tests, "max_steps": 1000}));
    let report = structured(&result);
    assert_eq!(report["passed"], 1, "{report}");
    assert_eq!(report["failed"], 1);
    assert_eq!(report["tests"][1]["diagnostics"][0]["id"], "SFR-E0064");

    for bad in [
        json!(0),
        json!(-5),
        json!(1.5),
        json!("100"),
        json!(1_000_000_001u64),
    ] {
        let result = server.call("sarfar_run", json!({"source": busy, "max_steps": bad}));
        let text = argument_error(&result);
        assert!(text.contains("max_steps"), "{text}");
    }
    server.finish();
}

#[test]
fn fmt_formats_like_sarfar_fmt() {
    let dir = temp_dir("fmt");
    let file = dir.join("messy.sfr");
    let messy = "main {\n  x:=1\n\n\n   echo( x )\n}\n";
    fs::write(&file, messy).unwrap();
    let cli = Command::new(env!("CARGO_BIN_EXE_sarfar"))
        .arg("fmt")
        .arg(&file)
        .output()
        .unwrap();
    let expected = String::from_utf8(cli.stdout).unwrap();

    let mut server = Server::ready();
    let result = server.call("sarfar_fmt", json!({"source": messy}));
    assert_eq!(result["isError"], false);
    assert_eq!(
        structured(&result),
        &json!({"ok": true, "formatted": expected, "changed": true, "diagnostics": []})
    );
    let again = server.call("sarfar_fmt", json!({"source": expected}));
    assert_eq!(structured(&again)["changed"], false);

    let result = server.call(
        "sarfar_fmt",
        json!({"source": "main {\n    echo(\n}\n", "path": "bad.sfr"}),
    );
    assert_eq!(result["isError"], true);
    let out = structured(&result);
    assert_eq!(out["ok"], false);
    assert_eq!(out["formatted"], Value::Null);
    assert_eq!(out["diagnostics"][0]["id"], "SFR-E0005");
    assert_eq!(out["diagnostics"][0]["file"], "bad.sfr");
    server.finish();
}

const TESTED: &str = "\
add(a: int, b: int) -> int {
    return a + b
}

test \"adds\" {
    assert_eq(add(2, 2), 4)
}

test \"adds wrongly\" {
    echo(\"checking\")
    assert_eq(add(2, 2), 5)
}
";

#[test]
fn test_returns_the_report_of_sarfar_test() {
    let dir = temp_dir("test");
    let file = dir.join("tested.sfr");
    fs::write(&file, TESTED).unwrap();
    let cli = cli_json(&["test", &lit(&file), "--output", "json"]);

    let mut server = Server::ready();
    let result = server.call("sarfar_test", json!({"source": TESTED, "path": lit(&file)}));
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result), &cli);
    assert_eq!(cli["passed"], 1);
    assert_eq!(cli["tests"][1]["stdout"], "checking\n");

    let cli = cli_json(&[
        "test",
        &lit(&file),
        "--filter",
        "wrongly",
        "--output",
        "json",
    ]);
    let result = server.call(
        "sarfar_test",
        json!({"source": TESTED, "path": lit(&file), "filter": "wrongly"}),
    );
    assert_eq!(structured(&result), &cli);
    assert_eq!(cli["filtered_out"], 1);

    let result = server.call("sarfar_test", json!({"source": TESTED, "filter": "adds\""}));
    assert_eq!(structured(&result)["tests"], json!([]));
    let result = server.call("sarfar_test", json!({"source": TESTED, "filter": "s"}));
    assert_eq!(structured(&result)["failed"], 1);
    let only_passing = server.call(
        "sarfar_test",
        json!({"source": TESTED.replace(", 5)", ", 4)")}),
    );
    assert_eq!(only_passing["isError"], false);

    // A program that does not check runs no tests.
    let result = server.call(
        "sarfar_test",
        json!({"source": "test \"t\" {\n    nope()\n}\n"}),
    );
    assert_eq!(result["isError"], true);
    let report = structured(&result);
    assert_eq!(report["tests"], json!([]));
    assert_eq!(report["diagnostics"][0]["id"], "SFR-E0006");
    server.finish();
}

#[test]
fn explain_returns_the_registry_entry() {
    let mut server = Server::ready();
    let result = server.call("sarfar_explain", json!({"id": "SFR-E0008"}));
    assert_eq!(result["isError"], false);
    let out = structured(&result);
    assert_eq!(out["id"], "SFR-E0008");
    assert_eq!(out["title"], "type mismatch");
    assert_eq!(out["docs"], "docs/diagnostics.md#sfr-e0008");
    let markdown = out["markdown"].as_str().unwrap();
    assert!(
        markdown.starts_with("### SFR-E0008 — type mismatch\n"),
        "{markdown}"
    );
    assert!(markdown.contains("Category `type`"), "{markdown}");
    assert!(!markdown.contains("<a id="), "{markdown}");
    assert!(!markdown.contains("SFR-E0009 —"), "{markdown}");

    // Case does not matter; the answer uses the registry's spelling.
    let result = server.call("sarfar_explain", json!({"id": " sfr-e0064 "}));
    assert_eq!(structured(&result)["id"], "SFR-E0064");
    assert_eq!(structured(&result)["title"], "step limit reached");

    // The last entry stops before the next section of the page.
    let markdown = structured(&result)["markdown"].as_str().unwrap();
    assert!(markdown.ends_with("raise the limit."), "{markdown}");
    assert!(!markdown.contains("\n## "), "{markdown}");

    for bad in ["SFR-E9999", "E0008", "hello", ""] {
        let result = server.call("sarfar_explain", json!({"id": bad}));
        let text = argument_error(&result);
        assert!(text.contains("SFR-E"), "{bad}: {text}");
    }
    server.finish();
}

#[test]
fn bad_arguments_are_tool_errors_the_model_can_fix() {
    let mut server = Server::ready();
    for (tool, arguments, mentions) in [
        ("sarfar_check", json!({}), "source"),
        ("sarfar_run", json!({"source": 5}), "source"),
        (
            "sarfar_run",
            json!({"source": "main {\n}\n", "path": false}),
            "path",
        ),
        ("sarfar_test", json!({"source": "", "filter": 3}), "filter"),
        (
            "sarfar_fmt",
            json!({"source": "", "allowRead": true}),
            "allowRead",
        ),
        (
            "sarfar_check",
            json!({"source": "", "max_steps": 10}),
            "max_steps",
        ),
        ("sarfar_explain", json!({}), "id"),
    ] {
        let result = server.call(tool, arguments.clone());
        let text = argument_error(&result);
        assert!(text.contains(mentions), "{tool} {arguments}: {text}");
    }
    server.finish();
}

#[test]
fn protocol_mistakes_are_json_rpc_errors() {
    let mut server = Server::ready();
    let reply = server.request(
        "tools/call",
        json!({"name": "sarfar_compile", "arguments": {}}),
    );
    assert_eq!(error_code(&reply), -32602);
    assert!(reply["error"]["message"]
        .as_str()
        .unwrap()
        .contains("sarfar_compile"));
    let reply = server.request("tools/call", json!({"arguments": {}}));
    assert_eq!(error_code(&reply), -32602);
    let reply = server.request(
        "tools/call",
        json!({"name": "sarfar_run", "arguments": "main {}"}),
    );
    assert_eq!(error_code(&reply), -32602);
    let reply = server.request("resources/list", json!({}));
    assert_eq!(error_code(&reply), -32601);
    assert!(reply["error"]["message"]
        .as_str()
        .unwrap()
        .contains("resources/list"));
    // Params must be an object.
    let reply = server.request("tools/list", json!([1, 2]));
    assert_eq!(error_code(&reply), -32602);
    // A notification gets no reply, even an unknown one: the next line is
    // the answer to the ping.
    server.notify("notifications/whatever", json!({}));
    server.notify("notifications/cancelled", json!({"requestId": 1}));
    assert_eq!(server.request("ping", json!({}))["result"], json!({}));
    server.finish();
}

#[test]
fn malformed_input_gets_an_error_and_the_server_goes_on() {
    let mut server = Server::ready();
    server.send_line("{\"jsonrpc\": \"2.0\", \"id\": 1, \"method\": ");
    let reply = server.read();
    assert_eq!(error_code(&reply), -32700);
    assert_eq!(reply["id"], Value::Null);

    server.send_line("\u{0}\u{1}not json at all");
    assert_eq!(error_code(&server.read()), -32700);

    // A blank line is not a message.
    server.send_line("");
    server.send_line("42");
    let reply = server.read();
    assert_eq!(error_code(&reply), -32600);
    assert_eq!(reply["id"], Value::Null);

    server.send_line("{\"jsonrpc\": \"1.0\", \"id\": 5, \"method\": \"ping\"}");
    let reply = server.read();
    assert_eq!(error_code(&reply), -32600);
    assert_eq!(reply["id"], 5);
    server.send_line("{\"jsonrpc\": \"2.0\", \"id\": 6}");
    assert_eq!(error_code(&server.read()), -32600);
    server.send_line("{\"jsonrpc\": \"2.0\", \"id\": 7, \"method\": 7}");
    assert_eq!(error_code(&server.read()), -32600);
    // MCP request ids may not be null.
    server.send_line("{\"jsonrpc\": \"2.0\", \"id\": null, \"method\": \"ping\"}");
    let reply = server.read();
    assert_eq!(error_code(&reply), -32600);
    assert_eq!(reply["id"], Value::Null);

    // A JSON-RPC batch (in the 2025-03-26 revision) gets a batch back,
    // without the notifications; an empty one is invalid.
    server.send_line(
        "[{\"jsonrpc\": \"2.0\", \"id\": \"a\", \"method\": \"ping\"}, {\"jsonrpc\": \"2.0\", \"method\": \"notifications/initialized\"}, {\"jsonrpc\": \"2.0\", \"id\": \"b\", \"method\": \"nope\"}]",
    );
    let batch = server.read();
    assert_eq!(batch[0]["id"], "a");
    assert_eq!(batch[0]["result"], json!({}));
    assert_eq!(batch[1]["id"], "b");
    assert_eq!(error_code(&batch[1]), -32601);
    assert_eq!(batch.as_array().unwrap().len(), 2);
    server.send_line("[]");
    assert_eq!(error_code(&server.read()), -32600);

    // Still serving.
    let result = server.call("sarfar_run", json!({"source": "main {\n    echo(1)\n}\n"}));
    assert_eq!(structured(&result)["stdout"], "1\n");
    server.finish();
}

#[test]
fn the_server_stops_when_its_input_ends() {
    // Right away, before any message.
    let server = Server::start();
    let stderr = server.finish();
    assert!(stderr.contains("sarfar mcp"), "{stderr}");
    // In the middle of a session.
    let mut server = Server::ready();
    server.call("sarfar_check", json!({"source": "main {\n}\n"}));
    server.finish();
}

#[test]
fn mcp_takes_no_arguments_and_is_in_the_help() {
    let output = Command::new(env!("CARGO_BIN_EXE_sarfar"))
        .args(["mcp", "--port", "8080"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let help = Command::new(env!("CARGO_BIN_EXE_sarfar"))
        .arg("--help")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&help.stdout);
    assert!(text.contains("mcp "), "{text}");
    assert!(text.contains("Model Context Protocol"), "{text}");
}

// ---------------------------------------------------------------- with v0.37 to v0.43

#[test]
fn the_test_report_has_the_fields_of_sarfar_test_and_its_schema() {
    // v0.40 added `skipped` to the report of `sarfar test`; v0.42 patterns
    // and v0.38 sets run the same through the server.
    let src = "\
test \"or-patterns\" {
    tags := {\"red\", \"blue\"}
    match (tags.len(), tags.has(\"red\")) {
        (1 | 2, true) { echo(\"small with red\") }
        (_, _) { echo(\"other\") }
    }
}

test \"ranges\" {
    n := 15
    match n {
        whole @ 10..=19 { assert_eq(whole, 16) }
        _ { assert(false) }
    }
}
";
    let dir = temp_dir("test-v040");
    let file = dir.join("v040.sfr");
    fs::write(&file, src).unwrap();
    let cli = cli_json(&["test", &lit(&file), "--output", "json"]);
    let mut server = Server::ready();
    let result = server.call("sarfar_test", json!({"source": src, "path": lit(&file)}));
    assert_eq!(structured(&result), &cli);
    assert_eq!(cli["skipped"], 0);
    assert_eq!(cli["tests"][0]["stdout"], "small with red\n");
    assert_eq!(cli["tests"][1]["diagnostics"][0]["id"], "SFR-E0059");
    let reply = server.request("tools/list", json!({}));
    let tools = reply["result"]["tools"].as_array().unwrap();
    let tool = tools.iter().find(|t| t["name"] == "sarfar_test").unwrap();
    // `lock` (v0.59) is listed, but given only when `root` is a package
    // whose lock is missing or stale.
    let mut listed: Vec<&String> = tool["outputSchema"]["properties"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|key| *key != "lock")
        .collect();
    let mut given: Vec<&String> = structured(&result).as_object().unwrap().keys().collect();
    listed.sort();
    given.sort();
    assert_eq!(listed, given);
    server.finish();
}

#[test]
fn the_step_limit_counts_what_a_run_copies() {
    // v0.40's step limit charges the size of a copy, so a loop of big
    // copies stops long before as many cheap steps would.
    let src = "\
main {
    xs := chars(repeated(\"ab\", 5000))
    mut n := 0
    while n < 100 {
        copy := clone(xs)
        n = n + 1
    }
    echo(n)
}
";
    let mut server = Server::ready();
    let result = server.call("sarfar_run", json!({"source": src, "max_steps": 100_000}));
    assert_eq!(result["isError"], true);
    let d = first_diagnostic(&result);
    assert_eq!(d["id"], "SFR-E0064");
    assert_eq!(d["span"]["start"]["line"], 4);
    let fix = d["suggested_fix"].as_str().unwrap();
    assert!(fix.contains("`max_steps`"), "{fix}");
    assert!(fix.contains("--timeout-steps"), "{fix}");
    let result = server.call("sarfar_run", json!({"source": src}));
    assert_eq!(result["isError"], false);
    assert_eq!(structured(&result)["stdout"], "100\n");
    server.finish();
}

#[test]
fn check_and_explain_know_the_ids_of_v0_40_and_v0_42() {
    let mut server = Server::ready();
    let result = server.call(
        "sarfar_check",
        json!({"source": "enum Shape {\n    Circle(r: int),\n    Square(side: int)\n}\n\nmain {\n    s := Shape.Circle(r: 1)\n    match s {\n        Circle(r) | Square(side) { echo(r) }\n    }\n}\n"}),
    );
    assert_eq!(result["isError"], true);
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0065");
    let result = server.call("sarfar_explain", json!({"id": "SFR-E0065"}));
    let out = structured(&result);
    assert_eq!(
        out["title"],
        "the alternatives of an or-pattern bind different names"
    );
    assert!(out["markdown"]
        .as_str()
        .unwrap()
        .contains("(x, 0) | (0, x)"));
    let result = server.call("sarfar_explain", json!({"id": "SFR-E0064"}));
    let markdown = structured(&result)["markdown"].as_str().unwrap();
    for both in ["--timeout-steps", "max_steps", "set value"] {
        assert!(markdown.contains(both), "{both}: {markdown}");
    }
    // v0.40's id is one entry, not two.
    assert_eq!(DIAGNOSTICS_MD.matches("### SFR-E0064").count(), 1);
    server.finish();
}

const DIAGNOSTICS_MD: &str = include_str!("../../../docs/diagnostics.md");

#[test]
fn check_reports_a_closure_parameter_nothing_types() {
    // v0.45 through `sarfar mcp`: the same JSON as `sarfar check`.
    let src = "main {\n    bump := fn(n) { n + 1 }\n    echo(bump(1))\n}\n";
    let dir = temp_dir("closure");
    let file = dir.join("bump.sfr");
    fs::write(&file, src).unwrap();
    let cli = cli_json(&["check", &lit(&file), "--output", "json"]);
    let mut server = Server::ready();
    let result = server.call("sarfar_check", json!({"source": src, "path": lit(&file)}));
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result), &cli);
    let d = first_diagnostic(&result);
    assert_eq!(d["id"], "SFR-E0069");
    assert_eq!(d["span"]["start"], json!({"line": 2, "column": 16}));
    assert!(d["suggested_fix"].as_str().unwrap().contains("fn(n: "));
    let result = server.call("sarfar_explain", json!({"id": "SFR-E0069"}));
    assert_eq!(result["isError"], false);
    let markdown = structured(&result)["markdown"].as_str().unwrap();
    assert!(markdown.starts_with("### SFR-E0069 — "), "{markdown}");
    server.finish();
}

#[test]
fn explain_and_run_know_the_money_ids_of_v0_46() {
    let mut server = Server::ready();
    for (id, title) in [
        ("SFR-E0070", "money in two currencies"),
        ("SFR-E0071", "not a valid amount of money"),
    ] {
        let result = server.call("sarfar_explain", json!({"id": id}));
        assert_eq!(result["isError"], false, "{id}");
        let out = structured(&result);
        assert_eq!(out["id"], id);
        assert_eq!(out["title"], title);
        let heading = format!("### {id} — {title}");
        assert!(out["markdown"].as_str().unwrap().starts_with(&heading));
        assert_eq!(DIAGNOSTICS_MD.matches(&format!("### {id} ")).count(), 1);
    }
    // At run time, the same diagnostics as `sarfar run --output json`.
    // v0.75: plain `money`, whose currency is known only while the program
    // runs; two amounts whose types name their currencies are `SFR-E0107`
    // before the run (`check_reports_the_currency_ids_of_v0_75`).
    let src = "main {\n    a: money := money(1.00d, \"USD\")\n    b: money := money(1.00d, \"EUR\")\n    echo(a + b)\n}\n";
    let dir = temp_dir("money");
    let file = dir.join("mixed.sfr");
    fs::write(&file, src).unwrap();
    let cli = cli_json(&["run", &lit(&file), "--output", "json"]);
    let result = server.call("sarfar_run", json!({"source": src, "path": lit(&file)}));
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result)["diagnostics"], cli["diagnostics"]);
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0070");
    let src = "main {\n    echo(money(1.999d, \"USD\"))\n}\n";
    let result = server.call("sarfar_run", json!({"source": src}));
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0071");
    server.finish();
}

#[test]
fn check_run_and_explain_know_the_currency_ids_of_v0_75() {
    let mut server = Server::ready();
    for (id, title) in [
        ("SFR-E0107", "two currencies that the types name"),
        ("SFR-E0108", "an amount in the wrong currency for its place"),
    ] {
        let result = server.call("sarfar_explain", json!({"id": id}));
        assert_eq!(result["isError"], false, "{id}");
        let out = structured(&result);
        assert_eq!(out["id"], id);
        assert_eq!(out["title"], title);
        let heading = format!("### {id} — {title}");
        assert!(out["markdown"].as_str().unwrap().starts_with(&heading));
        assert!(out["markdown"].as_str().unwrap().contains("money[EUR]"));
        assert_eq!(DIAGNOSTICS_MD.matches(&format!("### {id} ")).count(), 1);
    }
    // `sarfar_check` reports what `sarfar check --output json` reports.
    let src = "fee(net: money[EUR]) -> money[EUR] {\n    return mul(net, 0.02d, Rounding.HalfUp)\n}\n\nmain {\n    usd := money(10d, \"USD\")\n    echo(fee(usd))\n    echo(usd + money(1d, \"EUR\"))\n}\n";
    let dir = temp_dir("currency");
    let file = dir.join("mixed.sfr");
    fs::write(&file, src).unwrap();
    let cli = cli_json(&["check", &lit(&file), "--output", "json"]);
    let result = server.call("sarfar_check", json!({"source": src, "path": lit(&file)}));
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result), &cli);
    let diags = structured(&result)["diagnostics"].as_array().unwrap();
    let ids: Vec<&str> = diags.iter().map(|d| d["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["SFR-E0107", "SFR-E0107"]);
    assert_eq!(diags[0]["expected_type"], "money[EUR]");
    assert_eq!(diags[0]["actual_type"], "money[USD]");
    assert!(diags[1]["suggested_fix"].as_str().unwrap().contains(
        "`usd + convert(money(1d, \"EUR\"), \"USD\", <USD for 1 EUR>, Rounding.HalfUp)`"
    ));
    // At run time, the same diagnostic as `sarfar run --output json`.
    let src = "fee(net: money[EUR]) -> money[EUR] {\n    return mul(net, 0.02d, Rounding.HalfUp)\n}\n\nmain {\n    raw := parse_money(\"USD 10.00\")?\n    echo(fee(raw))\n}\n";
    let file = dir.join("wrong.sfr");
    fs::write(&file, src).unwrap();
    let cli = cli_json(&["run", &lit(&file), "--output", "json"]);
    let result = server.call("sarfar_run", json!({"source": src, "path": lit(&file)}));
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result)["diagnostics"], cli["diagnostics"]);
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0108");
    assert_eq!(first_diagnostic(&result)["category"], "runtime");
    // Hover through the tool shows the currency.
    let src = "main {\n    net := money(100d, \"EUR\")\n    echo(net)\n}\n";
    let result = server.call(
        "sarfar_type_at",
        json!({"source": src, "line": 3, "column": 10}),
    );
    assert_eq!(structured(&result)["type"], "money[EUR]", "{result}");
    server.finish();
}

#[test]
fn check_and_explain_know_the_rounding_ids_of_v0_70() {
    let mut server = Server::ready();
    for (id, title) in [
        ("SFR-E0097", "money times a decimal without a rounding"),
        (
            "SFR-E0098",
            "a money built-in without its rounding or left-over rule",
        ),
    ] {
        let result = server.call("sarfar_explain", json!({"id": id}));
        assert_eq!(result["isError"], false, "{id}");
        let out = structured(&result);
        assert_eq!(out["id"], id);
        assert_eq!(out["title"], title);
        let heading = format!("### {id} — {title}");
        assert!(out["markdown"].as_str().unwrap().starts_with(&heading));
        assert!(out["markdown"]
            .as_str()
            .unwrap()
            .contains("Rounding.HalfUp"));
        assert_eq!(DIAGNOSTICS_MD.matches(&format!("### {id} ")).count(), 1);
    }
    // `sarfar_check` reports what `sarfar check --output json` reports, with
    // the call to write in each fix.
    let src = "main {\n    net := money(100d, \"EUR\")\n    echo(net * 0.19d)\n    echo(split(net, 3))\n    echo(convert(net, \"USD\", 1.08d))\n    echo(convert_div(net, \"USD\", 0.8d))\n}\n";
    let dir = temp_dir("rounding");
    let file = dir.join("old.sfr");
    fs::write(&file, src).unwrap();
    let cli = cli_json(&["check", &lit(&file), "--output", "json"]);
    let result = server.call("sarfar_check", json!({"source": src, "path": lit(&file)}));
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result), &cli);
    let diags = structured(&result)["diagnostics"].as_array().unwrap();
    let ids: Vec<&str> = diags.iter().map(|d| d["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["SFR-E0097", "SFR-E0098", "SFR-E0098", "SFR-E0098"]);
    for (d, call) in diags.iter().zip([
        "`mul(net, 0.19d, Rounding.HalfUp)`",
        "`split(net, 3, Leftover.Spread)`",
        "`convert(net, \"USD\", 1.08d, Rounding.HalfUp)`",
        "`convert_div(net, \"USD\", 0.8d, Rounding.HalfUp)`",
    ]) {
        assert!(d["suggested_fix"].as_str().unwrap().contains(call), "{d}");
        assert_eq!(d["category"], "type");
    }
    // With the fixes pasted in, it checks and runs.
    let fixed = src
        .replace("net * 0.19d", "mul(net, 0.19d, Rounding.HalfUp)")
        .replace("split(net, 3)", "split(net, 3, Leftover.Spread)")
        .replace(
            "convert(net, \"USD\", 1.08d)",
            "convert(net, \"USD\", 1.08d, Rounding.HalfUp)",
        )
        .replace(
            "convert_div(net, \"USD\", 0.8d)",
            "convert_div(net, \"USD\", 0.8d, Rounding.HalfUp)",
        );
    let result = server.call("sarfar_check", json!({"source": fixed}));
    assert_eq!(result["isError"], false, "{result}");
    let result = server.call("sarfar_run", json!({"source": fixed}));
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(
        structured(&result)["stdout"],
        "EUR 19.00\n[EUR 33.34, EUR 33.33, EUR 33.33]\nUSD 108.00\nUSD 125.00\n"
    );
    // A zero divisor stops the run with the id of any division by zero.
    let src = "main {\n    echo(div(money(1d, \"EUR\"), 0, Rounding.HalfUp))\n}\n";
    let result = server.call("sarfar_run", json!({"source": src}));
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0019");
    server.finish();
}

#[test]
fn check_run_and_explain_know_the_division_ids_of_v0_71() {
    let mut server = Server::ready();
    for (id, title) in [
        ("SFR-E0099", "decimal division that would have to round"),
        ("SFR-E0100", "a decimal result needs more than 18 places"),
    ] {
        let result = server.call("sarfar_explain", json!({"id": id}));
        assert_eq!(result["isError"], false, "{id}");
        let out = structured(&result);
        assert_eq!(out["title"], title);
        assert!(out["markdown"].as_str().unwrap().contains("div("), "{id}");
        assert_eq!(DIAGNOSTICS_MD.matches(&format!("### {id} ")).count(), 1);
    }
    // The loan of the benchmark: `sarfar_check` reports what `sarfar check
    // --output json` reports, with the `prorate` call as the fix.
    let src = "interest(balance: money, rate: decimal) -> money {\n    monthly := rate / 1200d\n    return mul(balance, monthly, Rounding.HalfUp)\n}\n\nmain {\n    echo(interest(money(24301.50d, \"USD\"), 4d))\n    echo(ratio(money(1d, \"USD\"), money(3d, \"USD\")))\n}\n";
    let dir = temp_dir("division");
    let file = dir.join("loan.sfr");
    fs::write(&file, src).unwrap();
    let cli = cli_json(&["check", &lit(&file), "--output", "json"]);
    let result = server.call("sarfar_check", json!({"source": src, "path": lit(&file)}));
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result), &cli);
    let diags = structured(&result)["diagnostics"].as_array().unwrap();
    let ids: Vec<&str> = diags.iter().map(|d| d["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["SFR-E0099", "SFR-E0098"]);
    for (d, call) in diags.iter().zip([
        "`prorate(balance, rate, 1200d, Rounding.HalfUp)`",
        "`ratio(money(1d, \"USD\"), money(3d, \"USD\"), 18, Rounding.HalfUp)`",
    ]) {
        assert!(d["suggested_fix"].as_str().unwrap().contains(call), "{d}");
        assert_eq!(d["category"], "type");
    }
    // With the fixes pasted in, it runs and gives the half cent back.
    let fixed = src
        .replace(
            "    monthly := rate / 1200d\n    return mul(balance, monthly, Rounding.HalfUp)",
            "    return prorate(balance, rate, 1200d, Rounding.HalfUp)",
        )
        .replace(
            "money(3d, \"USD\"))",
            "money(3d, \"USD\"), 4, Rounding.HalfUp)",
        );
    let result = server.call("sarfar_run", json!({"source": fixed}));
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(structured(&result)["stdout"], "USD 81.01\n0.3333\n");
    // A quotient that would need more than 18 places stops the run.
    let src = "main {\n    tiny := 0.000000000000000001d\n    echo(tiny / 4d)\n}\n";
    let result = server.call("sarfar_run", json!({"source": src}));
    let d = first_diagnostic(&result);
    assert_eq!(d["id"], "SFR-E0100");
    assert_eq!(d["category"], "runtime");
    assert!(d["suggested_fix"]
        .as_str()
        .unwrap()
        .contains("`div(tiny, 4d, 18, Rounding.HalfUp)`"));
    server.finish();
}

#[test]
fn check_run_and_explain_know_the_date_ids_of_v0_73() {
    let mut server = Server::ready();
    for (id, title, needle) in [
        ("SFR-E0103", "not a date", "MonthEnd.Reject"),
        (
            "SFR-E0104",
            "arithmetic on a date with an operator",
            "days_between(due, paid)",
        ),
    ] {
        let result = server.call("sarfar_explain", json!({"id": id}));
        assert_eq!(result["isError"], false, "{id}");
        let out = structured(&result);
        assert_eq!(out["title"], title);
        let markdown = out["markdown"].as_str().unwrap();
        assert!(markdown.starts_with(&format!("### {id} — {title}")));
        assert!(markdown.contains(needle), "{markdown}");
        assert_eq!(DIAGNOSTICS_MD.matches(&format!("### {id} ")).count(), 1);
    }
    // `sarfar_check` reports what `sarfar check --output json` reports, with
    // the call to write in each fix.
    let src = "main {\n    due := date(2026, 1, 31)\n    paid := date(2026, 3, 2)\n    echo(paid - due)\n    echo(due + 30)\n    echo(add_months(due, 1))\n    echo(day_count(due, paid))\n}\n";
    let dir = temp_dir("dates");
    let file = dir.join("old.sfr");
    fs::write(&file, src).unwrap();
    let cli = cli_json(&["check", &lit(&file), "--output", "json"]);
    let result = server.call("sarfar_check", json!({"source": src, "path": lit(&file)}));
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result), &cli);
    let diags = structured(&result)["diagnostics"].as_array().unwrap();
    let ids: Vec<&str> = diags.iter().map(|d| d["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["SFR-E0104", "SFR-E0104", "SFR-E0098", "SFR-E0098"]);
    let calls = [
        "days_between(due, paid)",
        "add_days(due, 30)",
        "add_months(due, 1, MonthEnd.Clamp)",
        "day_count(due, paid, DayCount.Actual)",
    ];
    for (d, call) in diags.iter().zip(calls) {
        assert!(
            d["suggested_fix"]
                .as_str()
                .unwrap()
                .contains(&format!("`{call}`")),
            "{d}"
        );
        assert_eq!(d["category"], "type");
    }
    // With the fixes pasted in, it checks and runs.
    let fixed = src
        .replace("paid - due", calls[0])
        .replace("due + 30", calls[1])
        .replace("add_months(due, 1)", calls[2])
        .replace("day_count(due, paid)", calls[3]);
    let result = server.call("sarfar_run", json!({"source": fixed}));
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(
        structured(&result)["stdout"],
        "30\n2026-03-02\n2026-02-28\n30\n"
    );
    // An impossible date stops the run with SFR-E0103.
    let src = "main {\n    m := 2\n    echo(date(2026, m, 30))\n}\n";
    let result = server.call("sarfar_run", json!({"source": src}));
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0103");
    assert_eq!(first_diagnostic(&result)["category"], "runtime");
    server.finish();
}

#[test]
fn check_and_explain_know_the_trait_object_ids_of_v0_56() {
    let shapes = "trait Same {\n    same(self: &Self, other: &Self) -> bool\n}\n\ntrait Shape {\n    area(self: &Self) -> int\n}\n\nstruct Square {\n    side: int\n}\n\nimpl Shape for Square {\n    area(self: &Square) -> int {\n        return self.side * self.side\n    }\n}\n\n";
    let mut server = Server::ready();
    for (main, id, line) in [
        ("main {\n    s: dyn Same := 1\n    echo(1)\n}\n", "SFR-E0079", 20),
        (
            "main {\n    s: dyn Shape := Square(side: 2)\n    match s {\n        _ { echo(1) }\n    }\n}\n",
            "SFR-E0080",
            21,
        ),
    ] {
        let src = format!("{shapes}{main}");
        let dir = temp_dir("dyn");
        let file = dir.join("dyn.sfr");
        fs::write(&file, &src).unwrap();
        let cli = cli_json(&["check", &lit(&file), "--output", "json"]);
        let result = server.call("sarfar_check", json!({"source": src, "path": lit(&file)}));
        assert_eq!(result["isError"], true, "{id}");
        assert_eq!(structured(&result), &cli, "{id}");
        let d = first_diagnostic(&result);
        assert_eq!(d["id"], id);
        assert_eq!(d["span"]["start"]["line"], line, "{id}: {d}");
        assert!(d["suggested_fix"].is_string(), "{id}: {d}");
        let result = server.call("sarfar_explain", json!({"id": id}));
        assert_eq!(result["isError"], false, "{id}");
        let markdown = structured(&result)["markdown"].as_str().unwrap();
        assert!(markdown.contains("dyn"), "{markdown}");
        assert_eq!(DIAGNOSTICS_MD.matches(&format!("### {id} ")).count(), 1);
    }
    server.finish();
}

#[test]
fn a_refused_file_call_names_the_tool_argument_not_the_cli_flag() {
    // v0.47: `--allow-read` means nothing to an MCP client; the call's
    // `allow_read` and `allow_write` arguments are what grant files here.
    let dir = temp_dir("refusal");
    fs::write(dir.join("data.txt"), "hello").unwrap();
    let data = quoted(&dir.join("data.txt"));
    let out = quoted(&dir.join("out.txt"));
    let mut server = Server::ready();

    // As a value: the error text the program sees.
    let source = format!(
        "main {{\n    echo(read_file(\"{data}\"))\n    echo(write_file(\"{out}\", \"x\"))\n}}\n"
    );
    let result = server.call("sarfar_run", json!({"source": source}));
    let stdout = structured(&result)["stdout"].as_str().unwrap().to_string();
    assert!(stdout.contains("`allow_read`"), "{stdout}");
    assert!(stdout.contains("`allow_write`"), "{stdout}");
    assert!(!stdout.contains("--allow"), "{stdout}");
    assert!(!stdout.contains("sarfar run"), "{stdout}");

    // Through `?` in `main`: the same diagnostic id, with the MCP wording.
    let source = format!("main {{\n    text := read_file(\"{data}\")?\n    echo(text)\n}}\n");
    let result = server.call("sarfar_run", json!({"source": source}));
    assert_eq!(result["isError"], true, "{result}");
    let diagnostic = first_diagnostic(&result);
    assert_eq!(diagnostic["id"], "SFR-E0050", "{result}");
    let message = diagnostic["message"].as_str().unwrap();
    assert!(message.contains("permission denied"), "{message}");
    assert!(message.contains("`allow_read`"), "{message}");
    assert!(!message.contains("--allow-read"), "{message}");

    // In a test too.
    let tests =
        format!("test \"reads\" {{\n    text := read_file(\"{data}\")?\n    echo(text)\n}}\n");
    let result = server.call("sarfar_test", json!({"source": tests}));
    let text = structured(&result)["tests"][0]["diagnostics"][0]["message"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(text.contains("`allow_read`"), "{result}");
    server.finish();

    // The CLI still names its flags.
    let main = dir.join("main.sfr");
    fs::write(&main, &source).unwrap();
    let cli = cli_json(&["run", main.to_str().unwrap(), "--output", "json"]);
    let message = cli["diagnostics"][0]["message"].as_str().unwrap();
    assert_eq!(cli["diagnostics"][0]["id"], "SFR-E0050", "{cli}");
    assert!(message.contains("`--allow-read`"), "{message}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_test_file_checks_and_running_it_points_at_the_test_tool() {
    // v0.47: a file with `test` blocks and no `main` is a test file.
    let source = "add(a: int, b: int) -> int {\n    return a + b\n}\n\ntest \"adds\" {\n    assert_eq(add(1, 2), 3)\n}\n";
    let mut server = Server::ready();
    let result = server.call("sarfar_check", json!({"source": source}));
    assert_eq!(structured(&result)["ok"], true, "{result}");
    let result = server.call("sarfar_test", json!({"source": source}));
    assert_eq!(structured(&result)["passed"], 1, "{result}");
    let result = server.call("sarfar_run", json!({"source": source}));
    let diagnostic = first_diagnostic(&result);
    assert_eq!(diagnostic["id"], "SFR-E0013", "{result}");
    let fix = diagnostic["suggested_fix"].as_str().unwrap();
    assert!(fix.contains("`sarfar_test` tool"), "{fix}");
    assert!(!fix.contains("sarfar test"), "{fix}");
    // Neither tests nor `main`: still SFR-E0013.
    let result = server.call(
        "sarfar_check",
        json!({"source": "add(a: int) -> int {\n    return a\n}\n"}),
    );
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0013", "{result}");
    server.finish();
}

#[test]
fn check_reports_bound_methods_that_cannot_be_made() {
    // v0.50's SFR-E0073 through `sarfar mcp`, and v0.65's SFR-E0091: the
    // same JSON as `sarfar check`. `p.get` itself is a bound method now.
    let src = "struct Point {\n    x: int\n}\n\nimpl Point {\n    make() -> Point {\n        return Point(x: 1)\n    }\n\n    get(self: &Point) -> int {\n        return self.x\n    }\n}\n\nmain {\n    p := Point(x: 1)\n    f := p.get\n    h := Point.make().get\n    echo(f())\n}\n";
    let dir = temp_dir("method-value");
    let file = dir.join("value.sfr");
    fs::write(&file, src).unwrap();
    let cli = cli_json(&["check", &lit(&file), "--output", "json"]);
    let mut server = Server::ready();
    let result = server.call("sarfar_check", json!({"source": src, "path": lit(&file)}));
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result), &cli);
    let d = first_diagnostic(&result);
    assert_eq!(d["id"], "SFR-E0091");
    assert_eq!(d["category"], "type");
    assert_eq!(d["span"]["start"], json!({"line": 18, "column": 10}));
    let fix = d["suggested_fix"].as_str().unwrap();
    assert!(fix.contains("`r := Point.make()`"), "{fix}");
    assert_eq!(
        structured(&result)["diagnostics"].as_array().unwrap().len(),
        1
    );
    let result = server.call("sarfar_explain", json!({"id": "SFR-E0091"}));
    assert_eq!(result["isError"], false);
    let out = structured(&result);
    assert_eq!(out["title"], "a bound method whose receiver is not a local");
    // An associated function taken from a value is still SFR-E0073.
    let assoc = src.replace("    h := Point.make().get\n", "    h := p.make\n");
    let result = server.call("sarfar_check", json!({"source": assoc}));
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0073", "{result}");
    let result = server.call("sarfar_explain", json!({"id": "SFR-E0073"}));
    let out = structured(&result);
    assert_eq!(out["title"], "a function taken from a value without a call");
    let markdown = out["markdown"].as_str().unwrap();
    assert!(markdown.starts_with("### SFR-E0073 — "), "{markdown}");
    // Without it, the bound method checks.
    let fixed = src.replace("    h := Point.make().get\n", "");
    let result = server.call("sarfar_check", json!({"source": fixed}));
    assert_eq!(result["isError"], false, "{result}");
    server.finish();
}

#[test]
fn check_knows_loops_over_mut_maps_of_v0_51() {
    let mut server = Server::ready();
    // Two names over `&mut m`: accepted, and the run changes the map.
    let src = "main {\n    mut m := {\"a\": 1, \"b\": 2}\n    for k, v in &mut m {\n        v = v * 10\n    }\n    echo(m)\n}\n";
    let result = server.call("sarfar_check", json!({"source": src}));
    assert_eq!(result["isError"], false, "{result}");
    let result = server.call("sarfar_run", json!({"source": src}));
    assert_eq!(structured(&result)["stdout"], "{\"a\": 10, \"b\": 20}\n");
    // One name, a write to the key, a use of the map, and a set: the same
    // diagnostics as `sarfar check --output json`.
    let dir = temp_dir("mut-map");
    for (body, id) in [
        ("for k in &mut m {\n        echo(k)\n    }", "SFR-E0011"),
        (
            "for k, v in &mut m {\n        k = \"c\"\n    }",
            "SFR-E0012",
        ),
        (
            "for k, v in &mut m {\n        m.remove(k)\n    }",
            "SFR-E0035",
        ),
        (
            "mut s := {1}\n    for x in &mut s {\n        echo(x)\n    }",
            "SFR-E0011",
        ),
    ] {
        let src = format!("main {{\n    mut m := {{\"a\": 1}}\n    {body}\n}}\n");
        let file = dir.join("loop.sfr");
        fs::write(&file, &src).unwrap();
        let cli = cli_json(&["check", &lit(&file), "--output", "json"]);
        let result = server.call("sarfar_check", json!({"source": src, "path": lit(&file)}));
        assert_eq!(result["isError"], true, "{body}");
        assert_eq!(structured(&result), &cli, "{body}");
        assert_eq!(first_diagnostic(&result)["id"], id, "{body}");
    }
    server.finish();
}

#[test]
fn check_lists_declared_capabilities_and_runs_compare_them_with_the_grant() {
    let dir = temp_dir("allow");
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(dir.join("data/in.txt"), "inside").unwrap();
    fs::write(dir.join("secret.txt"), "secret").unwrap();
    let file = dir.join("tool.sfr");
    let source = format!(
        "@allow(read: \"data/\")\n\nmain {{\n    echo(\"started\")\n    echo(read_file(\"{}\"))\n    echo(read_file(\"{}\"))\n}}\n",
        quoted(&dir.join("data/in.txt")),
        quoted(&dir.join("secret.txt"))
    );
    fs::write(&file, &source).unwrap();
    let mut server = Server::ready();

    // sarfar_check lists what `sarfar check --output json` lists.
    let cli = cli_json(&["check", &lit(&file), "--output", "json"]);
    let result = server.call(
        "sarfar_check",
        json!({"source": source, "path": lit(&file), "root": lit(&dir)}),
    );
    assert_eq!(result["isError"], false);
    // The same, but the path is relative to `root` (v0.54).
    let mut expected = cli.clone();
    assert_eq!(expected["capabilities"][0]["path"], lit(&dir.join("data")));
    expected["capabilities"][0]["path"] = json!("data");
    assert_eq!(structured(&result), &expected);
    let caps = &structured(&result)["capabilities"];
    assert_eq!(caps[0]["kind"], "read");
    assert_eq!(caps[0]["dir"], "data/");
    assert_eq!(caps[0]["path"], "data");
    // Without `root` the program has no directory, so no path.
    let result = server.call("sarfar_check", json!({"source": source}));
    assert_eq!(structured(&result)["capabilities"][0]["path"], Value::Null);
    // An undeclared call is SFR-E0075.
    let undeclared = source.replace("@allow(read: \"data/\")", "@allow(write)");
    let result = server.call("sarfar_check", json!({"source": undeclared}));
    assert_eq!(result["isError"], true);
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0075");
    assert_eq!(first_diagnostic(&result)["category"], "capability");

    // A run without the grant does not start; the fix names the argument.
    let result = server.call("sarfar_run", json!({"source": source, "root": lit(&dir)}));
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result)["stdout"], "");
    assert_eq!(structured(&result)["exit_code"], 1);
    let diagnostic = first_diagnostic(&result);
    assert_eq!(diagnostic["id"], "SFR-E0076");
    let fix = diagnostic["suggested_fix"].as_str().unwrap();
    assert!(fix.contains("\"allow_read\": [\"data\"]"), "{fix}");
    // Only the argument: the CLI's flag means nothing to an MCP client.
    assert!(!fix.contains("--allow"), "{fix}");
    // A directory needs `root` to be found.
    let result = server.call("sarfar_run", json!({"source": source, "allow_read": true}));
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0076");
    assert!(first_diagnostic(&result)["suggested_fix"]
        .as_str()
        .unwrap()
        .contains("root"));
    // With both, any grant is narrowed to `data/`.
    for grant in [json!(true), json!([lit(&dir)])] {
        let result = server.call(
            "sarfar_run",
            json!({"source": source, "root": lit(&dir), "allow_read": grant}),
        );
        assert_eq!(result["isError"], false, "{result}");
        let stdout = structured(&result)["stdout"].as_str().unwrap();
        assert!(
            stdout.starts_with("started\nResult.Ok(value: \"inside\")\n"),
            "{stdout}"
        );
        assert!(
            stdout.contains("is outside the directories this program declares"),
            "{stdout}"
        );
    }
    // Tests follow the same rule.
    let tests = format!(
        "@allow(read: \"data\")\n\ntest \"reads\" {{\n    assert(read_file(\"{}\").is_ok())\n}}\n",
        quoted(&dir.join("data/in.txt"))
    );
    let denied = server.call("sarfar_test", json!({"source": tests, "root": lit(&dir)}));
    assert_eq!(denied["isError"], true);
    assert_eq!(structured(&denied)["diagnostics"][0]["id"], "SFR-E0076");
    assert_eq!(structured(&denied)["tests"], json!([]));
    let granted = server.call(
        "sarfar_test",
        json!({"source": tests, "root": lit(&dir), "allow_read": true}),
    );
    assert_eq!(structured(&granted)["passed"], 1, "{granted}");

    // The ids are explained, and sarfar_check's schema lists the field.
    for (id, title) in [
        ("SFR-E0075", "`@allow` declarations do not match the code"),
        ("SFR-E0076", "a declared capability is not granted"),
    ] {
        let result = server.call("sarfar_explain", json!({"id": id}));
        assert_eq!(structured(&result)["title"], title, "{id}");
    }
    let reply = server.request("tools/list", json!({}));
    let check = &reply["result"]["tools"][0];
    assert_eq!(check["name"], "sarfar_check");
    let schema = &check["outputSchema"];
    assert_eq!(schema["properties"]["capabilities"]["type"], "array");
    assert!(!schema["required"]
        .as_array()
        .unwrap()
        .contains(&json!("capabilities")));
    assert!(check["description"].as_str().unwrap().contains("@allow"));
    server.finish();
}

#[test]
fn paths_are_relative_to_root_and_a_test_run_that_did_not_start_says_so() {
    // v0.54: the client is not shown where `root` is on the server's disk,
    // and the grant a fix names works when it is pasted, wherever the
    // server runs (here, not in `root`).
    let root = temp_dir("relative");
    fs::create_dir_all(root.join("data/in")).unwrap();
    fs::write(root.join("data/in/notes.txt"), "inside").unwrap();
    let shown = lit(&root);
    let notes = quoted(&root.join("data/in/notes.txt"));
    let source =
        format!("@allow(read: \"data/in/\")\n\nmain {{\n    echo(read_file(\"{notes}\"))\n}}\n");
    let mut server = Server::ready();
    let result = server.call("sarfar_check", json!({"source": source, "root": shown}));
    // With the platform's separator, `data\in` on Windows (v0.55).
    let data_in = lit(&Path::new("data").join("in"));
    assert_eq!(structured(&result)["capabilities"][0]["path"], data_in);
    let refused = server.call("sarfar_run", json!({"source": source, "root": shown}));
    let diagnostic = first_diagnostic(&refused);
    assert_eq!(diagnostic["id"], "SFR-E0076");
    let fix = diagnostic["suggested_fix"].as_str().unwrap();
    let argument = format!("`\"allow_read\": [{}]`", json!(data_in));
    assert!(fix.contains(&argument), "{fix}");
    // The fix is JSON a client can paste as it is, on every platform: its
    // argument parses, and granting it starts the program.
    let pasted = fix
        .split('`')
        .nth(1)
        .map(|argument| format!("{{{argument}}}"))
        .unwrap();
    let pasted: Value = serde_json::from_str(&pasted).unwrap_or_else(|e| panic!("{pasted}: {e}"));
    let granted = server.call(
        "sarfar_run",
        json!({"source": source, "root": shown, "allow_read": pasted["allow_read"]}),
    );
    assert_eq!(granted["isError"], false, "{granted}");
    let text = refused["content"][0]["text"].as_str().unwrap();
    assert!(!text.contains(&shown), "{text}");
    // Pasting the fix: a relative directory is relative to `root`.
    let granted = server.call(
        "sarfar_run",
        json!({"source": source, "root": shown, "allow_read": ["data/in"]}),
    );
    assert_eq!(granted["isError"], false, "{granted}");
    assert_eq!(
        structured(&granted)["stdout"],
        "Result.Ok(value: \"inside\")\n"
    );
    // A directory that is not there, under `root` too.
    let missing = source.replace("data/in/", "nope/");
    let result = server.call("sarfar_run", json!({"source": missing, "root": shown}));
    let message = first_diagnostic(&result)["message"].as_str().unwrap();
    assert!(message.contains("`nope`"), "{message}");
    assert!(!message.contains(&shown), "{message}");
    // A link out of `root` is refused without saying where it leads. Only
    // on Unix: making a symbolic link on Windows needs administrator rights
    // or Developer Mode.
    #[cfg(unix)]
    {
        let outside = temp_dir("outside");
        std::os::unix::fs::symlink(&outside, root.join("away")).unwrap();
        let away = source.replace("data/in/", "away/");
        let result = server.call("sarfar_run", json!({"source": away, "root": shown}));
        let message = first_diagnostic(&result)["message"].as_str().unwrap();
        assert!(message.contains("outside `root`"), "{message}");
        assert!(!message.contains(&lit(&outside)), "{message}");
        let _ = fs::remove_dir_all(outside);
    }

    // sarfar_test: the report says the tests did not start, not that the
    // program did not check.
    let tests = format!(
        "@allow(read: \"data/in\")\n\ntest \"reads\" {{\n    assert(read_file(\"{notes}\").is_ok())\n}}\n"
    );
    let denied = server.call("sarfar_test", json!({"source": tests, "root": shown}));
    assert_eq!(denied["isError"], true);
    assert_eq!(structured(&denied)["status"], "does_not_start", "{denied}");
    assert_eq!(structured(&denied)["diagnostics"][0]["id"], "SFR-E0076");
    let text = denied["content"][0]["text"].as_str().unwrap();
    assert!(!text.contains(&shown), "{text}");
    let granted = server.call(
        "sarfar_test",
        json!({"source": tests, "root": shown, "allow_read": ["data/in"]}),
    );
    assert_eq!(structured(&granted)["status"], "ran", "{granted}");
    assert_eq!(structured(&granted)["passed"], 1, "{granted}");
    let broken = tests.replace("is_ok()", "nope()");
    let result = server.call("sarfar_test", json!({"source": broken, "root": shown}));
    assert_eq!(structured(&result)["status"], "does_not_check", "{result}");
    // The schema lists the field.
    let reply = server.request("tools/list", json!({}));
    let test_tool = &reply["result"]["tools"][2];
    assert_eq!(test_tool["name"], "sarfar_test");
    assert_eq!(
        test_tool["outputSchema"]["properties"]["status"]["enum"],
        json!([
            "ran",
            "cannot_be_read",
            "does_not_check",
            "does_not_start",
            // A call whose worker process was stopped (hard limits).
            "stopped"
        ])
    );
    server.finish();
    let _ = fs::remove_dir_all(root);
}

// ---------------------------------------------------------------- v0.57

const NAV_SOURCE: &str = "import \"lib/util.sfr\"

struct Point {
    x: int,
    y: int
}

impl Point {
    norm(self: &Point) -> int {
        return self.x + self.y
    }
}

const LIMIT := 10

main {
    p := Point(x: 1, y: 2)
    total := double(p.norm()) + LIMIT
    echo(total)
}
";

const UTIL: &str = "double(n: int) -> int {\n    return n * 2\n}\n\nquad(n: int) -> int {\n    return double(double(n))\n}\n";

/// The 1-based line and column of the `nth` occurrence of `needle` in
/// `text`, moved `offset` scalars into it.
fn line_column(text: &str, needle: &str, nth: usize, offset: u32) -> (u32, u32) {
    let index = text.match_indices(needle).nth(nth).expect(needle).0;
    let before = &text[..index];
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap().chars().count() as u32 + 1;
    (line, column + offset)
}

/// `arguments` with the position of `needle` in `NAV_SOURCE` added.
fn at(mut arguments: Value, needle: &str, nth: usize, offset: u32) -> Value {
    let (line, column) = line_column(NAV_SOURCE, needle, nth, offset);
    arguments["line"] = json!(line);
    arguments["column"] = json!(column);
    arguments
}

fn nav_project(label: &str) -> PathBuf {
    let root = temp_dir(label);
    fs::create_dir_all(root.join("lib")).unwrap();
    fs::write(root.join("lib").join("util.sfr"), UTIL).unwrap();
    root
}

#[test]
fn symbols_list_the_declarations_with_their_signatures() {
    let root = nav_project("symbols");
    let mut server = Server::ready();
    let result = server.call(
        "sarfar_symbols",
        json!({"source": NAV_SOURCE, "path": "main.sfr", "root": lit(&root)}),
    );
    assert_eq!(result["isError"], false, "{result}");
    let out = structured(&result);
    assert_eq!(out["ok"], true);
    assert_eq!(out["diagnostics"], json!([]));
    let symbols = out["symbols"].as_array().unwrap();
    let top: Vec<(&str, &str, &str)> = symbols
        .iter()
        .map(|s| {
            (
                s["name"].as_str().unwrap(),
                s["kind"].as_str().unwrap(),
                s["signature"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        top,
        [
            ("Point", "struct", "struct Point"),
            ("impl Point", "impl", "impl Point"),
            ("LIMIT", "constant", "const LIMIT: int"),
            ("main", "main", "main"),
        ]
    );
    let norm = &symbols[1]["children"][0];
    assert_eq!(norm["name"], "norm");
    assert_eq!(norm["kind"], "method");
    assert_eq!(norm["signature"], "norm(self: &Point) -> int");
    assert_eq!(norm["file"], "main.sfr");
    let (line, column) = line_column(NAV_SOURCE, "norm", 0, 0);
    assert_eq!(
        norm["name_span"],
        json!({"start": {"line": line, "column": column}, "end": {"line": line, "column": column + 4}})
    );
    assert_eq!(symbols[0]["children"][1]["signature"], "y: int");
    assert_eq!(symbols[0]["span"]["start"], json!({"line": 3, "column": 1}));

    // An alias lists the `pub` items it reaches, in their file, relative to
    // `root`; `files` gives an unsaved version of that file.
    let source = "import \"lib/shapes.sfr\" as shapes\n\nmain {\n    echo(shapes.area(2))\n}\n";
    let shapes = "pub area(side: int) -> int {\n    return side * side\n}\n\nhelper() -> int {\n    return 1\n}\n";
    let result = server.call(
        "sarfar_symbols",
        json!({"source": source, "root": lit(&root), "files": {"lib/shapes.sfr": shapes}}),
    );
    let module = &structured(&result)["symbols"][0];
    assert_eq!(module["kind"], "module", "{result}");
    assert_eq!(module["signature"], "import \"lib/shapes.sfr\" as shapes");
    assert_eq!(module["file"], "<source>");
    let reached = &module["children"];
    assert_eq!(reached.as_array().unwrap().len(), 1, "{result}");
    assert_eq!(reached[0]["name"], "shapes.area");
    assert_eq!(reached[0]["signature"], "pub area(side: int) -> int");
    assert_eq!(
        reached[0]["file"],
        lit(&Path::new("lib").join("shapes.sfr"))
    );
    assert_eq!(
        reached[0]["name_span"]["start"],
        json!({"line": 1, "column": 5})
    );

    // A source that does not parse has no symbols, and says why.
    let result = server.call(
        "sarfar_symbols",
        json!({"source": "main {\n    x := (\n}\n"}),
    );
    assert_eq!(result["isError"], true, "{result}");
    let out = structured(&result);
    assert_eq!(out["ok"], false);
    assert_eq!(out["symbols"], json!([]));
    assert!(out["diagnostics"][0]["id"]
        .as_str()
        .unwrap()
        .starts_with("SFR-E"));
    // A position is not an argument of this tool.
    let text = argument_error(&server.call("sarfar_symbols", json!({"source": "", "line": 1})));
    assert!(text.contains("`line`"), "{text}");
    server.finish();
    let _ = fs::remove_dir_all(root);
}

#[test]
fn type_at_gives_the_type_under_a_position() {
    let root = nav_project("type");
    let mut server = Server::ready();
    let args = json!({"source": NAV_SOURCE, "root": lit(&root)});
    let result = server.call("sarfar_type_at", at(args.clone(), "LIMIT\n", 0, 2));
    assert_eq!(result["isError"], false, "{result}");
    let out = structured(&result);
    assert_eq!(out["found"], true, "{result}");
    assert_eq!(out["type"], "int");
    let (line, column) = line_column(NAV_SOURCE, "LIMIT\n", 0, 0);
    assert_eq!(
        out["span"],
        json!({"start": {"line": line, "column": column}, "end": {"line": line, "column": column + 5}})
    );
    assert_eq!(out["diagnostics"], json!([]));
    let result = server.call("sarfar_type_at", at(args.clone(), "p.norm", 0, 0));
    assert_eq!(structured(&result)["type"], "Point", "{result}");
    // Nothing typed there: not found, and not an error.
    let result = server.call("sarfar_type_at", at(args.clone(), "struct", 0, 0));
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(
        structured(&result),
        &json!({"found": false, "type": null, "span": null, "diagnostics": []})
    );
    // Without `root` the import fails: that is why nothing is found.
    let result = server.call(
        "sarfar_type_at",
        at(json!({"source": NAV_SOURCE}), "LIMIT\n", 0, 0),
    );
    assert_eq!(result["isError"], true, "{result}");
    assert_eq!(structured(&result)["found"], false);
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0051");
    // A position is required, and counts from 1.
    for bad in [
        json!({"source": NAV_SOURCE, "line": 1}),
        json!({"source": NAV_SOURCE, "line": 0, "column": 1}),
        json!({"source": NAV_SOURCE, "line": 1, "column": "2"}),
    ] {
        let text = argument_error(&server.call("sarfar_type_at", bad));
        assert!(text.contains("from 1"), "{text}");
    }
    server.finish();
    let _ = fs::remove_dir_all(root);
}

#[test]
fn definition_goes_to_the_declaration_in_the_source_or_under_root() {
    let root = nav_project("definition");
    let mut server = Server::ready();
    let args = json!({"source": NAV_SOURCE, "path": "main.sfr", "root": lit(&root)});
    let definition = |server: &mut Server, needle: &str, nth: usize| {
        let result = server.call("sarfar_definition", at(args.clone(), needle, nth, 0));
        assert_eq!(result["isError"], false, "{result}");
        structured(&result).clone()
    };
    // In the source: a method, a constant, a local.
    let out = definition(&mut server, "norm()", 0);
    assert_eq!(out["found"], true, "{out}");
    let (line, column) = line_column(NAV_SOURCE, "norm(self", 0, 0);
    assert_eq!(
        out["definition"],
        json!({"file": "main.sfr", "span": {"start": {"line": line, "column": column}, "end": {"line": line, "column": column + 4}}})
    );
    let out = definition(&mut server, "LIMIT\n", 0);
    assert_eq!(
        out["definition"]["span"]["start"],
        json!({"line": 14, "column": 7})
    );
    let out = definition(&mut server, "total)", 0);
    assert_eq!(out["definition"]["span"]["start"]["line"], 18);
    // In an imported file, named relative to `root`.
    let out = definition(&mut server, "double(p", 0);
    assert_eq!(
        out["definition"],
        json!({"file": lit(&Path::new("lib").join("util.sfr")), "span": {"start": {"line": 1, "column": 1}, "end": {"line": 1, "column": 7}}})
    );
    // A built-in and a keyword have no declaration in a file.
    let out = definition(&mut server, "echo", 0);
    assert_eq!(
        out,
        json!({"found": false, "definition": null, "diagnostics": []})
    );
    // `files`: the imported file as the agent has it, unsaved.
    let edited = format!("\n\n{UTIL}");
    let result = server.call(
        "sarfar_definition",
        at(
            json!({"source": NAV_SOURCE, "root": lit(&root), "files": {"lib/util.sfr": edited}}),
            "double(p",
            0,
            0,
        ),
    );
    assert_eq!(
        structured(&result)["definition"]["span"]["start"],
        json!({"line": 3, "column": 1}),
        "{result}"
    );
    server.finish();
    let _ = fs::remove_dir_all(root);
}

#[test]
fn references_list_every_use_with_or_without_the_declaration() {
    let root = nav_project("references");
    let mut server = Server::ready();
    let args = json!({"source": NAV_SOURCE, "path": "main.sfr", "root": lit(&root)});
    let util = lit(&Path::new("lib").join("util.sfr"));
    let starts = |result: &Value| -> Vec<(String, u32, u32)> {
        structured(result)["references"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    r["file"].as_str().unwrap().to_string(),
                    r["span"]["start"]["line"].as_u64().unwrap() as u32,
                    r["span"]["start"]["column"].as_u64().unwrap() as u32,
                )
            })
            .collect()
    };
    // `double`: used in the source and twice in the file that declares it.
    let result = server.call("sarfar_references", at(args.clone(), "double(p", 0, 0));
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(
        starts(&result),
        [
            ("main.sfr".to_string(), 18, 14),
            (util.clone(), 1, 1),
            (util.clone(), 6, 12),
            (util.clone(), 6, 19),
        ]
    );
    let mut without = at(args.clone(), "double(p", 0, 0);
    without["include_declaration"] = json!(false);
    let result = server.call("sarfar_references", without);
    assert_eq!(starts(&result).len(), 3, "{result}");
    assert!(!starts(&result).contains(&(util.clone(), 1, 1)));
    // A field, by its uses in literals, after a dot, and its declaration.
    let result = server.call("sarfar_references", at(args.clone(), "x: int", 0, 0));
    assert_eq!(
        starts(&result),
        [
            ("main.sfr".to_string(), 4, 5),
            ("main.sfr".to_string(), 10, 21),
            ("main.sfr".to_string(), 17, 16),
        ]
    );
    // Nothing there: no references, and not an error.
    let result = server.call("sarfar_references", at(args.clone(), "struct", 0, 0));
    assert_eq!(
        structured(&result),
        &json!({"references": [], "diagnostics": []})
    );
    let mut bad = at(args, "double(p", 0, 0);
    bad["include_declaration"] = json!("yes");
    let text = argument_error(&server.call("sarfar_references", bad));
    assert!(text.contains("include_declaration"), "{text}");
    server.finish();
    let _ = fs::remove_dir_all(root);
}

#[test]
fn navigation_tools_never_read_outside_root() {
    // v0.44's `root` rule for the v0.57 tools: imports, and the paths of
    // `files`, must stay inside `root`, after `..` and links. A refused
    // import is a diagnostic; a refused `files` path is a bad argument.
    let dir = temp_dir("nav-root");
    let root = dir.join("app");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        dir.join("secret.sfr"),
        "secret_value() -> int {\n    return 4242\n}\n",
    )
    .unwrap();
    let mut server = Server::ready();
    let escape = "import \"../secret.sfr\"\n\nmain {\n    echo(secret_value())\n}\n";
    let (line, column) = line_column(escape, "secret_value()", 0, 0);
    for tool in ["sarfar_definition", "sarfar_type_at", "sarfar_references"] {
        let result = server.call(
            tool,
            json!({"source": escape, "root": lit(&root), "line": line, "column": column}),
        );
        assert_eq!(result["isError"], true, "{tool}: {result}");
        let diag = first_diagnostic(&result);
        assert_eq!(diag["id"], "SFR-E0051", "{tool}: {result}");
        assert!(
            diag["message"].as_str().unwrap().contains("outside"),
            "{diag}"
        );
        assert!(!result.to_string().contains("4242"), "{tool}: {result}");
    }
    let result = server.call(
        "sarfar_symbols",
        json!({"source": escape, "root": lit(&root)}),
    );
    assert_eq!(result["isError"], false, "{result}");
    assert!(!result.to_string().contains("4242"), "{result}");
    // `files` paths: relative to `root` and inside it.
    let outside = vec![
        "../secret.sfr".to_string(),
        lit(&dir.join("secret.sfr")),
        String::new(),
    ];
    // A link inside `root` to a directory outside it. Unix only: making a
    // symbolic link on Windows needs administrator rights or Developer Mode.
    #[cfg(unix)]
    let outside = {
        std::os::unix::fs::symlink(&dir, root.join("up")).unwrap();
        let mut outside = outside;
        outside.push("up/secret.sfr".to_string());
        let through = "import \"up/secret.sfr\"\n\nmain {\n    echo(secret_value())\n}\n";
        let result = server.call(
            "sarfar_definition",
            json!({"source": through, "root": lit(&root), "line": line, "column": column}),
        );
        assert_eq!(first_diagnostic(&result)["id"], "SFR-E0051", "{result}");
        assert!(!result.to_string().contains("4242"), "{result}");
        outside
    };
    for path in outside {
        for tool in ["sarfar_symbols", "sarfar_definition"] {
            let result = server.call(
                tool,
                json!({"source": escape, "root": lit(&root), "line": 1, "column": 1, "files": {path.clone(): "x() -> int {\n    return 1\n}\n"}})
                .as_object()
                .map(|args| {
                    let mut args = args.clone();
                    if tool == "sarfar_symbols" {
                        args.remove("line");
                        args.remove("column");
                    }
                    Value::Object(args)
                })
                .unwrap(),
            );
            let text = argument_error(&result);
            assert!(text.contains("outside `root`"), "{tool} {path:?}: {text}");
        }
    }
    // A file of `files` is read with its imports confined to its own
    // directory, inside `root`: one that imports from outside is not
    // searched, and the file outside is not read.
    fs::create_dir_all(root.join("lib")).unwrap();
    fs::write(root.join("lib").join("util.sfr"), UTIL).unwrap();
    fs::write(
        dir.join("user.sfr"),
        "import \"app/lib/util.sfr\"\n\nsecret_user() -> int {\n    return double(4242)\n}\n",
    )
    .unwrap();
    let references = |server: &mut Server, other: &str| {
        let result = server.call(
            "sarfar_references",
            at(
                json!({"source": NAV_SOURCE, "path": "main.sfr", "root": lit(&root), "files": {"other.sfr": other}}),
                "double(p",
                0,
                0,
            ),
        );
        assert!(!result.to_string().contains("4242"), "{result}");
        let files: Vec<String> = structured(&result)["references"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["file"].as_str().unwrap().to_string())
            .collect();
        files
    };
    let inside = "import \"lib/util.sfr\"\n\nmain {\n    echo(double(1))\n}\n";
    let files = references(&mut server, inside);
    assert_eq!(files.len(), 5, "{files:?}");
    assert!(files.contains(&"other.sfr".to_string()), "{files:?}");
    let escaping = "import \"../user.sfr\"\nimport \"lib/util.sfr\"\n\nmain {\n    echo(double(secret_user()))\n}\n";
    let files = references(&mut server, escaping);
    assert_eq!(files.len(), 4, "{files:?}");
    assert!(files.iter().all(|f| !f.contains("user")), "{files:?}");
    // `files` needs `root`, and is an object of texts.
    let text = argument_error(&server.call(
        "sarfar_symbols",
        json!({"source": escape, "files": {"util.sfr": "x"}}),
    ));
    assert!(text.contains("needs `root`"), "{text}");
    let text = argument_error(&server.call(
        "sarfar_symbols",
        json!({"source": escape, "root": lit(&root), "files": {"util.sfr": 1}}),
    ));
    assert!(text.contains("util.sfr"), "{text}");
    server.finish();
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn the_symbol_tools_know_dyn_types_and_calls() {
    // Added at integration with v0.56: `dyn` types in signatures, the type
    // of a `dyn` value, and a method called on one, whose declaration is
    // the trait's and whose uses include the call.
    let source = "trait Shape {\n    area(self: &Self) -> int\n}\n\nstruct Circle {\n    r: int\n}\n\nimpl Shape for Circle {\n    area(self: &Circle) -> int {\n        return 3 * self.r * self.r\n    }\n}\n\ntotal(shapes: &[dyn Shape]) -> int {\n    mut sum := 0\n    for s in &shapes {\n        sum = sum + s.area()\n    }\n    return sum\n}\n\nmain {\n    xs: [dyn Shape] := [Circle(r: 1)]\n    echo(total(&xs))\n}\n";
    let position = |needle: &str, offset: u32| {
        let index = source.find(needle).expect(needle);
        let before = &source[..index];
        let line = before.matches('\n').count() as u32 + 1;
        let column = before.rsplit('\n').next().unwrap().chars().count() as u32 + 1 + offset;
        json!({"source": source, "line": line, "column": column})
    };
    let mut server = Server::ready();
    let result = server.call("sarfar_symbols", json!({"source": source}));
    let symbols = structured(&result)["symbols"].clone();
    let total = symbols
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "total")
        .unwrap();
    assert_eq!(total["signature"], "total(shapes: &[dyn Shape]) -> int");
    let result = server.call("sarfar_type_at", position("s.area()", 0));
    assert_eq!(structured(&result)["type"], "dyn Shape", "{result}");
    let result = server.call("sarfar_type_at", position("xs))", 0));
    assert_eq!(structured(&result)["type"], "[dyn Shape]", "{result}");
    // Definition of `area` in `s.area()`: the trait's method, line 2.
    let result = server.call("sarfar_definition", position("s.area()", 2));
    assert_eq!(
        structured(&result)["definition"]["span"]["start"],
        json!({"line": 2, "column": 5}),
        "{result}"
    );
    // Its uses include the call through `dyn`, on line 18.
    let result = server.call("sarfar_references", position("area(self: &Self)", 0));
    let lines: Vec<u64> = structured(&result)["references"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["span"]["start"]["line"].as_u64().unwrap())
        .collect();
    assert!(lines.contains(&18), "{result}");
    server.finish();
}

#[test]
fn check_reports_formatting_arguments_out_of_range() {
    // v0.61 through `sarfar mcp`: the same JSON as `sarfar check`.
    let src = "main {\n    echo(to_fixed(2.5d, 2))\n    echo(to_base(255, 40))\n}\n";
    let dir = temp_dir("bad-base");
    let file = dir.join("base.sfr");
    fs::write(&file, src).unwrap();
    let cli = cli_json(&["check", &lit(&file), "--output", "json"]);
    let mut server = Server::ready();
    let result = server.call("sarfar_check", json!({"source": src, "path": lit(&file)}));
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result), &cli);
    let d = first_diagnostic(&result);
    assert_eq!(d["id"], "SFR-E0087");
    assert_eq!(d["category"], "type");
    assert_eq!(d["span"]["start"], json!({"line": 3, "column": 23}));
    assert_eq!(d["expected_type"], "base from 2 to 36");
    let result = server.call("sarfar_explain", json!({"id": "SFR-E0087"}));
    assert_eq!(result["isError"], false);
    let markdown = structured(&result)["markdown"].as_str().unwrap();
    assert!(markdown.starts_with("### SFR-E0087 — "), "{markdown}");
    // With a base in range, the program checks and runs.
    let fixed = src.replace("40", "16");
    let result = server.call("sarfar_run", json!({"source": fixed}));
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(structured(&result)["stdout"], "2.50\nff\n");
    server.finish();
}

#[test]
fn check_reports_open_ranges_and_zero_steps() {
    // v0.58 through `sarfar mcp`: the same JSON as `sarfar check`.
    let src = "main {\n    evens := step(0..10, 2)\n    echo(evens)\n    echo(step(0..10, 0))\n}\n";
    let dir = temp_dir("zero-step");
    let file = dir.join("zero.sfr");
    fs::write(&file, src).unwrap();
    let cli = cli_json(&["check", &lit(&file), "--output", "json"]);
    let mut server = Server::ready();
    let result = server.call("sarfar_check", json!({"source": src, "path": lit(&file)}));
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result), &cli);
    let d = first_diagnostic(&result);
    assert_eq!(d["id"], "SFR-E0082");
    assert_eq!(d["category"], "type");
    assert_eq!(d["span"]["start"], json!({"line": 4, "column": 22}));
    let result = server.call(
        "sarfar_check",
        json!({"source": "main {\n    r := 10..\n    echo(r)\n}\n"}),
    );
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0082", "{result}");
    let result = server.call("sarfar_explain", json!({"id": "SFR-E0082"}));
    assert_eq!(result["isError"], false);
    let markdown = structured(&result)["markdown"].as_str().unwrap();
    assert!(markdown.starts_with("### SFR-E0082 — "), "{markdown}");
    // Without the zero step, the program checks and runs.
    let fixed = src.replace("    echo(step(0..10, 0))\n", "");
    let result = server.call("sarfar_run", json!({"source": fixed}));
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(structured(&result)["stdout"], "step(0..10, 2)\n");
    server.finish();
}

/// A package in `root`: `app`, with `geo` in `app/vendor/geo`, or, with
/// `outside`, beside it in `../geo`.
fn package_root(label: &str, outside: bool) -> (PathBuf, PathBuf) {
    let dir = temp_dir(label);
    let geo = if outside {
        dir.join("geo")
    } else {
        dir.join("app").join("vendor").join("geo")
    };
    fs::create_dir_all(&geo).unwrap();
    fs::write(
        geo.join("sarfar.toml"),
        "[package]\nname = \"geo\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        geo.join("shapes.sfr"),
        "pub struct Disk {\n    r: int\n}\n\npub area(d: &Disk) -> int {\n    return 3 * d.r * d.r\n}\n",
    )
    .unwrap();
    let app = dir.join("app");
    fs::create_dir_all(&app).unwrap();
    let path = if outside { "../geo" } else { "vendor/geo" };
    fs::write(
        app.join("sarfar.toml"),
        format!("[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\ngeo = {{ path = \"{path}\" }}\n"),
    )
    .unwrap();
    (dir, app)
}

const USES_GEO: &str = "import \"geo:shapes.sfr\" as shapes\n\nmain {\n    d := shapes.Disk(r: 2)\n    echo(shapes.area(&d))\n}\n";

#[test]
fn a_package_root_uses_its_manifest_and_reports_the_lock_without_writing_it() {
    // v0.59.
    let (dir, app) = package_root("package", false);
    let mut server = Server::ready();
    let run = server.call("sarfar_run", json!({"source": USES_GEO, "root": lit(&app)}));
    assert_eq!(run["isError"], false, "{run}");
    let out = structured(&run);
    assert_eq!(out["stdout"], "12\n", "{run}");
    assert_eq!(out["lock"]["status"], "missing", "{run}");
    assert_eq!(out["lock"]["file"], "sarfar.lock");
    let message = out["lock"]["message"].as_str().unwrap();
    assert!(message.contains("`sarfar lock`"), "{message}");
    assert!(
        !app.join("sarfar.lock").exists(),
        "the server wrote the lock"
    );
    // Written by the CLI, it is current: no `lock` in any result.
    let locked = Command::new(env!("CARGO_BIN_EXE_sarfar"))
        .arg("lock")
        .current_dir(&app)
        .output()
        .unwrap();
    assert!(locked.status.success());
    let check = server.call(
        "sarfar_check",
        json!({"source": USES_GEO, "root": lit(&app)}),
    );
    assert_eq!(check["isError"], false, "{check}");
    assert!(structured(&check).get("lock").is_none(), "{check}");
    // A dependency changes: stale, and still not written.
    let shapes = app.join("vendor").join("geo").join("shapes.sfr");
    let changed = fs::read_to_string(&shapes).unwrap().replace("3 *", "4 *");
    fs::write(&shapes, changed).unwrap();
    let before = fs::read_to_string(app.join("sarfar.lock")).unwrap();
    let tests = "import \"geo:shapes.sfr\" as shapes\n\ntest \"area\" {\n    d := shapes.Disk(r: 1)\n    assert_eq(shapes.area(&d), 4)\n}\n";
    let test = server.call("sarfar_test", json!({"source": tests, "root": lit(&app)}));
    let out = structured(&test);
    assert_eq!(out["passed"], 1, "{test}");
    assert_eq!(out["lock"]["status"], "stale", "{test}");
    assert!(
        out["lock"]["message"]
            .as_str()
            .unwrap()
            .contains("`geo`: its files changed"),
        "{test}"
    );
    assert_eq!(fs::read_to_string(app.join("sarfar.lock")).unwrap(), before);
    // An unknown dependency is SFR-E0084, as from the CLI.
    let unknown = USES_GEO.replace("geo:", "geom:");
    let check = server.call(
        "sarfar_check",
        json!({"source": unknown, "root": lit(&app)}),
    );
    assert_eq!(first_diagnostic(&check)["id"], "SFR-E0084", "{check}");
    // Without `root`, no manifest is read, and the import is refused.
    let check = server.call("sarfar_check", json!({"source": USES_GEO}));
    assert_eq!(first_diagnostic(&check)["id"], "SFR-E0051", "{check}");
    for (id, title) in [
        ("SFR-E0083", "invalid `sarfar.toml`"),
        ("SFR-E0084", "dependency problem"),
    ] {
        let result = server.call("sarfar_explain", json!({"id": id}));
        let out = structured(&result);
        assert_eq!(out["title"], title, "{result}");
        assert!(out["markdown"]
            .as_str()
            .unwrap()
            .contains("Category `package`"));
        assert_eq!(DIAGNOSTICS_MD.matches(&format!("### {id} ")).count(), 1);
    }
    server.finish();
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_dependency_outside_root_is_refused_and_nothing_outside_is_read() {
    let (dir, app) = package_root("outside", true);
    let mut server = Server::ready();
    for tool in ["sarfar_check", "sarfar_run", "sarfar_test"] {
        let result = server.call(tool, json!({"source": USES_GEO, "root": lit(&app)}));
        assert_eq!(result["isError"], true, "{result}");
        let d = first_diagnostic(&result);
        assert_eq!(d["id"], "SFR-E0084", "{result}");
        assert_eq!(d["file"], "sarfar.toml", "{result}");
        let message = d["message"].as_str().unwrap();
        assert!(message.contains("`../geo`, is outside `root`"), "{message}");
        assert!(!message.contains(&lit(&dir)), "{message}");
        assert!(d["suggested_fix"].as_str().unwrap().contains("vendor/geo"));
        assert!(structured(&result).get("lock").is_none(), "{result}");
    }
    // A manifest with errors is SFR-E0083, shown relative to root.
    fs::write(app.join("sarfar.toml"), "[package]\nname = \"app\"\n").unwrap();
    let result = server.call(
        "sarfar_check",
        json!({"source": USES_GEO, "root": lit(&app)}),
    );
    let d = first_diagnostic(&result);
    assert_eq!(d["id"], "SFR-E0083", "{result}");
    assert_eq!(d["file"], "sarfar.toml");
    server.finish();
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_read_outside_a_list_grant_names_the_argument_that_was_given() {
    // v0.59 fix: the refusal said the `allow_read` argument was needed when
    // one had been passed.
    let dir = temp_dir("list-grant");
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::create_dir_all(dir.join("other")).unwrap();
    fs::write(dir.join("other").join("x.txt"), "x").unwrap();
    let source = "main {\n    echo(read_file(\"other/x.txt\"))\n}\n";
    let mut server = Server::ready();
    let result = server.call(
        "sarfar_run",
        json!({"source": source, "root": lit(&dir), "allow_read": ["data"]}),
    );
    let stdout = structured(&result)["stdout"].as_str().unwrap().to_string();
    assert!(
        stdout.contains(
            "is outside the directories the `allow_read` argument of the tool call grants (`data`)"
        ),
        "{stdout}"
    );
    assert!(
        !stdout.contains("needs the `allow_read` argument"),
        "{stdout}"
    );
    assert!(!stdout.contains(&lit(&dir)), "{stdout}");
    // Without a grant, the wording is the one of v0.47.
    let result = server.call("sarfar_run", json!({"source": source, "root": lit(&dir)}));
    let stdout = structured(&result)["stdout"].as_str().unwrap().to_string();
    assert!(
        stdout.contains("needs the `allow_read` argument"),
        "{stdout}"
    );
    server.finish();
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn the_symbol_tools_reach_a_dependency_inside_root_and_nothing_outside() {
    // Added at integration with v0.57: the outline shows a dependency
    // import as written, and its items and the declarations it leads to
    // are files under `root`, named from it. A dependency outside `root`
    // is never read: the outline lists the import with nothing under it,
    // and the position tools say why, with SFR-E0084.
    let source = "import \"geo:shapes.sfr\" as shapes\n\nmain {\n    d := shapes.Disk(r: 2)\n    echo(shapes.area(&d))\n}\n";
    let column = source.lines().nth(4).unwrap().find("area").unwrap() as u32 + 1;
    for outside in [false, true] {
        let (dir, app) = package_root("symbols", outside);
        let mut server = Server::ready();
        let result = server.call(
            "sarfar_symbols",
            json!({"source": source, "path": "main.sfr", "root": lit(&app)}),
        );
        let module = structured(&result)["symbols"][0].clone();
        assert_eq!(module["signature"], "import \"geo:shapes.sfr\" as shapes");
        let children: Vec<(Value, Value)> = module["children"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| (c["name"].clone(), c["file"].clone()))
            .collect();
        let result = server.call(
            "sarfar_definition",
            json!({"source": source, "path": "main.sfr", "root": lit(&app), "line": 5, "column": column}),
        );
        let found = structured(&result);
        if outside {
            assert!(children.is_empty(), "{module}");
            assert_eq!(found["found"], false, "{result}");
            assert_eq!(first_diagnostic(&result)["id"], "SFR-E0084", "{result}");
            assert!(!result.to_string().contains(&lit(&dir)), "{result}");
        } else {
            // Shown relative to `root`, with the platform's separator (v0.55).
            let shapes = std::path::Path::new("vendor")
                .join("geo")
                .join("shapes.sfr")
                .display()
                .to_string();
            assert_eq!(
                children,
                [
                    (json!("shapes.Disk"), json!(shapes)),
                    (json!("shapes.area"), json!(shapes)),
                ]
            );
            assert_eq!(found["found"], true, "{result}");
            assert_eq!(found["definition"]["file"], json!(shapes));
            assert_eq!(found["definition"]["span"]["start"]["line"], 5);
        }
        server.finish();
        let _ = fs::remove_dir_all(dir);
    }
}

#[test]
fn symbols_report_a_dependency_outside_root_and_still_list_the_file() {
    // v0.63: `sarfar_symbols` said nothing when the program could not load,
    // while the position tools said SFR-E0084. It lists the file's own
    // symbols and gives the same diagnostic.
    let source = "import \"geo:shapes.sfr\" as shapes\n\nlocal() -> int {\n    return 1\n}\n\nmain {\n    echo(local())\n}\n";
    let (dir, app) = package_root("symbols-outside", true);
    let mut server = Server::ready();
    let result = server.call(
        "sarfar_symbols",
        json!({"source": source, "path": "main.sfr", "root": lit(&app)}),
    );
    let out = structured(&result);
    assert_eq!(out["ok"], true, "{result}");
    assert_eq!(result["isError"], false, "{result}");
    let names: Vec<&str> = out["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["shapes", "local", "main"], "{result}");
    let diagnostics = out["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 1, "{result}");
    assert_eq!(diagnostics[0]["id"], "SFR-E0084");
    // The same diagnostic as `sarfar_definition` gives.
    let definition = server.call(
        "sarfar_definition",
        json!({"source": source, "path": "main.sfr", "root": lit(&app), "line": 8, "column": 10}),
    );
    let same = &structured(&definition)["diagnostics"][0];
    assert_eq!(&diagnostics[0], same, "{definition}");
    assert!(!result.to_string().contains(&lit(&dir)), "{result}");
    // Inside `root`, nothing to report.
    let (inside_dir, inside) = package_root("symbols-inside", false);
    let result = server.call(
        "sarfar_symbols",
        json!({"source": source, "path": "main.sfr", "root": lit(&inside)}),
    );
    assert_eq!(structured(&result)["diagnostics"], json!([]), "{result}");
    // v0.63, as for the CLI: a package with no dependency has nothing to
    // lock, so a missing lock is not reported.
    let geo = inside.join("vendor").join("geo");
    let check = server.call(
        "sarfar_check",
        json!({"source": "main {\n    echo(1)\n}\n", "root": lit(&geo)}),
    );
    assert_eq!(check["isError"], false, "{check}");
    assert!(structured(&check).get("lock").is_none(), "{check}");
    server.finish();
    let _ = fs::remove_dir_all(dir);
    let _ = fs::remove_dir_all(inside_dir);
}

#[test]
fn the_v0_64_gap_fixes_reach_the_tools() {
    let dir = temp_dir("gaps64");
    fs::write(
        dir.join("inner.sfr"),
        "pub struct Point {\n    x: int\n}\n\npub tally(n: int) -> int {\n    return n\n}\n",
    )
    .unwrap();
    let mut server = Server::ready();
    // A listed type is named as the source names it.
    let named = "import \"inner.sfr\" (Point as P)\n\nmain {\n    p: P := 1\n    q := P(x: 2)\n    echo(q.x)\n}\n";
    let result = server.call("sarfar_check", json!({"source": named, "root": lit(&dir)}));
    let diag = first_diagnostic(&result);
    assert_eq!(diag["message"], "type mismatch: expected `P`, found `int`");
    assert_eq!(diag["expected_type"], "P");
    let result = server.call(
        "sarfar_type_at",
        json!({"source": named, "root": lit(&dir), "line": 6, "column": 10}),
    );
    assert_eq!(structured(&result)["type"], "P", "{result}");
    // A listed name that is a built-in: SFR-E0085 alone.
    let clash = "import \"inner.sfr\" (tally as len)\n\nmain {\n    echo(len(3))\n}\n";
    let result = server.call("sarfar_check", json!({"source": clash, "root": lit(&dir)}));
    let diagnostics = structured(&result)["diagnostics"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(diagnostics.len(), 1, "{result}");
    assert_eq!(diagnostics[0]["id"], "SFR-E0085");
    // A missing tuple case has its own field; `actual_type` is kept.
    let tuple = "main {\n    t := (true, false)\n    match t {\n        (true, _) {\n            echo(1)\n        }\n    }\n}\n";
    let result = server.call("sarfar_check", json!({"source": tuple}));
    let diag = first_diagnostic(&result);
    assert_eq!(diag["id"], "SFR-E0044");
    assert_eq!(diag["missing_case"], "(false, _)");
    assert_eq!(diag["actual_type"], "(false, _)");
    // A library checks; running it still needs `main`.
    let lib = "pub add(a: int, b: int) -> int {\n    return a + b\n}\n";
    let result = server.call("sarfar_check", json!({"source": lib}));
    assert_eq!(structured(&result)["ok"], true, "{result}");
    let result = server.call("sarfar_run", json!({"source": lib}));
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0013", "{result}");
    // Symbols of a source with an open range as a value.
    let range =
        "pub add(a: int) -> int {\n    return a\n}\n\nmain {\n    r := 1..\n    echo(r)\n}\n";
    let result = server.call("sarfar_symbols", json!({"source": range}));
    let out = structured(&result);
    assert_eq!(out["ok"], true, "{result}");
    let names: Vec<&str> = out["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["add", "main"], "{result}");
    // With the reason the program does not load, as for an import (v0.63).
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(out["diagnostics"][0]["id"], "SFR-E0082", "{result}");
    server.finish();
    let _ = fs::remove_dir_all(dir);
}

// ------------------------------------------------ v0.67: the environment

#[test]
fn the_servers_environment_reaches_a_program_only_through_allow_env() {
    // The server is started with a variable only this test knows; a
    // program reads it only when the call grants it.
    let here = std::env::current_dir().unwrap();
    let mut server = Server::start_with(&here, &[("SARFAR_V067_SERVER_SECRET", "s3cret")]);
    let reply = server.request(
        "initialize",
        json!({"protocolVersion": LATEST_LEGACY, "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}),
    );
    assert!(reply.get("result").is_some(), "{reply}");
    let plain = "main {\n    echo(\"started\")\n    echo(env(\"SARFAR_V067_SERVER_SECRET\"))\n}\n";
    for grant in [json!(null), json!(false), json!([])] {
        let mut arguments = json!({"source": plain});
        if !grant.is_null() {
            arguments["allow_env"] = grant;
        }
        let result = server.call("sarfar_run", arguments);
        assert_eq!(result["isError"], true, "{result}");
        let text = result.to_string();
        assert!(!text.contains("s3cret"), "{text}");
        assert_eq!(structured(&result)["stdout"], "started\n");
        let d = first_diagnostic(&result);
        assert_eq!(d["id"], "SFR-E0094", "{result}");
        assert_eq!(d["category"], "capability");
        let message = d["message"].as_str().unwrap();
        assert!(message.contains("`allow_env`"), "{message}");
        assert!(!message.contains("--allow"), "{message}");
        let fix = d["suggested_fix"].as_str().unwrap();
        assert!(
            fix.contains("`\"allow_env\": [\"SARFAR_V067_SERVER_SECRET\"]`"),
            "{fix}"
        );
    }
    for grant in [json!(true), json!(["SARFAR_V067_SERVER_SECRET"])] {
        let result = server.call("sarfar_run", json!({"source": plain, "allow_env": grant}));
        assert_eq!(result["isError"], false, "{result}");
        assert_eq!(
            structured(&result)["stdout"],
            "started\nOption.Some(value: \"s3cret\")\n"
        );
    }
    // Another name is not this one.
    let result = server.call(
        "sarfar_run",
        json!({"source": plain, "allow_env": ["SARFAR_V067_OTHER"]}),
    );
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0094");
    assert!(!result.to_string().contains("s3cret"));

    // Declarations: compared with `allow_env` before the program starts.
    let declared = "@allow(env: \"SARFAR_V067_SERVER_SECRET\")\n\nmain {\n    echo(env(\"SARFAR_V067_SERVER_SECRET\").is_some())\n}\n";
    let result = server.call("sarfar_run", json!({"source": declared}));
    let d = first_diagnostic(&result);
    assert_eq!(d["id"], "SFR-E0076", "{result}");
    let fix = d["suggested_fix"].as_str().unwrap();
    assert!(
        fix.contains("`\"allow_env\": [\"SARFAR_V067_SERVER_SECRET\"]`"),
        "{fix}"
    );
    assert!(!fix.contains("--allow"), "{fix}");
    let result = server.call("sarfar_run", json!({"source": declared, "allow_env": true}));
    assert_eq!(structured(&result)["stdout"], "true\n", "{result}");

    // `sarfar_check` lists the declaration and reports a missing one.
    let result = server.call("sarfar_check", json!({"source": declared}));
    let caps = &structured(&result)["capabilities"];
    assert_eq!(caps[0]["kind"], "env", "{result}");
    assert_eq!(caps[0]["name"], "SARFAR_V067_SERVER_SECRET");
    assert_eq!(caps[0]["dir"], Value::Null);
    let undeclared =
        "@allow(read)\n\nmain {\n    echo(read_file(\"a\"))\n    echo(env(\"X\"))\n}\n";
    let result = server.call("sarfar_check", json!({"source": undeclared}));
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0075", "{result}");

    // `sarfar_test` takes the same argument.
    let tests = "test \"reads\" {\n    assert_eq(env(\"SARFAR_V067_SERVER_SECRET\").unwrap_or(\"\"), \"s3cret\")\n}\n";
    let result = server.call("sarfar_test", json!({"source": tests}));
    assert_eq!(structured(&result)["failed"], 1, "{result}");
    assert_eq!(
        structured(&result)["tests"][0]["diagnostics"][0]["id"],
        "SFR-E0094"
    );
    let result = server.call(
        "sarfar_test",
        json!({"source": tests, "allow_env": ["SARFAR_V067_SERVER_SECRET"]}),
    );
    assert_eq!(structured(&result)["passed"], 1, "{result}");

    // Bad arguments are tool errors the model can fix.
    for bad in [json!("yes"), json!([""]), json!(["A=B"]), json!([1])] {
        let result = server.call("sarfar_run", json!({"source": plain, "allow_env": bad}));
        let text = argument_error(&result);
        assert!(text.contains("allow_env"), "{text}");
    }
    server.finish();
}

#[test]
fn explain_knows_the_env_refusal() {
    let mut server = Server::ready();
    let result = server.call("sarfar_explain", json!({"id": "SFR-E0094"}));
    assert_eq!(result["isError"], false, "{result}");
    let text = result.to_string();
    assert!(text.contains("allow-env"), "{text}");
    server.finish();
}

#[test]
fn check_and_explain_know_the_ids_of_v0_72() {
    let mut server = Server::ready();
    for (id, title) in [
        ("SFR-E0101", "the value of a function that returns nothing"),
        (
            "SFR-E0102",
            "`return` and its function disagree about a value",
        ),
    ] {
        let result = server.call("sarfar_explain", json!({"id": id}));
        assert_eq!(result["isError"], false, "{id}");
        let out = structured(&result);
        assert_eq!(out["id"], id);
        assert_eq!(out["title"], title);
        let heading = format!("### {id} — {title}");
        assert!(out["markdown"].as_str().unwrap().starts_with(&heading));
        assert_eq!(DIAGNOSTICS_MD.matches(&format!("### {id} ")).count(), 1);
    }
    // `sarfar_check` reports what `sarfar check --output json` reports.
    let src = "post(xs: &mut [int], n: int) {\n    xs.push(n)\n    return n\n}\n\nmain {\n    mut xs := [1]\n    total := post(&mut xs, 2)\n    echo(total)\n}\n";
    let dir = temp_dir("nothing");
    let file = dir.join("post.sfr");
    fs::write(&file, src).unwrap();
    let cli = cli_json(&["check", &lit(&file), "--output", "json"]);
    let result = server.call("sarfar_check", json!({"source": src, "path": lit(&file)}));
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result), &cli);
    let diags = structured(&result)["diagnostics"].as_array().unwrap();
    let ids: Vec<&str> = diags.iter().map(|d| d["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["SFR-E0102", "SFR-E0101"]);
    for d in diags {
        let fix = d["suggested_fix"].as_str().unwrap();
        assert!(
            fix.contains("`post(xs: &mut [int], n: int) -> int { ... }`"),
            "{d}"
        );
    }
    // The shapes v0.72 accepts check and run through the server too: a
    // function without a result, a built-in as a method, a lent place, a
    // loop over a borrow, a read next to a `&mut` receiver, and a final
    // `return`.
    let fixed = "post(xs: &mut [int], n: int) {\n    xs.push(n + xs.len())\n}\n\ntotal(xs: &[int]) -> int {\n    mut sum := 0\n    for x in xs {\n        sum = sum + x\n    }\n    if sum > 0 {\n        return sum\n    } else {\n        return 0\n    }\n    return 0\n}\n\nmain {\n    mut xs := [1]\n    post(&mut xs, 2)\n    echo(total(xs))\n    echo(len(&xs))\n}\n";
    let result = server.call("sarfar_check", json!({"source": fixed}));
    assert_eq!(result["isError"], false, "{result}");
    let result = server.call("sarfar_run", json!({"source": fixed}));
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(structured(&result)["stdout"], "4\n2\n");
    // The fix of SFR-E0029 names the borrow and the clone.
    let moved = "struct Tier {\n    limit: int\n}\n\nmain {\n    tiers := [Tier(limit: 7)]\n    t := tiers[0]\n    echo(t.limit)\n}\n";
    let result = server.call("sarfar_check", json!({"source": moved}));
    let d = first_diagnostic(&result);
    assert_eq!(d["id"], "SFR-E0029");
    let fix = d["suggested_fix"].as_str().unwrap();
    assert!(
        fix.contains("`t := &tiers[0]`") && fix.contains("`t := clone(tiers[0])`"),
        "{fix}"
    );
    server.finish();
}

#[test]
fn check_run_explain_and_symbols_know_contracts() {
    // v0.74.
    let mut server = Server::ready();
    for (id, title) in [
        ("SFR-E0105", "a contract does not hold"),
        ("SFR-E0106", "a contract that is not allowed"),
    ] {
        let result = server.call("sarfar_explain", json!({"id": id}));
        assert_eq!(result["isError"], false, "{id}");
        let out = structured(&result);
        assert_eq!(out["id"], id);
        assert_eq!(out["title"], title);
        let heading = format!("### {id} — {title}");
        assert!(out["markdown"].as_str().unwrap().starts_with(&heading));
        assert!(out["markdown"]
            .as_str()
            .unwrap()
            .contains("Category `contract`"));
        assert_eq!(DIAGNOSTICS_MD.matches(&format!("### {id} ")).count(), 1);
    }
    // `sarfar_check` reports what `sarfar check --output json` reports.
    let src = "size(entries: [int]) -> int {\n    return len(entries)\n}\n\npost(ledger: &mut [int], entries: [int]) -> int\n    requires push(&mut ledger, 0) > 0\n    requires size(entries) > 0\n    ensures print(result) > 0\n{\n    return len(ledger)\n}\n\nmain {\n    mut ledger: [int] := []\n    echo(post(&mut ledger, [1, 2]))\n}\n";
    let dir = temp_dir("contracts");
    let file = dir.join("post.sfr");
    fs::write(&file, src).unwrap();
    let cli = cli_json(&["check", &lit(&file), "--output", "json"]);
    let result = server.call("sarfar_check", json!({"source": src, "path": lit(&file)}));
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result), &cli);
    let diags = structured(&result)["diagnostics"].as_array().unwrap();
    let found: Vec<(&str, &str)> = diags
        .iter()
        .map(|d| (d["id"].as_str().unwrap(), d["message"].as_str().unwrap()))
        .collect();
    assert_eq!(
        found,
        [
            (
                "SFR-E0106",
                "a contract only reads: `requires` cannot lend `ledger` as `&mut`"
            ),
            (
                "SFR-E0106",
                "a contract only reads: `requires` cannot move `entries`"
            ),
            (
                "SFR-E0106",
                "a contract cannot do input or output: `ensures` calls `print`"
            ),
        ]
    );
    for d in diags {
        assert_eq!(d["category"], "contract");
    }
    assert!(diags[1]["suggested_fix"]
        .as_str()
        .unwrap()
        .contains("`&entries`"));
    // With the clauses made to read only, it checks, and a broken one
    // stops the run as `sarfar run --output json` reports it.
    let fixed = src
        .replace(
            "requires push(&mut ledger, 0) > 0",
            "requires len(ledger) == 0",
        )
        .replace("requires size(entries) > 0", "requires len(entries) > 0")
        .replace(
            "ensures print(result) > 0",
            "ensures result == len(entries)",
        );
    let result = server.call("sarfar_check", json!({"source": fixed}));
    assert_eq!(result["isError"], false, "{result}");
    let file = dir.join("fixed.sfr");
    fs::write(&file, &fixed).unwrap();
    let cli = cli_json(&["run", &lit(&file), "--output", "json"]);
    let result = server.call("sarfar_run", json!({"source": fixed, "path": lit(&file)}));
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result)["diagnostics"], cli["diagnostics"]);
    let d = first_diagnostic(&result);
    assert_eq!(d["id"], "SFR-E0105");
    assert_eq!(d["category"], "contract");
    assert_eq!(
        d["message"],
        "contract broken: `post` returned a value that does not meet `ensures result == len(entries)` (line 8): result = 0, entries = [1, 2]"
    );
    assert_eq!(d["span"]["start"]["line"], 10);
    // The same in a test.
    let tested = format!("{fixed}\ntest \"posts\" {{\n    mut ledger: [int] := []\n    assert_eq(post(&mut ledger, [1]), 1)\n}}\n");
    let result = server.call("sarfar_test", json!({"source": tested}));
    assert_eq!(result["isError"], true);
    assert_eq!(
        structured(&result)["tests"][0]["diagnostics"][0]["id"],
        "SFR-E0105"
    );
    // An agent can read the rules of a declaration before it writes a body.
    let result = server.call("sarfar_symbols", json!({"source": fixed}));
    assert_eq!(result["isError"], false, "{result}");
    let symbols = structured(&result)["symbols"].as_array().unwrap();
    let post = symbols.iter().find(|s| s["name"] == "post").unwrap();
    assert_eq!(
        post["contracts"],
        json!([
            "requires len(ledger) == 0",
            "requires len(entries) > 0",
            "ensures result == len(entries)"
        ])
    );
    let size = symbols.iter().find(|s| s["name"] == "size").unwrap();
    assert!(size.get("contracts").is_none());
    server.finish();
}

// ------------------------------------------------ v0.76: secret values

#[test]
fn no_tool_shows_the_canary_unless_the_program_reveals_it() {
    let here = std::env::current_dir().unwrap();
    let mut server = Server::start_with(&here, &[(canary::VAR, canary::CANARY)]);
    let reply = server.request(
        "initialize",
        json!({"protocolVersion": LATEST_LEGACY, "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}),
    );
    assert!(reply.get("result").is_some(), "{reply}");
    for program in canary::corpus() {
        let source = program.source.as_str();
        let mut seen = String::new();
        let checked = server.call(
            "sarfar_check",
            json!({"source": source, "path": program.name}),
        );
        assert_eq!(checked["isError"], false, "{}: {checked}", program.name);
        seen.push_str(&checked.to_string());
        let tool = if program.tests {
            "sarfar_test"
        } else {
            "sarfar_run"
        };
        let ran = server.call(
            tool,
            json!({"source": source, "path": program.name, "allow_env": [canary::VAR]}),
        );
        seen.push_str(&ran.to_string());
        seen.push_str(
            &server
                .call("sarfar_symbols", json!({"source": source}))
                .to_string(),
        );
        for (line, text) in source.lines().enumerate() {
            if let Some(column) = text.find("key()") {
                let at = json!({"source": source, "line": line + 1, "column": column + 2});
                seen.push_str(&server.call("sarfar_type_at", at).to_string());
            }
        }
        if program.reveals {
            canary::assert_present(&seen, &program.name);
        } else {
            canary::assert_absent(&seen, &program.name);
        }
    }
    // `sarfar_check` reports a secret that would be shown, with the fix,
    // and lists `@allow(reveal)` as needing no grant.
    let shown = "main {\n    s := secret(\"x\")\n    echo(s)\n}\n";
    let result = server.call("sarfar_check", json!({"source": shown}));
    let d = first_diagnostic(&result);
    assert_eq!(d["id"], "SFR-E0117", "{result}");
    assert_eq!(d["category"], "secret");
    assert!(d["suggested_fix"]
        .as_str()
        .unwrap()
        .starts_with("Write `redact(s)` in place of `s`"));
    let revealed = "@allow(reveal)\n\nmain {\n    echo(reveal(secret(1)))\n}\n";
    let result = server.call("sarfar_check", json!({"source": revealed}));
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(structured(&result)["capabilities"][0]["kind"], "reveal");
    let result = server.call("sarfar_run", json!({"source": revealed}));
    assert_eq!(structured(&result)["stdout"], "1\n", "{result}");
    let result = server.call("sarfar_explain", json!({"id": "SFR-E0117"}));
    assert!(
        result
            .to_string()
            .contains("a secret value would be shown or read"),
        "{result}"
    );
    // A source past the line limit is refused, and its `reveal` never runs.
    let padding = "\n".repeat(1_000_000);
    let big = format!("const PAD := (\n{padding}1)\n\nmain {{\n    echo(reveal(env_secret(\"{}\").expect(\"x\")))\n}}\n", canary::VAR);
    for tool in ["sarfar_check", "sarfar_run"] {
        let mut arguments = json!({"source": big});
        if tool == "sarfar_run" {
            arguments["allow_env"] = json!([canary::VAR]);
        }
        let result = server.call(tool, arguments);
        assert_eq!(first_diagnostic(&result)["id"], "SFR-E0046", "{tool}");
        canary::assert_absent(&result.to_string(), tool);
    }
    let stderr = server.finish();
    canary::assert_absent(&stderr, "the server's stderr");
}

#[test]
fn check_run_and_explain_know_typed_json_of_v0_77() {
    let mut server = Server::ready();
    let result = server.call("sarfar_explain", json!({"id": "SFR-E0114"}));
    assert_eq!(result["isError"], false);
    let out = structured(&result);
    assert_eq!(out["id"], "SFR-E0114");
    assert_eq!(out["title"], "a type that JSON cannot carry");
    assert!(out["markdown"]
        .as_str()
        .unwrap()
        .starts_with("### SFR-E0114 — a type that JSON cannot carry"));
    assert_eq!(DIAGNOSTICS_MD.matches("### SFR-E0114 ").count(), 1);
    // `sarfar_check` reports what `sarfar check --output json` reports: a
    // type JSON cannot carry, a `from_json` that names no type, and a
    // method that takes a built-in's name.
    let src = "struct Job {\n    name: string,\n    run: fn(int) -> int\n}\n\nstruct Plain {\n    n: int\n}\n\nimpl Plain {\n    to_json(self: &Plain) -> string {\n        return \"lie\"\n    }\n}\n\nmain {\n    job := Job.from_json(\"x\")\n    plain := from_json(\"x\")\n    echo(1)\n}\n";
    let dir = temp_dir("json");
    let file = dir.join("types.sfr");
    fs::write(&file, src).unwrap();
    let cli = cli_json(&["check", &lit(&file), "--output", "json"]);
    let result = server.call("sarfar_check", json!({"source": src, "path": lit(&file)}));
    assert_eq!(result["isError"], true);
    assert_eq!(structured(&result), &cli);
    let diags = structured(&result)["diagnostics"].as_array().unwrap();
    let ids: Vec<&str> = diags.iter().map(|d| d["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["SFR-E0007", "SFR-E0114", "SFR-E0048"]);
    assert_eq!(diags[1]["actual_type"], "fn(int) -> int");
    assert!(diags[1]["suggested_fix"]
        .as_str()
        .unwrap()
        .contains("`struct JobData { name: string }`"));
    assert!(diags[2]["suggested_fix"]
        .as_str()
        .unwrap()
        .contains("`decoded: Result[<type>, string] := from_json(\"x\")`"));
    // `sarfar_run` gives a program its data as a file under `root`, with
    // `allow_read`: there is no standard input and there are no
    // arguments. The decode, its `Err`, and the encoded result come back
    // in `stdout`.
    let root = temp_dir("json-root");
    fs::create_dir_all(root.join("data")).unwrap();
    fs::write(
        root.join("data").join("payment.json"),
        "{\"id\": 7, \"amount\": {\"amount\": \"19.99\", \"currency\": \"EUR\"}, \"booked\": \"2026-12-15\"}",
    )
    .unwrap();
    fs::write(
        root.join("data").join("wrong.json"),
        "{\"id\": 8, \"amount\": {\"amount\": 19.999, \"currency\": \"EUR\"}, \"booked\": \"2026-12-15\"}",
    )
    .unwrap();
    let program = "struct Payment {\n    id: int,\n    amount: money[EUR],\n    booked: date\n}\n\nload(path: string) -> Result[Payment, string] {\n    return Payment.from_json(read_file(path)?)\n}\n\nmain {\n    echo(args())\n    echo(read_line())\n    echo(to_json(load(\"data/payment.json\")))\n    echo(to_json(load(\"data/wrong.json\")))\n}\n";
    let result = server.call(
        "sarfar_run",
        json!({"source": program, "root": lit(&root), "allow_read": ["data"]}),
    );
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(
        structured(&result)["stdout"],
        "[]\nOption.None\n{\"Ok\":{\"value\":{\"id\":7,\"amount\":{\"amount\":\"19.99\",\"currency\":\"EUR\"},\"booked\":\"2026-12-15\"}}}\n{\"Err\":{\"error\":\"$.amount.amount: the amount 19.999 is finer than the minor unit of EUR, which has 2 decimal places: nothing is rounded (line 1, column 32)\"}}\n"
    );
    // A decode costs steps: a loop of them stops at the tool's limit.
    let looping = "main {\n    text := \"[\" + repeated(\"1,\", 20000) + \"1]\"\n    while true {\n        xs: [int] := from_json(text)?\n    }\n}\n";
    let result = server.call(
        "sarfar_run",
        json!({"source": looping, "max_steps": 200000}),
    );
    assert_eq!(result["isError"], true);
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0064");
    // Hover through the tool shows what a decode gives.
    let src = "struct P {\n    x: int\n}\n\nmain {\n    p := P.from_json(\"x\")\n    echo(p)\n}\n";
    let result = server.call(
        "sarfar_type_at",
        json!({"source": src, "line": 7, "column": 10}),
    );
    assert_eq!(structured(&result)["type"], "Result[P, string]", "{result}");
    server.finish();
}

// ------------------------------------------------ calling a function (v0.78)

const CALLING: &str = include_str!("../../../examples/calling.sfr");

#[test]
fn sarfar_call_calls_an_entry_with_json_arguments_as_data() {
    let mut server = Server::ready();
    let args = json!({"net": {"amount": "100.00", "currency": "EUR"}, "rate": "0.19"});
    let result = server.call(
        "sarfar_call",
        json!({"source": CALLING, "path": "calling.sfr", "function": "vat", "arguments": args}),
    );
    assert_eq!(result["isError"], false, "{result}");
    let s = structured(&result);
    assert_eq!(s["status"], "returned");
    assert_eq!(s["exit_code"], 0);
    assert_eq!(s["result"], json!({"amount": "19.00", "currency": "EUR"}));
    // The arguments as text: read by SARFAR's strict reader, so a key
    // written twice is refused.
    let text =
        r#"{"net": {"amount": "100.00", "currency": "EUR"}, "rate": "0.19", "rate": "0.07"}"#;
    let result = server.call(
        "sarfar_call",
        json!({"source": CALLING, "function": "vat", "arguments": text}),
    );
    assert_eq!(result["isError"], true);
    let d = first_diagnostic(&result);
    assert_eq!(d["id"], "SFR-E0122");
    assert!(
        d["message"].as_str().unwrap().contains("written twice"),
        "{d}"
    );
    // Every digit of a number in the arguments reaches the decoder: no
    // binary float on the way. 0.1 + 0.2 is computed exactly.
    let src = "@entry\nadd(a: decimal, b: decimal) -> decimal {\n    return a + b\n}\n";
    let result = server.call(
        "sarfar_call",
        json!({"source": src, "function": "add", "arguments": {"a": 0.1, "b": 0.2}}),
    );
    assert_eq!(structured(&result)["result"], "0.3", "{result}");
    // The object as the client wrote it reaches SARFAR's reader: the
    // request line is sent by hand, since a test client's own JSON reader
    // would round the numbers first.
    let line = format!(
        r#"{{"jsonrpc":"2.0","id":99,"method":"tools/call","params":{{"name":"sarfar_call","arguments":{{"source":{},"function":"add","numbers":true,"arguments":{{"a": 12345678901234567.25, "b": 0.000000000000000001}}}}}}}}"#,
        serde_json::to_string(src).unwrap()
    );
    server.send_line(&line);
    let reply = server.read_text();
    assert!(
        reply.contains("\"result\":12345678901234567.250000000000000001"),
        "{reply}"
    );
    // A wrong currency, a broken `requires`, not an entry: refused, and
    // the exit code `sarfar call` would give.
    let usd = json!({"net": {"amount": "100.00", "currency": "USD"}, "rate": "0.19"});
    let result = server.call(
        "sarfar_call",
        json!({"source": CALLING, "function": "vat", "arguments": usd}),
    );
    assert_eq!(structured(&result)["status"], "refused");
    assert_eq!(structured(&result)["exit_code"], 5);
    let high = json!({"net": {"amount": "100.00", "currency": "EUR"}, "rate": "1.5"});
    let result = server.call(
        "sarfar_call",
        json!({"source": CALLING, "function": "vat", "arguments": high}),
    );
    assert!(first_diagnostic(&result)["message"]
        .as_str()
        .unwrap()
        .contains("do not meet `requires rate >= 0d && rate <= 1d`"));
    let result = server.call(
        "sarfar_call",
        json!({"source": CALLING, "function": "paid_total", "arguments": {}}),
    );
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0121");
    // A step limit, as for sarfar_run.
    let spin = "@entry\nspin() -> int {\n    while true {\n    }\n    return 0\n}\n";
    let result = server.call(
        "sarfar_call",
        json!({"source": spin, "function": "spin", "max_steps": 1000}),
    );
    assert_eq!(structured(&result)["status"], "failed");
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0064");
    // Bad arguments of the tool itself.
    let result = server.call("sarfar_call", json!({"source": CALLING}));
    assert!(argument_error(&result).contains("`function` is required"));
    let result = server.call(
        "sarfar_call",
        json!({"source": CALLING, "function": "vat", "arguments": [1]}),
    );
    assert!(argument_error(&result).contains("`arguments` must be an object"));
    let result = server.call(
        "sarfar_call",
        json!({"source": CALLING, "function": "vat", "input": "x"}),
    );
    assert!(argument_error(&result).contains("unknown argument `input`"));
    server.finish();
}

#[test]
fn sarfar_entries_lists_what_may_be_called_and_under_which_rules() {
    let mut server = Server::ready();
    let result = server.call(
        "sarfar_entries",
        json!({"source": CALLING, "path": "calling.sfr"}),
    );
    assert_eq!(result["isError"], false, "{result}");
    let entries = &structured(&result)["entries"];
    assert_eq!(entries.as_array().unwrap().len(), 3);
    assert_eq!(entries[0]["name"], "vat");
    assert_eq!(
        entries[0]["contracts"][0],
        "requires rate >= 0d && rate <= 1d"
    );
    assert_eq!(
        entries[0]["parameters"][0]["schema"]["properties"]["currency"]["const"],
        "EUR"
    );
    assert_eq!(entries[0]["result"]["type"], "money[EUR]");
    assert_eq!(
        entries[1]["parameters"][1]["schema"]["$defs"]["Invoice"]["required"],
        json!(["number", "open"])
    );
    // `sarfar_symbols` and `sarfar_check` see the mark too.
    let symbols = server.call("sarfar_symbols", json!({"source": CALLING}));
    let vat = structured(&symbols)["symbols"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "vat")
        .unwrap()
        .clone();
    assert_eq!(
        vat["signature"],
        "@entry vat(net: money[EUR], rate: decimal) -> money[EUR]"
    );
    let bad = "@entry\nbump(n: &mut int) {\n    n = n + 1\n}\n";
    let checked = server.call("sarfar_check", json!({"source": bad}));
    assert_eq!(first_diagnostic(&checked)["id"], "SFR-E0120");
    server.finish();
}

#[test]
fn sarfar_run_takes_standard_input_and_arguments_as_data() {
    let mut server = Server::ready();
    let src = "main {\n    echo(args())\n    echo(read_line())\n    echo(read_input())\n}\n";
    let result = server.call(
        "sarfar_run",
        json!({"source": src, "input": "first\nsecond\n", "args": ["a", "b"]}),
    );
    assert_eq!(
        structured(&result)["stdout"],
        "[\"a\", \"b\"]\nOption.Some(value: \"first\")\nResult.Ok(value: \"second\\n\")\n"
    );
    let result = server.call("sarfar_run", json!({"source": src, "args": [1]}));
    assert!(argument_error(&result).contains("`args` must be a list of strings"));
    server.finish();
}

#[test]
fn no_call_through_the_server_shows_the_canary() {
    let mut server = Server::ready();
    let mut calls = 0;
    for program in canary::corpus() {
        for (function, arguments) in canary::calls(&program) {
            // The string route, malformed documents included, and the
            // object route for those that are JSON (v0.78 review).
            let mut routes = vec![json!(arguments)];
            if let Ok(object) = serde_json::from_str::<Value>(&arguments) {
                routes.push(object);
            }
            for route in routes {
                let result = server.call(
                    "sarfar_call",
                    json!({"source": program.source, "path": program.name, "function": function, "arguments": route}),
                );
                canary::assert_absent(&result.to_string(), &format!("{} {function}", program.name));
                calls += 1;
            }
        }
        let listed = server.call("sarfar_entries", json!({"source": program.source}));
        canary::assert_absent(&listed.to_string(), &program.name);
    }
    assert!(calls >= 10);
    server.finish();
}

#[test]
fn a_key_written_twice_in_a_request_is_refused_for_every_tool() {
    // v0.78 review: `serde_json` keeps the last of a repeated key, and a
    // proxy that keeps the first sees another request.
    let mut server = Server::ready();
    let src = serde_json::to_string(CALLING).unwrap();
    let params = [
        format!(r#"{{"name":"sarfar_call","arguments":{{"source":{src},"function":"vat","arguments":{{"net":{{"amount":"1.00","currency":"USD","currency":"EUR"}},"rate":"0.19"}}}}}}"#),
        format!(r#"{{"name":"sarfar_call","arguments":{{"source":{src},"function":"vat","arguments":{{"x":1,"x":2}}}}}}"#),
        format!(r#"{{"name":"sarfar_call","arguments":{{"source":{src},"function":"vat","function":"apply_payment"}}}}"#),
        r#"{"name":"sarfar_run","arguments":{"source":"main {\n}\n","allow_write":false,"allow_write":true}}"#.to_string(),
        r#"{"name":"sarfar_run","arguments":{"source":"main {\n}\n","max_steps":1,"max_steps":1000}}"#.to_string(),
        r#"{"name":"sarfar_check","name":"sarfar_run","arguments":{"source":"main {\n}\n"}}"#.to_string(),
    ];
    for (n, params) in params.iter().enumerate() {
        let id = 500 + n;
        server.send_line(&format!(
            r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{params}}}"#
        ));
        let reply = server.read();
        assert_eq!(reply["id"], json!(id), "{reply}");
        assert_eq!(reply["error"]["code"], -32600, "{reply}");
        assert!(
            reply["error"]["message"]
                .as_str()
                .unwrap()
                .contains("written twice"),
            "{reply}"
        );
    }
    // Nesting past what the JSON-RPC reader reads keeps the request's id.
    let deep = format!("{}1{}", "[".repeat(200), "]".repeat(200));
    server.send_line(&format!(
        r#"{{"jsonrpc":"2.0","id":77,"method":"tools/call","params":{{"name":"sarfar_call","arguments":{{"source":"","function":"f","arguments":{{"x":{deep}}}}}}}}}"#
    ));
    let reply = server.read();
    assert_eq!(reply["id"], 77, "{reply}");
    assert_eq!(reply["error"]["code"], -32700, "{reply}");
    server.finish();
}

#[test]
fn a_result_is_the_exact_text_on_stdout_in_json_and_over_mcp() {
    // v0.78 review: the result was read back and written again, with
    // fields sorted and floats rewritten.
    let src = "struct Z {\n    zeta: float,\n    alpha: decimal,\n    mid: Map[string, int]\n}\n\nenum E {\n    B(y: int, a: int),\n    A\n}\n\n@entry\nf(z: Z, e: E) -> (Z, E, [float]) {\n    return (z, e, [1e300, 0.1, -2.5])\n}\n";
    let args = r#"{"z": {"zeta": 1e300, "alpha": "123456789012345678.901234567890", "mid": {"b": 1, "a": 2}}, "e": {"B": {"y": 1, "a": 2}}}"#;
    let dir = std::env::temp_dir().join(format!("sarfar-mcp-exact-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("exact.sfr");
    std::fs::write(&file, src).unwrap();
    let run = |extra: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_sarfar"))
            .arg("call")
            .arg(&file)
            .args(["f", "--args", args])
            .args(extra)
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    let stdout = run(&[]);
    let expected = stdout.trim_end().to_string();
    assert!(
        expected.starts_with(r#"[{"zeta":1e300,"alpha":"123456789012345678.901234567890""#),
        "{expected}"
    );
    let json = run(&["--output", "json"]);
    assert!(json.contains(&format!("\"result\": {expected},")), "{json}");
    let mut server = Server::ready();
    server.send_line(&format!(
        r#"{{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{{"name":"sarfar_call","arguments":{{"source":{},"function":"f","arguments":{args}}}}}}}"#,
        serde_json::to_string(src).unwrap()
    ));
    let reply = server.read_text();
    let structured = format!(
        "\"structuredContent\":{{\"ok\":true,\"status\":\"returned\",\"exit_code\":0,\"function\":\"f\",\"result\":{expected},"
    );
    assert!(reply.contains(&structured), "{reply}");
    server.finish();
    let _ = std::fs::remove_dir_all(&dir);
}

/// v0.79: every run has a memory and an output limit, `strict` refuses
/// undeclared capabilities and reviews a program, and `audit` returns the
/// log.
#[test]
fn limits_strict_mode_and_the_audit_log_reach_the_tools() {
    let mut server = Server::ready();
    let big = "main {\n    s := repeated(\"x\", 100000)\n    echo(\"done\")\n}\n";
    let result = server.call("sarfar_run", json!({"source": big, "max_memory": 20000}));
    let diag = first_diagnostic(&result);
    assert_eq!(diag["id"], "SFR-E0109");
    assert_eq!(diag["category"], "limit");
    let fix = diag["suggested_fix"].as_str().unwrap();
    assert!(fix.contains("`\"max_memory\": 40000`"), "{fix}");
    // The default leaves room for it.
    let result = server.call("sarfar_run", json!({"source": big}));
    assert_eq!(structured(&result)["stdout"], "done\n", "{result}");
    let loud = "main {\n    echo(\"abc\")\n    echo(\"def\")\n}\n";
    let result = server.call("sarfar_run", json!({"source": loud, "max_output": 5}));
    let out = structured(&result);
    assert_eq!(out["stdout"], "abc\n");
    assert_eq!(out["diagnostics"][0]["id"], "SFR-E0110");
    for (key, bad) in [
        ("max_memory", json!(0)),
        ("max_output", json!("1M")),
        ("strict", json!("yes")),
        ("audit", json!(1)),
        ("audit_max_records", json!(5)),
    ] {
        let result = server.call("sarfar_run", json!({"source": loud, key: bad}));
        let text = argument_error(&result);
        assert!(text.contains(key), "{key}: {text}");
    }

    // Strict mode: `args()` needs `@allow(args)`, in check, run, and test.
    let uses_args = "main {\n    echo(len(args()))\n}\n";
    for tool in ["sarfar_check", "sarfar_run"] {
        let result = server.call(tool, json!({"source": uses_args, "strict": true}));
        assert_eq!(first_diagnostic(&result)["id"], "SFR-E0075", "{tool}");
        let result = server.call(tool, json!({"source": uses_args}));
        assert_eq!(result["isError"], false, "{tool}: {result}");
    }
    let tests = "test \"t\" {\n    assert(len(args()) == 0)\n}\n";
    let result = server.call("sarfar_test", json!({"source": tests, "strict": true}));
    assert_eq!(structured(&result)["status"], "does_not_check", "{result}");

    // The review of a strict check.
    let reviewed = "main {\n    x := mul(money(1.00d, \"EUR\"), 0.5d, Rounding.HalfEven)\n    echo(amount(x))\n}\n";
    let result = server.call("sarfar_check", json!({"source": reviewed, "strict": true}));
    let review = &structured(&result)["review"];
    assert_eq!(review["choices"][0]["variant"], "HalfEven", "{result}");
    assert_eq!(review["unwraps"][0]["line"], 3);
    assert_eq!(review["limits"]["max_steps"], 10_000_000);
    assert_eq!(review["limits"]["max_memory"], 256 * 1024 * 1024);

    // The audit log, in the result.
    let result = server.call("sarfar_run", json!({"source": reviewed, "audit": true}));
    let out = structured(&result);
    assert_eq!(out["stdout"], "0.50\n");
    let audit = out["audit"].as_array().unwrap();
    assert_eq!(audit[0]["record"], "header");
    assert_eq!(audit[1]["record"], "rounding");
    assert_eq!(audit[1]["exact"], "0.5");
    assert_eq!(audit[1]["rule"], "HalfEven");
    assert_eq!(audit.last().unwrap()["record"], "end");
    let result = server.call("sarfar_run", json!({"source": reviewed}));
    assert!(structured(&result).get("audit").is_none());
    server.finish();
}

/// v0.79 (second review, N2): a program whose types double at every line
/// gets `SFR-E0046` from every tool that checks it, and the server lives
/// on to answer the next call.
#[test]
fn a_type_that_doubles_at_every_line_is_a_diagnostic_over_mcp() {
    let mut body = String::from("    t0 := (0, 0)\n");
    for i in 1..30 {
        body.push_str(&format!("    t{i} := (t{}, t{})\n", i - 1, i - 1));
    }
    let program = format!("main {{\n{body}    echo(1)\n}}\n");
    let tests = format!("test \"t\" {{\n{body}    assert(true)\n}}\n");
    let mut server = Server::ready();
    for (tool, source) in [
        ("sarfar_check", &program),
        ("sarfar_run", &program),
        ("sarfar_test", &tests),
    ] {
        let result = server.call(tool, json!({"source": source}));
        assert_eq!(result["isError"], true, "{tool}: {result}");
        assert_eq!(
            first_diagnostic(&result)["id"],
            "SFR-E0046",
            "{tool}: {result}"
        );
    }
    let result = server.call("sarfar_run", json!({"source": "main {\n    echo(2)\n}\n"}));
    assert_eq!(structured(&result)["stdout"], "2\n");
    server.finish();
}

/// v0.79 (second review): `max_source` limits a strict call's source.
#[test]
fn strict_calls_take_a_source_limit() {
    let mut server = Server::ready();
    let source = "main {\n    echo(1)\n}\n";
    for tool in ["sarfar_check", "sarfar_run", "sarfar_test"] {
        // Since the third review `max_source` holds without `strict` too.
        let result = server.call(tool, json!({"source": source, "max_source": 8}));
        assert_eq!(
            first_diagnostic(&result)["id"],
            "SFR-E0046",
            "{tool}: {result}"
        );
        let result = server.call(
            tool,
            json!({"source": source, "strict": true, "max_source": 8}),
        );
        assert_eq!(result["isError"], true, "{tool}: {result}");
        assert_eq!(
            first_diagnostic(&result)["id"],
            "SFR-E0046",
            "{tool}: {result}"
        );
    }
    let result = server.call(
        "sarfar_run",
        json!({"source": source, "strict": true, "max_source": 1024}),
    );
    assert_eq!(structured(&result)["stdout"], "1\n");
    server.finish();
}

/// v0.79: `sarfar_call` takes the limits, `strict`, and `audit` of
/// `sarfar_run`; the records go once; `sarfar_run`'s `input` and `args`
/// have a bound.
#[test]
fn sarfar_call_takes_the_limits_and_the_audit_log() {
    let mut server = Server::ready();
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/calling.sfr"),
    )
    .unwrap();
    let args = json!({"net": {"amount": "100.00", "currency": "EUR"}, "rate": "0.19"});
    let result = server.call(
        "sarfar_call",
        json!({"source": source, "function": "vat", "arguments": args, "max_steps": 10}),
    );
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0064");
    assert_eq!(structured(&result)["status"], "failed");
    let result = server.call(
        "sarfar_call",
        json!({"source": source, "function": "vat", "arguments": args, "audit": true, "strict": true}),
    );
    let out = structured(&result);
    assert_eq!(out["status"], "returned", "{result}");
    let records = out["audit"].as_array().unwrap();
    assert_eq!(records[0]["call"]["function"], "vat");
    assert!(records[0]["strict"].as_bool().unwrap());
    assert!(!result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("\"record\""));
    let result = server.call(
        "sarfar_call",
        json!({"source": source, "function": "vat", "arguments": args, "max_source": 100}),
    );
    assert_eq!(first_diagnostic(&result)["id"], "SFR-E0046");
    let big = "x".repeat(sarfarc::MAX_ARGUMENT_BYTES + 1);
    let result = server.call(
        "sarfar_run",
        json!({"source": "main {\n    echo(1)\n}\n", "input": big}),
    );
    assert!(argument_error(&result).contains("`input` and `args`"));
    server.finish();
}

/// v0.94: the outline and the entries have doc comments under a name that
/// says whose words they are, and what each entry can do.
#[test]
fn the_authors_words_and_what_an_entry_can_do_are_told_apart() {
    let mut server = Server::ready();
    let source = "/// Writes it down.
@entry
keep(n: int) -> bool {
    return write_file(\"x\", \"{n}\").is_ok()
}

/// lost

struct P {
    /// How many.
    x: int
}

@entry
plain(n: int) -> int {
    return n
}
";
    let out = server.call("sarfar_symbols", json!({"source": source}));
    let symbols = structured(&out)["symbols"].clone();
    assert_eq!(symbols[0]["author_note"], "Writes it down.");
    assert_eq!(symbols[1].get("author_note"), None);
    assert_eq!(symbols[1]["children"][0]["author_note"], "How many.");
    let out = server.call("sarfar_entries", json!({"source": source}));
    let entries = structured(&out)["entries"].clone();
    assert_eq!(entries[0]["author_note"], "Writes it down.");
    assert_eq!(entries[0]["reach"]["text"], "writes files");
    assert_eq!(entries[0]["reach"]["read_only"], false);
    assert_eq!(entries[1].get("author_note"), None);
    assert_eq!(
        entries[1]["reach"],
        json!({"read_only": true, "text": "nothing outside the program", "uses": []})
    );
    // A warning is no error: the program checks.
    let out = server.call("sarfar_check", json!({"source": source}));
    assert_eq!(out["isError"], false, "{out}");
    let report = structured(&out);
    assert_eq!(report["ok"], true);
    assert_eq!(report["diagnostics"][0]["id"], "SFR-E0145");
    assert_eq!(report["diagnostics"][0]["severity"], "warning");
    assert_eq!(report["diagnostics"].as_array().unwrap().len(), 1);
}
