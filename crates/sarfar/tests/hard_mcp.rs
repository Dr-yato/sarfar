//! `sarfar mcp` with a worker process for every request (`docs/mcp.md`,
//! "Workers and hard limits"): hostile calls are answered with a
//! diagnostic, and the server answers the next request.
//!
//! Each server of these tests is started with small limits (512 MiB of
//! address space for a worker, of which 128 MiB is heap; one or two
//! seconds), and every read from a server has a deadline, so a failure
//! ends a test instead of hanging it or exhausting the machine.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

#[path = "../../sarfarc/tests/support/canary.rs"]
mod canary;

/// How long a reply may take before the test fails. The limits of the
/// servers here are seconds; this is for a loaded CI machine.
const PATIENCE: Duration = Duration::from_secs(90);

struct Server {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: i64,
}

impl Server {
    /// A server started with `args`, after the `initialize` handshake.
    fn start(args: &[&str]) -> Server {
        let mut child = Command::new(env!("CARGO_BIN_EXE_sarfar"))
            .arg("mcp")
            .args(args)
            // The secret of the canary scan is in every server's
            // environment; only a call that is granted it reads it.
            .env(canary::VAR, canary::CANARY)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let (send, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let mut server = Server {
            child,
            stdin,
            lines,
            next_id: 1,
        };
        let reply = server.request(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "sarfar-tests", "version": "1"}
            }),
        );
        assert_eq!(reply["result"]["protocolVersion"], "2025-11-25", "{reply}");
        server
    }

    fn send_line(&mut self, line: &[u8]) {
        let stdin = self.stdin.as_mut().unwrap();
        stdin.write_all(line).unwrap();
        stdin.write_all(b"\n").unwrap();
        stdin.flush().unwrap();
    }

    /// The next line the server writes: one JSON-RPC message.
    fn read(&mut self) -> (Value, usize) {
        let line = self
            .lines
            .recv_timeout(PATIENCE)
            .expect("the server did not answer in time, or closed its output");
        let message: Value = serde_json::from_str(&line).expect("a line of JSON");
        // One message, or the replies to a batch.
        if message.is_object() {
            assert_eq!(message["jsonrpc"], "2.0", "{line}");
        }
        (message, line.len())
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.send_line(message.to_string().as_bytes());
        let (reply, _) = self.read();
        assert_eq!(reply["id"], json!(id), "{reply}");
        reply
    }

    /// `tools/call`: the result, which must be a tool result whose text
    /// is its structured content, how many bytes the reply was, and how
    /// long it took.
    fn call(&mut self, tool: &str, arguments: Value) -> (Value, usize, Duration) {
        let started = Instant::now();
        let id = self.next_id;
        self.next_id += 1;
        let message = json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": tool, "arguments": arguments}
        });
        self.send_line(message.to_string().as_bytes());
        let (reply, bytes) = self.read();
        assert_eq!(reply["id"], json!(id), "{reply}");
        assert!(reply.get("error").is_none(), "{reply}");
        let result = reply["result"].clone();
        assert!(result["isError"].is_boolean(), "{result}");
        if let Some(structured) = result.get("structuredContent") {
            let text: Value =
                serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(&text, structured);
        }
        (result, bytes, started.elapsed())
    }

    /// The server still runs a program and returns its output.
    fn assert_alive(&mut self) {
        let (result, _, _) = self.call(
            "sarfar_run",
            json!({"source": "main {\n    echo(\"still here\")\n}\n"}),
        );
        assert_eq!(result["isError"], false, "{result}");
        assert_eq!(result["structuredContent"]["stdout"], "still here\n");
        assert_eq!(result["structuredContent"]["exit_code"], 0);
    }

    /// Close the input: the server must end by itself, with exit code 0.
    fn close(mut self) {
        drop(self.stdin.take());
        let started = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert_eq!(status.code(), Some(0));
                return;
            }
            if started.elapsed() > PATIENCE {
                let _ = self.child.kill();
                panic!("the server did not end when its input did");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The one diagnostic of a call whose worker was stopped.
fn stopped<'a>(result: &'a Value, id: &str) -> &'a Value {
    assert_eq!(result["isError"], true, "{result}");
    let diagnostics = result["structuredContent"]["diagnostics"]
        .as_array()
        .unwrap_or_else(|| panic!("no diagnostics in {result}"));
    assert_eq!(diagnostics.len(), 1, "{result}");
    assert_eq!(diagnostics[0]["id"], id, "{result}");
    assert_eq!(diagnostics[0]["file"], "<source>");
    assert!(diagnostics[0]["suggested_fix"].is_string());
    &diagnostics[0]
}

