//! Approvals by a person on the command line, over HTTP, and over MCP
//! (`docs/approvals.md`): what each interface does at the step, and that
//! neither a client nor a program can answer in the person's place.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use serde_json::{json, Value};

const PAY: &str = r#"@entry
pay(vendor: string, cents: int) -> string {
    echo("asked")
    require_approval("Pay {cents} cents to {vendor}?")
    return "paid {vendor}"
}

main {
    who := "Ann"
    echo("before")
    require_approval("Pay {who}?")
    echo("after")
}
"#;
const ARGS: &str = r#"{"vendor": "Ann", "cents": 500}"#;
const STORE: [&str; 4] = ["--approvals", "asked", "--approval-key-file", "key"];

/// A directory with the program and a key, removed at the end.
struct Desk(PathBuf);

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Desk {
    fn new(label: &str) -> Desk {
        let dir =
            std::env::temp_dir().join(format!("sarfar-approvals-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("pay.sfr"), PAY).unwrap();
        fs::write(dir.join("key"), format!("{:>40}", std::process::id())).unwrap();
        Desk(dir)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sarfar"));
        command.current_dir(&self.0);
        command
    }

    /// Run `sarfar` with `args`: its exit code, stdout, and stderr.
    fn ended(&self, args: &[&str]) -> (i32, String, String) {
        let out = self
            .command()
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        (
            out.status.code().unwrap(),
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    }

    fn call(&self, more: &[&str]) -> (i32, String, String) {
        let args = [
            &["call", "pay.sfr", "pay", "--args", ARGS],
            &STORE[..],
            more,
        ]
        .concat();
        self.ended(&args)
    }

    /// Answer the request of `digest` as a person with the key does.
    fn answer(&self, digest: &str, how: &[&str]) -> String {
        // Two answers in one millisecond would be one.
        std::thread::sleep(Duration::from_millis(2));
        let file = format!("asked/{digest}.request.json");
        let args = [&["approve", &file, "--key-file", "key", "--by", "ann"], how].concat();
        let (code, out, err) = self.ended(&args);
        assert_eq!(code, 0, "{out}{err}");
        out
    }

    /// The digests of the requests that were written.
    fn asked(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.0.join("asked"))
            .unwrap()
            .filter_map(|entry| {
                let name = entry.unwrap().file_name().into_string().unwrap();
                name.strip_suffix(".request.json").map(str::to_string)
            })
            .collect();
        names.sort();
        names
    }
}

#[test]
fn a_call_waits_and_goes_on_under_every_kind_of_worker() {
    let desk = Desk::new("call");
    let (code, out, err) = desk.call(&[]);
    assert_eq!((code, out.as_str()), (7, ""), "{err}");
    assert!(err.starts_with("asked\nerror[SFR-E0128]"), "{err}");
    let digest = desk.asked().pop().unwrap();
    // The fix is the command, which works as it is but for the key.
    assert!(err.contains(&format!("{digest}.request.json --key-file KEY`")));

    for strict in [&[][..], &["--strict"][..]] {
        // The worker of `--strict` gives the same exit codes and report.
        let (code, out, _) = desk.call(&[strict, &["--output", "json"]].concat());
        assert_eq!(code, 7);
        let report: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(report["status"], "needs_approval");
        assert_eq!(report["stdout"], "asked\n");
        assert_eq!(report["result"], Value::Null);
        assert_eq!(report["approval"]["digest"], digest);
        let file = fs::read_to_string(desk.0.join(format!("asked/{digest}.request.json")));
        assert_eq!(
            format!("{}\n", report["approval"]["request"].as_str().unwrap()),
            file.unwrap()
        );

        desk.answer(&digest, &["--deny", "--reason", "not this month"]);
        let (code, _, err) = desk.call(strict);
        assert_eq!(code, 8);
        assert!(
            err.contains("SFR-E0129") && err.contains("not this month"),
            "{err}"
        );

        desk.answer(&digest, &["--yes"]);
        let log = desk.0.join("log");
        let (code, out, err) = desk.call(&[strict, &["--audit", "log"]].concat());
        assert_eq!((code, out.as_str()), (0, "\"paid Ann\"\n"), "{err}");
        let log = fs::read_to_string(log).unwrap();
        assert!(log.contains("\"action\":\"approved\"") && log.contains(&digest));
        // No text and no value of the request is in the log.
        assert!(!log.contains("cents to Ann"));
        assert_eq!(desk.call(strict).0, 7);
    }
    let (code, out, _) = desk.ended(&["audit", "summarize", "log"]);
    assert!(code == 0 && out.contains("approvals: 1 approved"), "{out}");
}

#[test]
fn a_run_keeps_what_it_printed_before_the_step() {
    let desk = Desk::new("run");
    let run = [&["run", "pay.sfr"], &STORE[..]].concat();
    let (code, out, _) = desk.ended(&run);
    assert_eq!((code, out.as_str()), (7, "before\n"));
    let json = desk.ended(&[&run[..], &["--output", "json"]].concat());
    let report: Value = serde_json::from_str(&json.1).unwrap();
    let digest = desk.asked().pop().unwrap();
    assert_eq!((json.0, &report["approval"]["digest"]), (7, &json!(digest)));
    desk.answer(&digest, &["--yes"]);
    // Arguments of the program are part of the question.
    let other = desk.ended(&[&run[..], &["--", "x"]].concat());
    assert_eq!(other.0, 7);
    assert_eq!(desk.ended(&run), (0, "before\nafter\n".into(), "".into()));
}

#[test]
fn approve_shows_everything_and_answers_nothing_by_itself() {
    let desk = Desk::new("approve");
    desk.call(&[]);
    let digest = desk.asked().pop().unwrap();
    let file = format!("asked/{digest}.request.json");
    let shown = desk.answer(&digest, &["--yes", "--valid-for", "30m"]);
    for part in [
        "\"Pay 500 cents to Ann?\"",
        "value \"cents\":\n    500\n",
        "value \"vendor\":\n    \"Ann\"\n",
        "the entry \"pay\", arguments sha256:\n    \"",
        "of \"pay.sfr\", sha256:\n    \"",
        &digest,
        "approved by \"ann\" until ",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    let again = desk.answer(&digest, &["--deny"]);
    assert!(again.contains("NOTE: this same question was approved, and not used yet"));
    desk.answer(&digest, &["--yes"]);
    assert_eq!(desk.call(&[]).0, 0);
    let again = desk.answer(&digest, &["--deny"]);
    assert!(again.contains("and USED at"), "{again}");

    // Also when the mark of the use is there and says nothing.
    desk.answer(&digest, &["--yes"]);
    let text = fs::read_to_string(desk.0.join(format!("asked/{digest}.answer.json"))).unwrap();
    let answer: Value = serde_json::from_str(&text).unwrap();
    let mark = format!("asked/{}.used", answer["mac"].as_str().unwrap());
    fs::create_dir(desk.0.join(mark)).unwrap();
    let again = desk.answer(&digest, &["--deny"]);
    assert!(again.contains("and USED at"), "{again}");

    // Without a terminal nothing is answered, and nothing written.
    let answer = desk.0.join(format!("asked/{digest}.answer.json"));
    fs::remove_file(&answer).unwrap();
    let base = ["approve", file.as_str(), "--key-file", "key", "--by", "ann"];
    let (code, _, err) = desk.ended(&base);
    assert!(code == 2 && err.contains("no terminal"), "{err}");
    for (args, says) in [
        (&["approve"][..], "missing request"),
        (&["approve", &file, "--yes"][..], "missing `--key-file KEY`"),
        (&[&base[..], &["--yes", "--deny"]].concat()[..], "together"),
        (
            &[&base[..], &["--yes", "--reason", "x"]].concat()[..],
            "--deny",
        ),
        (
            &[&base[..], &["--yes", "--valid-for", "0h"]].concat()[..],
            "--valid-for",
        ),
        (
            &[&base[..], &["--yes", "--valid-for", "31d"]].concat()[..],
            "--valid-for",
        ),
        (
            &[&base[..], &["--yes", "--valid-for", "8"]].concat()[..],
            "--valid-for",
        ),
        (
            &[&base[..4], &["--yes", "--by", "a\nb"]].concat()[..],
            "one line",
        ),
        (&[&base[..], &["--yes", "x"]].concat()[..], "unexpected"),
        (&[&base[..], &["--always"]].concat()[..], "unknown option"),
        (
            &["run", "pay.sfr", "--approvals", "asked"][..],
            "--approval-key-file",
        ),
        (
            &["run", "pay.sfr", "--approval-key-file", "key"][..],
            "--approvals DIR",
        ),
        (
            &["test", "pay.sfr", "--approvals", "asked"][..],
            "--approvals",
        ),
    ] {
        let (code, _, err) = desk.ended(args);
        assert!(code == 2 && err.contains(says), "{args:?}: {code} {err}");
    }
    // A request that was changed, and a key that is none.
    let text = fs::read_to_string(desk.0.join(&file)).unwrap();
    fs::write(
        desk.0.join("changed"),
        text.replace("{\"request\"", "{\"x\":1,\"request\""),
    )
    .unwrap();
    fs::write(desk.0.join("short"), "secret").unwrap();
    let changed = [
        "approve",
        "changed",
        "--key-file",
        "key",
        "--by",
        "a",
        "--yes",
    ];
    let short = [
        "approve",
        file.as_str(),
        "--key-file",
        "short",
        "--by",
        "a",
        "--yes",
    ];
    for args in [&changed[..], &short[..]] {
        let (code, _, err) = desk.ended(args);
        assert!(code == 3 && err.contains("SFR-E0024"), "{err}");
        assert!(!err.contains("secret"));
    }
    let run = [
        "run",
        "pay.sfr",
        "--approvals",
        "asked",
        "--approval-key-file",
        "short",
    ];
    assert_eq!(desk.ended(&run).0, 3);
    let run = [
        "run",
        "pay.sfr",
        "--approvals",
        "key",
        "--approval-key-file",
        "key",
    ];
    assert_eq!(desk.ended(&run).0, 3);
    assert!(!answer.exists());
}

#[cfg(unix)]
#[test]
fn a_file_name_cannot_write_to_the_terminal() {
    // `asked/*` finds the names that whoever writes there gave.
    let desk = Desk::new("names");
    let name = "x\u{1b}[2J\u{202e}.request.json";
    fs::write(desk.0.join(name), "{}").unwrap();
    let base = ["--by", "ann", "--yes", "--key-file"];
    for (args, code) in [
        ([&["approve", name][..], &base, &["key"]].concat(), 3),
        ([&["approve", name, name][..], &base, &["key"]].concat(), 2),
        ([&["approve", name][..], &base, &[name]].concat(), 3),
    ] {
        let ended = desk.ended(&args);
        assert_eq!(ended.0, code, "{ended:?}");
        assert!(ended.2.contains("x\\u001b[2J\\u202e"), "{}", ended.2);
        assert!(!ended.2.contains(['\u{1b}', '\u{202e}']));
    }
}

/// The process of a test, ended with it.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn serve(desk: &Desk, more: &[&str]) -> (Running, u16) {
    let mut child = desk
        .command()
        .args(["serve", "pay.sfr", "--listen", "127.0.0.1:0"])
        .args(more)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut log = BufReader::new(child.stderr.take().unwrap()).lines();
    let port = loop {
        let line = log.next().expect("the server ended").unwrap();
        if let Some(address) = line.strip_prefix("sarfar serve: listening on ") {
            break address.rsplit(':').next().unwrap().parse().unwrap();
        }
    };
    std::thread::spawn(move || log.for_each(drop));
    (Running(child), port)
}

fn post(port: u16, body: &str) -> (u16, Value) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(90)))
        .unwrap();
    write!(
        stream,
        "POST /call/pay HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let status = answer.split(' ').nth(1).unwrap().parse().unwrap();
    let body = answer.split_once("\r\n\r\n").unwrap().1;
    (status, serde_json::from_str(body).unwrap())
}

