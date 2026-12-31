//! The sandbox of the command line and the servers (`docs/security.md`, "The
//! sandbox"): that it is up in the worker of the real binary, that what a
//! program is granted still works in it, and what is said where there is
//! none. The walls themselves are tried in `src/sandbox/linux/tests.rs`,
//! from inside, with calls no program can make.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(target_os = "linux")]
use std::time::{Duration, Instant};

use serde_json::{json, Value};

fn sarfar() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sarfar"));
    command.stdin(Stdio::null());
    command
}

/// A directory of its own for each call: tests run side by side, and more
/// than one asks `whole_sandbox`.
fn temp_dir(label: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "sarfar-boxtest-{label}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    sarfarc::paths::canonicalize(&dir).unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// `sarfar ARGS` in `dir`.
fn run(dir: &Path, args: &[&str]) -> Output {
    sarfar().current_dir(dir).args(args).output().unwrap()
}

/// Whether this system has all of a sandbox for a program that is granted
/// files: what `--sandbox=required` says. Said when it has not.
fn whole_sandbox() -> bool {
    let dir = temp_dir("probe");
    fs::write(dir.join("a.sfr"), "main {\n    echo(1)\n}\n").unwrap();
    let ran = run(
        &dir,
        &["run", "--sandbox=required", "--allow-read=.", "a.sfr"],
    );
    fs::remove_dir_all(&dir).unwrap();
    if !ran.status.success() {
        eprintln!("not run: {}", text(&ran.stderr));
    }
    ran.status.success()
}

/// Whether the test runs where SARFAR has a sandbox at all.
const SOME: bool = cfg!(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
));

/// Reads `late/file` until it is there, or refused for another reason.
#[cfg(target_os = "linux")]
const LATE: &str = r#"@allow(read)
@allow(write)

main {
    echo(write_file("out/started", "x").is_ok())
    mut seen := ""
    while seen == "" {
        match read_file("late/file") {
            Ok(text) { seen = text }
            Err(why) {
                if !contains(why, "No such file") {
                    seen = why
                }
            }
        }
    }
    echo(seen)
}
"#;