const SPIN: &str = "main {\n    mut n := 0\n    while true {\n        n = n + 1\n    }\n}\n";
/// A text that doubles without end: past any memory limit in a few
/// steps, so the memory limit is met long before a time limit.
const GROW: &str =
    "main {\n    mut s := \"0123456789abcdef\"\n    while true {\n        s = s + s\n    }\n}\n";
/// The most steps and counted memory a call may ask for: the counted
/// limits are out of reach, so the worker's hard limits are what is met.
const MOST_STEPS: u64 = 1_000_000_000;
const MOST_BYTES: u64 = 4 << 30;

/// About 3 MiB of statements: the checker needs far more than the 128 MiB
/// of heap a worker of these servers has.
fn large_source() -> String {
    let mut text = String::from("main {\n");
    let mut i = 0;
    while text.len() < 3 << 20 {
        text.push_str(&format!("    v{i} := {i} + 1\n"));
        i += 1;
    }
    text.push_str("}\n");
    text
}

#[test]
fn a_call_that_passes_a_hard_limit_is_a_tool_result_and_the_server_goes_on() {
    // Memory: the program allocates without end under a counted limit it
    // cannot reach. (Time enough that the memory limit is what is met,
    // on a slow machine too.)
    let mut server = Server::start(&["--hard-memory", "256M", "--hard-seconds", "60"]);
    let (result, bytes, _) = server.call(
        "sarfar_run",
        json!({"source": GROW, "max_memory": MOST_BYTES, "max_steps": MOST_STEPS}),
    );
    let diagnostic = stopped(&result, "SFR-E0112");
    let message = diagnostic["message"].as_str().unwrap();
    assert!(
        message.contains(
            "the worker process of this request passed the hard memory limit of 268435456 bytes"
        ),
        "{message}"
    );
    assert!(
        diagnostic["suggested_fix"]
            .as_str()
            .unwrap()
            .contains("`sarfar mcp --hard-memory 536870912`"),
        "{diagnostic}"
    );
    assert_eq!(diagnostic["category"], "limit");
    assert_eq!(result["structuredContent"]["ok"], false);
    assert_eq!(result["structuredContent"]["exit_code"], 6);
    assert_eq!(result["structuredContent"]["stdout"], "");
    assert!(result["structuredContent"].get("audit").is_none());
    assert!(bytes < 4096, "{bytes}");
    server.assert_alive();
    server.close();
    // Time: the program spins under a step limit it does not reach in a
    // second. On a busy machine the wall clock can be met first; the fix
    // names the same flag, the only one the server has for time.
    let mut server = Server::start(&["--hard-seconds", "1"]);
    let (result, bytes, took) = server.call(
        "sarfar_run",
        json!({"source": SPIN, "max_steps": MOST_STEPS}),
    );
    let diagnostic = stopped(&result, "SFR-E0112");
    assert!(
        diagnostic["suggested_fix"]
            .as_str()
            .unwrap()
            .contains("`sarfar mcp --hard-seconds 2`"),
        "{diagnostic}"
    );
    assert!(took >= Duration::from_millis(900), "{took:?}");
    assert!(bytes < 4096, "{bytes}");
    server.assert_alive();
    // With `"audit": true` the log is the one record that says how the
    // run ended: the worker's records went with it.
    let (result, _, _) = server.call(
        "sarfar_run",
        json!({"source": SPIN, "max_steps": MOST_STEPS, "audit": true}),
    );
    stopped(&result, "SFR-E0112");
    let audit = &result["structuredContent"]["audit"];
    assert_eq!(audit.as_array().unwrap().len(), 1, "{audit}");
    assert_eq!(audit[0]["record"], "aborted");
    assert_eq!(audit[0]["seq"], 1);
    assert_eq!(audit[0]["diagnostic"], "SFR-E0112");
    assert!(
        matches!(audit[0]["reason"].as_str(), Some("cpu_time" | "wall_clock")),
        "{audit}"
    );
    server.assert_alive();
    // Tests: the report of `sarfar_test`, with status `stopped`.
    let spins = "test \"spins\" {\n    mut n := 0\n    while true {\n        n = n + 1\n    }\n}\n";
    let (result, _, _) = server.call(
        "sarfar_test",
        json!({"source": spins, "max_steps": MOST_STEPS}),
    );
    stopped(&result, "SFR-E0112");
    let report = &result["structuredContent"];
    assert_eq!(report["status"], "stopped");
    assert_eq!(report["tests"], json!([]));
    assert_eq!(
        (&report["passed"], &report["failed"]),
        (&json!(0), &json!(0))
    );
    server.assert_alive();
    server.close();
}

