//! `sarfar serve` (`docs/serving.md`): the entries of a file over HTTP.
//!
//! Each test starts the real server on a free port of this machine and
//! talks to it over plain sockets, so that it can send what no HTTP
//! library would. Every read has a deadline, every limit a test wants to
//! meet is small, and a server is killed when its test ends, so a failure
//! ends a test instead of hanging it.

use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// How long anything here may take before the test fails: for a loaded CI
/// machine, not what is expected.
const PATIENCE: Duration = Duration::from_secs(90);

const VAT: &str = r#"{"net": {"amount": "100.00", "currency": "EUR"}, "rate": "0.19"}"#;

/// Entries that end in every way a call can.
const WAYS: &str = r#"// Every way a call ends.
@entry
twice(n: int) -> int
    requires n < 1000
{
    echo("twice of {n}")
    return n * 2
}

@entry
half(n: int) -> Result[int, string] {
    if n % 2 == 1 {
        return Result.Err(error: "{n} is odd")
    }
    return Result.Ok(value: n / 2)
}

@entry
wrong(n: int) -> int
    ensures result > n
{
    echo("about to be wrong")
    return n
}

@entry
spin() {
    mut n := 0
    while true {
        n = n + 1
    }
}

@entry
grow() -> int {
    mut s := "0123456789abcdef"
    while true {
        s = s + s
    }
    return len(s)
}

@entry
steps(n: int) -> int {
    mut sum := 0
    for i in 0..n {
        sum = sum + i % 7
    }
    return sum
}

@entry
long(n: int) -> string {
    mut s := "0123456789abcdef"
    while len(s) < n {
        s = s + s
    }
    return s
}

@entry
tail(account: secret[string]) -> string {
    return mask(account, 4)
}

not_marked(n: int) -> int {
    return n
}
"#;

fn sarfar() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sarfar"));
    command.current_dir(workspace());
    command
}

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "sarfar-servetest-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

/// `text` written to `name` in `dir`.
fn write(dir: &Path, name: &str, text: &str) -> String {
    let file = dir.join(name);
    fs::write(&file, text).unwrap();
    file.to_str().unwrap().to_string()
}

/// A running server.
struct Server {
    child: Child,
    port: u16,
    /// What it wrote to standard error so far.
    log: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn start(args: &[&str]) -> Server {
        let mut command = sarfar();
        command.arg("serve").args(args);
        if !args.iter().any(|arg| arg.starts_with("--listen")) {
            command.args(["--listen", "127.0.0.1:0"]);
        }
        Server::spawn(command)
    }

