//! v0.79 (second review, N1, N7, N9): the memory limit is a count the
//! interpreter keeps in a fixed model, not a reading of the operating
//! system. These tests hold the model to the host: for each kind of value,
//! a program that builds it up to the limit must not make the process take
//! more than [`FACTOR`] times the limit (`docs/security.md` states the
//! factor). Each program runs in a child process of this test binary, so
//! that its peak (`VmHWM` in `/proc/self/status`) is its own. Linux only.

#![cfg(target_os = "linux")]

use std::process::Command;

use sarfarc::{run_source_with, RunOptions};

/// How far above the memory limit the host's memory may go: the factor
/// `docs/security.md` documents. Measured in release builds at 16, 64,
/// and 256 MiB: at most 1.56 for each of the third review's 109 kinds
/// (a linked list), 1.2 for the kinds here.
const FACTOR: f64 = 2.0;

const LIMIT: u64 = 32 << 20;

/// A name of 255 bytes, the longest a name may be.
fn long_name() -> String {
    format!("f{}", "x".repeat(254))
}

fn program(kind: &str) -> String {
    let body = match kind {
        "ints" => "mut a := [0]\nwhile true {\n    push(&mut a, 1)\n}".to_string(),
        "strings" => {
            "mut a := [\"\"]\nmut i := 0\nwhile true {\n    push(&mut a, \"s{i}\")\n    i = i + 1\n}"
                .to_string()
        }
        "functions" => format!(
            "mut a := [{f}]\nwhile true {{\n    push(&mut a, {f})\n}}",
            f = long_name()
        ),
        "closures" => "mut a := [fn(x: int) -> int { x }]\nmut i := 0\nwhile true {\n    k := i\n    push(&mut a, fn(x: int) -> int { x + k })\n    i = i + 1\n}".to_string(),
        "tuples" => "mut a := [(0, 0)]\nmut i := 0\nwhile true {\n    push(&mut a, (i, i))\n    i = i + 1\n}".to_string(),
        "structs" => "mut a := [P(x: 0, y: 0)]\nmut i := 0\nwhile true {\n    push(&mut a, P(x: i, y: i))\n    i = i + 1\n}".to_string(),
        "variants" => "mut a := [Option.Some(value: 0)]\nmut i := 0\nwhile true {\n    push(&mut a, Option.Some(value: i))\n    i = i + 1\n}".to_string(),
        "maps of tuples" => "mut m: Map[int, (int, int)] := {}\nmut i := 0\nwhile true {\n    m.insert(i, (i, i))\n    i = i + 1\n}".to_string(),
        "maps of strings" => "mut m: Map[string, int] := {}\nmut i := 0\nwhile true {\n    m.insert(\"k{i}\", i)\n    i = i + 1\n}".to_string(),
        "sets" => "mut s: Set[int] := {}\nmut i := 0\nwhile true {\n    s.insert(i)\n    i = i + 1\n}".to_string(),
        "arrays of arrays" => "mut a := [[0]]\nmut i := 0\nwhile true {\n    push(&mut a, [i])\n    i = i + 1\n}".to_string(),
        "money" => "mut a := [money(0d, \"EUR\")]\nwhile true {\n    push(&mut a, money(1.5d, \"EUR\"))\n}".to_string(),
        "texts built by +" => "mut s := \"\"\nmut keep := [\"\"]\nwhile true {\n    s = s + repeated(\"a\", 64)\n    if len(s) > 4000 {\n        push(&mut keep, s)\n        s = \"\"\n    }\n}".to_string(),
        "arrays emptied by pop" => "mut keep := [[0]]\nwhile true {\n    mut a := to_array(0..100000)\n    while len(a) > 0 {\n        x := pop(&mut a)\n    }\n    push(&mut keep, a)\n}".to_string(),
        "call frames" => "echo(deep(0))".to_string(),
        // Third review: one node of a map's tree is about 1 KB on the host,
        // and a map emptied by `remove` kept it.
        "maps of one entry" => "mut a: [Map[int, int]] := []\nmut i := 0\nwhile true {\n    mut m: Map[int, int] := {}\n    m.insert(i, i)\n    push(&mut a, m)\n    i = i + 1\n}".to_string(),
        "emptied maps" => "mut a: [Map[int, int]] := []\nmut i := 0\nwhile true {\n    mut m: Map[int, int] := {}\n    m.insert(i, i)\n    m.remove(i)\n    push(&mut a, m)\n    i = i + 1\n}".to_string(),
        "loops in recursion" => "echo(looped(0))".to_string(),
        "loans down a recursion" => "a := chain(100000)\necho(follow(&a, 0))".to_string(),
        // v0.83: a range is kept in a block of its own.
        "ranges" => "mut a := [0..1]\nwhile true {\n    push(&mut a, 0..5)\n}".to_string(),
        // v0.83: the variables of every frame are in one list, whose room
        // is not counted as such.
        "wide frames" => "echo(wide(0, 1, 2, 3, 4, 5, 6))".to_string(),
        "frames left behind" => "echo(back(0, 12000, 2, 3, 4, 5, 6))\nmut a := [\"\"]\nwhile true {\n    push(&mut a, repeated(\"x\", 60000))\n}".to_string(),
        other => panic!("no program for {other}"),
    };
    let header = match kind {
        "functions" => format!("{}(x: int) -> int {{\n    return x\n}}\n\n", long_name()),
        "structs" => "struct P {\n    x: int,\n    y: int\n}\n\n".to_string(),
        "call frames" => "deep(n: int) -> int {\n    a := n\n    b := n + 1\n    return deep(n + 1) + a + b\n}\n\n".to_string(),
        "wide frames" => "wide(n: int, a: int, b: int, c: int, d: int, e: int, f: int) -> int {\n    return wide(n + 1, a, b, c, d, e, f) + a\n}\n\n".to_string(),
        "frames left behind" => "back(n: int, last: int, a: int, b: int, c: int, d: int, e: int) -> int {\n    if n == last {\n        return a\n    }\n    return back(n + 1, last, a, b, c, d, e) + a\n}\n\n".to_string(),
        "loops in recursion" => "looped(n: int) -> int {\n    mut t := 0\n    repeat 1 {\n        repeat 1 {\n            repeat 1 {\n                repeat 1 {\n                    t = looped(n + 1)\n                }\n            }\n        }\n    }\n    return t\n}\n\n".to_string(),
        // Each level lends on a part one step deeper than the last, so the
        // paths of the loans held grow with the square of the depth.
        "loans down a recursion" => "struct N {\n    kids: [N]\n}\n\nchain(d: int) -> N {\n    mut h := [N(kids: [])]\n    mut i := 0\n    while i < d {\n        x := pop(&mut h)\n        push(&mut h, N(kids: [x]))\n        i = i + 1\n    }\n    return pop(&mut h)\n}\n\nfollow(a: &N, n: int) -> int {\n    return 1 + follow(&a.kids[0], n + 1)\n}\n\n".to_string(),
        _ => String::new(),
    };
    let body: String = body.lines().map(|l| format!("    {l}\n")).collect();
    format!("{header}main {{\n{body}}}\n")
}

