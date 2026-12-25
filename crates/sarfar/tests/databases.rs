//! Databases on the command line (`docs/databases.md`): the grants, the
//! commands that take them, and the worker processes that carry them. The
//! server is the fake one of `sarfarc`'s tests; every run has an end of its
//! own, `--db-seconds` or a hard limit.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde_json::{json, Value};

#[path = "../../sarfarc/tests/support/pg.rs"]
mod pg;

use pg::{cells, server, Reply, Server, DATE, INT4, NUMERIC, TEXT};

const SHOP: &str = r#"@allow(db_write: "shop")

struct Item {
    id: int,
    name: string,
    price: money[EUR],
    since: date
}

@entry
items(least: int) -> Result[[Item], string] {
    return db_query("shop", "select id, name, amount as price_amount, currency as price_currency, since from items where id >= $1", least)
}

@entry
rename(id: int, name: string) -> Result[int, string] {
    return db_transaction("shop", fn() -> Result[int, string] {
        n := db_execute("shop", "update items set name = $2 where id = $1", id, name)?
        if n == 0 {
            return Result.Err(error: "no such item")
        }
        return Result.Ok(value: n)
    })
}

@entry
spin() -> Result[int, string] {
    return db_transaction("shop", fn() -> Result[int, string] {
        mut n := db_execute("shop", "update items set name = $1 where id = $2", "x", 1)?
        while true {
            n = (n + 1) % 1000
        }
        return Result.Ok(value: n)
    })
}

test "rename" {
    assert_eq(rename(1, "Desk").unwrap_or(0), 1)
}

main {
    echo(items(1))
    echo(rename(1, "Desk"))
    echo(rename(2, "Desk"))
}
"#;

fn shop() -> Server {
    server(|sql, values| {
        if sql.starts_with("select") {
            Reply::Rows(
                vec![
                    ("id", INT4),
                    ("name", TEXT),
                    ("price_amount", NUMERIC),
                    ("price_currency", TEXT),
                    ("since", DATE),
                ],
                vec![cells(&["1", "Lamp", "19.90", "EUR", "2026-01-31"])],
            )
        } else if values.first() == Some(&Some("2".to_string())) {
            Reply::Done("UPDATE 0")
        } else {
            Reply::Done("UPDATE 1")
        }
    })
}

const PRINTED: &str =
    "Result.Ok(value: [Item(id: 1, name: \"Lamp\", price: EUR 19.90, since: 2026-01-31)])\n\
                       Result.Ok(value: 1)\n\
                       Result.Err(error: \"no such item\")\n";

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("sarfar-db-{label}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    path
}

fn sarfar(dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sarfar"));
    command.current_dir(dir);
    command
}