/// The one place where the interpreter's check and the kernel's differ
/// without a mistake in either: a granted directory that is not there when
/// the program starts. The interpreter looks at each call; the kernel was
/// told once. So the real binary shows that the kernel has the last word.
#[test]
#[cfg(target_os = "linux")]
fn the_kernel_refuses_what_the_interpreter_would_let_through() {
    let whole = whole_sandbox();
    for (mode, says) in [("on", "Permission denied (os error 13)"), ("off", "late")] {
        if mode == "on" && !whole {
            continue;
        }
        let dir = temp_dir(&format!("late-{mode}"));
        fs::create_dir(dir.join("out")).unwrap();
        fs::write(dir.join("late.sfr"), LATE).unwrap();
        let child = sarfar()
            .current_dir(&dir)
            .args([
                "run",
                "--strict",
                "--max-steps=100000000000",
                "--hard-seconds=60",
            ])
            .arg(format!("--sandbox={mode}"))
            .args(["--allow-read=late", "--allow-write=out", "late.sfr"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let since = Instant::now();
        while !dir.join("out/started").exists() {
            assert!(
                since.elapsed() < Duration::from_secs(60),
                "it never started"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        fs::create_dir(dir.join("new")).unwrap();
        fs::write(dir.join("new/file"), "late").unwrap();
        fs::rename(dir.join("new"), dir.join("late")).unwrap();
        let ran = child.wait_with_output().unwrap();
        let out = text(&ran.stdout);
        assert!(out.contains(says), "{mode}: {out}{}", text(&ran.stderr));
        fs::remove_dir_all(&dir).unwrap();
    }
}

/// `/proc` says of every thread of the worker that it is under a filter, and
/// can get no more rights.
#[test]
#[cfg(target_os = "linux")]
fn every_thread_of_the_worker_is_inside() {
    if !whole_sandbox() {
        return;
    }
    let dir = temp_dir("threads");
    let spin = "main {\n    mut n := 0\n    while true {\n        n = n + 1\n    }\n}\n";
    fs::write(dir.join("spin.sfr"), spin).unwrap();
    let mut child = sarfar()
        .current_dir(&dir)
        .args(["run", "--strict", "--hard-seconds=20", "spin.sfr"])
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let children = format!("/proc/{0}/task/{0}/children", child.id());
    let since = Instant::now();
    let filtered = |status: &str| {
        status.lines().any(|line| line == "Seccomp:\t2")
            && status.lines().any(|line| line == "NoNewPrivs:\t1")
    };
    loop {
        let worker = fs::read_to_string(&children).unwrap_or_default();
        let tasks = fs::read_dir(format!("/proc/{}/task", worker.trim()));
        let threads: Vec<String> = tasks
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|task| fs::read_to_string(task.path().join("status")).ok())
            .collect();
        if threads.len() == 2 && threads.iter().all(|status| filtered(status)) {
            break;
        }
        assert!(since.elapsed() < Duration::from_secs(15), "{threads:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
    // The process that watches it is not in one.
    let own = fs::read_to_string(format!("/proc/{}/status", child.id())).unwrap();
    assert!(!filtered(&own), "{own}");
    child.kill().unwrap();
    child.wait().unwrap();
    fs::remove_dir_all(&dir).unwrap();
}

/// A descriptor that whoever started `sarfar` left open is nobody's grant,
/// and still what a name on the command line may be.
#[test]
#[cfg(target_os = "linux")]
fn what_was_left_open_is_closed_and_can_be_named_before() {
    if !whole_sandbox() {
        return;
    }
    let dir = temp_dir("left");
    let spin = "main {\n    echo(1)\n    while true {\n    }\n}\n";
    fs::write(dir.join("spin.sfr"), spin).unwrap();
    fs::write(dir.join("secret"), "secret").unwrap();
    for (mode, stays) in [("on", false), ("off", true)] {
        let mut child = Command::new("sh")
            .arg("-c")
            .arg("exec 7<secret 8<spin.sfr; exec \"$0\" \"$@\"")
            .arg(env!("CARGO_BIN_EXE_sarfar"))
            .args(["run", "--strict", "--max-steps=100000000000"])
            .args(["--hard-seconds=20", "--audit=log"])
            .arg(format!("--sandbox={mode}"))
            .arg("/dev/fd/8")
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        // It runs, so the sandbox is up.
        let mut first = [0; 1];
        std::io::Read::read_exact(child.stdout.as_mut().unwrap(), &mut first).unwrap();
        let children = format!("/proc/{0}/task/{0}/children", child.id());
        let worker = fs::read_to_string(&children).unwrap();
        let open: Vec<PathBuf> = fs::read_dir(format!("/proc/{}/fd", worker.trim()))
            .unwrap()
            .filter_map(|file| fs::read_link(file.unwrap().path()).ok())
            .collect();
        child.kill().unwrap();
        child.wait().unwrap();
        for name in ["secret", "spin.sfr"] {
            assert_eq!(open.contains(&dir.join(name)), stays, "{mode}: {open:?}");
        }
        assert!(open.contains(&dir.join("log")), "{mode}: {open:?}");
    }
    fs::remove_dir_all(&dir).unwrap();
}

/// A step that a person has to approve, in a sandbox that is whole: asked,
/// denied, approved, and used once, by each command (`sarfar serve` is in
/// `approvals.rs`, with the sandbox that is on by itself).
#[test]
fn a_person_is_asked_from_inside() {
    if !whole_sandbox() {
        return;
    }
    let dir = temp_dir("approvals");
    let program = "@entry\npay(n: int) -> int {\n    require_approval(\"Pay {n}?\")\n    return n\n}\n\nmain {\n    total := 5\n    require_approval(\"Run {total}?\")\n    echo(\"done\")\n}\n";
    fs::write(dir.join("pay.sfr"), program).unwrap();
    fs::write(dir.join("key"), "k".repeat(32)).unwrap();
    let asked = ["--approvals=asked", "--approval-key-file=key"];
    let inside = ["--sandbox=required", "--strict", asked[0], asked[1]];
    let open = json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}});
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "sarfar_run", "arguments": {"source": program, "path": "tool.sfr"}}});
    fs::write(dir.join("input"), format!("{open}\n{call}\n")).unwrap();
    // The exit code of the run, whoever starts it.
    let run_it = |command: &str| -> i32 {
        let ran = match command {
            "run" => run(&dir, &[&["run"], &inside[..], &["pay.sfr"]].concat()),
            "call" => run(
                &dir,
                &[
                    &["call"],
                    &inside[..],
                    &["pay.sfr", "pay", "--args={\"n\": 5}"],
                ]
                .concat(),
            ),
            _ => {
                let ran = sarfar()
                    .current_dir(&dir)
                    .args(["mcp", "--sandbox=required", asked[0], asked[1]])
                    .stdin(fs::File::open(dir.join("input")).unwrap())
                    .output()
                    .unwrap();
                let out = text(&ran.stdout);
                let reply: Value = serde_json::from_str(out.lines().last().unwrap()).unwrap();
                let code = &reply["result"]["structuredContent"]["exit_code"];
                return code.as_i64().unwrap_or_else(|| panic!("{reply}")) as i32;
            }
        };
        ran.status.code().unwrap()
    };
    for command in ["run", "call", "mcp"] {
        assert_eq!(run_it(command), 7, "{command}: asked");
        let request = fs::read_dir(dir.join("asked"))
            .unwrap()
            .map(|file| file.unwrap().path())
            .find(|file| file.to_string_lossy().ends_with(".request.json"))
            .expect("the question is there");
        let answer = |how: &str| {
            // Two answers in one millisecond would be one.
            std::thread::sleep(std::time::Duration::from_millis(2));
            let request = request.to_str().unwrap();
            let done = run(
                &dir,
                &["approve", request, "--key-file=key", "--by=ann", how],
            );
            assert!(done.status.success(), "{}", text(&done.stderr));
        };
        answer("--deny");
        assert_eq!(run_it(command), 8, "{command}: denied");
        answer("--yes");
        assert_eq!(run_it(command), 0, "{command}: approved");
        assert_eq!(run_it(command), 7, "{command}: used");
        fs::remove_dir_all(dir.join("asked")).unwrap();
    }
    fs::remove_dir_all(&dir).unwrap();
}