const KINDS: [&str; 22] = [
    "ints",
    "strings",
    "functions",
    "closures",
    "tuples",
    "structs",
    "variants",
    "maps of tuples",
    "maps of strings",
    "sets",
    "arrays of arrays",
    "money",
    "texts built by +",
    "arrays emptied by pop",
    "call frames",
    "maps of one entry",
    "emptied maps",
    "loops in recursion",
    "loans down a recursion",
    "ranges",
    "wide frames",
    "frames left behind",
];

fn status_kb(field: &str) -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    status
        .lines()
        .find_map(|line| line.strip_prefix(field))
        .and_then(|rest| rest.trim().trim_end_matches("kB").trim().parse().ok())
        .unwrap()
}

/// Run in a child process by [`no_kind_of_value_takes_more_than_the_documented_factor`]:
/// one program, then the process's peak.
#[test]
fn child_runs_one_kind() {
    let Ok(kind) = std::env::var("SARFAR_HOST_MEMORY_KIND") else {
        return;
    };
    let base = status_kb("VmRSS:");
    let options = RunOptions {
        max_memory: Some(LIMIT),
        // Enough for every kind to reach the limit; a program that never
        // does (the arrays emptied by `pop`) stops here.
        max_steps: Some(20_000_000),
        ..RunOptions::default()
    };
    let src = program(&kind);
    let report = run_source_with("kind.sfr", &src, &options);
    let ids: Vec<&str> = report.diagnostics.iter().map(|d| d.id.as_str()).collect();
    println!(
        "HOST-MEMORY {base} {} {}",
        status_kb("VmHWM:"),
        ids.join(",")
    );
}

#[test]
fn no_kind_of_value_takes_more_than_the_documented_factor() {
    let exe = std::env::current_exe().unwrap();
    let mut report = Vec::new();
    for kind in KINDS {
        let output = Command::new(&exe)
            .args([
                "--exact",
                "child_runs_one_kind",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("SARFAR_HOST_MEMORY_KIND", kind)
            .env("SARFAR_RECURSION_LIMIT", "10000000")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let line = stdout
            .lines()
            .find_map(|line| line.split_once("HOST-MEMORY ").map(|(_, rest)| rest))
            .unwrap_or_else(|| panic!("{kind}: {stdout}"));
        let parts: Vec<&str> = line.split(' ').collect();
        let base: u64 = parts[0].parse().unwrap();
        let peak: u64 = parts[1].parse().unwrap();
        let ids = parts.get(2).copied().unwrap_or("");
        let grown = peak.saturating_sub(base) * 1024;
        let ratio = grown as f64 / LIMIT as f64;
        report.push(format!("{kind}: {ratio:.2} ({ids})"));
        // Every kind but the emptied arrays reaches the limit.
        if kind != "arrays emptied by pop" {
            assert_eq!(ids, "SFR-E0109", "{kind}");
        }
        assert!(
            ratio <= FACTOR,
            "{kind}: the process grew by {grown} bytes under a limit of {LIMIT}: {}",
            report.join(", ")
        );
    }
    println!("{}", report.join("\n"));
}
