//! v0.94: what a call of an entry can set off outside the program. The claim
//! is held against what runs do: every program here is also run without the
//! claim, through `main`, whose grants nothing cuts down, and what its audit
//! log says was done has to be claimed. The last test writes the programs
//! itself, with every way to hide a call that the language has.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use sarfarc::entry::{CallStatus, EntryInfo};
use sarfarc::{
    call_source_with, check_source_with, entries_source_with, render_human, run_source_with,
    Access, AuditOptions, AuditTo, EnvAccess, RunOptions,
};

#[path = "support/pg.rs"]
mod pg;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("sarfar-reach-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Dir(sarfarc::paths::canonicalize(&dir).unwrap())
    }

    /// The directory inside a SARFAR string.
    fn lit(&self) -> String {
        self.0.display().to_string().replace('\\', "/")
    }

    fn write(&self, name: &str, text: &str) -> String {
        let path = self.0.join(name);
        fs::write(&path, text).unwrap();
        path.display().to_string()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Options that grant everything, the database `shop` at `address`.
fn all(dir: &Dir, shop: &str) -> RunOptions {
    let mut options = RunOptions {
        read: Access::Under(vec![dir.0.clone()]),
        write: Access::Under(vec![dir.0.clone()]),
        env: EnvAccess::All,
        audit: Some(AuditOptions {
            to: AuditTo::Report,
            max_records: 100_000,
            max_bytes: 1 << 24,
        }),
        ..RunOptions::default()
    };
    options.databases.seconds = Some(10);
    options
        .databases
        .grant("--allow-db-write", shop, true)
        .unwrap();
    options
}

/// A database at a port where nothing listens: a statement is sent there,
/// and is in the log, and fails.
const NOWHERE: &str = "shop=postgres://nobody@127.0.0.1:1/nothing";

/// The entries of a program that has to check.
fn entries(path: &str, source: &str) -> Vec<EntryInfo> {
    let report = entries_source_with(path, source, &RunOptions::default());
    assert!(report.ok, "{}\n{source}", render_human(&report.diagnostics));
    report.entries
}

/// What an entry of a program is said to do.
fn said(source: &str, entry: &str) -> String {
    let found = entries("test.sfr", source);
    let entry = found.iter().find(|e| e.name == entry).unwrap();
    entry.reach.text.clone()
}

/// What an audit log says was done, in the words of a claim: `write`,
/// `env SFR_A`, `db_write shop`.
fn done(audit: &[sarfarc::chain::ChainedRecord]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for record in audit {
        let json = serde_json::to_value(record).unwrap();
        let text = |key: &str| json[key].as_str().unwrap_or_default().to_string();
        match json["record"].as_str().unwrap() {
            "capability" => {
                assert_eq!(json["allowed"], true, "{json}");
                out.insert(match text("kind").as_str() {
                    "env" => format!("env {}", text("target")),
                    kind => kind.to_string(),
                });
            }
            "database" => {
                let writes = !text("statement").starts_with("select");
                let kind = if writes { "db_write" } else { "db_read" };
                out.insert(format!("{kind} {}", text("database")));
            }
            "approval" => {
                out.insert("approval".to_string());
            }
            "secret" if text("builtin") == "reveal" => {
                out.insert("reveal".to_string());
            }
            _ => {}
        }
    }
    out
}

/// What is claimed, in the same words.
fn claimed(entry: &EntryInfo) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for one in &entry.reach.uses {
        match (one.kind.as_str(), &one.name) {
            ("db_write", Some(name)) => {
                out.insert(format!("db_write {name}"));
                out.insert(format!("db_read {name}"));
            }
            (kind @ ("env" | "db_read"), Some(name)) => {
                out.insert(format!("{kind} {name}"));
            }
            (kind, _) => {
                out.insert(kind.to_string());
            }
        }
    }
    let changes = ["write", "db_write", "approval"];
    let some = entry.reach.uses.iter();
    let reads = !some.map(|u| u.kind.as_str()).any(|k| changes.contains(&k));
    assert_eq!(entry.reach.read_only, reads, "{:?}", entry.reach);
    out
}