/// Inside, no thread can be started to wait for the server of a Unix socket.
#[test]
#[cfg(target_os = "linux")]
fn a_unix_socket_is_connected_to_without_a_thread() {
    use std::os::unix::net::UnixListener;
    let dir = temp_dir("busy");
    let _server = UnixListener::bind(dir.join(".s.PGSQL.5432")).unwrap();
    let program = "@allow(db_read: \"shop\")\n\nmain {\n    found: Result[int, string] := db_query_one(\"shop\", \"select 1\")\n    echo(found)\n}\n";
    fs::write(dir.join("db.sfr"), program).unwrap();
    let grant = "--allow-db-read=shop=postgres://u@/d?host=.";
    for mode in ["--sandbox=on", "--sandbox=off"] {
        let ran = run(
            &dir,
            &["run", "--strict", mode, "--db-seconds=1", grant, "db.sfr"],
        );
        let out = text(&ran.stdout);
        // Connected, and then nothing: the queue of the listener took it.
        assert!(out.contains("took more than 1 second"), "{mode}: {out}");
        assert!(!out.contains("not permitted"), "{mode}: {out}");
    }
    fs::remove_dir_all(&dir).unwrap();
}

/// What a program does with its grants gives the same with and without.
#[test]
fn what_is_granted_works_inside() {
    let dir = temp_dir("works");
    for sub in ["data/deep", "out"] {
        fs::create_dir_all(dir.join(sub)).unwrap();
    }
    fs::write(dir.join("data/deep/a.txt"), "text").unwrap();
    let program = r#"@allow(read)
@allow(write)
@allow(env: "HOME_OF_TEST")
@allow(args)
@allow(stdin)

deep(n: int) -> int {
    if n == 0 {
        return 0
    }
    return deep(n - 1) + 1
}

main {
    echo(read_file("data/deep/a.txt"))
    echo(read_file("data/deep/../deep/a.txt"))
    echo(read_file("data/none"))
    echo(read_file("data"))
    echo(read_file("secret").is_err())
    echo(write_file("out/new.txt", "one"))
    echo(write_file("out/new.txt", "another"))
    echo(write_file("out/../out/more.txt", "x"))
    echo(write_file("out", "x").is_err())
    echo(env("HOME_OF_TEST"))
    echo(read_line())
    echo(deep(50000))
    echo(len(repeated("x", 900000)))
    for i in 0..20000 {
        echo("a line of output, number {i}")
    }
    zero := len(args())
    echo(1 / zero)
}
"#;
    fs::write(dir.join("all.sfr"), program).unwrap();
    let with = |mode: &str| {
        let ran = run(
            &dir,
            &[
                "run",
                "--strict",
                mode,
                "--allow-read=data",
                "--allow-write=out",
                "--allow-env=HOME_OF_TEST",
                "--audit=log.jsonl",
                "all.sfr",
            ],
        );
        let log = fs::read(dir.join("log.jsonl")).unwrap();
        (ran.status.code(), text(&ran.stdout), text(&ran.stderr), log)
    };
    let (inside, outside) = (with("--sandbox=on"), with("--sandbox=off"));
    assert_eq!(inside.0, Some(1), "{}", inside.2);
    assert!(inside.2.contains("by zero"), "{}", inside.2);
    assert_eq!(fs::read(dir.join("out/new.txt")).unwrap(), b"another");
    if whole_sandbox() {
        assert_eq!(inside, outside);
    } else {
        // Less what the first says it lacks.
        assert_eq!(
            (inside.0, inside.1, inside.3),
            (outside.0, outside.1, outside.3)
        );
    }
    fs::remove_dir_all(&dir).unwrap();
}