    fn spawn(mut command: Command) -> Server {
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stderr = child.stderr.take().unwrap();
        let log = Arc::new(Mutex::new(Vec::new()));
        let lines = Arc::clone(&log);
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines() {
                let Ok(line) = line else { break };
                lines.lock().unwrap().push(line);
            }
        });
        let mut server = Server {
            child,
            port: 0,
            log,
        };
        let started = Instant::now();
        while server.port == 0 {
            let ready = server.log.lock().unwrap().iter().find_map(|line| {
                line.strip_prefix("sarfar serve: listening on http://")
                    .and_then(|address| address.rsplit(':').next()?.parse().ok())
            });
            if let Some(port) = ready {
                server.port = port;
            } else {
                assert!(
                    started.elapsed() < PATIENCE && server.child.try_wait().unwrap().is_none(),
                    "the server did not start: {:?}",
                    server.log.lock().unwrap()
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        server
    }

    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        stream.set_write_timeout(Some(PATIENCE)).unwrap();
        stream
    }

    /// Send `bytes` and read the answer. A server may answer and close
    /// before it was sent everything, so a write that fails is no failure.
    fn raw(&self, bytes: &[u8]) -> Answer {
        let mut stream = self.connect();
        let _ = stream.write_all(bytes);
        Answer::read(stream)
    }

    fn send(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Answer {
        self.raw(&self.request(method, path, headers, body))
    }

    /// The bytes of a request. `Host` and, with a body, the headers of a
    /// JSON body are added unless `headers` holds them; a header with an
    /// empty value is left out.
    fn request(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Vec<u8> {
        let mut all: Vec<(&str, String)> = vec![("Host", format!("127.0.0.1:{}", self.port))];
        if !body.is_empty() || method == "POST" {
            all.push(("Content-Type", "application/json".to_string()));
            all.push(("Content-Length", body.len().to_string()));
        }
        for (name, value) in headers {
            all.retain(|(known, _)| !known.eq_ignore_ascii_case(name));
            if !value.is_empty() {
                all.push((name, value.to_string()));
            }
        }
        let mut text = format!("{method} {path} HTTP/1.1\r\n");
        for (name, value) in all {
            text.push_str(&format!("{name}: {value}\r\n"));
        }
        text.push_str("\r\n");
        text.push_str(body);
        text.into_bytes()
    }

    fn call(&self, entry: &str, body: &str) -> Answer {
        self.send("POST", &format!("/call/{entry}"), &[], body)
    }

    /// The server still answers, and right.
    fn assert_alive(&self) {
        assert_eq!(self.send("GET", "/health", &[], "").status, 200);
    }

    /// Wait for a line of the log that holds `text`.
    fn logged(&self, text: &str) -> String {
        let started = Instant::now();
        loop {
            if let Some(line) = self
                .log
                .lock()
                .unwrap()
                .iter()
                .find(|line| line.contains(text))
            {
                return line.clone();
            }
            assert!(
                started.elapsed() < PATIENCE,
                "nothing in the log says {text}: {:?}",
                self.log.lock().unwrap()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Wait until the server ended by itself: its exit code.
    #[cfg(unix)]
    fn ended(&mut self) -> Option<i32> {
        let started = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status.code();
            }
            assert!(started.elapsed() < PATIENCE, "the server did not end");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Ask the server to end, as a service manager does.
    #[cfg(unix)]
    fn terminate(&self) {
        let done = Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status()
            .unwrap();
        assert!(done.success());
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Debug)]
struct Answer {
    status: u16,
    head: String,
    body: String,
}

impl Answer {
    fn read(mut stream: TcpStream) -> Answer {
        let mut bytes = Vec::new();
        // A connection the server reset after its answer still gave it.
        let mut chunk = [0u8; 65536];
        loop {
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => bytes.extend_from_slice(&chunk[..n]),
                Err(err) if err.kind() == ErrorKind::Interrupted => {}
                Err(err)
                    if matches!(
                        err.kind(),
                        ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
                    ) =>
                {
                    break
                }
                Err(err) => panic!("no answer: {err}"),
            }
        }
        Answer::parse(&bytes)
    }

    fn parse(bytes: &[u8]) -> Answer {
        let text = String::from_utf8(bytes.to_vec()).expect("an answer in UTF-8");
        let text = text
            .strip_prefix("HTTP/1.1 100 Continue\r\n\r\n")
            .unwrap_or(&text);
        let (head, body) = text
            .split_once("\r\n\r\n")
            .unwrap_or_else(|| panic!("not an answer: {text:?}"));
        let status = head
            .strip_prefix("HTTP/1.1 ")
            .and_then(|rest| rest.get(..3)?.parse().ok())
            .unwrap_or_else(|| panic!("not an answer: {text:?}"));
        let answer = Answer {
            status,
            head: head.to_string(),
            body: body.to_string(),
        };
        assert_eq!(answer.header("connection"), Some("close"), "{head}");
        if let Some(length) = answer.header("content-length") {
            assert!(
                length == body.len().to_string() || body.is_empty(),
                "{head}: {} bytes",
                body.len()
            );
        }
        answer
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().skip(1).find_map(|line| {
            let (known, value) = line.split_once(": ")?;
            known.eq_ignore_ascii_case(name).then_some(value)
        })
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|err| panic!("{err}: {}", self.body))
    }

    /// The `reason` of a request that did not become a call.
    fn reason(&self) -> String {
        let json = self.json();
        assert_eq!(json["ok"], false, "{json}");
        assert_eq!(json["status"], "not_called", "{json}");
        for key in ["message", "suggested_fix"] {
            assert!(!json[key].as_str().unwrap().is_empty(), "{json}");
        }
        json["reason"].as_str().unwrap().to_string()
    }

    /// The id of the only diagnostic.
    fn diagnostic(&self) -> String {
        let json = self.json();
        let all = json["diagnostics"].as_array().unwrap().clone();
        assert_eq!(all.len(), 1, "{json}");
        all[0]["id"].as_str().unwrap().to_string()
    }
}

/// `sarfar serve ARGS`, which is expected not to start: its exit code and
/// what it says.
fn refused_start(args: &[&str]) -> (Option<i32>, String) {
    let mut child = sarfar()
        .arg("serve")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > PATIENCE {
            let _ = child.kill();
            panic!("the server started: {args:?}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let out = child.wait_with_output().unwrap();
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn a_call_is_answered_with_the_report_of_sarfar_call() {
    let dir = temp_dir("same");
    let ways = write(&dir, "ways.sfr", WAYS);
    let calling = "examples/calling.sfr";
    for (file, flags, cases) in [
        (
            calling,
            &[][..],
            &[
                ("vat", VAT, 200),
                (
                    "vat",
                    r#"{"net": {"amount": "100.00", "currency": "USD"}, "rate": "0.19"}"#,
                    422,
                ),
                (
                    "vat",
                    r#"{"net": {"amount": "100.00", "currency": "EUR"}, "rate": "1.5"}"#,
                    422,
                ),
                ("vat", r#"{"rate": "0.19"}"#, 422),
                ("vat", "{}", 422),
                (
                    "account_tail",
                    r#"{"account": "DE89370400440532013000"}"#,
                    200,
                ),
                (
                    "apply_payment",
                    r#"{"payment": {"amount": "100.00", "currency": "EUR"}, "invoices": [{"number": "A-1", "open": {"amount": "30.00", "currency": "EUR"}}]}"#,
                    200,
                ),
                (
                    "apply_payment",
                    r#"{"payment": {"amount": 100.00, "currency": "EUR"}, "invoices": [{"number": "A-1", "open": {"amount": "30.00", "currency": "EUR"}}]}"#,
                    422,
                ),
            ][..],
        ),
        (
            &ways,
            &["--numbers", "--max-steps", "200000", "--max-memory", "32M"],
            &[
                ("twice", r#"{"n": 21}"#, 200),
                ("twice", r#"{"n": 1000}"#, 422),
                // A repeated key, an unknown one, a number of another kind.
                ("twice", r#"{"n": 1, "n": 2}"#, 422),
                ("twice", r#"{"n": 1, "m": 2}"#, 422),
                ("twice", r#"{"n": 1.0}"#, 422),
                ("twice", "[1]", 422),
                // Not JSON.
                ("twice", r#"{"n": 1"#, 400),
                ("twice", "n=1", 400),
                ("half", r#"{"n": 4}"#, 200),
                ("half", r#"{"n": 5}"#, 200),
                ("wrong", r#"{"n": 4}"#, 500),
                // The limits the interpreter counts.
                ("spin", "{}", 500),
                ("grow", "{}", 500),
            ],
        ),
    ] {
        let mut args = vec![file];
        args.extend(flags);
        let server = Server::start(&args);
        for (entry, body, status) in cases {
            let answer = server.call(entry, body);
            // The limits the server has are those of a strict call.
            let called = sarfar()
                .args(["call", file, entry, "--output", "json", "--args", body])
                .args(flags)
                .args(["--hard-output", "4M"])
                .output()
                .unwrap();
            let called = String::from_utf8(called.stdout).unwrap();
            assert_eq!(answer.body, called.replace("\r\n", "\n"), "{entry} {body}");
            assert_eq!(answer.status, *status, "{entry} {body}: {}", answer.body);
            assert_eq!(answer.header("content-type"), Some("application/json"));
            assert!(answer.header("sarfar-call").is_some());
        }
        // The same call again and again, each in a process of its own.
        for _ in 0..3 {
            assert_eq!(server.call(cases[0].0, cases[0].1).status, 200);
        }
    }
}

#[test]
fn what_can_be_called_is_listed_and_described() {
    let server = Server::start(&["examples/calling.sfr"]);
    let entries = server.send("GET", "/entries", &[], "");
    let listed = sarfar()
        .args(["call", "examples/calling.sfr", "--list", "--output", "json"])
        .output()
        .unwrap();
    assert_eq!(entries.status, 200);
    assert_eq!(
        entries.body,
        String::from_utf8(listed.stdout)
            .unwrap()
            .replace("\r\n", "\n")
    );
    let answer = server.send("GET", "/openapi.json", &[], "");
    assert_eq!(answer.status, 200);
    let api = answer.json();
    assert_eq!(api["openapi"], "3.1.0");
    assert_eq!(api["info"]["title"], "calling.sfr");
    let paths: Vec<&str> = api["paths"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        paths,
        [
            "/call/account_tail",
            "/call/apply_payment",
            "/call/vat",
            "/entries",
            "/health",
            "/openapi.json"
        ]
    );
    let call = &api["paths"]["/call/apply_payment"]["post"];
    let body = &call["requestBody"]["content"]["application/json"]["schema"];
    assert_eq!(body["required"], json!(["payment", "invoices"]));
    assert_eq!(
        body["properties"]["invoices"]["items"]["$ref"],
        "#/components/schemas/Invoice"
    );
    assert_eq!(
        call["responses"]["200"]["content"]["application/json"]["schema"]["allOf"][1]["properties"]
            ["result"]["$ref"],
        "#/components/schemas/Applied"
    );
    assert!(call["description"]
        .as_str()
        .unwrap()
        .contains("requires sign(payment) > 0"));
    assert_eq!(call["security"], Value::Null);
    // Every reference points at something in the document.
    let mut open = vec![&api];
    let mut references = 0;
    while let Some(value) = open.pop() {
        match value {
            Value::Object(members) => {
                assert!(!members.contains_key("$defs"));
                if let Some(Value::String(to)) = members.get("$ref") {
                    references += 1;
                    assert!(api.pointer(&to[1..]).is_some(), "{to}");
                }
                open.extend(members.values());
            }
            Value::Array(items) => open.extend(items),
            _ => {}
        }
    }
    assert!(references > 5);
}

/// A decimal is a string in both directions; with `--numbers` it may be a
/// number in a body and is one in a result, and the description says each,
/// also of a type that is both a parameter's and a result's.
#[test]
fn numbers_are_taken_and_described_only_with_numbers() {
    let dir = temp_dir("numbers");
    let file = write(
        &dir,
        "rates.sfr",
        "struct Rate {\n    of: decimal\n}\n\nstruct Rates {\n    all: [Rate]\n}\n\n@entry\nsame(rates: Rates) -> Rates {\n    return rates\n}\n",
    );
    let number = r#"{"rates": {"all": [{"of": 0.5}]}}"#;
    let string = r#"{"rates": {"all": [{"of": "0.5"}]}}"#;
    let types = |server: &Server| {
        let api = server.send("GET", "/openapi.json", &[], "").json();
        let post = &api["paths"]["/call/same"]["post"];
        let answer = &post["responses"]["200"]["content"]["application/json"]["schema"];
        let parameter =
            &post["requestBody"]["content"]["application/json"]["schema"]["properties"]["rates"];
        [parameter, &answer["allOf"][1]["properties"]["result"]].map(|rates| {
            let follow = |to: &Value| {
                let to = to["$ref"].as_str().unwrap();
                api.pointer(&to[1..]).unwrap().clone()
            };
            follow(&follow(rates)["properties"]["all"]["items"])["properties"]["of"]["type"].clone()
        })
    };
    let server = Server::start(&[&file]);
    let answer = server.call("same", number);
    assert_eq!(answer.status, 422);
    let diagnostic = &answer.json()["diagnostics"][0];
    assert_eq!(diagnostic["id"], "SFR-E0122");
    assert!(diagnostic["message"]
        .as_str()
        .unwrap()
        .contains("$.rates.all[0].of: expected a decimal as a string"));
    assert_eq!(server.call("same", string).status, 200);
    assert_eq!(types(&server), [json!("string"), json!("string")]);
    let server = Server::start(&[&file, "--numbers"]);
    for body in [number, string] {
        let answer = server.call("same", body);
        assert_eq!(answer.status, 200);
        assert_eq!(answer.json()["result"]["all"][0]["of"], 0.5);
    }
    assert_eq!(
        types(&server),
        [json!(["string", "number"]), json!("number")]
    );
}

#[test]
fn types_that_no_component_can_be_named_after_keep_apart_in_the_description() {
    let dir = temp_dir("names");
    let file = write(
        &dir,
        "pages.sfr",
        "struct Page[T] {\n    items: [T]\n}\n\n@entry\nboth(a: Page[int], b: Page[string]) -> Page[int] {\n    echo(len(b.items))\n    return a\n}\n",
    );
    let server = Server::start(&[&file]);
    let api = server.send("GET", "/openapi.json", &[], "").json();
    let schemas = &api["components"]["schemas"];
    assert_eq!(
        schemas["Page_int_"]["properties"]["items"]["items"]["type"],
        "integer"
    );
    assert_eq!(
        schemas["Page_string_"]["properties"]["items"]["items"]["type"],
        "string"
    );
    assert_eq!(
        server
            .call("both", r#"{"a": {"items": [1]}, "b": {"items": ["x"]}}"#)
            .status,
        200
    );
}

#[test]
fn every_route_answers_its_methods_and_nothing_else() {
    let server = Server::start(&["examples/calling.sfr"]);
    for (method, path, status, reason) in [
        ("GET", "/health", 200, ""),
        ("GET", "/entries", 200, ""),
        ("GET", "/openapi.json", 200, ""),
        ("POST", "/health", 405, "wrong_method"),
        ("DELETE", "/entries", 405, "wrong_method"),
        ("PUT", "/call/vat", 405, "wrong_method"),
        ("GET", "/call/vat", 405, "wrong_method"),
        ("OPTIONS", "/call/vat", 405, "wrong_method"),
        ("BREW", "/health", 405, "wrong_method"),
        ("GET", "/", 404, "no_such_route"),
        ("GET", "/entries/", 404, "no_such_route"),
        ("GET", "/entries?x=1", 404, "no_such_route"),
        ("GET", "/../etc/passwd", 404, "no_such_route"),
        ("POST", "/call", 404, "no_such_route"),
        ("POST", "//call/vat", 404, "no_such_route"),
    ] {
        let answer = server.send(method, path, &[], "");
        assert_eq!(answer.status, status, "{method} {path}: {}", answer.body);
        if status != 200 {
            assert_eq!(answer.reason(), reason, "{method} {path}");
        }
        if status == 405 {
            assert!(answer.header("allow").is_some());
        }
    }
    assert_eq!(
        server.send("GET", "/health", &[], "").body,
        "{\"ok\":true}\n"
    );
    // `HEAD` is a `GET` whose body is only counted.
    let head = server.send("HEAD", "/entries", &[], "");
    assert_eq!((head.status, head.body.as_str()), (200, ""));
    let length = server.send("GET", "/entries", &[], "").body.len();
    assert_eq!(
        head.header("content-length"),
        Some(length.to_string().as_str())
    );
    // What is no entry: one answer, whether the function is there or not,
    // and nothing of the name that a terminal would act on.
    for name in ["paid_total", "nope", "vat/", "vat%00", "", "len", "VAT"] {
        let answer = server.call(name, VAT);
        assert_eq!(
            (answer.status, answer.diagnostic().as_str()),
            (404, "SFR-E0121"),
            "{name}"
        );
        assert_eq!(answer.json()["status"], "refused");
        assert_eq!(
            answer.json()["diagnostics"][0]["message"],
            format!("this server has no entry `{name}`")
        );
    }
}

#[test]
fn a_request_that_is_not_a_call_says_why() {
    let server = Server::start(&["examples/calling.sfr", "--max-body", "200"]);
    let post =
        |headers: &[(&str, &str)], body: &str| server.send("POST", "/call/vat", headers, body);
    let long = "x".repeat(300);
    for (headers, body, status, reason) in [
        (&[("Content-Type", "")][..], VAT, 415, "not_json"),
        (&[("Content-Type", "text/plain")], VAT, 415, "not_json"),
        (
            &[("Content-Type", "application/x-www-form-urlencoded")],
            VAT,
            415,
            "not_json",
        ),
        (
            &[("Content-Type", "application/json; charset=latin1")],
            VAT,
            415,
            "not_json",
        ),
        (
            &[("Content-Encoding", "gzip")],
            VAT,
            415,
            "content_encoding",
        ),
        (&[("Content-Length", "")], VAT, 411, "length_required"),
        (
            &[("Content-Length", ""), ("Transfer-Encoding", "chunked")],
            VAT,
            411,
            "length_required",
        ),
        (
            &[("Transfer-Encoding", "chunked")],
            VAT,
            400,
            "malformed_request",
        ),
        (&[], long.as_str(), 413, "body_too_large"),
        (
            &[("Content-Length", "99999999999999999999999999")],
            VAT,
            413,
            "body_too_large",
        ),
        (&[("Content-Length", "-1")], VAT, 400, "malformed_request"),
        (&[("Expect", "a-miracle")], VAT, 417, "expectation"),
        (&[("Host", "")], VAT, 400, "malformed_request"),
        (
            &[("X-Long", long.repeat(60).as_str())],
            VAT,
            431,
            "headers_too_large",
        ),
    ] {
        let answer = post(headers, body);
        assert_eq!(
            (answer.status, answer.reason().as_str()),
            (status, reason),
            "{headers:.60?}"
        );
    }
    for good in ["application/json", "Application/JSON; charset=\"UTF-8\""] {
        assert_eq!(post(&[("Content-Type", good)], VAT).status, 200);
    }
    let path = format!("/{}", "x".repeat(20_000));
    let answer = server.send("GET", &path, &[], "");
    assert_eq!(
        (answer.status, answer.reason().as_str()),
        (414, "path_too_long")
    );
    // A client that asks before it sends is told to go on, or not to.
    let answer = post(&[("Expect", "100-continue")], VAT);
    assert_eq!(answer.status, 200);
    let mut asks = server.connect();
    let head = server.request(
        "POST",
        "/call/vat",
        &[("Expect", "100-continue"), ("Content-Length", "64")],
        "",
    );
    asks.write_all(&head).unwrap();
    let mut go = [0u8; 25];
    asks.read_exact(&mut go).unwrap();
    assert_eq!(&go, b"HTTP/1.1 100 Continue\r\n\r\n");
    asks.write_all(VAT.as_bytes()).unwrap();
    assert_eq!(Answer::read(asks).status, 200);
    // A body that is not UTF-8 is refused as `--args-stdin` is.
    let mut bytes = server.request("POST", "/call/vat", &[("Content-Length", "3")], "");
    bytes.extend_from_slice(b"{\xff}");
    let answer = server.raw(&bytes);
    assert_eq!(
        (answer.status, answer.diagnostic().as_str()),
        (400, "SFR-E0024")
    );
    // No body at all is no object.
    let answer = post(&[], "");
    assert_eq!(
        (answer.status, answer.diagnostic().as_str()),
        (400, "SFR-E0122")
    );
}

#[test]
fn malformed_and_smuggled_requests_are_refused_and_nothing_after_a_request_is_read() {
    let server = Server::start(&["examples/calling.sfr"]);
    let ok = "Host: 127.0.0.1\r\n";
    for (bytes, status) in [
        ("GET /health HTTP/1.1\nHost: 127.0.0.1\n\n".to_string(), 400),
        ("\r\n\r\n".to_string(), 400),
        ("hello\r\n\r\n".to_string(), 400),
        (format!("GET /health\r\n{ok}\r\n"), 400),
        (format!("GET /health HTTP/3.0\r\n{ok}\r\n"), 505),
        ("PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n".to_string(), 505),
        (format!("GET http://127.0.0.1/health HTTP/1.1\r\n{ok}\r\n"), 400),
        (format!("CONNECT a:443 HTTP/1.1\r\n{ok}\r\n"), 400),
        (format!("GET /health HTTP/1.1\r\n{ok}{ok}\r\n"), 400),
        (format!("GET /health HTTP/1.1\r\n{ok}X : a\r\n\r\n"), 400),
        (format!("GET /health HTTP/1.1\r\n{ok}X: a\r\n b\r\n\r\n"), 400),
        (format!("GET /health HTTP/1.1\r\n{ok}X: a\0b\r\n\r\n"), 400),
        (format!("GET /health HTTP/1.1\r\n{ok}Content-Length: 1\r\nContent-Length: 2\r\n\r\n"), 400),
        (format!("GET /health HTTP/1.1\r\n{ok}Content-Length: 4\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"), 400),
        (format!("GET /health HTTP/1.1\r\n{ok}Transfer-Encoding: chunked\r\n\r\n0\r\n\r\n"), 411),
        ("\u{16}\u{3}\u{1}\u{2}\0\u{1}\0".to_string(), 400),
        // HTTP/1.0, as some proxies speak it.
        (format!("GET /health HTTP/1.0\r\n{ok}\r\n"), 200),
    ] {
        let answer = server.raw(bytes.as_bytes());
        assert_eq!(answer.status, status, "{bytes:?}: {}", answer.body);
    }
    // A second request behind the first, whether as pipelining or hidden
    // in what the first one's length leaves over, gets no answer.
    let mut two = server.request("POST", "/call/vat", &[], VAT);
    two.extend(server.request("GET", "/entries", &[], ""));
    let answer = server.raw(&two);
    assert_eq!(answer.status, 200);
    assert_eq!(answer.json()["function"], "vat");
    assert_eq!(answer.body.matches("HTTP/1.1").count(), 0);
    server.assert_alive();
}

#[test]
fn only_requests_meant_for_this_server_are_taken() {
    let server = Server::start(&[
        "examples/calling.sfr",
        "--allow-host",
        "api.example.com",
        // Browsers leave out the port that the scheme has anyway.
        "--allow-origin",
        "https://App.example.com:443",
        "--allow-origin",
        "http://[::1]:80",
        "--allow-origin",
        "http://localhost:443",
    ]);
    for (host, status) in [
        ("localhost", 200),
        ("LOCALHOST:1", 200),
        ("[::1]:80", 200),
        ("192.168.1.7", 200),
        ("Api.Example.com.", 200),
        // A name that a page's own DNS points at this machine.
        ("evil.example", 421),
        ("127.0.0.1.evil.example", 421),
        ("example.com", 421),
    ] {
        for path in ["/health", "/entries"] {
            let answer = server.send("GET", path, &[("Host", host)], "");
            assert_eq!(answer.status, status, "{host}");
        }
        let answer = server.send("POST", "/call/vat", &[("Host", host)], VAT);
        assert_eq!(answer.status, status, "{host}");
        if status == 421 {
            assert_eq!(answer.reason(), "wrong_host");
        }
    }
    let own = format!("http://127.0.0.1:{}", server.port);
    for (headers, status) in [
        (&[("Origin", "https://app.example.com")][..], 200),
        (
            &[
                ("Origin", "https://app.example.com"),
                ("Sec-Fetch-Site", "cross-site"),
            ],
            200,
        ),
        (&[("Sec-Fetch-Site", "none")], 200),
        (&[("Origin", "http://[::1]")], 200),
        (&[("Origin", "http://localhost:443")], 200),
        (&[("Origin", "http://localhost")], 403),
        (&[("Origin", "https://evil.example")], 403),
        (&[("Origin", "https://app.example.com.evil.example")], 403),
        (&[("Origin", "http://app.example.com")], 403),
        (&[("Origin", "null")], 403),
        (&[("Origin", own.as_str())], 403),
        (&[("Sec-Fetch-Site", "cross-site")], 403),
        (&[("Sec-Fetch-Site", "same-site")], 403),
    ] {
        let answer = server.send("POST", "/call/vat", headers, VAT);
        assert_eq!(answer.status, status, "{headers:?}");
        let allowed = answer.header("access-control-allow-origin");
        if status == 403 {
            assert_eq!(answer.reason(), "cross_site");
            assert_eq!(allowed, None);
        } else if headers[0].0 == "Origin" {
            assert_eq!(allowed, Some(headers[0].1));
        }
    }
    // What a browser asks before it sends JSON to another site.
    let asks = |origin: &str| {
        server.send(
            "OPTIONS",
            "/call/vat",
            &[
                ("Origin", origin),
                ("Access-Control-Request-Method", "POST"),
                ("Access-Control-Request-Headers", "content-type"),
            ],
            "",
        )
    };
    let answer = asks("https://app.example.com");
    assert_eq!(answer.status, 204);
    assert_eq!(answer.header("vary"), Some("Origin"));
    assert!(answer
        .header("access-control-allow-headers")
        .unwrap()
        .contains("Authorization"));
    assert_eq!(asks("https://evil.example").status, 403);
    // Without the flag no origin is taken, and no header of CORS sent.
    let closed = Server::start(&["examples/calling.sfr"]);
    let answer = closed.send(
        "OPTIONS",
        "/call/vat",
        &[
            ("Origin", "https://app.example.com"),
            ("Access-Control-Request-Method", "POST"),
        ],
        "",
    );
    assert_eq!(answer.status, 403);
    assert!(!answer.head.to_lowercase().contains("access-control"));
}

#[test]
fn a_server_with_a_token_answers_nobody_without_it() {
    let dir = temp_dir("token");
    let token = "0123456789abcdef0123456789abcdef-._~+/=";
    let file = write(&dir, "token", &format!("{token}\n"));
    let server = Server::start(&["examples/calling.sfr", "--token-file", &file]);
    let good = format!("Bearer {token}");
    let lower = format!("bearer  {token} ");
    let longer = format!("Bearer {token}x");
    let shorter = &good[..good.len() - 1];
    let basic = format!("Basic {token}");
    for (shown, status, reason) in [
        (good.as_str(), 200, ""),
        (&lower, 200, ""),
        ("", 401, "no_token"),
        (token, 401, "no_token"),
        (&basic, 401, "no_token"),
        ("Bearer ", 401, "no_token"),
        ("Bearer x", 401, "wrong_token"),
        (&longer, 401, "wrong_token"),
        (shorter, 401, "wrong_token"),
    ] {
        for (method, path, body) in [
            ("POST", "/call/vat", VAT),
            ("GET", "/entries", ""),
            ("GET", "/openapi.json", ""),
        ] {
            let answer = server.send(method, path, &[("Authorization", shown)], body);
            assert_eq!(answer.status, status, "{shown} {path}");
            if status == 401 {
                assert_eq!(answer.reason(), reason, "{shown}");
                assert_eq!(answer.header("www-authenticate"), Some("Bearer"));
                assert!(!answer.body.contains(token));
            }
        }
    }
    // Without a token nobody learns which paths there are.
    for path in ["/", "/call/nope", "/call/vat"] {
        assert_eq!(server.send("GET", path, &[], "").status, 401);
    }
    server.assert_alive();
    let api = server
        .send("GET", "/openapi.json", &[("Authorization", &good)], "")
        .json();
    assert_eq!(
        api["paths"]["/call/vat"]["post"]["security"],
        json!([{"token": []}])
    );
    assert_eq!(
        api["components"]["securitySchemes"]["token"]["scheme"],
        "bearer"
    );
    server.logged("401 wrong_token");
    assert!(!server
        .log
        .lock()
        .unwrap()
        .iter()
        .any(|line| line.contains(token)));
}

#[test]
fn a_program_cannot_reach_the_token_the_key_or_the_logs_of_other_calls() {
    let dir = temp_dir("withheld");
    let secret = "0123456789abcdef0123456789abcdef";
    let token = write(&dir, "token", secret);
    let copy = write(&dir, "copy", &format!("a copy: {secret}"));
    let key = write(&dir, "key", "fedcba9876543210fedcba9876543210");
    let logs = dir.join("logs");
    let file = write(
        &dir,
        "reach.sfr",
        r#"@allow(read)
@allow(write)

@entry
get(path: string) -> Result[string, string] {
    return read_file(path)
}

@entry
put(path: string) -> Result[int, string] {
    return write_file(path, "forged")
}
"#,
    );
    let dir_text = dir.to_str().unwrap();
    let server = Server::start(&[
        &file,
        "--token-file",
        &token,
        "--audit",
        logs.to_str().unwrap(),
        "--audit-key-file",
        &key,
        &format!("--allow-read={dir_text}"),
        &format!("--allow-write={dir_text}"),
        "--strict",
    ]);
    let bearer = format!("Bearer {secret}");
    let call = |entry: &str, path: &str| {
        let body = json!({ "path": path }).to_string();
        let answer = server.send(
            "POST",
            &format!("/call/{entry}"),
            &[("Authorization", &bearer)],
            &body,
        );
        assert_eq!(answer.status, 200, "{}", answer.body);
        assert!(!answer.body.contains(secret), "{}", answer.body);
        answer.json()["result"].clone()
    };
    // The grant is real: another file there can be read and written.
    let open = write(&dir, "open", "hello");
    assert_eq!(call("get", &open)["Ok"]["value"], "hello");
    assert!(call("put", &open)["Ok"]["value"].is_number());
    let first = fs::read_dir(&logs)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .min()
        .unwrap();
    let first = first.to_str().unwrap().to_string();
    let new = logs.join("new.jsonl").to_str().unwrap().to_string();
    let round = logs.join("..").join("token").to_str().unwrap().to_string();
    for (entry, path, says) in [
        (
            "get",
            token.as_str(),
            "holds the token of the server's clients",
        ),
        ("get", &round, "holds the token of the server's clients"),
        ("get", &copy, "holds the token of the server's clients"),
        ("put", &token, "holds the token of the server's clients"),
        ("get", &key, "holds the host's key for its audit logs"),
        ("put", &key, "holds the host's key for its audit logs"),
        (
            "get",
            &first,
            "is in the directory of the server's audit logs",
        ),
        (
            "put",
            &first,
            "is in the directory of the server's audit logs",
        ),
        (
            "put",
            &new,
            "is in the directory of the server's audit logs",
        ),
    ] {
        let result = call(entry, path);
        let error = result["Err"]["error"]
            .as_str()
            .unwrap_or_else(|| panic!("{entry} {path}: {result}"));
        assert!(error.contains(says), "{entry} {path}: {error}");
    }
    assert!(!Path::new(&new).exists());
}

#[test]
fn a_call_that_takes_everything_is_stopped_and_the_server_goes_on() {
    let dir = temp_dir("limits");
    let file = write(&dir, "ways.sfr", WAYS);
    for (entry, seconds, body, says, flag) in [
        ("spin", "1", "{}", "", "--hard-seconds 2"),
        // Where a clock keeps the limit on CPU time, a slow machine must
        // have the time to fill the memory first.
        ("grow", "60", "{}", "memory limit of", "--hard-memory"),
        (
            "long",
            "60",
            r#"{"n": 100000}"#,
            "wrote more than 65536 bytes",
            "--hard-output 131072",
        ),
    ] {
        let logs = dir.join(entry);
        let logs_text = logs.to_str().unwrap();
        // The counted limits are out of reach: the hard ones are what is
        // met.
        let server = Server::start(&[
            &file,
            "--max-steps",
            "100000000000",
            "--max-memory",
            "4G",
            "--hard-memory",
            "640M",
            "--hard-seconds",
            seconds,
            "--hard-wall-seconds",
            "60",
            "--hard-output",
            "64K",
            "--audit",
            logs_text,
        ]);
        let answer = server.call(entry, body);
        assert_eq!(
            (answer.status, answer.diagnostic().as_str()),
            (500, "SFR-E0112"),
            "{entry}: {}",
            answer.body
        );
        let report = answer.json();
        assert_eq!(report["status"], "stopped");
        assert_eq!(report["result"], Value::Null);
        let diagnostic = &report["diagnostics"][0];
        assert!(
            diagnostic["message"].as_str().unwrap().contains(says),
            "{report}"
        );
        let fix = diagnostic["suggested_fix"].as_str().unwrap();
        assert!(fix.contains(&format!("`sarfar serve {flag}")), "{fix}");
        // Its log says how it ended, and its seal is in the answer.
        let log = logs.join(format!("{}.jsonl", answer.header("sarfar-call").unwrap()));
        let seal = report["audit_seal"].as_str().unwrap();
        let verified = sarfar()
            .args(["audit", "verify", log.to_str().unwrap(), "--seal", seal])
            .output()
            .unwrap();
        // Whole, and ended by the server: `aborted`, which is incomplete.
        let shown = String::from_utf8_lossy(&verified.stdout).into_owned();
        assert_eq!(verified.status.code(), Some(4), "{shown}");
        assert_eq!(server.call("twice", r#"{"n": 2}"#).status, 200);
    }
}

#[test]
fn clients_that_are_slow_or_never_end_are_given_up() {
    let server = Server::start(&["examples/calling.sfr", "--request-seconds", "1"]);
    let started = Instant::now();
    // The headers do not come to their end; the body does not.
    let mut half_head = server.connect();
    half_head
        .write_all(b"POST /call/vat HTTP/1.1\r\nHost: local")
        .unwrap();
    let mut half_body = server.connect();
    let whole = server.request("POST", "/call/vat", &[], VAT);
    half_body.write_all(&whole[..whole.len() - 5]).unwrap();
    // One byte at a time, each in time, the request never.
    let trickle = server.connect();
    let mut writes = trickle.try_clone().unwrap();
    let head = whole.clone();
    let writer = std::thread::spawn(move || {
        for byte in head {
            if writes.write_all(&[byte]).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    });
    // Nothing at all is not worth an answer.
    let mut silent = server.connect();
    let mut nothing = Vec::new();
    // In the meantime others are served.
    assert_eq!(server.call("vat", VAT).status, 200);
    for stream in [half_head, half_body, trickle] {
        let answer = Answer::read(stream);
        assert_eq!((answer.status, answer.reason().as_str()), (408, "too_slow"));
    }
    let _ = silent.read_to_end(&mut nothing);
    assert_eq!(nothing, b"");
    writer.join().unwrap();
    assert!(started.elapsed() < PATIENCE);
    // A client that says it sends no more still gets its answer.
    let mut half_closed = server.connect();
    half_closed.write_all(&whole).unwrap();
    half_closed.shutdown(Shutdown::Write).unwrap();
    assert_eq!(Answer::read(half_closed).status, 200);
    // One that ends too early is told so.
    let mut short = server.connect();
    short.write_all(&whole[..whole.len() - 1]).unwrap();
    short.shutdown(Shutdown::Write).unwrap();
    assert_eq!(Answer::read(short).reason(), "malformed_request");
}

/// A limit that says "forever" once made every connection panic: no clock
/// can count to it.
#[test]
fn a_time_limit_can_be_of_any_length() {
    let longest = u64::MAX.to_string();
    let server = Server::start(&[
        "examples/calling.sfr",
        "--request-seconds",
        &longest,
        "--queue-seconds",
        &longest,
        "--hard-seconds",
        &longest,
        "--hard-wall-seconds",
        &longest,
    ]);
    assert_eq!(server.call("vat", VAT).status, 200);
}

#[test]
fn a_client_that_does_not_read_or_goes_away_costs_only_itself() {
    let dir = temp_dir("unread");
    let file = write(&dir, "ways.sfr", WAYS);
    let server = Server::start(&[&file, "--max-calls", "1", "--request-seconds", "2"]);
    // An answer of 2 MB that nobody reads, and one whose client is gone.
    let mut unread = server.connect();
    unread
        .write_all(&server.request("POST", "/call/long", &[], r#"{"n": 2000000}"#))
        .unwrap();
    let mut gone = server.connect();
    gone.write_all(&server.request("POST", "/call/steps", &[], r#"{"n": 10}"#))
        .unwrap();
    drop(gone);
    // There is one place for a call, and neither keeps it.
    for _ in 0..5 {
        assert_eq!(server.call("twice", r#"{"n": 2}"#).status, 200);
    }
    // The call of the client that went away was made all the same.
    server.logged("/call/steps 200 returned");
    drop(unread);
}

#[test]
fn there_are_only_so_many_connections_and_calls_at_once() {
    let dir = temp_dir("many");
    let file = write(&dir, "ways.sfr", WAYS);
    let server = Server::start(&[
        &file,
        "--max-connections",
        "4",
        "--max-calls",
        "1",
        "--queue-seconds",
        "1",
        "--hard-seconds",
        "60",
        "--max-steps",
        "100000000000",
    ]);
    // One call that does not end, and it takes the one place for a call.
    let mut long = server.connect();
    long.write_all(&server.request("POST", "/call/spin", &[], "{}"))
        .unwrap();
    // (Until the server has read it, another call can still come first.)
    let started = Instant::now();
    let answer = loop {
        let answer = server.call("twice", r#"{"n": 2}"#);
        if answer.status != 200 {
            break answer;
        }
        assert!(started.elapsed() < PATIENCE);
    };
    assert_eq!(
        (answer.status, answer.reason().as_str()),
        (503, "too_many_calls")
    );
    assert_eq!(answer.header("retry-after"), Some("1"));
    // The server can still say that it is there.
    server.assert_alive();
    // Three more connections that say nothing: the next is turned away at
    // once.
    let idle: Vec<TcpStream> = (0..3).map(|_| server.connect()).collect();
    let started = Instant::now();
    loop {
        let answer = server.send("GET", "/health", &[], "");
        if answer.status == 503 {
            assert_eq!(answer.reason(), "too_many_connections");
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(8),
            "none was turned away"
        );
    }
    drop(idle);
    let started = Instant::now();
    while server.send("GET", "/health", &[], "").status != 200 {
        assert!(started.elapsed() < PATIENCE);
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn many_clients_at_once_get_their_own_answers() {
    let dir = temp_dir("crowd");
    let file = write(&dir, "ways.sfr", WAYS);
    let logs = dir.join("logs");
    let server = Server::start(&[
        &file,
        "--audit",
        logs.to_str().unwrap(),
        "--queue-seconds",
        "60",
    ]);
    std::thread::scope(|scope| {
        for client in 0..8 {
            let server = &server;
            scope.spawn(move || {
                for turn in 0..6 {
                    let n = client * 100 + turn;
                    // Two entries in turn: a worker that was made ready
                    // for the other one still answers right.
                    if turn % 2 == 0 {
                        let answer = server.call("twice", &json!({ "n": n }).to_string());
                        assert_eq!(answer.json()["result"], n * 2);
                        assert_eq!(answer.json()["stdout"], format!("twice of {n}\n"));
                    } else {
                        let answer = server.call("half", &json!({ "n": n }).to_string());
                        assert_eq!(answer.json()["status"], "returned_err");
                        assert_eq!(
                            answer.json()["result"]["Err"]["error"],
                            format!("{n} is odd")
                        );
                    }
                }
            });
        }
    });
    // One log for each call, numbered without a gap, and every one holds.
    let mut names: Vec<String> = fs::read_dir(&logs)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().into_string().unwrap())
        .collect();
    assert_eq!(names.len(), 48);
    names.sort_by_key(|name| name.rsplit('-').next().unwrap().to_string());
    for (index, name) in names.iter().enumerate() {
        assert!(
            name.ends_with(&format!("-{:06}.jsonl", index + 1)),
            "{name}"
        );
        let log = fs::read(logs.join(name)).unwrap();
        let found = sarfarc::chain::verify(&log[..], None, None).unwrap();
        assert_eq!(found.status, sarfarc::chain::ChainStatus::Intact, "{name}");
    }
}

#[test]
fn each_call_has_a_log_that_verifies_with_the_seal_of_its_answer() {
    let dir = temp_dir("audit");
    let logs = dir.join("logs");
    let key = write(&dir, "key", "0123456789abcdef0123456789abcdef");
    let server = Server::start(&[
        "examples/calling.sfr",
        "--strict",
        "--audit",
        logs.to_str().unwrap(),
        "--audit-key-file",
        &key,
        "--audit-max-records",
        "50",
    ]);
    for (id, taken) in [
        ("inv-2026.7_a:b", true),
        ("has space", false),
        ("quote\"", false),
        (&"x".repeat(129) as &str, false),
        ("\u{e9}", false),
    ] {
        let answer = server.send("POST", "/call/vat", &[("X-Request-Id", id)], VAT);
        assert_eq!(answer.status, 200);
        assert_eq!(answer.header("x-request-id"), taken.then_some(id));
        let call = answer.header("sarfar-call").unwrap();
        let log = logs.join(format!("{call}.jsonl"));
        let seal = answer.json()["audit_seal"].as_str().unwrap().to_string();
        let verified = sarfar()
            .args(["audit", "verify", log.to_str().unwrap(), "--seal", &seal])
            .args(["--audit-key-file", &key])
            .output()
            .unwrap();
        assert_eq!(verified.status.code(), Some(0), "{verified:?}");
        let text = fs::read_to_string(&log).unwrap();
        let header: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
        assert_eq!(header["call"]["function"], "vat");
        assert_eq!(header["call"]["id"], call);
        assert_eq!(header["call"]["arguments"]["bytes"], VAT.len());
        assert_eq!(header["strict"], true);
        assert_eq!(header["limits"]["max_records"], 50);
        assert_eq!(header["files"][0]["file"], "calling.sfr");
        if taken {
            assert_eq!(header["call"]["request"], id);
        } else {
            assert_eq!(header["call"]["request"], Value::Null);
        }
        // The server's own log names the call and its seal, for whoever
        // keeps it away from the audit logs.
        let line = server.logged(call);
        assert!(line.contains(" POST /call/vat 200 returned "), "{line}");
        assert!(line.contains(&format!("audit_seal={seal}")), "{line}");
        assert_eq!(line.contains(" request="), taken, "{line}");
    }
}

/// The numbers in the names of the logs in `dir`, in order.
fn numbers_of_logs(dir: &Path) -> Vec<u64> {
    let mut found: Vec<u64> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|entry| {
            let name = entry.file_name().into_string().unwrap();
            let name = name.strip_suffix(".jsonl").unwrap();
            name.rsplit('-').next().unwrap().parse().unwrap()
        })
        .collect();
    found.sort_unstable();
    found
}

/// Whatever a client sends as the body, the numbers of the logs have no
/// gap that a removed log could hide behind: a body that is not text is no
/// call, and every other one has its log, refused or not.
#[test]
fn a_client_cannot_make_a_gap_in_the_logs() {
    let dir = temp_dir("gap");
    let logs = dir.join("logs");
    let server = Server::start(&[
        "examples/calling.sfr",
        "--private-errors",
        "--audit",
        logs.to_str().unwrap(),
    ]);
    assert_eq!(server.call("vat", VAT).status, 200);
    let mut bytes = server.request(
        "POST",
        "/call/vat",
        &[("Content-Length", "3"), ("X-Request-Id", "bad")],
        "",
    );
    bytes.extend_from_slice(b"{\xff}");
    let answer = server.raw(&bytes);
    assert_eq!(
        (answer.status, answer.diagnostic().as_str()),
        (400, "SFR-E0024")
    );
    assert_eq!(answer.header("sarfar-call"), None);
    assert_eq!(answer.header("x-request-id"), Some("bad"));
    // It is the client's mistake, so it is told, also with
    // `--private-errors`.
    assert!(answer.body.contains("not UTF-8"), "{}", answer.body);
    server.logged("POST /call/vat 400 cannot_be_read ");
    for (body, status) in [("{", 400), ("{}", 422), ("\0", 400), (VAT, 200)] {
        let answer = server.call("vat", body);
        assert_eq!(answer.status, status, "{body:?}");
        let log = logs.join(format!("{}.jsonl", answer.header("sarfar-call").unwrap()));
        let log = fs::read_to_string(log).unwrap();
        let end: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
        if status == 200 {
            assert_eq!(end["diagnostic"], Value::Null);
        } else {
            assert_eq!(end["diagnostic"], answer.diagnostic(), "{body:?}");
        }
    }
    assert_eq!(numbers_of_logs(&logs), [1, 2, 3, 4, 5]);
}

/// A disk that takes no byte: the call is not made, and no empty file is
/// left that would look like a log somebody emptied. (Every write to a file
/// fails under `ulimit -f 0`, once its signal is ignored.)
#[cfg(unix)]
#[test]
fn a_full_disk_leaves_no_empty_log() {
    let dir = temp_dir("disk");
    let logs = dir.join("logs");
    let mut command = Command::new("sh");
    command
        .current_dir(workspace())
        .args(["-c", "trap '' XFSZ; ulimit -f 0; exec \"$@\"", "sh"])
        .arg(env!("CARGO_BIN_EXE_sarfar"))
        .args(["serve", "examples/calling.sfr", "--listen", "127.0.0.1:0"])
        .arg("--audit")
        .arg(&logs);
    let server = Server::spawn(command);
    let answer = server.call("vat", VAT);
    assert_eq!(
        (answer.status, answer.diagnostic().as_str()),
        (503, "SFR-E0024")
    );
    assert_eq!(numbers_of_logs(&logs), [0u64; 0]);
}

#[test]
fn under_strict_a_log_that_is_full_stops_the_call_and_no_log_no_call() {
    let dir = temp_dir("full");
    let logs = dir.join("logs");
    let file = write(
        &dir,
        "round.sfr",
        "@entry\nlots(n: int) -> int {\n    mut sum := 0d\n    for i in 0..n {\n        sum = sum + mul(1.5d, 0.333d, 2, Rounding.HalfUp)\n    }\n    echo(sum)\n    return n\n}\n",
    );
    let (code, shown) = {
        let out = sarfar().args(["check", &file]).output().unwrap();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    assert_eq!(code, Some(0), "{shown}");
    let server = Server::start(&[
        &file,
        "--strict",
        "--audit",
        logs.to_str().unwrap(),
        "--audit-max-records",
        "3",
        "--ready-workers",
        "0",
    ]);
    assert_eq!(server.call("lots", r#"{"n": 2}"#).status, 200);
    let answer = server.call("lots", r#"{"n": 5}"#);
    assert_eq!(
        (answer.status, answer.diagnostic().as_str()),
        (500, "SFR-E0111")
    );
    // The directory went away: nothing runs without a log, and the client
    // is told that it can try again.
    fs::remove_dir_all(&logs).unwrap();
    let answer = server.call("lots", r#"{"n": 2}"#);
    assert_eq!(
        (answer.status, answer.diagnostic().as_str()),
        (503, "SFR-E0024")
    );
    assert!(answer.header("retry-after").is_some());
}

#[test]
fn what_is_served_is_the_program_as_it_was_when_the_server_started() {
    let dir = temp_dir("frozen");
    let lib = write(&dir, "lib.sfr", "pub rate() -> int {\n    return 1\n}\n");
    let main = write(
        &dir,
        "main.sfr",
        "import \"lib.sfr\"\n\n@entry\nnow() -> int {\n    return rate()\n}\n",
    );
    let logs = dir.join("logs");
    let server = Server::start(&[
        &main,
        "--audit",
        logs.to_str().unwrap(),
        "--ready-workers",
        "0",
    ]);
    let hash = |answer: &Answer| {
        let log = logs.join(format!("{}.jsonl", answer.header("sarfar-call").unwrap()));
        let text = fs::read_to_string(log).unwrap();
        let header: Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
        header["files"].clone()
    };
    let version = |server: &Server| {
        server.send("GET", "/openapi.json", &[], "").json()["info"]["version"].clone()
    };
    let first = server.call("now", "{}");
    assert_eq!(first.json()["result"], 1);
    let served = version(&server);
    // Another rate, then no program at all, then a broken one.
    write(&dir, "lib.sfr", "pub rate() -> int {\n    return 2\n}\n");
    let second = server.call("now", "{}");
    assert_eq!(second.json()["result"], 1);
    assert_eq!(hash(&first), hash(&second));
    let other = Server::start(&[&main]);
    assert_eq!(other.call("now", "{}").json()["result"], 2);
    assert_ne!(version(&other), served);
    fs::remove_file(&lib).unwrap();
    write(&dir, "main.sfr", "this is no program");
    assert_eq!(server.call("now", "{}").json()["result"], 1);
}

#[test]
fn a_package_is_served_with_the_dependencies_that_were_locked() {
    let dir = temp_dir("locked");
    for name in ["app", "geo"] {
        fs::create_dir_all(dir.join(name)).unwrap();
    }
    write(
        &dir.join("app"),
        "sarfar.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\ngeo = { path = \"../geo\" }\n",
    );
    write(
        &dir.join("geo"),
        "sarfar.toml",
        "[package]\nname = \"geo\"\nversion = \"0.1.0\"\n",
    );
    let lib = "pub one() -> int {\n    return 1\n}\n";
    write(&dir.join("geo"), "lib.sfr", lib);
    write(
        &dir.join("app"),
        "main.sfr",
        "import \"geo:lib.sfr\"\n\n@entry\nnow() -> int {\n    return one()\n}\n",
    );
    let main = dir.join("app").join("main.sfr");
    let main = main.to_str().unwrap();
    // Without a lock, a strict server does not start.
    let (code, says) = refused_start(&[main, "--strict"]);
    assert_eq!(code, Some(1), "{says}");
    assert!(says.contains("SFR-E0123"), "{says}");
    let locked = sarfar()
        .arg("lock")
        .current_dir(dir.join("app"))
        .status()
        .unwrap();
    assert!(locked.success());
    let server = Server::start(&[main, "--strict"]);
    assert_eq!(server.call("now", "{}").json()["result"], 1);
    // The dependency changes: the server goes on with what was locked, and
    // no other strict server starts with it.
    write(&dir.join("geo"), "lib.sfr", &lib.replace('1', "2"));
    assert_eq!(server.call("now", "{}").json()["result"], 1);
    let (code, says) = refused_start(&[main, "--strict"]);
    assert_eq!(code, Some(1));
    assert!(says.contains("SFR-E0123"), "{says}");
}

#[test]
fn what_would_fail_every_call_fails_the_start() {
    let dir = temp_dir("start");
    let not_a_program = write(
        &dir,
        "broken.sfr",
        "@entry\nf() -> int {\n    return \"x\"\n}\n",
    );
    let nothing = write(&dir, "nothing.sfr", "f() -> int {\n    return 1\n}\n");
    let undeclared = write(
        &dir,
        "undeclared.sfr",
        "@entry\nf() -> Result[string, string] {\n    return read_file(\"x\")\n}\n",
    );
    let declared = write(
        &dir,
        "declared.sfr",
        "@allow(read)\n\n@entry\nf() -> Result[string, string] {\n    return read_file(\"x\")\n}\n",
    );
    let short = write(&dir, "short", "too short\n");
    let two_lines = write(
        &dir,
        "two",
        &format!("{0}\n{0}\n", "0123456789abcdef".repeat(2)),
    );
    let missing = dir.join("missing").to_str().unwrap().to_string();
    let ok = "examples/calling.sfr";
    let holder = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let held = holder.local_addr().unwrap().to_string();
    for (args, code, says) in [
        (&[not_a_program.as_str()][..], 1, "SFR-E0008"),
        (&[&nothing], 1, "SFR-E0121"),
        (&[&undeclared, "--strict"], 1, "SFR-E0075"),
        (&[&declared], 1, "SFR-E0076"),
        (&[&missing], 3, "SFR-E0024"),
        (&[ok, "--token-file", &missing], 3, "SFR-E0024"),
        (
            &[ok, "--token-file", &short],
            3,
            "a token has 32 to 4096 characters",
        ),
        (&[ok, "--token-file", &two_lines], 3, "on one line"),
        (&[ok, "--audit", &short], 3, "SFR-E0024"),
        (&[ok, "--audit", &format!("{missing}/a/b")], 3, "SFR-E0024"),
        (
            &[ok, "--audit-key-file", &short, "--audit", &missing],
            3,
            "SFR-E0024",
        ),
        (&[ok, "--listen", &held], 3, "cannot listen on"),
        (&[ok, "--listen", "0.0.0.0:0"], 2, "--no-token"),
        (&[ok, "--listen", "[::]:0"], 2, "--token-file"),
        (&[ok, "--listen", "example.com:80"], 2, "--listen"),
        (&[ok, "--listen", "127.0.0.1"], 2, "--listen"),
        (
            &[ok, "--no-token", "--token-file", &short],
            2,
            "cannot be used together",
        ),
        (&[ok, "--allow-host", "a:1"], 2, "without a port"),
        (
            &[ok, "--allow-origin", "app.example.com"],
            2,
            "a scheme and a host",
        ),
        (&[ok, "--max-body", "65M"], 2, "at most 67108864 bytes"),
        (&[ok, "--max-calls", "0"], 2, "above 0"),
        (
            &[ok, "--max-calls", "1", "--max-calls=2"],
            2,
            "more than once",
        ),
        (&[ok, "--audit-key-file", &short], 2, "--audit DIR"),
        (&[ok, "--nope"], 2, "unknown option"),
        (&[ok, "other"], 2, "unexpected argument"),
        (&[], 2, "missing file"),
    ] {
        let (found, text) = refused_start(args);
        assert_eq!(found, Some(code), "{args:?}: {text}");
        assert!(text.contains(says), "{args:?}: {text}");
        assert!(
            !text.contains("too short") && !text.contains("0123456789abcdef"),
            "{text}"
        );
    }
    // A person who says so can be reached from outside without a token.
    let open = Server::start(&[ok, "--listen", "0.0.0.0:0", "--no-token"]);
    assert_eq!(open.call("vat", VAT).status, 200);
    open.logged("no token: everyone who can reach this address can call it");
}

#[test]
fn with_private_errors_a_client_learns_nothing_of_the_inside() {
    let dir = temp_dir("private");
    let file = write(&dir, "ways.sfr", WAYS);
    let server = Server::start(&[
        &file,
        "--private-errors",
        "--max-steps",
        "100000000000",
        "--hard-seconds",
        "1",
        "--hard-wall-seconds",
        "30",
    ]);
    let answer = server.call("wrong", r#"{"n": 4}"#);
    assert_eq!(
        (answer.status, answer.diagnostic().as_str()),
        (500, "SFR-E0105")
    );
    for inside in ["result > n", "ways.sfr", "about to be wrong"] {
        assert!(!answer.body.contains(inside), "{}", answer.body);
        // The server's log has it, under the call's id.
        server.logged(inside);
    }
    for (entry, status) in [("twice", 422), ("nope", 404)] {
        let answer = server.call(entry, "{}");
        assert_eq!(answer.status, status);
        assert!(!answer.body.contains("ways.sfr"), "{}", answer.body);
    }
    let call = answer.header("sarfar-call").unwrap();
    assert!(server.logged("ensures result > n").starts_with(call));
    // What the caller did wrong it is still told.
    let answer = server.call("twice", r#"{"n": 4000}"#);
    assert_eq!(answer.status, 422);
    assert!(answer.body.contains("requires n < 1000"));
    let answer = server.call("spin", "{}");
    assert_eq!(
        (answer.status, answer.diagnostic().as_str()),
        (500, "SFR-E0112")
    );
    assert!(!answer.body.contains("--hard-seconds"), "{}", answer.body);
    // What a program prints is one line of the log, whatever it holds.
    let answer = server.call("twice", r#"{"n": 7}"#);
    assert_eq!(answer.json()["stdout"], "");
    server.logged("twice of 7");
}

/// The log takes a limited part of what a program prints, and why the call
/// failed is in it all the same.
#[test]
fn a_program_that_prints_a_lot_does_not_hide_why_it_failed() {
    let dir = temp_dir("loud");
    let file = write(
        &dir,
        "loud.sfr",
        "@entry\nloud(n: int) -> int\n    ensures result > n\n{\n    for i in 0..n {\n        echo(\"\u{e9}{i} 0123456789 0123456789 0123456789 0123456789\")\n    }\n    return n\n}\n",
    );
    let server = Server::start(&[&file, "--private-errors"]);
    let answer = server.call("loud", r#"{"n": 5000}"#);
    assert_eq!(
        (answer.status, answer.diagnostic().as_str()),
        (500, "SFR-E0105")
    );
    let call = answer.header("sarfar-call").unwrap();
    server.logged(&format!("{call}: \u{e9}0 0123456789"));
    server.logged("more bytes of what the program printed are left out)");
    assert!(server.logged("ensures result > n").starts_with(call));
}

#[test]
fn a_secret_is_in_no_answer_and_no_log() {
    let dir = temp_dir("secret");
    let file = write(&dir, "ways.sfr", WAYS);
    let logs = dir.join("logs");
    let server = Server::start(&[&file, "--audit", logs.to_str().unwrap()]);
    let canary = "CANARY-7f3a9b";
    for (body, status) in [
        (format!(r#"{{"account": "{canary}"}}"#), 200),
        (format!(r#"{{"account": ["{canary}"]}}"#), 422),
        (format!(r#"{{"account": "x", "{canary}": 1}}"#), 422),
        (format!(r#"{{"account": {canary}}}"#), 400),
    ] {
        let answer = server.call("tail", &body);
        assert_eq!(answer.status, status, "{}", answer.body);
        // A key names a place and is shown; a value is not.
        if !body.contains(&format!("\"{canary}\": 1")) {
            assert!(!answer.body.contains(canary), "{}", answer.body);
        }
        server.logged(answer.header("sarfar-call").unwrap());
    }
    assert!(!server
        .log
        .lock()
        .unwrap()
        .iter()
        .any(|line| line.contains(canary)));
    for log in fs::read_dir(&logs).unwrap().flatten() {
        assert!(!fs::read_to_string(log.path()).unwrap().contains(canary));
    }
}

/// Bytes a client could send, from a fixed seed: pieces of HTTP in any
/// order, whole requests with bytes changed, cut, or doubled, and noise.
/// Whatever comes, the server answers with HTTP or closes, and goes on.
#[test]
fn random_bytes_do_not_disturb_the_server() {
    let server = Server::start(&[
        "examples/calling.sfr",
        "--request-seconds",
        "1",
        "--max-connections",
        "64",
    ]);
    let whole = server.request("POST", "/call/vat", &[("X-Request-Id", "a")], VAT);
    let pieces: [&[u8]; 16] = [
        b"GET /health HTTP/1.1\r\n",
        b"POST /call/vat HTTP/1.1\r\n",
        b"Host: 127.0.0.1\r\n",
        b"Host: \r\n",
        b"Content-Length: 5\r\n",
        b"Content-Length: 18446744073709551616\r\n",
        b"Content-Type: application/json\r\n",
        b"Transfer-Encoding: chunked\r\n",
        b"Expect: 100-continue\r\n",
        b"\r\n",
        b"\n",
        b"\r",
        b"{}",
        b"\0\x7f\xff",
        b"Authorization: Bearer x\r\n",
        b": \r\n",
    ];
    std::thread::scope(|scope| {
        for client in 0..8u64 {
            let (server, whole) = (&server, &whole);
            scope.spawn(move || {
                let mut state =
                    0x9e37_79b9_7f4a_7c15 ^ (client + 1).wrapping_mul(0x2545_f491_4f6c_dd1d);
                let mut next = move |n: usize| {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    (state % n as u64) as usize
                };
                for _ in 0..60 {
                    let mut bytes = Vec::new();
                    match next(3) {
                        0 => {
                            for _ in 0..next(12) {
                                bytes.extend_from_slice(pieces[next(pieces.len())]);
                            }
                        }
                        1 => {
                            bytes = whole.clone();
                            for _ in 0..1 + next(4) {
                                let at = next(bytes.len());
                                match next(3) {
                                    0 => bytes[at] = next(256) as u8,
                                    1 => {
                                        bytes.remove(at);
                                    }
                                    _ => bytes.insert(at, next(256) as u8),
                                }
                            }
                        }
                        _ => bytes.extend((0..next(400)).map(|_| next(256) as u8)),
                    }
                    let mut stream = server.connect();
                    let _ = stream.write_all(&bytes);
                    let _ = stream.shutdown(Shutdown::Write);
                    let mut answer = Vec::new();
                    let read = stream.read_to_end(&mut answer);
                    if !answer.is_empty() && read.is_ok() {
                        let answer = Answer::parse(&answer);
                        assert!(answer.status >= 200, "{bytes:?}");
                        if !answer.body.is_empty() {
                            assert!(answer.json().is_object(), "{bytes:?}");
                        }
                    }
                }
            });
        }
    });
    assert_eq!(server.call("vat", VAT).status, 200);
}

// Unix only: there is no signal on Windows to ask a process to end with.
#[cfg(unix)]
#[test]
fn a_server_that_is_asked_to_end_ends_its_calls_first() {
    let dir = temp_dir("end");
    let file = write(&dir, "ways.sfr", WAYS);
    let logs = dir.join("logs");
    let flags = [
        file.as_str(),
        "--audit",
        logs.to_str().unwrap(),
        "--max-steps",
        "100000000000",
        "--max-calls",
        "2",
    ];
    // A call has begun when its log is there.
    let begun = |count: usize| {
        let started = Instant::now();
        while fs::read_dir(&logs).map_or(0, |logs| logs.count()) < count {
            assert!(started.elapsed() < PATIENCE, "no call began");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    // A call that ends soon is answered, and nothing new is taken.
    let mut server = Server::start(&flags);
    let mut running = server.connect();
    running
        .write_all(&server.request("POST", "/call/steps", &[], r#"{"n": 500000}"#))
        .unwrap();
    begun(1);
    server.terminate();
    server.logged("asked to end");
    let answer = Answer::read(running);
    assert_eq!(
        (answer.status, answer.json()["status"].as_str()),
        (200, Some("returned"))
    );
    assert_eq!(server.ended(), Some(0));
    // One that does not end is stopped when the server is asked again; its
    // client is told, and its log is ended.
    let mut server = Server::start(&flags);
    let mut running = server.connect();
    running
        .write_all(&server.request("POST", "/call/spin", &[], "{}"))
        .unwrap();
    begun(2);
    server.terminate();
    server.logged("asked to end; 1 request in progress");
    let answer = server.call("twice", r#"{"n": 1}"#);
    assert_eq!(
        (answer.status, answer.reason().as_str()),
        (503, "server_ending")
    );
    assert_eq!(server.send("GET", "/health", &[], "").status, 503);
    server.terminate();
    let answer = Answer::read(running);
    assert_eq!(
        (answer.status, answer.diagnostic().as_str()),
        (500, "SFR-E0113")
    );
    assert!(
        answer.body.contains("the server was asked to end"),
        "{}",
        answer.body
    );
    let log = logs.join(format!("{}.jsonl", answer.header("sarfar-call").unwrap()));
    let text = fs::read_to_string(log).unwrap();
    assert!(
        text.lines()
            .last()
            .unwrap()
            .contains(r#""reason":"server_ended""#),
        "{text}"
    );
    assert_eq!(server.ended(), Some(0));
}

/// A server whose log nobody reads any more waits to write it, and still
/// ends when it is asked to.
#[cfg(unix)]
#[test]
fn a_log_that_nobody_reads_does_not_keep_the_server_from_ending() {
    let dir = temp_dir("unread-log");
    let file = write(
        &dir,
        "loud.sfr",
        "@entry\nloud(n: int) {\n    for i in 0..n {\n        echo(\"0123456789 0123456789 0123456789\")\n    }\n}\n",
    );
    let mut child = sarfar()
        .args(["serve", &file, "--private-errors"])
        .args(["--listen", "127.0.0.1:0"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut log = BufReader::new(child.stderr.take().unwrap());
    let mut port = 0;
    while port == 0 {
        let mut line = String::new();
        assert!(log.read_line(&mut line).unwrap() > 0, "it did not start");
        if let Some((_, address)) = line.trim_end().split_once("listening on http://") {
            port = address.rsplit(':').next().unwrap().parse().unwrap();
        }
    }
    let mut server = Server {
        child,
        port,
        log: Arc::default(),
    };
    // Each puts more into the log than a pipe holds (64 KiB, or less), and
    // is answered after that: none is.
    let calls: Vec<TcpStream> = (0..3)
        .map(|_| {
            let mut stream = server.connect();
            stream
                .write_all(&server.request("POST", "/call/loud", &[], r#"{"n": 2000}"#))
                .unwrap();
            stream
        })
        .collect();
    std::thread::sleep(Duration::from_secs(1));
    server.terminate();
    std::thread::sleep(Duration::from_millis(200));
    server.terminate();
    assert_eq!(server.ended(), Some(0));
    drop((calls, log));
}

/// The children of the process `pid` (Linux: from `/proc`).
#[cfg(target_os = "linux")]
fn children(pid: u32) -> Vec<u32> {
    let mut found = Vec::new();
    for entry in fs::read_dir("/proc").unwrap().flatten() {
        let Some(child) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok())
        else {
            continue;
        };
        let Ok(stat) = fs::read_to_string(format!("/proc/{child}/stat")) else {
            continue;
        };
        // After the name, which may hold anything: the state and the parent.
        let Some((_, rest)) = stat.rsplit_once(") ") else {
            continue;
        };
        let mut words = rest.split(' ');
        let state = words.next();
        if words.next() == Some(&pid.to_string()) && state != Some("Z") {
            found.push(child);
        }
    }
    found
}

// Linux only: workers are found through `/proc`, and only there is a worker
// ended with the server whatever ends it.
#[cfg(target_os = "linux")]
#[test]
fn no_worker_outlives_its_call_or_its_server() {
    let dir = temp_dir("workers");
    let file = write(&dir, "ways.sfr", WAYS);
    let mut server = Server::start(&[
        &file,
        "--ready-workers",
        "2",
        "--max-calls",
        "2",
        "--max-steps",
        "100000000000",
    ]);
    let pid = server.child.id();
    let wait_for = |count: usize| {
        let started = Instant::now();
        loop {
            let now = children(pid);
            if now.len() == count {
                return now;
            }
            assert!(started.elapsed() < PATIENCE, "{now:?}, not {count}");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let ready = wait_for(2);
    // The arguments of a call and the token are nowhere another process of
    // the machine can read them.
    for worker in &ready {
        // (Until it runs its own binary, a child's is still the server's.)
        let started = Instant::now();
        let line = loop {
            let line = fs::read(format!("/proc/{worker}/cmdline")).unwrap();
            if String::from_utf8_lossy(&line).contains("__worker") {
                break line;
            }
            assert!(started.elapsed() < PATIENCE);
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(line.ends_with(b"\0__serve-call\0"), "{line:?}");
    }
    // A worker that waits is killed from outside: the next call does not
    // notice.
    for worker in &ready {
        Command::new("kill")
            .args(["-9", &worker.to_string()])
            .status()
            .unwrap();
    }
    std::thread::sleep(Duration::from_millis(100));
    for _ in 0..4 {
        assert_eq!(server.call("twice", r#"{"n": 2}"#).status, 200);
    }
    // One that works is killed: a diagnostic, and the server goes on.
    wait_for(2);
    let mut running = server.connect();
    running
        .write_all(&server.request("POST", "/call/spin", &[], "{}"))
        .unwrap();
    // The one that took the call is the one that has used a second of CPU
    // time: the others only made themselves ready.
    let cpu_ticks = |pid: &u32| -> u64 {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let rest = stat.rsplit_once(") ").map_or("", |(_, rest)| rest);
        rest.split(' ')
            .nth(11)
            .and_then(|ticks| ticks.parse().ok())
            .unwrap_or(0)
    };
    let started = Instant::now();
    let busy = loop {
        if let Some(worker) = children(pid).into_iter().find(|w| cpu_ticks(w) >= 100) {
            break worker;
        }
        assert!(started.elapsed() < PATIENCE, "no worker works");
        std::thread::sleep(Duration::from_millis(20));
    };
    Command::new("kill")
        .args(["-9", &busy.to_string()])
        .status()
        .unwrap();
    let answer = Answer::read(running);
    assert_eq!(
        (answer.status, answer.diagnostic().as_str()),
        (500, "SFR-E0113")
    );
    assert_eq!(server.call("twice", r#"{"n": 2}"#).status, 200);
    // The server is killed with a call running and two workers waiting.
    let mut running = server.connect();
    running
        .write_all(&server.request("POST", "/call/spin", &[], "{}"))
        .unwrap();
    let all = wait_for(3);
    server.child.kill().unwrap();
    server.child.wait().unwrap();
    let started = Instant::now();
    while all.iter().any(|worker| {
        fs::read_to_string(format!("/proc/{worker}/stat")).is_ok_and(|stat| !stat.contains(") Z "))
    }) {
        assert!(started.elapsed() < PATIENCE, "a worker is left: {all:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_worker_of_the_server_is_no_command() {
    for job in ["__serve-call", "__serve-load"] {
        let out = sarfar()
            .args(["__worker", "0", "0", "0", "0", job])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&out.stderr).contains("is internal"));
    }
}
