//! `sarfar lsp` with a worker process for every check and every request
//! about a document (`docs/editors.md`): a document that makes the
//! checker pass a hard limit gets a diagnostic, and the session goes on.
//!
//! The servers of these tests give a worker 512 MiB of address space, of
//! which 128 MiB is heap, and every read from a server has a deadline.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const PATIENCE: Duration = Duration::from_secs(90);

struct Client {
    child: Child,
    stdin: Option<ChildStdin>,
    messages: Receiver<Value>,
    next_id: i64,
}

impl Client {
    /// A server started with `args`, after `initialize`.
    fn start(args: &[&str]) -> Client {
        let mut child = Command::new(env!("CARGO_BIN_EXE_sarfar"))
            .arg("lsp")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let (send, messages) = mpsc::channel();
        std::thread::spawn(move || loop {
            let mut length = None;
            loop {
                let mut line = String::new();
                if stdout.read_line(&mut line).unwrap_or(0) == 0 {
                    return;
                }
                let line = line.trim_end();
                if line.is_empty() {
                    break;
                }
                if let Some(value) = line.strip_prefix("Content-Length: ") {
                    length = value.parse::<usize>().ok();
                }
            }
            let mut body = vec![0u8; length.expect("a Content-Length header")];
            if stdout.read_exact(&mut body).is_err() {
                return;
            }
            let message: Value = serde_json::from_slice(&body).expect("a JSON body");
            if send.send(message).is_err() {
                return;
            }
        });
        let mut client = Client {
            child,
            stdin,
            messages,
            next_id: 1,
        };
        let reply = client.request("initialize", json!({"capabilities": {}}));
        assert!(reply["result"]["capabilities"].is_object(), "{reply}");
        client.notify("initialized", json!({}));
        client
    }