#[test]
fn every_tool_that_reads_program_text_has_a_worker() {
    let mut server = Server::start(&["--hard-memory", "128M", "--hard-seconds", "60"]);
    let large = large_source();
    // (tool, extra arguments, the fields its stopped result has)
    let tools: Vec<(&str, Value, Value)> = vec![
        (
            "sarfar_check",
            json!({}),
            json!({"ok": false, "stdout": ""}),
        ),
        (
            "sarfar_run",
            json!({}),
            json!({"ok": false, "exit_code": 6, "stdout": ""}),
        ),
        (
            "sarfar_test",
            json!({}),
            json!({"ok": false, "status": "stopped", "tests": [], "passed": 0, "failed": 0, "filtered_out": 0}),
        ),
        (
            "sarfar_fmt",
            json!({}),
            json!({"ok": false, "changed": false, "formatted": null}),
        ),
        (
            "sarfar_symbols",
            json!({}),
            json!({"ok": false, "symbols": []}),
        ),
        (
            "sarfar_type_at",
            json!({"line": 2, "column": 5}),
            json!({"found": false, "type": null, "span": null}),
        ),
        (
            "sarfar_definition",
            json!({"line": 2, "column": 5}),
            json!({"found": false, "definition": null}),
        ),
        (
            "sarfar_references",
            json!({"line": 2, "column": 5}),
            json!({"references": []}),
        ),
        // v0.78: a call of an entry, and the list of entries.
        (
            "sarfar_call",
            json!({"function": "vat", "arguments": {"net": "1.00"}}),
            json!({"ok": false, "status": "stopped", "exit_code": 6, "function": "vat", "result": null, "stdout": ""}),
        ),
        (
            "sarfar_entries",
            json!({}),
            json!({"ok": false, "entries": []}),
        ),
    ];
    for (tool, extra, fields) in tools {
        let mut arguments = json!({"source": large});
        for (key, value) in extra.as_object().unwrap() {
            arguments[key] = value.clone();
        }
        let (result, bytes, _) = server.call(tool, arguments);
        let diagnostic = stopped(&result, "SFR-E0112");
        assert!(
            diagnostic["message"]
                .as_str()
                .unwrap()
                .contains("the worker process of this request passed the hard memory limit"),
            "{tool}: {diagnostic}"
        );
        for (key, value) in fields.as_object().unwrap() {
            assert_eq!(&result["structuredContent"][key], value, "{tool}: {key}");
        }
        assert!(bytes < 4096, "{tool}: {bytes}");
        server.assert_alive();
    }
    // The registry of diagnostics knows the two ids.
    for (id, title) in [
        ("SFR-E0112", "a hard limit stopped the worker process"),
        ("SFR-E0113", "the worker process ended abnormally"),
    ] {
        let (result, _, _) = server.call("sarfar_explain", json!({"id": id}));
        assert_eq!(result["isError"], false);
        assert_eq!(result["structuredContent"]["title"], title);
    }
    // A strict review lists the hard limits of a run on this server.
    let (result, _, _) = server.call(
        "sarfar_check",
        json!({"source": "main {\n    echo(1)\n}\n", "strict": true}),
    );
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(
        result["structuredContent"]["review"]["limits"]["hard"],
        json!({
            "hard_memory": 128 << 20,
            "hard_seconds": 60,
            "hard_wall_seconds": 120,
            "hard_output": 16 << 20
        })
    );
    server.close();
}