/// Each file of a directory has a sandbox of its own, and the next can still
/// be read; and a package's lock is written after its tests.
#[test]
fn many_files_are_tested_one_after_the_other() {
    let dir = temp_dir("tests");
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(dir.join("data/a"), "a").unwrap();
    fs::write(dir.join("lib.sfr"), "pub one() -> int {\n    return 1\n}\n").unwrap();
    for name in ["a", "b", "c"] {
        let program = "import \"lib.sfr\"\n\n@allow(read)\n\ntest \"reads\" {\n    assert_eq(read_file(\"data/a\").unwrap_or(\"\"), \"a\")\n    assert_eq(one(), 1)\n}\n";
        fs::write(dir.join(format!("{name}.sfr")), program).unwrap();
    }
    let ran = run(&dir, &["test", "--strict", "--allow-read=data", "."]);
    let out = text(&ran.stdout);
    assert!(ran.status.success(), "{out}{}", text(&ran.stderr));
    assert!(out.contains("3 passed"), "{out}");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_required_sandbox_is_in_the_log_and_one_that_is_not_there_refuses() {
    let dir = temp_dir("required");
    let program = "@entry\none() -> int {\n    return 1\n}\n\ntest \"t\" {\n    assert_eq(one(), 1)\n}\n\nmain {\n    echo(one())\n}\n";
    fs::write(dir.join("one.sfr"), program).unwrap();
    let ran = run(
        &dir,
        &["run", "--sandbox=required", "--audit=log", "one.sfr"],
    );
    let called = run(&dir, &["call", "--sandbox=required", "one.sfr", "one"]);
    let tested = run(&dir, &["test", "--sandbox=required", "one.sfr"]);
    // No grant: seccomp is all it takes.
    let inside = ran.status.success();
    assert!(SOME || !inside);
    if inside {
        assert!(called.status.success() && tested.status.success());
        let log = fs::read_to_string(dir.join("log")).unwrap();
        let header: Value = serde_json::from_str(log.lines().next().unwrap()).unwrap();
        assert_eq!(header["sandbox"], "required");
        let ran = run(&dir, &["run", "--sandbox=on", "--audit=log", "one.sfr"]);
        assert!(ran.status.success());
        // What a machine has is not in it: the log is the same on every one.
        assert!(!fs::read_to_string(dir.join("log"))
            .unwrap()
            .contains("sandbox"));
        let verified = run(&dir, &["audit", "verify", "log"]);
        assert!(verified.status.success(), "{}", text(&verified.stderr));
    } else {
        for ran in [&ran, &called, &tested] {
            let err = text(&ran.stderr);
            assert_eq!(ran.status.code(), Some(1), "{err}");
            assert!(
                err.contains("SFR-E0132") && err.contains("this system lacks"),
                "{err}"
            );
            assert_eq!(text(&ran.stdout), "");
        }
        // Nothing ran, so there is no log of it.
        assert!(!dir.join("log").exists());
        let err = text(&ran.stderr);
        assert_eq!(err.contains("64-bit Linux only"), !SOME, "{err}");
    }
    for command in ["run", "call", "test"] {
        let ran = run(&dir, &[command, "--sandbox=maybe", "one.sfr", "one"]);
        assert_eq!(ran.status.code(), Some(2));
        let says = "`--sandbox` takes `required`, `on`, or `off`, found `maybe`";
        assert!(text(&ran.stderr).contains(says), "{}", text(&ran.stderr));
    }
    fs::remove_dir_all(&dir).unwrap();
}

/// A batch is one worker's, and each of its calls has a program and grants
/// of its own.
#[test]
fn the_calls_of_a_batch_have_a_sandbox_each() {
    let dir = temp_dir("batch");
    for name in ["a", "b"] {
        fs::create_dir(dir.join(name)).unwrap();
        fs::write(dir.join(name).join("file"), name).unwrap();
        let library = format!("pub name() -> string {{\n    return \"{name}\"\n}}\n");
        fs::write(dir.join(name).join("lib.sfr"), library).unwrap();
    }
    let call = |id: u32, name: &str| {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {
            "name": "sarfar_run",
            "arguments": {
                "source": "import \"lib.sfr\"\n\nmain {\n    echo(name() + read_file(\"file\").unwrap_or(\"\"))\n}\n",
                "root": dir.join(name),
                "allow_read": ["."],
            }
        }})
    };
    let open = json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}});
    let batch = json!([call(1, "a"), call(2, "b")]);
    let input = format!("{open}\n{batch}\n{}\n", call(3, "b"));
    fs::write(dir.join("input"), input).unwrap();
    let ran = sarfar()
        .args(["mcp", "--sandbox=on"])
        .stdin(fs::File::open(dir.join("input")).unwrap())
        .output()
        .unwrap();
    let replies: Vec<Value> = text(&ran.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let printed = |reply: &Value| reply["result"]["structuredContent"]["stdout"].clone();
    let says = |name: &str| json!(format!("{name}{name}\n"));
    assert_eq!(printed(&replies[1][0]), says("a"), "{replies:?}");
    assert_eq!(printed(&replies[1][1]), says("b"), "{replies:?}");
    assert_eq!(printed(&replies[2]), says("b"), "{replies:?}");
    fs::remove_dir_all(&dir).unwrap();
}