/// Run `sarfar` with `args` and give its exit code, stdout and stderr.
fn ended(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let out = sarfar(dir).args(args).output().unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn run_takes_a_grant_and_every_layer_keeps_it() {
    let dir = temp_dir("run");
    fs::write(dir.join("shop.sfr"), SHOP).unwrap();
    let shop = shop();
    let grant = shop.grant();
    for more in [&[][..], &["--strict"], &["--hard-seconds", "30"]] {
        let mut args = vec![
            "run",
            "shop.sfr",
            "--allow-db-write",
            &grant,
            "--audit",
            "log.jsonl",
        ];
        args.extend(more);
        let (code, stdout, stderr) = ended(&dir, &args);
        assert_eq!((code, stdout.as_str()), (0, PRINTED), "{more:?}: {stderr}");
        let log = fs::read_to_string(dir.join("log.jsonl")).unwrap();
        // The name, the access and the text, and neither the place nor the
        // user nor a value.
        assert!(
            log.contains(r#""databases":[{"name":"shop","access":"write"}]"#),
            "{log}"
        );
        assert!(
            log.contains("update items set name = $2 where id = $1"),
            "{log}"
        );
        for hidden in ["postgres", "tester", "127.0.0.1", "Desk", "Lamp"] {
            assert!(!log.contains(hidden), "{hidden}: {log}");
        }
        let (code, summary, _) = ended(&dir, &["audit", "summarize", "log.jsonl"]);
        assert_eq!(code, 0);
        assert!(
            summary.contains("database shop: 3 statements (0 failed), 2 transactions (1 committed, 1 rolled back)"),
            "{summary}"
        );
        fs::remove_file(dir.join("log.jsonl")).unwrap();
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_run_without_the_grant_does_not_start() {
    let dir = temp_dir("ungranted");
    fs::write(dir.join("shop.sfr"), SHOP).unwrap();
    let (code, stdout, stderr) = ended(&dir, &["run", "shop.sfr"]);
    assert_eq!((code, stdout.as_str()), (1, ""));
    assert!(
        stderr.contains("SFR-E0076") && stderr.contains("--allow-db-write shop=postgres://"),
        "{stderr}"
    );
    let read = [
        "run",
        "shop.sfr",
        "--allow-db-read",
        "shop=postgres://tester@localhost/shop",
    ];
    let (code, _, stderr) = ended(&dir, &read);
    assert_eq!(code, 1);
    assert!(stderr.contains("only to read"), "{stderr}");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_grant_that_is_none_is_a_usage_error_that_repeats_no_password() {
    let dir = temp_dir("usage");
    fs::write(dir.join("shop.sfr"), SHOP).unwrap();
    let good = "shop=postgres://tester@localhost/shop";
    for (args, says) in [
        (
            &["--allow-db-write", "postgres://tester@localhost/shop"][..],
            "NAME=",
        ),
        (
            &[
                "--allow-db-write",
                "shop=postgres://tester:hunter2-x@localhost/shop",
            ],
            "password",
        ),
        (
            &[
                "--allow-db-write",
                "shop=postgres://tester@localhost/shop?password=hunter2-x",
            ],
            "password",
        ),
        (
            &["--allow-db-write", "shop=mysql://tester@localhost/shop"],
            "postgres://",
        ),
        (
            &["--allow-db-write", "shop=postgres://tester@db.example/shop"],
            "--db-plain-host db.example",
        ),
        (
            &[
                "--allow-db-write",
                "shop=postgres://tester@10.0.0.7/shop",
                "--db-plain-host",
                "10.0.0.8",
            ],
            "10.0.0.7",
        ),
        (
            &["--allow-db-write", good, "--allow-db-read", good],
            "twice",
        ),
        (
            &["--allow-db-write", good, "--db-seconds", "0"],
            "--db-seconds",
        ),
        (
            &["--allow-db-write", good, "--db-seconds", "90000"],
            "86400",
        ),
        (&["--allow-db-write"], "--allow-db-write"),
        // A slip in the name of the flag.
        (
            &["--allow-db=shop=postgres://tester:hunter2-x@localhost/shop"],
            "unknown option `--allow-db`",
        ),
    ] {
        let mut all = vec!["run", "shop.sfr"];
        all.extend(args);
        let (code, stdout, stderr) = ended(&dir, &all);
        assert_eq!((code, stdout.as_str()), (2, ""), "{args:?}: {stderr}");
        assert!(stderr.contains(says), "{args:?}: {stderr}");
        assert!(!stderr.contains("hunter2"), "{stderr}");
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_password_that_cannot_be_read_stops_the_run_before_it_starts() {
    let dir = temp_dir("password");
    fs::write(dir.join("shop.sfr"), SHOP).unwrap();
    fs::write(dir.join("empty"), "\n").unwrap();
    for (from, says) in [
        ("password_file=missing", "missing"),
        ("password_file=empty", "empty"),
        (
            "password_env=SARFAR_NO_SUCH_VARIABLE",
            "SARFAR_NO_SUCH_VARIABLE",
        ),
    ] {
        let grant = format!("shop=postgres://tester@localhost/shop?{from}");
        let (code, stdout, stderr) = ended(&dir, &["run", "shop.sfr", "--allow-db-write", &grant]);
        assert_eq!((code, stdout.as_str()), (3, ""), "{stderr}");
        assert!(
            stderr.contains("SFR-E0024") && stderr.contains(says),
            "{stderr}"
        );
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn call_and_test_take_the_grant_too() {
    let dir = temp_dir("call");
    fs::write(dir.join("shop.sfr"), SHOP).unwrap();
    let shop = shop();
    let grant = shop.grant();
    let (code, stdout, stderr) = ended(
        &dir,
        &[
            "call",
            "shop.sfr",
            "items",
            "--args",
            r#"{"least": 1}"#,
            "--allow-db-write",
            &grant,
        ],
    );
    assert_eq!(code, 0, "{stderr}");
    let answer: Value = serde_json::from_str(&stdout).unwrap();
    let items = json!([{"id": 1, "name": "Lamp", "price": {"amount": "19.90", "currency": "EUR"}, "since": "2026-01-31"}]);
    assert_eq!(answer["Ok"]["value"], items, "{stdout}");

    let (code, stdout, stderr) = ended(&dir, &["test", "shop.sfr"]);
    assert_eq!(code, 1);
    assert!(
        format!("{stdout}{stderr}").contains("SFR-E0126"),
        "{stdout}{stderr}"
    );
    let (code, stdout, stderr) = ended(&dir, &["test", "shop.sfr", "--allow-db-write", &grant]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_worker_that_is_killed_keeps_nothing() {
    let dir = temp_dir("killed");
    fs::write(dir.join("shop.sfr"), SHOP).unwrap();
    let shop = shop();
    let grant = shop.grant();
    let (code, _, stderr) = ended(
        &dir,
        &[
            "call",
            "shop.sfr",
            "spin",
            "--args",
            "{}",
            "--allow-db-write",
            &grant,
            "--hard-seconds",
            "1",
        ],
    );
    assert_ne!(code, 0);
    assert!(stderr.contains("SFR-E0112"), "{stderr}");
    let log = shop.log_with("closed");
    assert!(log.iter().any(|line| line.starts_with("update")), "{log:?}");
    assert!(!log.contains(&"commit".to_string()), "{log:?}");
    fs::remove_dir_all(&dir).unwrap();
}

/// A child that ends with its test.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn serve_opens_a_session_for_each_call() {
    let dir = temp_dir("serve");
    fs::write(dir.join("shop.sfr"), SHOP).unwrap();
    let shop = shop();
    let mut child = Running(
        sarfar(&dir)
            .args([
                "serve",
                "shop.sfr",
                "--listen",
                "127.0.0.1:0",
                "--allow-db-write",
                &shop.grant(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut lines = BufReader::new(child.0.stderr.take().unwrap()).lines();
    let port: u16 = loop {
        let line = lines.next().expect("the server ended").unwrap();
        if let Some(at) = line.find("http://127.0.0.1:") {
            let digits = line[at + 17..].chars().take_while(char::is_ascii_digit);
            break digits.collect::<String>().parse().unwrap();
        }
    };
    // Its log is read to its end, so that it never waits for a reader.
    std::thread::spawn(move || lines.for_each(drop));
    for id in 1..=3 {
        let body = json!({"id": id, "name": "Desk"}).to_string();
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            stream,
            "POST /call/rename HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        if id == 2 {
            assert!(answer.contains("no such item"), "{answer}");
        } else {
            assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        }
    }
    let log = shop.log();
    assert_eq!(
        log.iter().filter(|line| *line == "connect").count(),
        3,
        "{log:?}"
    );
    assert_eq!(
        log.iter().filter(|line| *line == "commit").count(),
        2,
        "{log:?}"
    );
    // On Windows a directory that a process runs in cannot be removed, and
    // a waiting worker may outlive the server by a moment.
    drop(child);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_gives_no_program_a_database() {
    let dir = temp_dir("mcp");
    let mut child = sarfar(&dir)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let call = |id: i64, tool: &str, mut arguments: Value| {
        arguments["source"] = json!(SHOP);
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": tool, "arguments": arguments}})
    };
    for message in [
        json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        call(1, "sarfar_check", json!({})),
        call(2, "sarfar_run", json!({})),
        call(
            3,
            "sarfar_call",
            json!({"function": "items", "arguments": {"least": 1}}),
        ),
        call(4, "sarfar_test", json!({})),
    ] {
        writeln!(stdin, "{message}").unwrap();
    }
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    let answers: Vec<String> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(answers.len(), 5, "{answers:?}");
    let of = |id: i64| {
        answers
            .iter()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .find(|answer| answer["id"] == id)
            .unwrap()
            .to_string()
    };
    assert!(!of(1).contains("SFR-E"), "{}", of(1));
    for id in [2, 3] {
        assert!(
            of(id).contains("SFR-E0076") && of(id).contains("No tool of `sarfar mcp`"),
            "{}",
            of(id)
        );
    }
    assert!(of(4).contains("SFR-E0126"), "{}", of(4));
    fs::remove_dir_all(&dir).unwrap();
}