#[test]
fn hostile_calls_are_all_answered_within_bounds() {
    let mut server = Server::start(&["--hard-memory", "256M", "--hard-seconds", "2"]);
    // The reproductions of the third review of the counted limits, and a
    // few more. Whatever stops each (a counted limit, a cap of the
    // checker, or the worker's hard limit), the answer is a tool result
    // of bounded size in bounded time, and the server answers again.
    let mut tuple = String::from("main {\n    t := (");
    tuple.push_str(&vec!["false"; 30].join(", "));
    tuple.push_str(")\n    match t {\n");
    for arm in 0..30 {
        let mut columns = vec!["_"; 30];
        columns[arm] = "true";
        if arm < 29 {
            columns[29] = "true";
        }
        tuple.push_str(&format!("        ({}) {{ echo(1) }}\n", columns.join(", ")));
    }
    let mut last = vec!["_"; 30];
    last[29] = "false";
    tuple.push_str(&format!(
        "        ({}) {{ echo(1) }}\n    }}\n}}\n",
        last.join(", ")
    ));
    let mut chain = String::from("main {\n    mut s := \"a\"\n");
    for _ in 0..40 {
        chain.push_str(&format!("    s = s{}\n", ".trim()".repeat(499)));
    }
    chain.push_str("    echo(s)\n}\n");
    let nested = format!("main {{\n{}{}\n}}\n", "{".repeat(900), "}".repeat(900));
    let mut many_tests = String::from(
        "big() -> string {\n    mut s := \"a\"\n    repeat 23 {\n        s = s + s\n    }\n    return s\n}\n",
    );
    for i in 0..300 {
        many_tests.push_str(&format!("test \"t{i}\" {{\n    echo(big())\n}}\n"));
    }
    let loans = "struct N {\n    kids: [N],\n    v: int\n}\nmk(d: int) -> N {\n    mut h := [N(kids: [], v: 0)]\n    mut i := 0\n    while i < d {\n        x := pop(&mut h)\n        push(&mut h, N(kids: [x], v: i))\n        i = i + 1\n    }\n    return pop(&mut h)\n}\nf(a: &N, n: int) -> int {\n    return 1 + f(&a.kids[0], n + 1)\n}\nmain {\n    b1 := to_array(0..1000000)\n    b2 := to_array(0..1000000)\n    a := mk(60000)\n    echo(f(&a, 0) + len(&b1) + len(&b2))\n}\n";
    let recursion =
        "down(n: int) -> int {\n    return down(n + 1) + 1\n}\nmain {\n    echo(down(0))\n}\n";
    let prints =
        "main {\n    while true {\n        echo(\"0123456789012345678901234567890123456789\")\n    }\n}\n";
    let mut imports = String::new();
    for i in 0..20000 {
        imports.push_str(&format!("import \"m{i}.sfr\"\n"));
    }
    imports.push_str("main {\n    echo(1)\n}\n");
    let position = json!({"line": 3, "column": 5});
    let calls: Vec<(&str, &str, Value)> = vec![
        ("sarfar_run", loans, json!({})),
        ("sarfar_run", loans, json!({"strict": true})),
        ("sarfar_test", &many_tests, json!({})),
        ("sarfar_check", &tuple, json!({})),
        ("sarfar_check", &tuple, json!({"strict": true})),
        ("sarfar_run", &tuple, json!({})),
        ("sarfar_type_at", &tuple, position.clone()),
        ("sarfar_references", &tuple, position.clone()),
        ("sarfar_check", &chain, json!({"strict": true})),
        ("sarfar_definition", &chain, position),
        ("sarfar_fmt", &nested, json!({})),
        ("sarfar_symbols", &nested, json!({})),
        (
            "sarfar_run",
            recursion,
            json!({"max_memory": MOST_BYTES, "max_steps": MOST_STEPS}),
        ),
        (
            "sarfar_run",
            prints,
            json!({"max_output": MOST_BYTES, "max_steps": MOST_STEPS, "max_memory": MOST_BYTES}),
        ),
        ("sarfar_check", &imports, json!({"strict": true})),
        (
            "sarfar_run",
            GROW,
            json!({"audit": true, "max_memory": MOST_BYTES}),
        ),
    ];
    for (tool, source, extra) in calls {
        let mut arguments = json!({"source": source});
        for (key, value) in extra.as_object().unwrap() {
            arguments[key] = value.clone();
        }
        let (result, bytes, took) = server.call(tool, arguments);
        // Two seconds of CPU, four of elapsed time, and a margin for a
        // loaded machine.
        assert!(took < Duration::from_secs(30), "{tool}: {took:?}");
        // The default result cap is 16 MiB.
        assert!(bytes <= (16 << 20) + 1024, "{tool}: {bytes}");
        assert!(
            result["structuredContent"].is_object(),
            "{tool}: no structured content"
        );
        server.assert_alive();
    }
    // Every worker was reaped: the server has no child left, alive or
    // not. (Linux: read from `/proc`; elsewhere the same code runs, and
    // this is not looked at.)
    #[cfg(target_os = "linux")]
    {
        let server_pid = server.child.id();
        let children: Vec<String> = std::fs::read_dir("/proc")
            .unwrap()
            .flatten()
            .filter_map(|entry| {
                let stat = std::fs::read_to_string(entry.path().join("stat")).ok()?;
                let after = stat.rsplit_once(')')?.1.to_string();
                let ppid = after.split_whitespace().nth(1)?.parse::<u32>().ok()?;
                (ppid == server_pid).then_some(stat)
            })
            .collect();
        assert_eq!(children, Vec::<String>::new());
    }
    server.close();
}