/// A real database, over TCP by a name that has to be looked up and over a
/// Unix socket, where `scripts/test_databases.sh` started one.
#[test]
fn a_real_database_is_reached_from_inside() {
    let Ok(place) = std::env::var("SARFAR_TEST_POSTGRES") else {
        eprintln!("not run: SARFAR_TEST_POSTGRES names no server (scripts/test_databases.sh)");
        return;
    };
    let (socket, port) = place.split_once(':').unwrap();
    let dir = temp_dir("database");
    let program = r#"@allow(db_read: "tcp")
@allow(db_read: "unix")

main {
    first: Result[int, string] := db_query_one("tcp", "select 41 + 1")
    second: Result[int, string] := db_query_one("unix", "select 41 + 1")
    echo(first)
    echo(second)
}
"#;
    fs::write(dir.join("db.sfr"), program).unwrap();
    // `by_trust` needs no password over TCP: `databases_real.rs`, which the
    // script runs first, made it.
    let grants = [
        format!("--allow-db-read=tcp=postgres://by_trust@localhost:{port}/postgres"),
        format!("--allow-db-read=unix=postgres://postgres@:{port}/postgres?host={socket}"),
    ];
    for mode in ["--sandbox=on", "--sandbox=off"] {
        let ran = run(
            &dir,
            &["run", "--strict", mode, &grants[0], &grants[1], "db.sfr"],
        );
        let out = text(&ran.stdout);
        assert_eq!(
            out.matches("value: 42").count(),
            2,
            "{mode}: {out}{}",
            text(&ran.stderr)
        );
    }
    fs::remove_dir_all(&dir).unwrap();
}