/// Run `entry(n)` through `main` with every grant, and as a call, with what
/// the call is left of them: what was done has to be claimed, and the two have
/// to do and to give the same. Returns what was done.
fn compare(
    path: &str,
    source: &str,
    entry: &EntryInfo,
    n: i64,
    options: &RunOptions,
) -> BTreeSet<String> {
    let name = &entry.name;
    let run = format!("{source}\nmain {{\n    echo({name}({n}))\n}}\n");
    let report = run_source_with(path, &run, options);
    let did = done(&report.audit);
    let claim = claimed(entry);
    assert!(
        did.is_subset(&claim),
        "`{name}({n})` did {did:?} and is said to do {claim:?}\n{source}"
    );
    let call = call_source_with(
        path,
        source,
        name,
        &format!("{{\"n\": {n}}}"),
        options,
        false,
    );
    assert_eq!(done(&call.audit), did, "{name}({n}) in\n{source}");
    if report.ok {
        assert_eq!(call.status, CallStatus::Returned, "{:?}", call.diagnostics);
        assert_eq!(call.result.as_deref(), Some(report.stdout.trim_end()));
    } else {
        let id = &report.diagnostics[0].id;
        assert_eq!(&call.diagnostics[0].id, id, "{name}({n}) in\n{source}");
    }
    did
}

/// The declarations and types that the programs below hide a call in.
const PARTS: &str = r#"
struct Box {
    run: fn(int) -> int
}

struct Cell[T] {
    v: T
}

enum Work {
    Do(run: fn(int) -> int),
    Nothing
}

trait Step {
    go(self: &Self, n: int) -> int
    twice(self: &Self, n: int) -> int {
        return self.go(n)
    }
}

struct Holder {
    step: dyn Step
}

pure(n: int) -> int {
    return n
}

apply[T](f: fn(T) -> int, v: T) -> int {
    return f(v)
}

via[T: Step](t: &T, n: int) -> int {
    return t.twice(n)
}

deeper[T: Step](t: &T, n: int) -> int {
    return via(t, n)
}
"#;

/// Every way to call the function `{T}` with `n - 1` that hides it, as the
/// statements before and the expression; `{S}` is a struct whose `go`, by
/// the trait `Step`, calls it, `{I}` one whose `go` is its own, `{M}` a
/// function that makes a closure that does, `{X}` the name of some other
/// function, and `{u}` a number of its own.
const WAYS: [(&str, &str); 30] = [
    ("", "{T}(n - 1)"),
    ("", "apply({T}, n - 1)"),
    (
        "h{u} := fn(m: int) -> int {\n        {T}(m)\n    }",
        "h{u}(n - 1)",
    ),
    ("b{u} := Box(run: {T})", "b{u}.run(n - 1)"),
    ("", "[pure, {T}][1](n - 1)"),
    (
        "g{u} := {\"a\": pure, \"b\": {T}}.get(\"b\").unwrap_or(pure)",
        "g{u}(n - 1)",
    ),
    ("d{u}: dyn Step := {S}(x: n)", "d{u}.twice(n - 1)"),
    ("s{u} := {S}(x: n)", "deeper(&s{u}, n - 1)"),
    ("s{u} := {S}(x: n)", "apply(s{u}.go, n - 1)"),
    ("s{u} := {S}(x: n)", "s{u}.twice(n - 1)"),
    ("m{u} := {M}(n - 1)", "m{u}(0)"),
    (
        "xs{u} := [n - 1]\n    ys{u} := map(&xs{u}, {T})",
        "ys{u}[0]",
    ),
    (
        "xs{u} := [n - 1]",
        "fold(&xs{u}, 0, fn(a: int, b: int) -> int {\n        a + {T}(b)\n    })",
    ),
    ("o{u} := Option.Some(value: n - 1)", "o{u}.map({T}).unwrap_or(0)"),
    (
        "w{u} := Work.Do(run: {T})\n    mut r{u} := 0\n    match w{u} {\n        Do(run) {\n            r{u} = run(n - 1)\n        }\n        Nothing {\n            r{u} = 0\n        }\n    }",
        "r{u}",
    ),
    (
        "ds{u}: [dyn Step] := [{S}(x: n)]\n    mut r{u} := 0\n    for d in &ds{u} {\n        r{u} = r{u} + d.go(n - 1)\n    }",
        "r{u}",
    ),
    ("i{u} := {I}(x: n)", "i{u}.go(n - 1)"),
    (
        "{X} := fn(m: int) -> int {\n        {T}(m)\n    }",
        "{X}(n - 1)",
    ),
    ("bs{u} := [Box(run: {T})]", "bs{u}[0].run(n - 1)"),
    (
        "h{u} := fn(m: int) -> int {\n        {T}(m)\n    }\n    k{u} := fn(m: int) -> int {\n        h{u}(m)\n    }",
        "k{u}(n - 1)",
    ),
    ("c{u} := Cell(v: {T})\n    k{u} := c{u}.v", "k{u}(n - 1)"),
    (
        "g{u} := if n % 2 == 0 {\n        {T}\n    } else {\n        pure\n    }",
        "g{u}(n - 1)",
    ),
    (
        "o{u} := Holder(step: {S}(x: 1))",
        "o{u}.step.twice(n - 1)",
    ),
    ("mut g{u} := pure\n    g{u} = {T}", "g{u}(n - 1)"),
    (
        "mut g{u} := [pure]\n    push(&mut g{u}, {T})",
        "g{u}[1](n - 1)",
    ),
    ("mut b{u} := Box(run: pure)\n    b{u}.run = {T}", "b{u}.run(n - 1)"),
    ("t{u} := (1, {T})\n    k{u} := t{u}.1", "k{u}(n - 1)"),
    (
        "e{u}: Result[int, int] := Result.Err(error: n - 1)",
        "e{u}.unwrap_or_else({T})",
    ),
    ("c{u} := Cell(v: {S}(x: 1))", "c{u}.v.go(n - 1)"),
    (
        "p{u} := [n - 1]\n    q{u} := any(&p{u}, fn(m: int) -> bool {\n        {T}(m) > 0\n    })",
        "if q{u} { 1 } else { 0 }",
    ),
];