    fn send(&mut self, message: &Value) {
        let body = message.to_string();
        let stdin = self.stdin.as_mut().unwrap();
        write!(stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        stdin.flush().unwrap();
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    fn read(&mut self) -> Value {
        self.messages
            .recv_timeout(PATIENCE)
            .expect("the server did not answer in time, or closed its output")
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let reply = self.read();
        assert_eq!(reply["id"], json!(id), "{reply}");
        reply
    }

    /// Open a document and return the diagnostics published for it.
    fn open(&mut self, uri: &str, text: &str) -> Value {
        self.notify(
            "textDocument/didOpen",
            json!({"textDocument": {"uri": uri, "languageId": "sarfar", "version": 1, "text": text}}),
        );
        let published = self.read();
        assert_eq!(
            published["method"], "textDocument/publishDiagnostics",
            "{published}"
        );
        assert_eq!(published["params"]["uri"], uri);
        published["params"]["diagnostics"].clone()
    }

    fn close(mut self) {
        let reply = self.request("shutdown", Value::Null);
        assert_eq!(reply["result"], Value::Null);
        self.notify("exit", Value::Null);
        let started = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert_eq!(status.code(), Some(0));
                return;
            }
            if started.elapsed() > PATIENCE {
                let _ = self.child.kill();
                panic!("the server did not exit");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A `file://` URI in the temporary directory, which no test writes to.
fn uri(name: &str) -> String {
    let path = std::env::temp_dir().join(format!("sarfar-hard-lsp-{}", std::process::id()));
    let path = path.join(name).display().to_string().replace('\\', "/");
    if path.starts_with('/') {
        format!("file://{path}")
    } else {
        format!("file:///{path}")
    }
}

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

const GOOD: &str = "main {\n    total := 40 + 2\n    echo(total)\n}\n";

#[test]
fn a_document_that_stops_its_worker_gets_a_diagnostic_and_the_session_goes_on() {
    let mut client = Client::start(&["--hard-memory", "128M", "--hard-seconds", "60"]);
    // An ordinary document first: checked, and hovered, by workers.
    let good = uri("good.sfr");
    assert_eq!(client.open(&good, GOOD), json!([]));
    let hover = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": good}, "position": {"line": 1, "character": 13}}),
    );
    assert_eq!(
        hover["result"]["contents"]["value"], "```sarfar\nint\n```",
        "{hover}"
    );
    // A document whose check passes the worker's memory limit: one
    // diagnostic at its first line, with the id and the server's flag.
    let large = uri("large.sfr");
    let diagnostics = client.open(&large, &large_source());
    assert_eq!(
        diagnostics.as_array().map(Vec::len),
        Some(1),
        "{diagnostics}"
    );
    let diagnostic = &diagnostics[0];
    assert_eq!(diagnostic["code"], "SFR-E0112", "{diagnostic}");
    assert_eq!(
        diagnostic["range"]["start"],
        json!({"line": 0, "character": 0})
    );
    let message = diagnostic["message"].as_str().unwrap();
    assert!(
        message.contains("the worker process of the check of this document passed the hard memory limit of 134217728 bytes"),
        "{message}"
    );
    assert!(
        message.contains("`sarfar lsp --hard-memory 268435456`"),
        "{message}"
    );
    // Requests about it are answered, with nothing: each is a worker
    // that is stopped the same way.
    let position = json!({"textDocument": {"uri": large}, "position": {"line": 1, "character": 5}});
    for method in [
        "textDocument/hover",
        "textDocument/definition",
        "textDocument/completion",
        "textDocument/documentSymbol",
        "textDocument/formatting",
    ] {
        let reply = client.request(method, position.clone());
        assert_eq!(reply["result"], Value::Null, "{method}: {reply}");
        assert!(reply.get("error").is_none(), "{method}: {reply}");
    }
    // A rename is refused with the reason, since `null` would read as
    // done.
    let mut rename = position.clone();
    rename["newName"] = json!("w");
    let reply = client.request("textDocument/rename", rename);
    assert_eq!(reply["error"]["code"], -32803, "{reply}");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("passed the hard memory limit"),
        "{reply}"
    );
    // The other document is as it was. (The large one is open, so its
    // text is handed to this worker too; it is not read, because the
    // good document does not import it.)
    let hover = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": good}, "position": {"line": 1, "character": 13}}),
    );
    assert_eq!(
        hover["result"]["contents"]["value"], "```sarfar\nint\n```",
        "{hover}"
    );
    // Fixing the large document clears its diagnostic.
    client.notify(
        "textDocument/didChange",
        json!({"textDocument": {"uri": large, "version": 2}, "contentChanges": [{"text": GOOD}]}),
    );
    let published = client.read();
    assert_eq!(published["params"]["uri"], large.as_str());
    assert_eq!(published["params"]["diagnostics"], json!([]));
    let symbols = client.request("textDocument/documentSymbol", position);
    assert_eq!(symbols["result"][0]["name"], "main", "{symbols}");
    client.close();
}

#[test]
fn a_check_that_runs_too_long_is_stopped_by_the_servers_time_limit() {
    // The exhaustiveness check of a match on a tuple of 30 bools took
    // minutes when the third review of the counted limits wrote it.
    // Whatever stops it now (a cap of the checker, or the worker's two
    // seconds), the document's diagnostics arrive in time.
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
    let mut client = Client::start(&["--hard-seconds", "2"]);
    let started = Instant::now();
    let diagnostics = client.open(&uri("tuple.sfr"), &tuple);
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "{:?}",
        started.elapsed()
    );
    for diagnostic in diagnostics.as_array().unwrap() {
        let code = diagnostic["code"].as_str().unwrap();
        assert!(code.starts_with("SFR-E"), "{diagnostic}");
        if code == "SFR-E0112" {
            assert!(
                diagnostic["message"]
                    .as_str()
                    .unwrap()
                    .contains("`sarfar lsp --hard-seconds 4`"),
                "{diagnostic}"
            );
        }
    }
    // The session goes on.
    assert_eq!(client.open(&uri("good.sfr"), GOOD), json!([]));
    client.close();
}

#[test]
fn the_language_servers_flags_are_checked() {
    for (args, says) in [
        (vec!["--stdio"], "unexpected argument `--stdio` (`sarfar lsp` takes `--hard-memory BYTES` and `--hard-seconds N`; see docs/editors.md)"),
        (vec!["--hard-memory", "64M"], "`--hard-memory` must be at least 128M"),
        (vec!["--hard-seconds", "none"], "`--hard-seconds` needs a whole number of seconds above 0"),
        (vec!["--hard-seconds=1", "--hard-seconds=2"], "`--hard-seconds` given more than once"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_sarfar"))
            .arg("lsp")
            .args(&args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(says), "{args:?}: {stderr}");
    }
    // A message over 64 MiB is passed over unread and answered with a
    // parse error; the next message is read.
    let mut client = Client::start(&[]);
    {
        let stdin = client.stdin.as_mut().unwrap();
        let length = (64usize << 20) + 1;
        write!(stdin, "Content-Length: {length}\r\n\r\n").unwrap();
        let block = vec![b' '; 1 << 20];
        let mut left = length;
        while left > 0 {
            let part = left.min(block.len());
            stdin.write_all(&block[..part]).unwrap();
            left -= part;
        }
        stdin.flush().unwrap();
    }
    let reply = client.read();
    assert_eq!(reply["error"]["code"], -32700, "{reply}");
    assert_eq!(client.open(&uri("after.sfr"), GOOD), json!([]));
    client.close();
}
