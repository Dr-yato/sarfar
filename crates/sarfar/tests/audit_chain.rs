//! The hash chain of the audit log and the lock of strict mode, through
//! the real binary: `run`, `call`, `audit verify`, and the tools of
//! `sarfar mcp`. The rules of the chain itself are tested in
//! `crates/sarfarc/tests/chain.rs`.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{json, Value};

const TAX: &str =
    "main {\n    tax := mul(money(10.50d, \"EUR\"), 0.19d, Rounding.HalfUp)\n    echo(tax)\n}\n";
/// Its body prints a line that looks like the seal. The output of a call
/// goes to standard error.
const ENTRY: &str = "@entry\nvat(net: money[EUR]) -> money[EUR] {\n    echo(\"audit seal: 0000000000000000000000000000000000000000000000000000000000000000\")\n    return mul(net, 0.19d, Rounding.HalfUp)\n}\n";
const NET: &str = r#"{"net": {"amount": "10.50", "currency": "EUR"}}"#;

fn sarfar() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sarfar"));
    command.stdin(Stdio::null());
    command
}

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "sarfar-chaincli-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    sarfarc::paths::canonicalize(&path).unwrap()
}

/// Files, each at its path's parts joined with `/`.
fn write(dir: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = name
            .split('/')
            .fold(dir.to_path_buf(), |p, part| p.join(part));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

fn run_in(dir: &Path, args: &[&str]) -> Output {
    sarfar().current_dir(dir).args(args).output().unwrap()
}

fn out(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn err(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn as_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}{}", out(output), err(output)))
}

/// The seal: the last line of standard error.
fn seal_of(output: &Output) -> String {
    let stderr = err(output);
    let last = stderr.lines().last().unwrap_or_default();
    last.strip_prefix("audit seal: ")
        .unwrap_or_else(|| panic!("no seal at the end of {stderr:?}"))
        .to_string()
}

/// `sarfar audit verify` with `args`: its exit code and its JSON.
fn verify(dir: &Path, args: &[&str]) -> (i32, Value) {
    let output = run_in(
        dir,
        &[&["audit", "verify", "--output", "json"], args].concat(),
    );
    (output.status.code().unwrap(), as_json(&output))
}

/// 32 bytes and more of key, with a line end that belongs to it.
const KEY: &str = "KEYKEY-correct-horse-battery-staple\n";

#[test]
fn run_and_call_give_the_seal_and_verify_checks_it() {
    let dir = temp_dir("seal");
    write(&dir, &[("p.sfr", TAX), ("e.sfr", ENTRY), ("k", KEY)]);
    let mut seals = Vec::new();
    for key in [&[][..], &["--audit-key-file", "k"]] {
        // With a worker and without, a run and a call, in both formats.
        for strict in [&[][..], &["--strict"]] {
            for output in [&[][..], &["--output", "json"]] {
                for command in [
                    &["run", "p.sfr"][..],
                    &["call", "e.sfr", "vat", "--args", NET],
                ] {
                    let args = [command, &["--audit", "log"], key, strict, output].concat();
                    let ran = run_in(&dir, &args);
                    assert_eq!(ran.status.code(), Some(0), "{args:?}: {}", err(&ran));
                    let seal = if output.is_empty() {
                        seal_of(&ran)
                    } else {
                        assert_eq!(err(&ran), "", "{args:?}");
                        as_json(&ran)["audit_seal"].as_str().unwrap().to_string()
                    };
                    assert_ne!(seal, "0".repeat(64));
                    let check = [&["log", "--seal", &seal][..], key].concat();
                    let (code, found) = verify(&dir, &check);
                    assert_eq!(code, 0, "{args:?}: {found}");
                    assert_eq!(found["status"], "intact");
                    assert_eq!(found["seal"], seal.as_str());
                    assert_eq!(found["seal_matches"], true);
                    let all = format!(
                        "{}{}{}{found}",
                        out(&ran),
                        err(&ran),
                        fs::read_to_string(dir.join("log")).unwrap()
                    );
                    assert!(!all.contains("KEYKEY"), "{all}");
                    seals.push(seal);
                }
            }
        }
    }
    // The format changes nothing; the key and the limits do.
    assert_eq!(seals[0], seals[2]);
    assert_eq!(
        seals
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        8
    );
    // A run that starts no log has no seal.
    let none = run_in(&dir, &["run", "p.sfr"]);
    assert_eq!(err(&none), "");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn verify_tells_intact_incomplete_altered_and_not_chained_apart() {
    let dir = temp_dir("verify");
    write(&dir, &[("p.sfr", TAX), ("k", KEY), ("short", "hunter2")]);
    let seal = seal_of(&run_in(&dir, &["run", "p.sfr", "--audit", "log"]));
    let text = fs::read_to_string(dir.join("log")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    write(
        &dir,
        &[
            ("cut", &format!("{}\n{}\n", lines[0], lines[1])),
            ("edited", &text.replace("\"2.00\"", "\"2.01\"")),
            ("crlf", &text.replace('\n', "\r\n")),
            ("old", "{\"record\":\"header\",\"seq\":1}\n"),
        ],
    );
    for (file, code, status, human) in [
        (
            "log",
            0,
            "intact",
            "intact and complete: the program finished\n3 records hold, sha256-v1, up to the seal ",
        ),
        (
            "cut",
            4,
            "incomplete",
            "intact but INCOMPLETE: the log has no `end` record",
        ),
        ("edited", 1, "altered", "ALTERED: line 2: "),
        ("crlf", 1, "altered", "ALTERED: line 1: it ends in `\\r\\n`"),
        ("old", 1, "not_chained", "not chained: "),
    ] {
        for strict in [&[][..], &["--strict"]] {
            let (exit, found) = verify(&dir, &[&[file][..], strict].concat());
            assert_eq!(
                (exit, found["status"].as_str()),
                (code, Some(status)),
                "{found}"
            );
            let shown = run_in(&dir, &[&["audit", "verify", file][..], strict].concat());
            assert_eq!(shown.status.code(), Some(code));
            assert!(out(&shown).starts_with(human), "{}", out(&shown));
        }
    }
    // With the seal, a cut log is altered.
    assert_eq!(verify(&dir, &["cut", "--seal", &seal]).0, 1);
    // The summary refuses what was altered.
    let summary = run_in(&dir, &["audit", "summarize", "edited"]);
    assert_eq!(summary.status.code(), Some(1));
    assert_eq!(out(&summary), "");
    assert!(
        err(&summary).contains("line 2: the log was altered"),
        "{}",
        err(&summary)
    );
    let summary = run_in(&dir, &["audit", "summarize", "log"]);
    assert!(out(&summary).contains(&format!("chain: intact, seal {seal}")));
    // Usage, and files that cannot be read.
    for (args, code, says) in [
        (
            &["audit", "verify"][..],
            2,
            "missing audit log: `sarfar audit verify FILE`",
        ),
        (
            &["audit", "verify", "log", "--seal", "12"],
            2,
            "`--seal` needs the 64",
        ),
        (
            &["audit", "summarize", "log", "--seal", &seal],
            2,
            "unknown option `--seal`",
        ),
        (
            &["audit", "check", "log"],
            2,
            "expected `summarize` or `verify`",
        ),
        (&["audit", "verify", "nowhere"], 3, "SFR-E0024"),
        (&["audit", "verify", "."], 3, "SFR-E0024"),
        (
            &["audit", "verify", "log", "--audit-key-file", "nowhere"],
            3,
            "SFR-E0024",
        ),
        (
            &["run", "p.sfr", "--audit-key-file", "k"],
            2,
            "give `--audit FILE` too",
        ),
        (
            &[
                "run",
                "p.sfr",
                "--audit",
                "new",
                "--audit-key-file",
                "short",
            ],
            3,
            "it holds 7 bytes",
        ),
        (
            &[
                "call",
                "p.sfr",
                "f",
                "--audit",
                "new",
                "--audit-key-file",
                "short",
            ],
            3,
            "it holds 7 bytes",
        ),
        (
            &["run", "p.sfr", "--audit", "k", "--audit-key-file", "k"],
            3,
            "the file with the key of the log",
        ),
        (
            &["run", "k", "--audit", "new", "--audit-key-file", "k"],
            3,
            "SFR-E0024",
        ),
    ] {
        let output = run_in(&dir, args);
        let all = format!("{}{}", out(&output), err(&output));
        assert_eq!(output.status.code(), Some(code), "{args:?}: {all}");
        assert!(all.contains(says), "{args:?}: {all}");
        assert!(!all.contains("KEYKEY") && !all.contains("hunter2"), "{all}");
        assert!(!dir.join("new").exists(), "{args:?}");
    }
    assert_eq!(fs::read_to_string(dir.join("k")).unwrap(), KEY);
    fs::remove_dir_all(dir).unwrap();
}

/// The supervisor goes on with a keyed chain, and the key is never on its
/// worker's command line: the flag that names its file is.
#[test]
fn a_stopped_run_is_sealed_with_its_key() {
    let dir = temp_dir("stopped");
    let spin = "main {\n    tax := mul(money(10.50d, \"EUR\"), 0.19d, Rounding.HalfUp)\n    echo(tax)\n    mut n := 0\n    while true {\n        n = n + 1\n    }\n}\n";
    write(&dir, &[("p.sfr", spin), ("k", KEY)]);
    for output in [&[][..], &["--output", "json"]] {
        let limits = ["--hard-seconds", "60", "--hard-wall-seconds", "2"];
        let args = [
            &["run", "p.sfr", "--audit", "log", "--audit-key-file", "k"][..],
            &limits,
            output,
        ]
        .concat();
        let ran = run_in(&dir, &args);
        assert_eq!(ran.status.code(), Some(6), "{}", err(&ran));
        let seal = if output.is_empty() {
            seal_of(&ran)
        } else {
            as_json(&ran)["audit_seal"].as_str().unwrap().to_string()
        };
        let (code, found) = verify(&dir, &["log", "--seal", &seal, "--audit-key-file", "k"]);
        assert_eq!(code, 4, "{found}");
        assert_eq!(found["reason"], "wall_clock");
        assert_eq!(found["seal_matches"], true);
        // Without the key nobody can say.
        assert_eq!(
            verify(&dir, &["log", "--seal", &seal]).1["status"],
            "not_checked"
        );
        fs::remove_file(dir.join("log")).unwrap();
    }
    fs::remove_dir_all(dir).unwrap();
}

/// A log whose file takes no more: wherever the write fails, the log ends
/// with a whole record, its chain holds, its seal is the one the run gave,
/// and an `end` record, if it still fits, says that the run was stopped.
/// Unix only: `ulimit -f` limits the size of a file.
#[cfg(unix)]
#[test]
fn a_log_that_cannot_be_written_on_is_still_one_chain() {
    let dir = temp_dir("full");
    let (mut cut, mut ended) = (0, 0);
    let widths = (1..240).step_by(12);
    // Also from inside the sandbox, where the log is only a descriptor.
    for (width, mode) in widths.flat_map(|width| [(width, "off"), (width, "on")]) {
        let name = "f".repeat(width);
        // Two calls, or eight: the logs reach past the limit of either
        // shell. Until v0.83 the longest had 2,070 bytes, which a shell that
        // counts in units of 1,024, as macOS's does, let through whole.
        let calls: String = (0..if width % 24 == 1 { 2 } else { 8 })
            .map(|i| format!("    echo({name}(money({i}0.50d, \"EUR\")))\n"))
            .collect();
        write(
            &dir,
            &[(
                "p.sfr",
                &format!("{name}(n: money[EUR]) -> money[EUR]\n    requires n > money(0d, \"EUR\")\n{{\n    return mul(n, 0.19d, Rounding.HalfUp)\n}}\n\nmain {{\n{calls}}}\n"),
            )],
        );
        // 1.5 or 3 KiB, as the shell counts: some of the records.
        let ran = Command::new("sh")
            .args([
                "-c",
                "trap '' XFSZ; ulimit -f 3; \"$S\" run --sandbox=$M --audit log p.sfr",
            ])
            .env("M", mode)
            .env("S", env!("CARGO_BIN_EXE_sarfar"))
            .current_dir(&dir)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let text = fs::read_to_string(dir.join("log")).unwrap();
        assert!(text.ends_with('\n') && !text.contains('\0'), "{text}");
        let (code, found) = verify(&dir, &["log", "--seal", &seal_of(&ran)]);
        assert_eq!(found["seal_matches"], true, "{found}\n{text}");
        if ran.status.success() {
            assert_eq!(code, 0);
            continue;
        }
        assert!(err(&ran).contains("SFR-E0111"), "{}", err(&ran));
        cut += 1;
        if code == 0 {
            ended += 1;
            assert_eq!(
                found["message"], "the program was stopped by SFR-E0111",
                "{text}"
            );
        } else {
            assert_eq!((code, found["reason"].as_str()), (4, Some("no_end")));
        }
    }
    assert!(cut > 0, "no run met the limit");
    println!("{cut} logs met the limit, {ended} of them with room for their end");
    fs::remove_dir_all(dir).unwrap();
}

/// The script of `docs/audit.md`, which knows nothing of SARFAR's code,
/// computes the same seals. Skipped where there is no Python 3; CI's Linux
/// and macOS have one.
#[test]
fn an_independent_script_verifies_the_log() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let script = root.join("scripts").join("verify_audit_log.py");
    let docs = fs::read_to_string(root.join("docs").join("audit.md")).unwrap();
    assert!(
        docs.contains(fs::read_to_string(&script).unwrap().trim_end()),
        "docs/audit.md shows scripts/verify_audit_log.py as it is"
    );
    let python = ["python3", "python"].into_iter().find(|name| {
        Command::new(name)
            .args(["-c", "import sys; sys.exit(sys.version_info < (3, 6))"])
            .stdin(Stdio::null())
            .output()
            .is_ok_and(|output| output.status.success())
    });
    let Some(python) = python else {
        eprintln!("skipped: no Python 3");
        return;
    };
    let dir = temp_dir("script");
    write(&dir, &[("p.sfr", TAX), ("k", KEY)]);
    for key in [None, Some("k")] {
        let mut args = vec!["run", "p.sfr", "--audit", "log"];
        args.extend(key.iter().flat_map(|key| ["--audit-key-file", key]));
        let seal = seal_of(&run_in(&dir, &args));
        let check = |log: &str| {
            Command::new(python)
                .arg(&script)
                .arg(log)
                .args(key)
                .current_dir(&dir)
                .output()
                .unwrap()
        };
        let output = check("log");
        assert!(output.status.success(), "{}", err(&output));
        assert_eq!(out(&output).trim(), seal);
        let text = fs::read_to_string(dir.join("log")).unwrap();
        write(&dir, &[("bad", &text.replace("\"2.00\"", "\"2.01\""))]);
        let output = check("bad");
        assert!(!output.status.success());
        assert!(
            err(&output).contains("line 2 does not follow"),
            "{}",
            err(&output)
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

/// A log larger than all the memory the check may take: 68 MiB under a
/// worker whose heap is 64 MiB. The records are the real ones, of a run's
/// splits of long lists, so that hashing them, not making them, takes the
/// time.
#[test]
fn a_log_larger_than_the_memory_limit_is_verified_and_summed() {
    let dir = temp_dir("large");
    let mut chain = sarfarc::chain::Chain::after(None, None);
    let mut log = std::io::BufWriter::new(fs::File::create(dir.join("log")).unwrap());
    let mut put = |record: &str| {
        let record: sarfarc::audit::AuditRecord = serde_json::from_str(record).unwrap();
        let (line, hash) = chain.line(&record).unwrap();
        log.write_all(line.as_bytes()).unwrap();
        chain.wrote(hash);
        line.len()
    };
    let mut bytes = put(
        r#"{"record":"header","seq":1,"sarfar":"0","chain":"sha256-v1","files":[],"limits":{"max_steps":null,"max_memory":null,"max_output":null,"max_records":1,"max_bytes":1},"strict":false}"#,
    );
    let long = "f".repeat(1 << 20);
    let mut seq = 1;
    while bytes < 68 << 20 {
        seq += 1;
        bytes += put(&format!(
            r#"{{"record":"secret","seq":{seq},"file":"{long}","line":1,"function":"main","builtin":"mask"}}"#
        ));
    }
    seq += 1;
    put(&format!(
        r#"{{"record":"end","seq":{seq},"status":"finished","diagnostic":null,"steps":1,"steps_over":0,"memory_peak":1,"records":{seq},"dropped":0}}"#
    ));
    log.flush().unwrap();
    drop(log);
    let limit = ["--hard-memory", "128M"];
    let (code, found) = verify(&dir, &[&["log"][..], &limit].concat());
    assert_eq!(code, 0, "{found}");
    assert_eq!(found["records"], seq);
    let summary = run_in(&dir, &[&["audit", "summarize", "log"][..], &limit].concat());
    assert_eq!(summary.status.code(), Some(0), "{}", err(&summary));
    // 80 MB without one line end: refused, within the same memory.
    fs::write(dir.join("line"), vec![b'x'; 80 << 20]).unwrap();
    let (code, found) = verify(&dir, &[&["line"][..], &limit].concat());
    assert_eq!(
        (code, found["status"].as_str()),
        (1, Some("not_chained")),
        "{found}"
    );
    fs::remove_dir_all(dir).unwrap();
}

// ------------------------------------------------------------------- MCP

/// One `sarfar mcp` server, asked one call at a time.
struct Server {
    child: std::process::Child,
    lines: std::io::Lines<BufReader<std::process::ChildStdout>>,
}

impl Server {
    fn start(dir: &Path, args: &[&str]) -> Server {
        let mut child = sarfar()
            .arg("mcp")
            .args(args)
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        Server { child, lines }
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let request = json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": tool, "arguments": arguments, "_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {}
            }}
        });
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{request}").unwrap();
        stdin.flush().unwrap();
        let line = self.lines.next().expect("a reply").unwrap();
        assert!(!line.contains("KEYKEY"), "{line}");
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].clone()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

#[test]
fn the_tools_return_a_log_that_verifies_and_never_the_key() {
    let dir = temp_dir("mcp");
    write(&dir, &[("k", KEY), ("sub/note.txt", "x")]);
    // The text makes each turn slow: since v0.89 a loop over numbers alone
    // reaches the step limit before the seconds are over.
    let spin = "main {\n    mut n := 0\n    mut text := \"\"\n    while true {\n        n = n + 1\n        text = \"{n}\"\n    }\n}\n";
    for key in [&[][..], &["--audit-key-file", "k"]] {
        let mut server = Server::start(&dir, &[key, &["--hard-seconds", "10"]].concat());
        for (tool, source, more, code) in [
            ("sarfar_run", TAX, json!({}), 0),
            (
                "sarfar_call",
                ENTRY,
                json!({"function": "vat", "arguments": serde_json::from_str::<Value>(NET).unwrap()}),
                0,
            ),
            // Stopped by a hard limit: the server's own record.
            ("sarfar_run", spin, json!({"max_steps": 1_000_000_000}), 4),
        ] {
            let mut arguments = more;
            arguments["source"] = json!(source);
            arguments["audit"] = json!("text");
            let result = server.call(tool, arguments.clone());
            let content = &result["structuredContent"];
            assert!(content.get("audit").is_none());
            let text = content["audit_text"]
                .as_str()
                .unwrap_or_else(|| panic!("{result}"));
            fs::write(dir.join("log"), text).unwrap();
            let seal = content["audit_seal"].as_str().unwrap();
            let (exit, found) = verify(&dir, &[&["log", "--seal", seal][..], key].concat());
            assert_eq!(exit, code, "{tool}: {found}\n{text}");
            assert_eq!(found["seal_matches"], true);
            if code != 0 {
                continue;
            }
            // As records: the same ones, the same seal.
            arguments["audit"] = json!(true);
            let result = server.call(tool, arguments.clone());
            let content = &result["structuredContent"];
            assert_eq!(content["audit_seal"], seal);
            let records = content["audit"].as_array().unwrap();
            assert_eq!(records.last().unwrap()["hash"], seal);
            assert_eq!(records.len(), text.lines().count());
            for (record, line) in records.iter().zip(text.lines()) {
                assert_eq!(record, &serde_json::from_str::<Value>(line).unwrap());
            }
            // And without a log, no seal.
            arguments["audit"] = json!(false);
            let result = server.call(tool, arguments);
            assert!(result["structuredContent"].get("audit_seal").is_none());
        }
    }
    // The client chooses the grants, and still never reads or writes the
    // key's file: not with a log or without, not by an import, not by the
    // tools that only read code.
    let mut server = Server::start(&dir, &["--audit-key-file", "k"]);
    let root = dir.display().to_string();
    let doors = "main {\n    echo(read_file(\"k\").unwrap_or(\"refused\"))\n    echo(read_file(\"sub/../k\").unwrap_or(\"refused\"))\n    match write_file(\"k\", \"mine\") {\n        Ok(value) { echo(\"wrote\") }\n        Err(error) { echo(\"refused\") }\n    }\n}\n";
    for audit in [json!(false), json!(true)] {
        let result = server.call(
            "sarfar_run",
            json!({"source": doors, "root": root, "allow_read": true, "allow_write": true, "audit": audit}),
        );
        assert_eq!(
            result["structuredContent"]["stdout"], "refused\nrefused\nrefused\n",
            "{result}"
        );
    }
    let import = "import \"k\"\n\nmain {\n}\n";
    for (tool, more) in [
        ("sarfar_check", json!({})),
        ("sarfar_run", json!({})),
        ("sarfar_test", json!({})),
        ("sarfar_entries", json!({})),
        ("sarfar_symbols", json!({})),
        ("sarfar_type_at", json!({"line": 1, "column": 9})),
        ("sarfar_definition", json!({"line": 1, "column": 9})),
        ("sarfar_references", json!({"line": 1, "column": 9})),
    ] {
        let mut arguments = more;
        arguments["source"] = json!(import);
        arguments["root"] = json!(root);
        // `Server::call` looks for the key in every reply.
        server.call(tool, arguments);
    }
    assert_eq!(fs::read_to_string(dir.join("k")).unwrap(), KEY);
    // Only the operator names the key.
    let result = server.call("sarfar_run", json!({"source": TAX, "audit_key_file": "k"}));
    assert_eq!(result["isError"], true);
    let result = server.call("sarfar_run", json!({"source": TAX, "audit": "file"}));
    assert_eq!(result["isError"], true);
    drop(server);
    // A server without its key does not start.
    let output = run_in(&dir, &["mcp", "--audit-key-file", "nowhere"]);
    assert_eq!(output.status.code(), Some(2), "{}", err(&output));
    fs::remove_dir_all(dir).unwrap();
}

// ------------------------------------------------- the lock under --strict

const SHAPES: &str = "pub double(n: int) -> int {\n    return n * 2\n}\n";
const APP: &str = "import \"geo:shapes.sfr\" as shapes\n\nmain {\n    echo(shapes.double(2))\n}\n\ntest \"double\" {\n    assert(shapes.double(2) == 4)\n}\n";
const LIB: &str = "import \"geo:shapes.sfr\" as shapes\n\n@entry\ntwice(n: int) -> int {\n    return shapes.double(n)\n}\n";

/// A package `app` that depends on `vendor/geo`, inside it so that the
/// tools of `sarfar mcp` reach it.
fn package(label: &str) -> PathBuf {
    let dir = temp_dir(label);
    write(
        &dir,
        &[
            (
                "sarfar.toml",
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\ngeo = { path = \"vendor/geo\" }\n",
            ),
            ("main.sfr", APP),
            ("lib.sfr", LIB),
            (
                "vendor/geo/sarfar.toml",
                "[package]\nname = \"geo\"\nversion = \"0.1.0\"\n",
            ),
            ("vendor/geo/shapes.sfr", SHAPES),
        ],
    );
    dir
}

/// Every command that takes `--strict` on a program.
const COMMANDS: [&[&str]; 8] = [
    &["run"],
    &["run", "main.sfr"],
    &["check", "main.sfr"],
    &["test"],
    &["test", "main.sfr"],
    &["test", "."],
    &["call", "lib.sfr", "twice", "--args", "{\"n\": 2}"],
    &["call", "lib.sfr", "--list"],
];

#[test]
fn strict_mode_refuses_dependencies_that_are_not_the_locked_ones() {
    let dir = package("strict");
    let root = dir.display().to_string();
    let mut server = Server::start(&dir, &[]);
    let tools = [
        ("sarfar_check", json!({"source": APP})),
        ("sarfar_run", json!({"source": APP, "audit": true})),
        ("sarfar_test", json!({"source": APP})),
        (
            "sarfar_call",
            json!({"source": LIB, "function": "twice", "arguments": {"n": 2}}),
        ),
    ];
    // `says` is in the one kind of diagnostic of each, or, without it,
    // each does its work.
    let mut every = |says: Option<&str>| {
        for command in COMMANDS {
            let plain = run_in(&dir, command);
            let strict = run_in(&dir, &[command, &["--strict", "--output", "json"]].concat());
            let text = out(&strict);
            match says {
                None => {
                    assert_eq!(strict.status.code(), Some(0), "{command:?}: {text}");
                    assert_eq!(plain.status.code(), Some(0), "{command:?}");
                }
                Some(says) => {
                    assert_eq!(strict.status.code(), Some(1), "{command:?}: {text}");
                    assert!(
                        text.contains("\"SFR-E0123\"") && text.contains(says),
                        "{command:?}: {text}"
                    );
                    assert!(
                        text.contains("run `sarfar lock` in the directory of `sarfar.toml`"),
                        "{text}"
                    );
                    let human = run_in(&dir, &[command, &["--strict"]].concat());
                    let shown = format!("{}{}", out(&human), err(&human));
                    assert!(shown.contains("error[SFR-E0123]"), "{command:?}: {shown}");
                    assert!(!shown.contains("it is written when"), "{shown}");
                    assert!(!out(&human).starts_with("4\n"), "{shown}");
                }
            }
        }
        for (tool, arguments) in &tools {
            for strict in [true, false] {
                let mut arguments = arguments.clone();
                arguments["root"] = json!(root);
                arguments["strict"] = json!(strict);
                let result = server.call(tool, arguments);
                let refused = strict && says.is_some();
                assert_eq!(result["isError"], refused, "{tool} {strict}: {result}");
                if refused {
                    let diagnostics = result["structuredContent"]["diagnostics"]
                        .as_array()
                        .unwrap();
                    assert_eq!(diagnostics.len(), 1, "{result}");
                    assert_eq!(diagnostics[0]["id"], "SFR-E0123");
                    assert_eq!(diagnostics[0]["category"], "package");
                    assert_eq!(diagnostics[0]["file"], "sarfar.toml");
                }
            }
        }
    };
    // No lock. (The strict commands come after plain ones, which write a
    // missing lock when they succeed, so each is asked alone.)
    let lock = dir.join("sarfar.lock");
    for command in COMMANDS {
        let strict = run_in(&dir, &[command, &["--strict"]].concat());
        let shown = format!("{}{}", out(&strict), err(&strict));
        assert_eq!(strict.status.code(), Some(1), "{command:?}: {shown}");
        assert!(
            shown.contains("has dependencies and no `sarfar.lock`"),
            "{command:?}: {shown}"
        );
        assert!(!lock.exists(), "{command:?} wrote the lock");
    }
    // The fix, as the diagnostic gives it.
    let locked = run_in(&dir, &["lock"]);
    assert_eq!(locked.status.code(), Some(0));
    every(None);
    // One byte of a dependency.
    let shapes = dir.join("vendor").join("geo").join("shapes.sfr");
    fs::write(&shapes, SHAPES.replace("* 2", "* 3")).unwrap();
    let before = fs::read_to_string(&lock).unwrap();
    every_stale(&dir, "`geo`: its files changed");
    fs::write(&shapes, SHAPES).unwrap();
    every(None);
    // Line ends of another platform are the same dependency.
    fs::write(&shapes, SHAPES.replace('\n', "\r\n")).unwrap();
    every(None);
    fs::write(&shapes, SHAPES).unwrap();
    // A file nothing imports is part of the dependency too.
    write(&dir, &[("vendor/geo/new.sfr", "")]);
    every(Some("`geo`: its files changed"));
    fs::remove_file(dir.join("vendor").join("geo").join("new.sfr")).unwrap();
    // A lock that is none.
    fs::write(&lock, "version = 1\n[packages]\n").unwrap();
    every(Some("`geo` is a new dependency"));
    fs::write(&lock, "hash\n").unwrap();
    every(Some("is not in the expected format"));
    fs::write(&lock, &before).unwrap();
    every(None);
    assert_eq!(fs::read_to_string(&lock).unwrap(), before);
    drop(server);
    fs::remove_dir_all(dir).unwrap();
}

/// A changed dependency whose own test would fail: only the strict
/// commands are asked.
fn every_stale(dir: &Path, says: &str) {
    for command in COMMANDS {
        let strict = run_in(dir, &[command, &["--strict"]].concat());
        let shown = format!("{}{}", out(&strict), err(&strict));
        assert_eq!(strict.status.code(), Some(1), "{command:?}: {shown}");
        assert!(
            shown.contains("error[SFR-E0123]") && shown.contains(says),
            "{shown}"
        );
        assert!(!shown.contains("error[SFR-E0025]"), "{shown}");
    }
}

/// An import can name files the lock does not hash. Under strict mode none
/// of them runs.
#[test]
fn strict_mode_refuses_a_file_the_lock_does_not_cover() {
    let dir = package("uncovered");
    write(
        &dir,
        &[
            ("vendor/geo/.hidden/a.sfr", SHAPES),
            ("vendor/geo/notes.txt", SHAPES),
            (
                "vendor/geo/inner/sarfar.toml",
                "[package]\nname = \"inner\"\nversion = \"0.1.0\"\n",
            ),
            ("vendor/geo/inner/b.sfr", SHAPES),
            ("vendor/geo/sub/c.sfr", SHAPES),
        ],
    );
    assert_eq!(run_in(&dir, &["lock"]).status.code(), Some(0));
    for (import, covered) in [
        ("geo:sub/c.sfr", true),
        ("vendor/geo/sub/c.sfr", true),
        ("geo:.hidden/a.sfr", false),
        ("vendor/geo/.hidden/a.sfr", false),
        ("geo:notes.txt", false),
        ("geo:inner/b.sfr", false),
    ] {
        fs::write(dir.join("main.sfr"), APP.replace("geo:shapes.sfr", import)).unwrap();
        let plain = run_in(&dir, &["run", "main.sfr"]);
        assert_eq!(out(&plain), "4\n", "{import}: {}", err(&plain));
        let strict = run_in(&dir, &["run", "--strict", "main.sfr"]);
        if covered {
            assert_eq!(out(&strict), "4\n", "{import}: {}", err(&strict));
        } else {
            assert_eq!(strict.status.code(), Some(1), "{import}");
            assert_eq!(out(&strict), "");
            assert!(
                err(&strict).contains("error[SFR-E0123]"),
                "{}",
                err(&strict)
            );
            assert!(err(&strict).contains("does not cover"), "{}", err(&strict));
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

/// What strict mode asks of a package it asks of nothing else: a package
/// with no dependency needs no lock, and a file outside a package none.
#[test]
fn strict_mode_asks_for_no_lock_where_there_is_nothing_to_lock() {
    let dir = temp_dir("nolock");
    write(
        &dir,
        &[
            ("alone.sfr", TAX),
            (
                "app/sarfar.toml",
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
            ),
            ("app/main.sfr", TAX),
        ],
    );
    // The example of a package, whose lock is current.
    let example = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
        .join("packages")
        .join("app");
    let ran = run_in(&example, &["run", "--strict"]);
    assert_eq!(out(&ran), "kitchen: 12 m2\nhall: 4 m2\ntotal: 16 m2\n");
    assert_eq!(err(&ran), "");
    let ran = run_in(&dir, &["run", "--strict", "alone.sfr"]);
    assert_eq!((out(&ran).as_str(), err(&ran).as_str()), ("EUR 2.00\n", ""));
    let app = dir.join("app");
    let ran = run_in(&app, &["run", "--strict"]);
    assert_eq!((out(&ran).as_str(), err(&ran).as_str()), ("EUR 2.00\n", ""));
    assert!(!app.join("sarfar.lock").exists());
    // A lock with a dependency the package no longer has is not its lock.
    fs::write(
        app.join("sarfar.lock"),
        "version = 1\n[packages]\ngeo = { version = \"0.1.0\", path = \"x\", hash = \"y\" }\n",
    )
    .unwrap();
    let ran = run_in(&app, &["run", "--strict"]);
    assert_eq!(ran.status.code(), Some(1));
    assert!(
        err(&ran).contains("`geo` is no longer a dependency"),
        "{}",
        err(&ran)
    );
    fs::remove_dir_all(dir).unwrap();
}

/// A key is rotated by renaming its file while the server runs: the old
/// key, which the server still uses, stays out of reach under its new
/// name, and so does a copy, alone or inside another file.
#[test]
fn a_renamed_or_copied_key_is_still_withheld() {
    let dir = temp_dir("rotate");
    write(&dir, &[("k", KEY)]);
    let mut server = Server::start(&dir, &["--audit-key-file", "k"]);
    // An answer shows that the server has started, and so has read its key.
    server.call("sarfar_check", json!({"source": "main {\n}\n"}));
    fs::rename(dir.join("k"), dir.join("k.old")).unwrap();
    write(
        &dir,
        &[
            ("k", "NEW-0123456789-0123456789-0123456789"),
            ("backup.txt", &format!("saved: {KEY}\n")),
            ("note.txt", "nothing secret"),
        ],
    );
    let source = "main {\n    for name in [\"k\", \"k.old\", \"backup.txt\", \"note.txt\"] {\n        echo(read_file(name).unwrap_or(\"refused\"))\n    }\n}\n";
    let result = server.call(
        "sarfar_run",
        json!({"source": source, "root": dir.display().to_string(), "allow_read": true}),
    );
    assert_eq!(
        result["structuredContent"]["stdout"], "refused\nrefused\nrefused\nnothing secret\n",
        "{result}"
    );
    drop(server);
    fs::remove_dir_all(dir).unwrap();
}

/// `summarize` with a key says by its exit code that the log was not
/// chained with it; an empty file is no log.
#[test]
fn summarize_does_not_vouch_for_a_log_its_key_did_not_make() {
    let dir = temp_dir("summarize-key");
    write(&dir, &[("k", KEY), ("p.sfr", TAX), ("empty", "")]);
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_sarfar"))
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap()
    };
    assert!(run(&["run", "--audit", "plain", "p.sfr"]).status.success());
    assert!(
        run(&["run", "--audit", "keyed", "--audit-key-file", "k", "p.sfr"])
            .status
            .success()
    );
    let code = |args: &[&str]| run(args).status.code();
    assert_eq!(code(&["audit", "summarize", "plain"]), Some(0));
    assert_eq!(
        code(&["audit", "summarize", "--audit-key-file", "k", "keyed"]),
        Some(0)
    );
    assert_eq!(
        code(&["audit", "summarize", "--audit-key-file", "k", "plain"]),
        Some(1)
    );
    assert_ne!(code(&["audit", "summarize", "empty"]), Some(0));
    fs::remove_dir_all(dir).unwrap();
}

/// A pipe is refused before it is opened: opening one waits for a writer.
#[cfg(unix)]
#[test]
fn a_pipe_is_not_an_audit_log() {
    let dir = temp_dir("pipe");
    assert!(Command::new("mkfifo")
        .arg(dir.join("p"))
        .status()
        .unwrap()
        .success());
    for what in ["verify", "summarize"] {
        let output = Command::new(env!("CARGO_BIN_EXE_sarfar"))
            .args(["audit", what, "p"])
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(!output.status.success());
        let shown = String::from_utf8_lossy(&output.stderr);
        assert!(shown.contains("not a regular file"), "{shown}");
    }
    fs::remove_dir_all(dir).unwrap();
}

/// A strict gate on a package without a test still asks for its lock.
#[test]
fn a_strict_test_of_a_package_without_tests_needs_its_lock() {
    let dir = temp_dir("no-tests");
    fs::create_dir_all(dir.join("geo")).unwrap();
    fs::create_dir_all(dir.join("app")).unwrap();
    write(
        &dir,
        &[
            ("geo/sarfar.toml", "[package]\nname = \"geo\"\nversion = \"0.1.0\"\n"),
            ("geo/lib.sfr", "pub area() -> int { return 1 }\n"),
            (
                "app/sarfar.toml",
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\ngeo = { path = \"../geo\" }\n",
            ),
            ("app/main.sfr", "main {\n}\n"),
        ],
    );
    let run = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_sarfar"))
            .args(args)
            .current_dir(dir.join("app"))
            .output()
            .unwrap();
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stdout).into_owned()
                + &String::from_utf8_lossy(&output.stderr),
        )
    };
    let refused = |(code, shown): (Option<i32>, String)| {
        assert_eq!(code, Some(1), "{shown}");
        assert_eq!(shown.matches("SFR-E0123").count(), 1, "{shown}");
    };
    refused(run(&["test", "--strict"]));
    assert_eq!(run(&["lock"]).0, Some(0));
    let (code, shown) = run(&["test", "--strict"]);
    assert_eq!(code, Some(0), "{shown}");
    write(&dir, &[("geo/lib.sfr", "pub area() -> int { return 2 }\n")]);
    refused(run(&["test", "--strict"]));
    refused(run(&["test", "--strict", "--list"]));
    // Without `--strict` nothing changes.
    assert_eq!(run(&["test"]).0, Some(0));
    fs::remove_dir_all(dir).unwrap();
}