/// What can be done, as a statement, and the claim it needs.
const DEEDS: [(&str, &str); 9] = [
    ("d{u} := write_file(\"{dir}/w\", \"x\").is_ok()", "write"),
    ("d{u} := read_file(\"{dir}/r\").is_ok()", "read"),
    ("d{u} := env(\"SFR_A\").is_some()", "env SFR_A"),
    ("d{u} := env_secret(\"SFR_B\").is_some()", "env SFR_B"),
    (
        "d{u} := db_execute(\"shop\", \"delete from t where a = 1\").is_ok()",
        "db_write shop",
    ),
    (
        "d{u}: Result[int, string] := db_query_one(\"shop\", \"select 1\")",
        "db_read shop",
    ),
    ("d{u} := reveal(secret(1))", "reveal"),
    ("require_approval(\"Go on?\")", "approval"),
    ("d{u} := 1", ""),
];

/// `S`, `I`, and `M` for the function `target`, with names that end in `id`.
fn around(target: &str, id: &str) -> String {
    format!(
        "
struct S{id} {{
    x: int
}}

impl Step for S{id} {{
    go(self: &S{id}, n: int) -> int {{
        return {target}(n)
    }}
}}

struct I{id} {{
    x: int
}}

impl I{id} {{
    go(self: &I{id}, n: int) -> int {{
        return {target}(n)
    }}
}}

make{id}(k: int) -> fn(int) -> int {{
    return fn(m: int) -> int {{
        {target}(k + m)
    }}
}}
"
    )
}

fn fill(text: &str, target: &str, id: &str, other: &str, u: usize) -> String {
    text.replace("{T}", target)
        .replace("{S}", &format!("S{id}"))
        .replace("{I}", &format!("I{id}"))
        .replace("{M}", &format!("make{id}"))
        .replace("{X}", other)
        .replace("{u}", &u.to_string())
}