#[test]
fn requests_and_results_are_bounded_in_size() {
    // A request line of 100 MB, under the default cap of 128 MiB: the
    // server reads it, holds it once, and a worker answers it (here: a
    // source that large is refused). The answer is small, and the server
    // goes on.
    let mut server = Server::start(&["--hard-seconds", "60"]);
    let mut huge =
        br#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"sarfar_check","arguments":{"source":""#
            .to_vec();
    huge.resize(100_000_000, b'x');
    huge.extend_from_slice(br#""}}}"#);
    server.send_line(&huge);
    drop(huge);
    let (reply, bytes) = server.read();
    assert_eq!(reply["id"], 7, "{bytes} bytes");
    assert_eq!(reply["result"]["isError"], true);
    assert!(bytes < 16 << 10, "{bytes}");
    server.assert_alive();
    server.close();

    // A server with small caps of its own.
    let mut server = Server::start(&["--max-request", "64K", "--max-result", "4096"]);
    // A line over the request cap is dropped unread: it is never parsed,
    // so the answer has no id, and says how long the line was.
    let padded = format!("main {{\n    echo(1)\n}}\n// {}\n", "x".repeat(70_000));
    let message = json!({
        "jsonrpc": "2.0", "id": 5, "method": "tools/call",
        "params": {"name": "sarfar_check", "arguments": {"source": padded}}
    })
    .to_string();
    server.send_line(message.as_bytes());
    let (reply, bytes) = server.read();
    assert_eq!(reply["id"], Value::Null);
    assert_eq!(reply["error"]["code"], -32600);
    assert_eq!(
        reply["error"]["message"],
        format!(
            "Invalid Request: the message is {} bytes long, over the limit of 65536 bytes of one request (`sarfar mcp --max-request`); it was not read",
            message.len() + 1
        )
    );
    assert!(bytes < 1024);
    // A result over the cap is not returned in part: the answer is a
    // diagnostic that says what to ask for instead.
    let says = "main {\n    repeat 100 {\n        echo(\"0123456789012345678901234567890123456789\")\n    }\n}\n";
    let (result, bytes, _) = server.call("sarfar_run", json!({"source": says}));
    let diagnostic = stopped(&result, "SFR-E0112");
    assert_eq!(
        diagnostic["message"],
        "the result of this request is larger than 4096 bytes, the most `sarfar mcp` returns for one request, so none of it is returned"
    );
    assert!(
        diagnostic["suggested_fix"]
            .as_str()
            .unwrap()
            .contains("`sarfar mcp --max-result 8192`"),
        "{diagnostic}"
    );
    assert!(bytes < 4096, "{bytes}");
    // A small result still fits.
    server.assert_alive();
    server.close();
}

#[test]
fn a_stopped_worker_is_answered_for_every_kind_of_request() {
    let mut server = Server::start(&["--hard-seconds", "1"]);
    let spin = json!({"name": "sarfar_run", "arguments": {"source": SPIN, "max_steps": MOST_STEPS, "path": "spin.sfr"}});
    // A batch is one request line and has one worker: when it is
    // stopped, every request of the batch that has an id is answered, a
    // tool call in its tool's shape, and a notification is not.
    let batch = json!([
        {"jsonrpc": "2.0", "id": "a", "method": "tools/call", "params": spin},
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        {"jsonrpc": "2.0", "id": 9, "method": "ping"},
        {"jsonrpc": "2.0", "id": 10, "method": "tools/call", "params": {"name": "sarfar_fmt", "arguments": {"source": "main {}"}}}
    ]);
    server.send_line(batch.to_string().as_bytes());
    let (reply, bytes) = server.read();
    let replies = reply.as_array().expect("one reply for the batch");
    assert_eq!(replies.len(), 3, "{reply}");
    assert_eq!(replies[0]["id"], "a");
    let run = &replies[0]["result"];
    assert_eq!(run["isError"], true);
    let diagnostic = &run["structuredContent"]["diagnostics"][0];
    assert_eq!(diagnostic["id"], "SFR-E0112", "{reply}");
    assert_eq!(diagnostic["file"], "spin.sfr");
    assert_eq!(run["structuredContent"]["exit_code"], 6);
    assert_eq!(replies[1]["id"], 9);
    assert_eq!(replies[1]["error"]["code"], -32603, "{reply}");
    assert_eq!(replies[1]["error"]["data"]["diagnostic"], "SFR-E0112");
    assert_eq!(replies[2]["id"], 10);
    assert_eq!(
        replies[2]["result"]["structuredContent"]["formatted"],
        Value::Null
    );
    assert!(bytes < 16 << 10, "{bytes}");
    server.assert_alive();
    // A request of the current revision, which names its version in
    // `_meta`: the answer the server writes is complete in that form too.
    let mut modern = spin.clone();
    modern["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    let reply = server.request("tools/call", modern);
    assert_eq!(
        reply["result"]["structuredContent"]["diagnostics"][0]["id"], "SFR-E0112",
        "{reply}"
    );
    assert_eq!(reply["result"]["resultType"], "complete", "{reply}");
    assert_eq!(
        reply["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "sarfar"
    );
    // An id written with an escape, and keys in another order: the
    // server finds the id without building the request.
    server.send_line(
        format!(r#"{{"params":{spin},"method":"tools/call","\u0069d":"k\"1","jsonrpc":"2.0"}}"#)
            .as_bytes(),
    );
    let (reply, _) = server.read();
    assert_eq!(reply["id"], "k\"1", "{reply}");
    assert_eq!(
        reply["result"]["structuredContent"]["diagnostics"][0]["id"],
        "SFR-E0112"
    );
    // The session is still open: the server kept that bit itself.
    server.assert_alive();
    server.close();
}

#[test]
fn several_servers_at_once_share_nothing() {
    // Each call has a worker of its own, so servers that run hostile
    // calls at the same moment do not disturb each other.
    let threads: Vec<_> = (0..4)
        .map(|i| {
            std::thread::spawn(move || {
                let mut server = Server::start(&["--hard-memory", "256M", "--hard-seconds", "1"]);
                for round in 0..2 {
                    let (result, _, _) = if (i + round) % 2 == 0 {
                        server.call(
                            "sarfar_run",
                            json!({"source": GROW, "max_memory": MOST_BYTES, "max_steps": MOST_STEPS}),
                        )
                    } else {
                        server.call("sarfar_run", json!({"source": SPIN, "max_steps": MOST_STEPS}))
                    };
                    stopped(&result, "SFR-E0112");
                    let (result, _, _) = server.call(
                        "sarfar_run",
                        json!({"source": format!("main {{\n    echo({i} * 100 + {round})\n}}\n")}),
                    );
                    assert_eq!(
                        result["structuredContent"]["stdout"],
                        format!("{}\n", i * 100 + round)
                    );
                }
                server.close();
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
}

#[test]
fn the_servers_limits_are_its_operators_not_the_calls() {
    // Usage errors, before the server reads anything.
    for (args, says) in [
        (vec!["--bogus"], "unexpected argument `--bogus` (`sarfar mcp` takes `--hard-memory BYTES`, `--hard-seconds N`, `--max-request BYTES`, `--max-result BYTES`, `--audit-key-file FILE`, `--approvals DIR`, `--approval-key-file FILE`, and `--sandbox MODE`; see docs/mcp.md)"),
        (vec!["--hard-memory", "1M"], "`--hard-memory` must be at least 128M"),
        (vec!["--hard-seconds", "0"], "`--hard-seconds` needs a whole number of seconds above 0"),
        (vec!["--max-request", "big"], "`--max-request`: `big` is not a size"),
        (vec!["--max-result=1K", "--max-result=2K"], "`--max-result` given more than once"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_sarfar"))
            .arg("mcp")
            .args(&args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(says), "{args:?}: {stderr}");
        assert!(output.stdout.is_empty());
    }
    // A call cannot change its worker's limits: it asks for the most
    // steps and memory there are, and is still stopped after the server's
    // one second.
    let mut server = Server::start(&["--hard-seconds", "1"]);
    let (result, _, took) = server.call(
        "sarfar_run",
        json!({"source": SPIN, "max_steps": MOST_STEPS, "max_memory": MOST_BYTES}),
    );
    stopped(&result, "SFR-E0112");
    assert!(took < Duration::from_secs(30), "{took:?}");
    // No argument names a hard limit.
    let (result, _, _) = server.call("sarfar_run", json!({"source": SPIN, "hard_seconds": 1000}));
    assert_eq!(result["isError"], true);
    assert!(
        result["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("unknown argument `hard_seconds`"),
        "{result}"
    );
    server.assert_alive();
    server.close();
}

// Linux only: there a running program's file can be removed, and the
// server then cannot start itself again. (On Windows a running binary
// cannot be removed; the rule is the same code, `End::NotStarted`.)
#[cfg(target_os = "linux")]
#[test]
fn a_worker_that_cannot_be_started_is_a_diagnostic_too() {
    let dir = std::env::temp_dir().join(format!("sarfar-hard-mcp-gone-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let copy = dir.join("sarfar-copy");
    std::fs::copy(env!("CARGO_BIN_EXE_sarfar"), &copy).unwrap();
    let mut child = Command::new(&copy)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut ask = |message: Value| -> Value {
        writeln!(stdin, "{message}").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };
    ask(
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25", "capabilities": {}}}),
    );
    let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "sarfar_run", "arguments": {"source": "main {\n    echo(1)\n}\n"}}});
    let reply = ask(call.clone());
    assert_eq!(
        reply["result"]["structuredContent"]["stdout"], "1\n",
        "{reply}"
    );
    // The binary goes away under the running server.
    std::fs::remove_file(&copy).unwrap();
    let reply = ask(call);
    let result = &reply["result"];
    let diagnostic = stopped(result, "SFR-E0113");
    assert_eq!(diagnostic["category"], "internal");
    assert!(
        diagnostic["message"]
            .as_str()
            .unwrap()
            .contains("the worker process of this request could not be started"),
        "{diagnostic}"
    );
    assert_eq!(result["structuredContent"]["exit_code"], 6);
    // The server itself goes on, and says the same of every request:
    // it reads none of them itself.
    let reply = ask(json!({"jsonrpc": "2.0", "id": 4, "method": "ping"}));
    assert_eq!(reply["id"], 4);
    assert_eq!(reply["error"]["code"], -32603, "{reply}");
    assert_eq!(reply["error"]["data"]["diagnostic"], "SFR-E0113");
    drop(stdin);
    assert_eq!(child.wait().unwrap().code(), Some(0));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_stopped_call_shows_nothing_of_a_secret_it_held() {
    let mut server = Server::start(&["--hard-seconds", "1"]);
    // A program that reads the secret from the server's environment,
    // shows it masked, and never ends, with its audit log asked for.
    let holds = format!(
        "@allow(env: \"{var}\")\n\nmain {{\n    s := env_secret(\"{var}\").expect(\"the canary is set\")\n    echo(mask(s, 4))\n    mut n := 0\n    while s != secret(\"\") {{\n        n = n + 1\n    }}\n}}\n",
        var = canary::VAR
    );
    let (result, _, _) = server.call(
        "sarfar_run",
        json!({"source": holds, "allow_env": [canary::VAR], "audit": true, "max_steps": MOST_STEPS}),
    );
    stopped(&result, "SFR-E0112");
    assert_eq!(result["structuredContent"]["audit"][0]["record"], "aborted");
    canary::assert_absent(&result.to_string(), "a stopped run");
    // A call of an entry with the secret in its arguments, which the
    // server passes to its worker through a pipe with the request.
    let entry = "@entry\nhold(account: secret[string], n: int) -> int {\n    mut m := n\n    while account != secret(\"\") {\n        m = m + 1\n    }\n    return m\n}\n";
    let (result, _, _) = server.call(
        "sarfar_call",
        json!({
            "source": entry, "function": "hold", "max_steps": MOST_STEPS, "audit": true,
            "arguments": {"account": canary::CANARY, "n": 1}
        }),
    );
    stopped(&result, "SFR-E0112");
    let call = &result["structuredContent"];
    assert_eq!(call["status"], "stopped");
    assert_eq!(call["function"], "hold");
    assert_eq!(call["result"], Value::Null);
    assert_eq!(call["audit"][0]["record"], "aborted");
    canary::assert_absent(&result.to_string(), "a stopped call");
    // The same request without an id's worth of structure the server
    // could misread: the secret as the tool's name, the path, and the
    // function. A name is shown only when it is short, and these are the
    // caller's own words; the secret is not among what the server adds.
    let (result, _, _) = server.call(
        "sarfar_run",
        json!({"source": holds, "allow_env": [canary::VAR], "max_steps": MOST_STEPS, "path": "pay.sfr"}),
    );
    assert_eq!(
        stopped_at(&result, "SFR-E0112", "pay.sfr")["file"],
        "pay.sfr"
    );
    canary::assert_absent(&result.to_string(), "a stopped run with a path");
    server.assert_alive();
    server.close();
}

/// [`stopped`], for a call that named a `path`.
fn stopped_at<'a>(result: &'a Value, id: &str, path: &str) -> &'a Value {
    assert_eq!(result["isError"], true, "{result}");
    let diagnostics = result["structuredContent"]["diagnostics"]
        .as_array()
        .unwrap_or_else(|| panic!("no diagnostics in {result}"));
    assert_eq!(diagnostics.len(), 1, "{result}");
    assert_eq!(diagnostics[0]["id"], id, "{result}");
    assert_eq!(diagnostics[0]["file"], path, "{result}");
    &diagnostics[0]
}