#[test]
fn a_server_answers_409_until_a_person_answered() {
    let desk = Desk::new("serve");
    let (_server, port) = serve(&desk, &STORE);
    let (status, body) = post(port, ARGS);
    assert_eq!((status, &body["status"]), (409, &json!("needs_approval")));
    let digest = body["approval"]["digest"].as_str().unwrap().to_string();
    assert!(body["approval"]["request"]
        .as_str()
        .unwrap()
        .contains("Pay 500 cents to Ann?"));
    // A client learns no path of the server's machine.
    assert!(!body.to_string().contains(desk.0.to_str().unwrap()));
    assert_eq!(desk.asked(), [digest.as_str()]);
    desk.answer(&digest, &["--deny"]);
    let (status, body) = post(port, ARGS);
    assert_eq!((status, &body["status"]), (403, &json!("denied")));
    desk.answer(&digest, &["--yes"]);
    let (status, body) = post(port, ARGS);
    assert_eq!((status, &body["result"]), (200, &json!("paid Ann")));
    // Many at once with one yes: one goes on.
    desk.answer(&digest, &["--yes"]);
    let through = std::thread::scope(|scope| {
        let calls: Vec<_> = (0..6)
            .map(|_| scope.spawn(move || post(port, ARGS).0))
            .collect();
        calls
            .into_iter()
            .map(|call| call.join().unwrap())
            .filter(|status| *status == 200)
            .count()
    });
    assert_eq!(through, 1);
    // An answer in the request is an argument that nobody declared.
    let (status, _) = post(port, r#"{"vendor": "Ann", "cents": 500, "approval": {}}"#);
    assert_eq!(status, 422);
}

#[test]
fn a_server_that_keeps_errors_inside_names_only_the_question() {
    let desk = Desk::new("private");
    let (_server, port) = serve(&desk, &[&STORE[..], &["--private-errors"]].concat());
    let (status, body) = post(port, ARGS);
    assert_eq!(status, 409);
    assert_eq!(
        body["approval"],
        json!({"digest": desk.asked().pop().unwrap()})
    );
    assert!(!body.to_string().contains("500 cents"), "{body}");
    desk.answer(
        body["approval"]["digest"].as_str().unwrap(),
        &["--deny", "--reason", "Ann is a fraud"],
    );
    let (status, body) = post(port, ARGS);
    assert_eq!(status, 403);
    assert!(!body.to_string().contains("fraud"), "{body}");
}

/// Send tool calls to one `sarfar mcp` and give their results.
fn mcp(desk: &Desk, flags: &[&str], calls: &[(&str, Value)]) -> Vec<Value> {
    let mut child = desk
        .command()
        .arg("mcp")
        .args(flags)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut ask = |message: Value| -> Value {
        writeln!(input, "{message}").unwrap();
        serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap()
    };
    ask(
        json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
        "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}}),
    );
    let results = calls
        .iter()
        .map(|(tool, arguments)| {
            ask(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": tool, "arguments": arguments}}))["result"]
                .clone()
        })
        .collect();
    drop(input);
    child.wait().unwrap();
    results
}

#[test]
fn an_agent_gets_the_question_and_cannot_answer_it() {
    let desk = Desk::new("mcp");
    let call = json!({"source": PAY, "path": "pay.sfr", "function": "pay",
        "arguments": {"vendor": "Ann", "cents": 500}});
    let run = json!({"source": PAY, "path": "pay.sfr"});
    let both = [("sarfar_call", call.clone()), ("sarfar_run", run.clone())];
    for flags in [&[][..], &STORE[..]] {
        for result in mcp(&desk, flags, &both) {
            assert_eq!(result["isError"], true);
            let result = &result["structuredContent"];
            assert_eq!(result["exit_code"], 7);
            assert_eq!(result["diagnostics"][0]["id"], "SFR-E0128");
            assert!(result["approval"]["request"].is_string());
            assert!(!result.to_string().contains(desk.0.to_str().unwrap()));
        }
    }
    assert_eq!(desk.asked().len(), 2);
    // Whatever a call grants, its program reads neither the key nor an
    // answer, and writes none; and no argument of a tool names a store.
    let dir = fs::canonicalize(&desk.0).unwrap();
    let path = |name: &str| format!("{:?}", dir.join(name).to_str().unwrap());
    let digest = &desk.asked()[0];
    let source = format!(
        "main {{\n    echo(read_file({}))\n    echo(read_file({}))\n    echo(write_file({}, \"x\"))\n}}\n",
        path("key"),
        path(&format!("asked/{digest}.request.json")),
        path(&format!("asked/{digest}.answer.json")),
    );
    let mut named = call.clone();
    named["approvals"] = json!("asked");
    let results = mcp(
        &desk,
        &STORE,
        &[
            (
                "sarfar_run",
                json!({"source": source, "allow_read": true, "allow_write": true}),
            ),
            ("sarfar_call", named),
        ],
    );
    let out = results[0]["structuredContent"]["stdout"].as_str().unwrap();
    assert_eq!(out.matches("permission denied").count(), 3, "{out}");
    assert_eq!(results[1]["isError"], true);
    assert!(results[1].to_string().contains("approvals"));

    for digest in desk.asked() {
        desk.answer(&digest, &["--yes"]);
    }
    let results = mcp(&desk, &STORE, &[&both[..], &both[..]].concat());
    let codes: Vec<&Value> = results
        .iter()
        .map(|result| &result["structuredContent"]["exit_code"])
        .collect();
    assert_eq!(codes, [&json!(0), &json!(0), &json!(7), &json!(7)]);
}

#[test]
fn a_store_that_cannot_be_used_starts_nothing() {
    let desk = Desk::new("start");
    for args in [
        &["serve", "pay.sfr", "--approvals", "asked"][..],
        &["mcp", "--approvals", "asked"][..],
    ] {
        assert_eq!(desk.ended(args).0, 2, "{args:?}");
    }
    let missing = ["--approvals", "asked", "--approval-key-file", "none"];
    assert_eq!(
        desk.ended(&[&["serve", "pay.sfr"][..], &missing].concat())
            .0,
        3
    );
    assert_ne!(desk.ended(&[&["mcp"][..], &missing].concat()).0, 0);
    // Made for this user alone.
    assert_eq!(desk.call(&[]).0, 7);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(Path::new(&desk.0).join("asked"))
            .unwrap()
            .permissions();
        assert_eq!(mode.mode() & 0o777, 0o700);
    }
}