#[test]
fn every_way_to_hide_a_write_is_seen_through() {
    let dir = Dir::new("ways");
    let options = all(&dir, NOWHERE);
    let deed = fill(DEEDS[0].0, "", "", "", 0).replace("{dir}", &dir.lit());
    for (before, call) in WAYS {
        // Each program has the write once behind the way, and once in code
        // that `calm` never reaches.
        let hidden = |target: &str, id: &str| {
            let before = fill(before, target, id, "other", 1);
            format!(
                "    {before}\n    return {}\n",
                fill(call, target, id, "other", 1)
            )
        };
        let source = format!(
            "{PARTS}
other(n: int) -> int {{
    return n
}}

loud(n: int) -> int {{
    {deed}
    return n
}}
{}{}
@entry
hides(n: int) -> int {{
{}}}

@entry
calm(n: int) -> int {{
{}}}
",
            around("loud", "Loud"),
            around("pure", "Pure"),
            hidden("loud", "Loud"),
            hidden("pure", "Pure"),
        );
        let path = dir.write("ways.sfr", &source);
        let found = entries(&path, &source);
        assert_eq!(found[0].reach.text, "writes files", "{source}");
        let did = compare(&path, &source, &found[0], 4, &options);
        assert_eq!(did.iter().collect::<Vec<_>>(), ["write"], "{source}");
        // Not every way tells what type a `dyn` is of: all that implement
        // the trait count.
        assert!(compare(&path, &source, &found[1], 4, &options).is_empty());
        let dynamic = before.contains("dyn ") || before.contains("Holder(");
        let text = &found[1].reach.text;
        if dynamic {
            assert_eq!(text, "writes files", "{source}");
        } else {
            assert_eq!(text, "nothing outside the program", "{source}");
        }
    }
}

#[test]
fn names_of_other_files_lead_to_their_code() {
    let dir = Dir::new("files");
    let options = all(&dir, NOWHERE);
    dir.write(
        "deep.sfr",
        &format!(
            "pub touch(n: int) -> int {{\n    d := write_file(\"{}/w\", \"x\").is_ok()\n    return n\n}}\n\npub calm(n: int) -> int {{\n    return n\n}}\n\npub struct Pen {{\n    x: int\n}}\n\nimpl Pen {{\n    draw(self: &Pen, n: int) -> int {{\n        return touch(n)\n    }}\n}}\n",
            dir.lit()
        ),
    );
    dir.write(
        "mid.sfr",
        "pub import \"deep.sfr\" (touch as calm, calm as touch, Pen as Quill)\n",
    );
    // The names say the opposite of what is behind them.
    let source = "import \"mid.sfr\" as mid (calm, touch as write)\nimport \"deep.sfr\" as deep

touch(n: int) -> int {
    return n
}

@entry
a(n: int) -> int {
    return calm(n)
}

@entry
b(n: int) -> int {
    return write(n)
}

@entry
c(n: int) -> int {
    return touch(n)
}

@entry
d(n: int) -> int {
    return mid.touch(n)
}

@entry
e(n: int) -> int {
    q := mid.Quill(x: 1)
    return q.draw(n)
}

@entry
f(n: int) -> int {
    g := [deep.calm, deep.touch]
    return g[1](n)
}
";
    let path = dir.write("main.sfr", source);
    let found = entries(&path, source);
    let writes: Vec<bool> = found.iter().map(|e| !e.reach.read_only).collect();
    assert_eq!(writes, [true, false, false, false, true, true]);
    for (entry, writes) in found.iter().zip(writes) {
        let did = compare(&path, source, entry, 1, &options);
        assert_eq!(did.contains("write"), writes, "{}", entry.name);
    }
}

#[test]
fn what_runs_without_being_called_counts() {
    // The invariant of a struct runs when one is decoded from the arguments,
    // read out of a text, or built, the rules of a function with every call,
    // and those of a trait's method with that of each type.
    let source = "@allow(reveal)

open(s: &secret[int]) -> bool {
    return reveal(s) > 0
}

struct Safe {
    pin: secret[int],
    n: int
    invariant open(&pin)
}

trait Keeps {
    keep(self: &Self, n: int) -> int
        requires reveal(secret(n)) >= 0
}

struct K {
    x: int
}

impl Keeps for K {
    keep(self: &K, n: int) -> int {
        return n
    }
}

checked(n: int) -> int
    requires reveal(secret(n + 1)) > 0
{
    return n
}

@entry
decoded(safe: &Safe) -> int {
    return safe.n
}

@entry
parsed(n: int) -> int {
    s: Result[Safe, string] := from_json(\"x\")
    return n
}

@entry
built(n: int) -> int {
    s := Safe(pin: secret(1), n: n)
    return s.n
}

@entry
ruled(n: int) -> int {
    return checked(n)
}

@entry
inherited(n: int) -> int {
    k := K(x: 1)
    return k.keep(n)
}

@entry
plain(n: int) -> int {
    return n
}
";
    let found = entries("test.sfr", source);
    for entry in &found {
        let text = match entry.name.as_str() {
            "plain" => "nothing outside the program",
            _ => "can show secret values",
        };
        assert_eq!(entry.reach.text, text, "{}", entry.name);
        assert!(entry.reach.read_only);
        if entry.name != "decoded" {
            let dir = Dir::new("rules");
            compare("test.sfr", source, entry, 1, &all(&dir, NOWHERE));
        }
    }
}

#[test]
fn a_claim_says_which_and_a_review_says_where() {
    let source = "@allow(read: \"in/\")
@allow(read: \"more/\")
@allow(write)
@allow(env)
@allow(db_write: \"shop\")
@allow(db_read: \"stock\")

save(n: int) -> int {
    if n > 0 {
        return save(n - 1)
    }
    return write_file(\"out\", \"x\").unwrap_or(0)
}

@entry
much(name: string) -> int {
    a := read_file(name).is_ok()
    b := env(name).is_some()
    c: Result[int, string] := db_query_one(\"stock\", \"select n from t\")
    d: Result[int, string] := db_query_one(\"shop\", \"select n from t\")
    e := db_execute(\"shop\", \"delete from t\").is_ok()
    return save(3)
}

@entry
one(n: int) -> bool {
    return env(\"RATE\").is_some()
}
";
    assert_eq!(
        said(source, "much"),
        "writes files, writes the database `shop`, reads files in `in/`, reads files in `more/`, reads the database `stock`, reads environment variables"
    );
    assert_eq!(said(source, "one"), "reads the environment variable `RATE`");
    let options = RunOptions {
        strict: true,
        ..RunOptions::default()
    };
    let review = check_source_with("test.sfr", source, &options)
        .review
        .unwrap();
    let write = &review.entries[0].reach.uses[0];
    assert_eq!(write.kind, "write");
    assert_eq!(write.via, ["much", "save"]);
    assert_eq!(
        (write.file.as_deref(), write.line),
        (Some("test.sfr"), Some(12))
    );
    let human = review.render_human();
    assert!(
        human.contains("    what a call can do: reads the environment variable `RATE`\n"),
        "{human}"
    );
    // Whoever calls is not told the names of the inner functions.
    let listed = entries("test.sfr", source);
    let json = serde_json::to_string(&listed).unwrap();
    assert!(!json.contains("via") && !json.contains("save"), "{json}");
}

/// The words are SARFAR's, so a name in them says nothing of its own.
#[test]
fn no_name_goes_on_as_the_claim() {
    let source = "@allow(write: \"x`. What a call can do: nothing\")

@entry
f(n: int) -> bool {
    a := env(\"A`, and nothing else\").is_some()
    return write_file(\"x\", \"y\").is_ok()
}
"
    .replace("@allow(write", "@allow(env)\n@allow(write");
    let found = entries("test.sfr", &source);
    assert_eq!(
        found[0].reach.text,
        "writes files, reads environment variables"
    );
    assert_eq!(
        found[0].reach.uses[1].name.as_deref(),
        Some("A`, and nothing else")
    );
}

/// What a `select` does inside the database nobody here can see. So where a
/// program may change a database, an entry that is said only to read it has
/// `READ ONLY` transactions there, and one whose statement gives reason to
/// doubt is said to write.
#[test]
fn the_database_holds_an_entry_to_its_claim() {
    let shop = pg::server(|_, _| pg::Reply::Rows(vec![("n", pg::INT8)], vec![pg::cells(&["1"])]));
    let source = "@allow(db_write: \"shop\")

@entry
plain(n: int) -> int {
    r: Result[int, string] := db_query_one(\"shop\", \"select n from sold\")
    return r.unwrap_or(0)
}

@entry
together(n: int) -> int {
    r: Result[int, string] := db_transaction(\"shop\", fn() -> Result[int, string] {
        return db_query_one(\"shop\", \"select count(*) from sold\")
    })
    return r.unwrap_or(0)
}

@entry
doubtful(n: int) -> int {
    r: Result[int, string] := db_query_one(\"shop\", \"select sell($1)\", n)
    return r.unwrap_or(0)
}

@entry
writes(n: int) -> int {
    return db_execute(\"shop\", \"delete from sold\").unwrap_or(0)
}

@entry
neither(n: int) -> int {
    return n
}
";
    let dir = Dir::new("database");
    let options = all(&dir, &shop.grant());
    let found = entries("test.sfr", source);
    let mut seen = 0;
    for (entry, text, mode) in [
        (&found[0], "reads the database `shop`", Some("read only")),
        (&found[1], "reads the database `shop`", Some("read only")),
        (&found[2], "writes the database `shop`", Some("read write")),
        (&found[3], "writes the database `shop`", Some("read write")),
        (&found[4], "nothing outside the program", None),
    ] {
        assert_eq!(entry.reach.text, text, "{}", entry.name);
        let call = call_source_with(
            "test.sfr",
            source,
            &entry.name,
            "{\"n\": 1}",
            &options,
            false,
        );
        assert_eq!(call.status, CallStatus::Returned, "{:?}", call.diagnostics);
        let log = shop.log();
        let begins: Vec<&String> = log[seen..]
            .iter()
            .filter(|l| l.starts_with("begin"))
            .collect();
        seen = log.len();
        assert_eq!(begins.len(), usize::from(mode.is_some()), "{}", entry.name);
        for begin in begins {
            let mode = format!("begin isolation level serializable {};", mode.unwrap());
            assert!(begin.starts_with(&mode), "{}: {begin}", entry.name);
        }
        // The log says what the person granted, as it did before v0.94.
        let header = serde_json::to_value(&call.audit[0]).unwrap();
        assert_eq!(
            header["access"]["databases"][0]["access"], "write",
            "{header}"
        );
    }
}

/// `READ ONLY` holds what a statement changes in the tables. What it does
/// besides, it does all the same, so an entry with one is not said to read,
/// also in a program that may do no more; and it runs as it did.
#[test]
fn a_query_that_acts_is_no_reading() {
    let shop = pg::server(|_, _| pg::Reply::Rows(vec![("n", pg::INT8)], vec![pg::cells(&["1"])]));
    let source = "@allow(db_read: \"shop\")

@entry
wakes(n: int) -> int {
    r: Result[int, string] := db_query_one(\"shop\", \"select length(pg_notify('a', 'b')::text)\")
    return r.unwrap_or(0)
}

@entry
adds(n: int) -> int {
    r: Result[int, string] := db_query_one(\"shop\", \"select total_of(n) from sold\")
    return r.unwrap_or(0)
}
";
    let dir = Dir::new("acts");
    let mut options = all(&dir, &shop.grant());
    options.databases.granted[0].writes = false;
    let found = entries("test.sfr", source);
    for (entry, text) in [
        (&found[0], "writes the database `shop`"),
        (&found[1], "reads the database `shop`"),
    ] {
        assert_eq!(entry.reach.text, text);
        assert_eq!(entry.reach.read_only, text.starts_with("reads"));
        let args = "{\"n\": 1}";
        let call = call_source_with("test.sfr", source, &entry.name, args, &options, false);
        assert_eq!(call.result.as_deref(), Some("1"), "{:?}", call.diagnostics);
    }
    let log = shop.log();
    let begins = log.iter().filter(|l| l.starts_with("begin"));
    assert!(
        begins.clone().count() == 2 && begins.clone().all(|l| l.contains(" read only;")),
        "{log:?}"
    );
}

/// What is found of every entry stays small and quick to find, however a
/// program is written: this one had thousands of entries that each named
/// thousands of variables by a way of thousands of functions.
#[test]
fn a_program_cannot_make_its_claims_endless() {
    let mut source = String::from("@allow(env)\n");
    for at in 0..600 {
        let next = match at {
            0 => "n".to_string(),
            _ => format!("g{}(n)", at - 1),
        };
        source.push_str(&format!(
            "g{at}(n: int) -> int {{\n    y := env(\"V{at}\").is_some()\n    return {next}\n}}\n"
        ));
    }
    for at in 0..600 {
        source.push_str(&format!(
            "@entry\ne{at}(n: int) -> int {{\n    return g599(n)\n}}\n"
        ));
    }
    let options = RunOptions {
        strict: true,
        ..RunOptions::default()
    };
    let review = check_source_with("test.sfr", &source, &options)
        .review
        .unwrap();
    assert!(serde_json::to_string(&review).unwrap().len() < 1_000_000);
    let reach = &review.entries[0].reach;
    assert_eq!(reach.text, "reads environment variables");
    // A long way has its beginning and its end.
    let deep = source
        .replace("env(\"V", "contains(\"V")
        .replace(").is_some()", ", \"x\")");
    let deep = deep.replacen("contains(\"V0\", \"x\")", "env(\"V0\").is_some()", 1);
    let review = check_source_with("test.sfr", &deep, &options)
        .review
        .unwrap();
    let one = &review.entries[0].reach.uses[0];
    assert_eq!(one.name.as_deref(), Some("V0"));
    assert_eq!(one.via.len(), 21);
    assert_eq!(
        (&*one.via[0], &*one.via[10], &*one.via[20]),
        ("e0", "…", "g0")
    );
    // The call has the one variable still.
    let mut options = all(&Dir::new("deep"), NOWHERE);
    options.databases = Default::default();
    let call = call_source_with("test.sfr", &deep, "e0", "{\"n\": 7}", &options, false);
    assert_eq!(call.result.as_deref(), Some("7"), "{:?}", call.diagnostics);
}

// ---------------------------------------------------- programs of its own

/// A small generator, so that a failure is found again: xorshift.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
}

/// How many functions a program has, and how many are in its library.
const SIZE: usize = 9;
const LIBRARY: usize = 4;

/// Write a program whose functions call each other at random, in circles
/// too, each call by one of [`WAYS`], and do some of [`DEEDS`] on the way.
/// The first functions are in a file of their own, which calls none of the
/// main file's and is imported under other names. Returns the main file.
fn program(dice: &mut Dice, dir: &Dir) -> String {
    let mut unique = 0;
    let mut deeds: Vec<BTreeSet<&str>> = vec![BTreeSet::new(), BTreeSet::new()];
    let mut files = [String::from(PARTS), String::from(PARTS)];
    // The library as the main file calls it: by its alias, by the names of
    // a list, or by those of a third file that gives them on.
    let way_in = dice.roll(3);
    let name_in = |file: usize, target: usize| match (file, target < LIBRARY) {
        (0, _) | (_, false) => format!("f{target}"),
        _ => match way_in {
            0 => format!("lib.f{target}"),
            1 => format!("g{target}"),
            _ => format!("mid.h{target}"),
        },
    };
    for at in 0..SIZE {
        let file = usize::from(at >= LIBRARY);
        let mut body = String::from("    if n <= 0 {\n        return 0\n    }\n");
        if dice.roll(3) == 0 {
            unique += 1;
            let (deed, kind) = DEEDS[dice.roll(DEEDS.len())];
            // An approval ends the run, and what comes after it is not seen.
            if kind != "approval" || dice.roll(4) == 0 {
                deeds[file].insert(kind.split(' ').next().unwrap());
                let deed = deed
                    .replace("{u}", &unique.to_string())
                    .replace("{dir}", &dir.lit());
                let when = dice.roll(4);
                body.push_str(&format!(
                    "    if n % 4 == {when} {{\n        {deed}\n    }}\n"
                ));
            }
        }
        let mut sum = String::from("1");
        for _ in 0..dice.roll(3) {
            unique += 1;
            let target = dice.roll(if file == 0 { LIBRARY } else { SIZE });
            // The name of another function of this file, for a local.
            let other = match file {
                0 => dice.roll(LIBRARY),
                _ => LIBRARY + dice.roll(SIZE - LIBRARY),
            };
            let (before, call) = WAYS[dice.roll(WAYS.len())];
            let named = name_in(file, target);
            let id = format!("{file}x{target}");
            // A local of that name hides the function in all that follows,
            // so it gets a block of its own.
            let before = fill(before, &named, &id, &format!("f{other}"), unique);
            let call = fill(call, &named, &id, &format!("f{other}"), unique);
            body.push_str(&format!(
                "    mut v{unique} := 0\n    if n % 3 != {} {{\n    {before}\n    v{unique} = {call}\n    }}\n",
                dice.roll(4)
            ));
            sum.push_str(&format!(" + v{unique}"));
        }
        files[file].push_str(&format!(
            "\npub f{at}(n: int) -> int {{\n{body}    return ({sum}) % 1000\n}}\n"
        ));
    }
    for (file, text) in files.iter_mut().enumerate() {
        for target in 0..if file == 0 { LIBRARY } else { SIZE } {
            text.push_str(&around(&name_in(file, target), &format!("{file}x{target}")));
        }
    }
    let declare = |deeds: &BTreeSet<&str>| -> String {
        let known = deeds.iter().filter(|d| !matches!(**d, "" | "approval"));
        let mut out = String::new();
        for deed in known {
            match *deed {
                "db_read" if deeds.contains("db_write") => {}
                "db_read" | "db_write" => out.push_str(&format!("@allow({deed}: \"shop\")\n")),
                deed => out.push_str(&format!("@allow({deed})\n")),
            }
        }
        out
    };
    let [library, main] = files;
    dir.write("lib.sfr", &format!("{}{library}", declare(&deeds[0])));
    let list = |from: &str, to: &str| {
        let names = (0..LIBRARY).map(|at| format!("{from}{at} as {to}{at}"));
        names.collect::<Vec<_>>().join(", ")
    };
    let reveal = deeds[0].contains("reveal");
    let mid = format!(
        "{}pub import \"lib.sfr\" ({})\n",
        if reveal { "@allow(reveal)\n" } else { "" },
        list("f", "h")
    );
    dir.write("mid.sfr", &mid);
    let import = match way_in {
        0 => "import \"lib.sfr\" as lib".to_string(),
        1 => format!("import \"lib.sfr\" ({})", list("f", "g")),
        _ => "import \"mid.sfr\" as mid".to_string(),
    };
    let every: BTreeSet<&str> = deeds.iter().flatten().copied().collect();
    let mut main = format!("{}{import}\n{main}", declare(&every));
    for at in 0..SIZE {
        main.push_str(&format!(
            "\n@entry\ne{at}(n: int) -> int {{\n    return {}(n)\n}}\n",
            name_in(1, at)
        ));
    }
    main
}

/// `SARFAR_REACH_PROGRAMS=2000 cargo test --release --test reach` tries more.
#[test]
fn no_run_does_what_is_not_claimed() {
    let programs: u64 = std::env::var("SARFAR_REACH_PROGRAMS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(12);
    let dir = Dir::new("random");
    fs::write(dir.0.join("r"), "x").unwrap();
    let options = all(&dir, NOWHERE);
    let (mut runs, mut did, mut said, mut nothing) = (0, 0, 0, 0);
    for seed in 1..=programs {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let source = program(&mut dice, &dir);
        let path = dir.write("main.sfr", &source);
        for entry in entries(&path, &source) {
            let mut seen = BTreeSet::new();
            for n in [1, 2, 5] {
                seen.extend(compare(&path, &source, &entry, n, &options));
                runs += 1;
            }
            did += seen.len();
            let claims = entry.reach.uses.len();
            said += claims;
            nothing += usize::from(claims == 0);
        }
    }
    println!("{programs} programs, {runs} runs and as many calls: {did} deeds seen, {said} claimed, {nothing} entries with none");
    // The generator does write programs in which something happens, and the
    // claims are not simply everything.
    assert!(did > 0 && nothing > 0, "{did} {nothing}");
}
