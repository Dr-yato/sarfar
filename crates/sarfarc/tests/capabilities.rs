//! v0.52: `@allow(...)` declarations. A program states the file access it
//! expects; the checker compares the declarations with the calls, and a run
//! compares them with the grant, before anything runs. The program can never
//! grant itself access: a declaration only ever narrows what the person who
//! runs it grants.

use std::fs;
use std::path::{Path, PathBuf};

use sarfarc::{
    allow_at, check_source, check_source_with, completions_at, definition_at, format_source,
    prepare_rename_at, references_at, rename_at, render_human, run_source_with, test_source_with,
    type_at, Access, Imports, Interface, Report, RunOptions,
};

fn temp_dir(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "sarfar-allow-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    sarfarc::paths::canonicalize(&path).unwrap()
}

/// `path` inside a SARFAR string literal: a Windows path's `\` escaped.
fn lit(path: &Path) -> String {
    shown(path).replace('\\', "\\\\")
}

/// `path` as SARFAR shows it (v0.55): with the platform's separator.
fn shown(path: &Path) -> String {
    path.display().to_string()
}

fn ids(report: &Report) -> Vec<&str> {
    report.diagnostics.iter().map(|d| d.id.as_str()).collect()
}

/// The program at `dir/main.sfr`, written there too, so a run has a
/// directory and imports beside it.
fn main_at(dir: &Path, source: &str) -> String {
    let main = dir.join("main.sfr");
    fs::write(&main, source).unwrap();
    main.display().to_string()
}

fn check_at(dir: &Path, source: &str) -> Report {
    check_source(&main_at(dir, source), source)
}

fn run_at(dir: &Path, source: &str, options: &RunOptions) -> Report {
    run_source_with(&main_at(dir, source), source, options)
}

fn reading(dirs: &[&Path]) -> RunOptions {
    RunOptions {
        read: Access::Under(dirs.iter().map(|d| d.to_path_buf()).collect()),
        ..RunOptions::default()
    }
}

const READS: &str = "\
@allow(read: \"data/\")

main {
    echo(\"started\")
    echo(read_file(args()[0]))
}
";

// ------------------------------------------------------------- syntax

#[test]
fn the_formatter_writes_declarations_canonically_and_keeps_comments() {
    let source = "// what this tool touches\n@ allow ( read : \"data/\" )  // inputs\n@allow(\n    write\n)\n\nmain {\n    echo(read_file(\"data/a\"))\n    echo(write_file(\"x\", \"y\"))\n}\n";
    let formatted = format_source("f.sfr", source).unwrap();
    assert_eq!(
        formatted,
        "// what this tool touches\n@allow(read: \"data/\") // inputs\n@allow(write)\n\nmain {\n    echo(read_file(\"data/a\"))\n    echo(write_file(\"x\", \"y\"))\n}\n"
    );
    assert_eq!(format_source("f.sfr", &formatted).unwrap(), formatted);
    // The directory is kept as written, escapes included.
    let odd = "@allow(read: \"a \\\"b\\\"\")\n";
    assert_eq!(format_source("f.sfr", odd).unwrap(), odd);
}

#[test]
fn malformed_declarations_are_syntax_errors() {
    for (source, needle) in [
        ("@deny(read)\n", "`@allow"),
        (
            "@allow(net)\n",
            "`read`, `write`, `env`, `db_read`, `db_write`, `args`, `stdin`, or `reveal`",
        ),
        (
            "@allow(filesystem.read)\n",
            "`read`, `write`, `env`, `db_read`, `db_write`, `args`, `stdin`, or `reveal`",
        ),
        ("@allow(read, write)\n", "one capability"),
        ("@allow(read: data)\n", "plain string"),
        ("@allow(read: \"a{1}\")\n", "plain string"),
        (
            "@allow()\n",
            "`read`, `write`, `env`, `db_read`, `db_write`, `args`, `stdin`, or `reveal`",
        ),
        ("@allow(read\n", "`)`"),
        ("@allow\n", "`(`"),
        ("main {\n    @allow(read)\n    echo(1)\n}\n", "top level"),
    ] {
        let report = check_source("bad.sfr", source);
        assert_eq!(ids(&report)[0], "SFR-E0005", "{source}");
        assert!(
            report.diagnostics[0].message.contains(needle)
                || report.diagnostics[0]
                    .suggested_fix
                    .as_deref()
                    .unwrap_or("")
                    .contains(needle),
            "{source}: {}",
            render_human(&report.diagnostics)
        );
        assert!(format_source("bad.sfr", source).is_err(), "{source}");
    }
}

#[test]
fn allow_read_and_write_stay_ordinary_names() {
    // Only `@` at the start of a top-level item begins a declaration.
    let source = "allow(read: int, write: int) -> int {\n    return read + write\n}\n\nmain {\n    allow := 1\n    echo(allow)\n    match 5 {\n        n @ 1..=9 {\n            echo(n)\n        }\n        else {\n            echo(0)\n        }\n    }\n}\n";
    let report = check_source("names.sfr", source);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
}

// ------------------------------------------------- backward compatibility

#[test]
fn a_program_without_declarations_behaves_as_before() {
    let dir = temp_dir("compat");
    fs::write(dir.join("in.txt"), "hello").unwrap();
    let source = format!(
        "main {{\n    echo(read_file(\"{}\"))\n}}\n",
        lit(&dir.join("in.txt"))
    );
    let report = check_at(&dir, &source);
    assert!(report.ok);
    assert!(report.capabilities.is_empty());
    let json = serde_json::to_value(&report).unwrap();
    assert!(json.get("capabilities").is_none(), "{json}");
    // No grant: an error value, as since v0.18.
    let report = run_at(&dir, &source, &RunOptions::default());
    assert!(report.ok);
    assert!(report.stdout.contains("permission denied"));
    // Any grant is used as given.
    let report = run_at(
        &dir,
        &source,
        &RunOptions {
            read: Access::Everywhere,
            ..RunOptions::default()
        },
    );
    assert_eq!(report.stdout, "Result.Ok(value: \"hello\")\n");
}

// ------------------------------------------------------- the static check

#[test]
fn every_call_needs_a_declaration_in_its_own_file() {
    let source = "\
@allow(write: \"out\")

trait Loader {
    load(self: &Self) -> string {
        return read_file(\"t\").unwrap_or(\"\")
    }
}

struct Doc {
    path: string
}

impl Doc {
    text(self: &Doc) -> string {
        return read_file(self.path).unwrap_or(\"\")
    }
}

helper() -> int {
    return write_file(\"out/x\", \"y\").unwrap_or(0)
}

never_called() -> bool {
    return read_file(\"dead\").is_ok()
}

main {
    f := fn(p: string) { read_file(p) }
    echo(f(\"a\"))
    echo(helper())
}

test \"reads too\" {
    assert(read_file(\"b\").is_err())
}
";
    let report = check_source("calls.sfr", source);
    assert_eq!(
        ids(&report),
        ["SFR-E0075"; 5],
        "{}",
        render_human(&report.diagnostics)
    );
    // Every call, reachable or not, in a trait default, a method, a plain
    // function, a closure, and a test: pointed at the call, in source order.
    let lines: Vec<u32> = report
        .diagnostics
        .iter()
        .map(|d| d.span.start.line)
        .collect();
    assert_eq!(lines, [5, 15, 24, 28, 34]);
    let first = &report.diagnostics[0];
    assert_eq!(first.category, sarfarc::Category::Capability);
    assert!(first.message.contains("`read_file`"), "{}", first.message);
    assert!(first.message.contains("@allow(read"), "{}", first.message);
    assert_eq!(
        first.snippet,
        "        return read_file(\"t\").unwrap_or(\"\")"
    );
    assert_eq!(first.span.start.column, 16);
    assert_eq!(first.span.end.column, 25);
    assert!(first
        .suggested_fix
        .as_deref()
        .unwrap()
        .contains("@allow(read"));
    assert_eq!(first.docs, "docs/diagnostics.md#sfr-e0075");
    // Declaring `read` fixes them all.
    let fixed = source.replace(
        "@allow(write: \"out\")",
        "@allow(write: \"out\")\n@allow(read)",
    );
    let report = check_source("calls.sfr", &fixed);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
}

#[test]
fn a_function_cannot_shadow_a_built_in_and_a_local_needs_no_declaration() {
    // Until v0.73 a program's own `read_file` took the name and needed no
    // declaration. Since v0.74 the name is reserved (SFR-E0007), so a call
    // of `read_file` is always the built-in, and always needs `@allow`.
    let source = "\
@allow(write)

read_file(path: string) -> int {
    return len(path)
}

main {
    echo(read_file(\"abc\"))
    echo(write_file(\"x\", \"y\"))
}
";
    let report = check_source("shadow.sfr", source);
    assert_eq!(ids(&report), ["SFR-E0007"]);
    assert_eq!(
        report.diagnostics[0].message,
        "`read_file` is a built-in function, and a program cannot declare a function of that name"
    );
    // A local closure named like the built-in is not the built-in.
    let source = "@allow(write)\n\nmain {\n    read_file := fn(p: string) -> int { len(p) }\n    echo(read_file(\"ab\"))\n    echo(write_file(\"x\", \"y\"))\n}\n";
    let report = check_source("local.sfr", source);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
}

#[test]
fn an_unused_declaration_is_an_error() {
    let source = "@allow(read)\n@allow(write: \"out/\")\n\nmain {\n    echo(read_file(\"a\"))\n}\n";
    let report = check_source("unused.sfr", source);
    assert_eq!(ids(&report), ["SFR-E0075"]);
    let d = &report.diagnostics[0];
    assert_eq!(d.span.start.line, 2);
    assert!(d.message.contains("not used"), "{}", d.message);
    assert!(d.message.contains("`write_file`"), "{}", d.message);
    assert!(d.suggested_fix.as_deref().unwrap().contains("Remove"));
}

#[test]
fn a_declaration_covered_by_another_of_its_file_is_an_error() {
    for (decls, line, needle) in [
        (
            "@allow(read)\n@allow(read: \"data\")\n",
            2,
            "already covered",
        ),
        (
            "@allow(read: \"data\")\n@allow(read)\n",
            1,
            "already covered",
        ),
        (
            "@allow(read: \"data\")\n@allow(read: \"./data/\")\n",
            2,
            "twice",
        ),
        (
            "@allow(read: \"data\")\n@allow(read: \"data/cache\")\n",
            2,
            "already covered",
        ),
        (
            "@allow(read: \"data/cache\")\n@allow(read: \".\")\n",
            1,
            "already covered",
        ),
    ] {
        let source = format!("{decls}\nmain {{\n    echo(read_file(\"a\"))\n}}\n");
        let report = check_source("twice.sfr", &source);
        assert_eq!(ids(&report), ["SFR-E0075"], "{decls}");
        let d = &report.diagnostics[0];
        assert_eq!(d.span.start.line, line, "{decls}");
        assert!(d.message.contains(needle), "{decls}: {}", d.message);
    }
    // Two separate directories are fine, and so are both kinds.
    let source = "@allow(read: \"data\")\n@allow(read: \"logs\")\n@allow(write: \"data\")\n\nmain {\n    echo(read_file(\"a\"))\n    echo(write_file(\"b\", \"c\"))\n}\n";
    let report = check_source("two.sfr", source);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
}

#[test]
fn a_declared_directory_stays_inside_the_program() {
    for (dir, needle) in [
        ("../", "outside"),
        ("data/../..", "outside"),
        ("a/../b", "`..`"),
        ("/etc", "absolute"),
        ("", "empty"),
    ] {
        let source =
            format!("@allow(read: \"{dir}\")\n\nmain {{\n    echo(read_file(\"a\"))\n}}\n");
        let report = check_source("escape.sfr", &source);
        assert_eq!(ids(&report), ["SFR-E0075"], "{dir}");
        let d = &report.diagnostics[0];
        assert!(d.message.contains(needle), "{dir}: {}", d.message);
        // Pointed at the directory string.
        assert_eq!(d.span.start.column, 14, "{dir}");
    }
    for dir in [".", "./", "data", "data/", "./data/in"] {
        let source =
            format!("@allow(read: \"{dir}\")\n\nmain {{\n    echo(read_file(\"a\"))\n}}\n");
        let report = check_source("inside.sfr", &source);
        assert!(report.ok, "{dir}: {}", render_human(&report.diagnostics));
    }
}

#[test]
fn type_and_move_errors_come_before_capability_errors() {
    // The type checker and the move checker see the declaration and step
    // over it; their errors stop the pipeline first, as for every phase.
    let typed = "@allow(write)\n\nmain {\n    x: int := \"no\"\n    echo(read_file(\"a\"))\n}\n";
    assert_eq!(ids(&check_source("t.sfr", typed)), ["SFR-E0008"]);
    let moved = "@allow(write)\n\nmain {\n    s := [\"a\"]\n    t := s\n    echo(s)\n    echo(read_file(t[0]))\n}\n";
    assert_eq!(ids(&check_source("m.sfr", moved)), ["SFR-E0028"]);
    // Hover still knows the types around a declaration.
    let fine = "@allow(read)\n\nmain {\n    text := read_file(\"a\")\n    echo(text)\n}\n";
    let (_, ty) = type_at("h.sfr", fine, 5, 10).unwrap();
    assert_eq!(ty, "Result[string, string]");
}

// ------------------------------------------------------------- imports

#[test]
fn an_imported_file_declares_its_own_calls() {
    let dir = temp_dir("import-own");
    fs::write(
        dir.join("lib.sfr"),
        "load(path: string) -> string {\n    return read_file(path).unwrap_or(\"\")\n}\n",
    )
    .unwrap();
    // The file you run declares `read`, but the call is in `lib.sfr`.
    let report = check_at(
        &dir,
        "import \"lib.sfr\"\n@allow(read)\n\nmain {\n    echo(load(\"a\"))\n    echo(read_file(\"b\"))\n}\n",
    );
    assert_eq!(
        ids(&report),
        ["SFR-E0075"],
        "{}",
        render_human(&report.diagnostics)
    );
    let d = &report.diagnostics[0];
    assert!(d.file.ends_with("lib.sfr"), "{}", d.file);
    assert_eq!(d.span.start.line, 2);
    assert_eq!(d.snippet, "    return read_file(path).unwrap_or(\"\")");
}

#[test]
fn the_file_you_run_covers_every_imported_declaration() {
    let dir = temp_dir("import-cover");
    fs::write(
        dir.join("lib.sfr"),
        "@allow(read)\n\nload(path: string) -> string {\n    return read_file(path).unwrap_or(\"\")\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("cache.sfr"),
        "@allow(read: \"cache/\")\n\ncached(key: string) -> bool {\n    return read_file(\"cache/\" + key).is_ok()\n}\n",
    )
    .unwrap();
    // Without any declaration of its own, the program opted in through its
    // imports, and the file you run must say what the run may touch.
    let report = check_at(
        &dir,
        "import \"lib.sfr\"\n\nmain {\n    echo(load(\"a\"))\n}\n",
    );
    assert_eq!(ids(&report), ["SFR-E0075"]);
    let d = &report.diagnostics[0];
    assert!(d.file.ends_with("lib.sfr"), "{}", d.file);
    assert_eq!(d.span.start.line, 1);
    assert!(d.message.contains("not covered"), "{}", d.message);
    assert!(d.message.contains("main.sfr"), "{}", d.message);
    // A library's bare declaration leaves the directory to the program.
    let report = check_at(
        &dir,
        "import \"lib.sfr\"\n@allow(read: \"data/\")\n\nmain {\n    echo(load(\"data/a\"))\n}\n",
    );
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    // A library's directory needs one that contains it.
    let report = check_at(
        &dir,
        "import \"cache.sfr\"\n@allow(read: \"data/\")\n\nmain {\n    echo(cached(\"k\"))\n    echo(read_file(\"data/a\"))\n}\n",
    );
    assert_eq!(ids(&report), ["SFR-E0075"]);
    assert!(report.diagnostics[0].file.ends_with("cache.sfr"));
    for covering in [
        "@allow(read: \"cache\")",
        "@allow(read: \".\")",
        "@allow(read)",
    ] {
        let report = check_at(
            &dir,
            &format!("import \"cache.sfr\"\n{covering}\n\nmain {{\n    echo(cached(\"k\"))\n}}\n"),
        );
        assert!(
            report.ok,
            "{covering}: {}",
            render_human(&report.diagnostics)
        );
    }
}

// ------------------------------------------------------ check's listing

#[test]
fn check_lists_the_declarations_of_the_file_you_run() {
    let dir = temp_dir("list");
    fs::write(
        dir.join("lib.sfr"),
        "@allow(write)\n\nsave(text: string) -> bool {\n    return write_file(\"out/log\", text).is_ok()\n}\n",
    )
    .unwrap();
    let source = "import \"lib.sfr\"\n@allow(read: \"data/\")\n@allow(write: \"./out\")\n\nmain {\n    echo(read_file(\"data/a\"))\n    echo(save(\"x\"))\n}\n";
    let path = main_at(&dir, source);
    let report = check_source(&path, source);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let caps = &report.capabilities;
    assert_eq!(caps.len(), 2, "{caps:?}");
    assert_eq!(caps[0].kind, "read");
    assert_eq!(caps[0].dir.as_deref(), Some("data/"));
    assert_eq!(caps[0].path, Some(shown(&dir.join("data"))));
    assert_eq!(caps[0].file, path);
    assert_eq!((caps[0].span.start.line, caps[0].span.start.column), (2, 1));
    assert_eq!(caps[0].span.end.column, 22);
    assert_eq!(caps[1].kind, "write");
    assert_eq!(caps[1].path, Some(shown(&dir.join("out"))));
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["capabilities"][0]["kind"], "read");
    assert_eq!(json["capabilities"][0]["dir"], "data/");
    assert_eq!(json["capabilities"][1]["dir"], "./out");
    // Still listed when the check fails.
    let broken = source.replace("echo(save(\"x\"))", "echo(nope)");
    let report = check_source(&path, &broken);
    assert_eq!(ids(&report), ["SFR-E0006"]);
    assert_eq!(report.capabilities.len(), 2);
    // A bare declaration names no directory; a program given as text
    // without a directory (`sarfar mcp` without `root`) has no path.
    let bare = "@allow(read)\n@allow(write: \"out\")\n\nmain {\n    echo(read_file(\"a\"))\n    echo(write_file(\"out/b\", \"c\"))\n}\n";
    let denied = RunOptions {
        imports: Imports::Denied,
        ..RunOptions::default()
    };
    let report = check_source_with("<source>", bare, &denied);
    assert!(report.ok);
    assert_eq!(report.capabilities[0].dir, None);
    assert_eq!(report.capabilities[0].path, None);
    assert_eq!(report.capabilities[1].path, None);
    let under = RunOptions {
        imports: Imports::Under(dir.clone()),
        ..RunOptions::default()
    };
    let report = check_source_with("<source>", bare, &under);
    // Relative to `root` (v0.54), as `sarfar mcp`'s grants are.
    assert_eq!(report.capabilities[1].path.as_deref(), Some("out"));
    // A file named without a directory: paths relative to where it runs.
    let report = check_source("tool.sfr", bare);
    assert_eq!(report.capabilities[1].path.as_deref(), Some("out"));
}

// ------------------------------------------------------------- the run

#[test]
fn a_declared_directory_must_be_granted_before_the_program_starts() {
    let dir = temp_dir("grant");
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(dir.join("data/in.txt"), "inside").unwrap();
    for options in [
        RunOptions::default(),
        // A grant of another directory, or of a part of it, is not enough.
        reading(&[&dir.join("elsewhere")]),
        reading(&[&dir.join("data/sub")]),
        // A grant of the other kind does not count.
        RunOptions {
            write: Access::Everywhere,
            ..RunOptions::default()
        },
    ] {
        let mut options = options;
        options.args = vec![dir.join("data/in.txt").display().to_string()];
        let report = run_at(&dir, READS, &options);
        assert_eq!(ids(&report), ["SFR-E0076"]);
        // Nothing ran: not even the first `echo`.
        assert_eq!(report.stdout, "");
        let d = &report.diagnostics[0];
        assert_eq!(d.category, sarfarc::Category::Capability);
        assert_eq!(d.span.start.line, 1);
        assert!(
            d.message.contains("@allow(read: \"data/\")"),
            "{}",
            d.message
        );
        assert!(d.message.contains("did not start"), "{}", d.message);
        // The fix names the grant in the words of whoever runs the
        // program, as v0.47's refusals do: the CLI's flag only...
        let fix = d.suggested_fix.as_deref().unwrap();
        let flag = format!("--allow-read={}", dir.join("data").display());
        assert!(fix.contains(&flag), "{fix}");
        assert!(!fix.contains("allow_read"), "{fix}");
        assert!(!fix.contains("mcp"), "{fix}");
        // ...or the argument of `sarfar mcp`'s tool call only.
        options.interface = Interface::Mcp;
        let report = run_at(&dir, READS, &options);
        assert_eq!(ids(&report), ["SFR-E0076"]);
        let fix = report.diagnostics[0].suggested_fix.as_deref().unwrap();
        // A JSON string to copy: a Windows path's `\` escaped (v0.55).
        let data = serde_json::json!(shown(&dir.join("data")));
        let argument = format!("\"allow_read\": [{data}]");
        assert!(fix.contains(&argument), "{fix}");
        assert!(!fix.contains("--allow"), "{fix}");
    }
    for grant in [&dir, &dir.join("data")] {
        let mut options = reading(&[grant]);
        options.args = vec![dir.join("data/in.txt").display().to_string()];
        let report = run_at(&dir, READS, &options);
        assert!(report.ok, "{}", render_human(&report.diagnostics));
        assert_eq!(report.stdout, "started\nResult.Ok(value: \"inside\")\n");
    }
}

#[test]
fn a_wider_grant_is_narrowed_to_the_declaration() {
    let dir = temp_dir("narrow");
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(dir.join("data/in.txt"), "inside").unwrap();
    fs::write(dir.join("secret.txt"), "secret").unwrap();
    for grant in [
        RunOptions {
            read: Access::Everywhere,
            ..RunOptions::default()
        },
        reading(&[&dir]),
    ] {
        // Refused because of the declaration, not for want of a flag.
        let refused =
            "is outside the directories this program declares (`@allow(read: \\\"data/\\\")`)";
        for (file, expected) in [
            ("data/in.txt", "Result.Ok(value: \"inside\")"),
            ("data/../secret.txt", refused),
            ("secret.txt", refused),
        ] {
            let mut options = grant.clone();
            options.args = vec![dir.join(file).display().to_string()];
            let report = run_at(&dir, READS, &options);
            assert!(report.ok, "{}", render_human(&report.diagnostics));
            assert!(
                report.stdout.contains(expected),
                "{file}: {}",
                report.stdout
            );
        }
    }
}

#[test]
fn a_bare_declaration_takes_the_grant_as_given() {
    let dir = temp_dir("bare");
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(dir.join("data/in.txt"), "inside").unwrap();
    fs::write(dir.join("other.txt"), "other").unwrap();
    let source = "@allow(read)\n\nmain {\n    echo(read_file(args()[0]))\n}\n";
    let report = run_at(&dir, source, &RunOptions::default());
    assert_eq!(ids(&report), ["SFR-E0076"]);
    let fix = report.diagnostics[0].suggested_fix.as_deref().unwrap();
    assert!(fix.contains("`--allow-read`"), "{fix}");
    assert!(fix.contains("--allow-read=DIR"), "{fix}");
    let mut options = reading(&[&dir.join("data")]);
    options.args = vec![dir.join("data/in.txt").display().to_string()];
    assert_eq!(
        run_at(&dir, source, &options).stdout,
        "Result.Ok(value: \"inside\")\n"
    );
    options.args = vec![dir.join("other.txt").display().to_string()];
    assert!(run_at(&dir, source, &options)
        .stdout
        .contains("permission denied"));
    options.read = Access::Everywhere;
    assert_eq!(
        run_at(&dir, source, &options).stdout,
        "Result.Ok(value: \"other\")\n"
    );
}

#[test]
fn every_missing_grant_is_reported_with_the_flags_to_pass() {
    let dir = temp_dir("many");
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::create_dir_all(dir.join("out")).unwrap();
    let source = "@allow(read: \"data\")\n@allow(write: \"out\")\n\nmain {\n    echo(read_file(\"data/a\"))\n    echo(write_file(\"out/b\", \"c\"))\n}\n";
    let report = run_at(&dir, source, &RunOptions::default());
    assert_eq!(ids(&report), ["SFR-E0076", "SFR-E0076"]);
    let all = format!(
        "--allow-read={} --allow-write={}",
        dir.join("data").display(),
        dir.join("out").display()
    );
    for d in &report.diagnostics {
        assert!(d.suggested_fix.as_deref().unwrap().contains(&all), "{d:?}");
    }
    // Granting one leaves only the other.
    let report = run_at(&dir, source, &reading(&[&dir]));
    assert_eq!(ids(&report), ["SFR-E0076"]);
    assert!(report.diagnostics[0].message.contains("write"));
}

#[test]
fn a_declared_directory_must_exist_and_stay_inside_after_links() {
    let dir = temp_dir("exist");
    let source = "@allow(write: \"out\")\n\nmain {\n    echo(write_file(\"out/x\", \"y\"))\n}\n";
    let everything = RunOptions {
        write: Access::Everywhere,
        ..RunOptions::default()
    };
    let report = run_at(&dir, source, &everything);
    assert_eq!(ids(&report), ["SFR-E0076"]);
    assert!(
        report.diagnostics[0].message.contains("not a directory"),
        "{}",
        report.diagnostics[0].message
    );
    // Unix only: making a symbolic link on Windows needs administrator
    // rights or Developer Mode, and a link there is a file link or a
    // directory link, so `std` has no one call for it.
    #[cfg(unix)]
    {
        let outside = temp_dir("outside");
        std::os::unix::fs::symlink(&outside, dir.join("out")).unwrap();
        let report = run_at(&dir, source, &everything);
        assert_eq!(ids(&report), ["SFR-E0076"]);
        assert!(
            report.diagnostics[0].message.contains("outside"),
            "{}",
            report.diagnostics[0].message
        );
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    }
}

#[test]
fn a_program_given_as_text_resolves_against_its_root() {
    let root = temp_dir("root");
    fs::create_dir_all(root.join("data")).unwrap();
    fs::write(root.join("data/in.txt"), "inside").unwrap();
    let mut options = RunOptions {
        imports: Imports::Under(root.clone()),
        read: Access::Everywhere,
        args: vec![root.join("data/in.txt").display().to_string()],
        ..RunOptions::default()
    };
    let report = run_source_with("<source>", READS, &options);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert!(report.stdout.contains("inside"));
    // Without a root, a directory cannot be resolved; a bare one can.
    // Under `sarfar mcp`, the fix names the `root` argument.
    options.imports = Imports::Denied;
    options.interface = Interface::Mcp;
    let report = run_source_with("<source>", READS, &options);
    assert_eq!(ids(&report), ["SFR-E0076"]);
    assert!(
        report.diagnostics[0]
            .suggested_fix
            .as_deref()
            .unwrap()
            .contains("`root` argument"),
        "{:?}",
        report.diagnostics[0]
    );
    let bare = READS.replace("@allow(read: \"data/\")", "@allow(read)");
    let report = run_source_with("<source>", &bare, &options);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
}

#[test]
fn tests_follow_the_same_rule() {
    let dir = temp_dir("tests");
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(dir.join("data/in.txt"), "inside").unwrap();
    fs::write(dir.join("secret.txt"), "secret").unwrap();
    let source = format!(
        "@allow(read: \"data\")\n\ntest \"inside\" {{\n    assert(read_file(\"{}\").is_ok())\n}}\n\ntest \"outside\" {{\n    assert(read_file(\"{}\").is_err())\n}}\n",
        lit(&dir.join("data/in.txt")),
        lit(&dir.join("secret.txt"))
    );
    let path = main_at(&dir, &source);
    let report = test_source_with(&path, &source, &RunOptions::default(), None);
    assert!(!report.ok);
    assert!(report.tests.is_empty());
    assert_eq!(report.diagnostics[0].id, "SFR-E0076");
    let everything = RunOptions {
        read: Access::Everywhere,
        ..RunOptions::default()
    };
    let report = test_source_with(&path, &source, &everything, None);
    assert!(report.ok, "{report:?}");
    assert_eq!(report.passed, 2);
    // An undeclared call fails the check, and no test runs.
    let undeclared = source.replace("@allow(read: \"data\")", "@allow(write)");
    let report = test_source_with(&path, &undeclared, &everything, None);
    assert_eq!(report.diagnostics[0].id, "SFR-E0075");
    assert!(report.tests.is_empty());
}

// ------------------------------------------------------ editor support

#[test]
fn hover_on_a_declaration_says_what_it_allows() {
    let source = "@allow(read: \"data/\")\n@allow(write)\n\nmain {\n    echo(read_file(\"data/a\"))\n    echo(write_file(\"b\", \"c\"))\n}\n";
    let (span, text) = allow_at("tool.sfr", source, 1, 3).unwrap();
    assert_eq!(
        (span.start.line, span.start.column, span.end.column),
        (1, 1, 22)
    );
    assert!(text.contains("`@allow(read: \"data/\")`"), "{text}");
    assert!(text.contains("`read_file`"), "{text}");
    assert!(text.contains("`data/`"), "{text}");
    assert!(text.contains("--allow-read"), "{text}");
    assert!(text.contains("narrowed"), "{text}");
    let (_, text) = allow_at("tool.sfr", source, 2, 9).unwrap();
    assert!(text.contains("`write_file`"), "{text}");
    assert!(text.contains("grant"), "{text}");
    assert!(allow_at("tool.sfr", source, 5, 10).is_none());
    assert!(allow_at("tool.sfr", source, 3, 1).is_none());
}

#[test]
fn completion_offers_allow_and_its_capabilities() {
    let labels = |source: &str, line: u32, column: u32| -> Vec<String> {
        completions_at("c.sfr", source, line, column)
            .into_iter()
            .map(|c| c.label)
            .collect()
    };
    assert_eq!(labels("@al\n\nmain {\n    echo(1)\n}\n", 1, 4), ["allow"]);
    assert_eq!(labels("@\n", 1, 2), ["allow"]);
    assert_eq!(
        labels("@allow(\n\nmain {\n    echo(1)\n}\n", 1, 8),
        ["read", "write", "env", "db_read", "db_write", "args", "stdin", "reveal"]
    );
    assert_eq!(labels("@allow(wr\n", 1, 10), ["write"]);
}

#[test]
fn navigation_steps_over_declarations() {
    let source = "@allow(read)\n\nread() -> string {\n    return read_file(\"a\").unwrap_or(\"\")\n}\n\nmain {\n    echo(read())\n}\n";
    // `read` in the declaration is not the function, and not a name at all.
    assert!(definition_at("n.sfr", source, 1, 8).is_none());
    let refs = references_at("n.sfr", source, 8, 10, true, &[]);
    let lines: Vec<u32> = refs.iter().map(|r| r.span.start.line).collect();
    assert_eq!(lines, [3, 8]);
    let edits = rename_at("n.sfr", source, 8, 10, "load", &[]).unwrap();
    assert!(edits.iter().all(|e| e.span.start.line != 1), "{edits:?}");
    assert_eq!(edits.len(), 2);
    // Nothing in a declaration can be renamed.
    assert!(prepare_rename_at("n.sfr", source, 1, 8).is_err());
    assert!(prepare_rename_at("n.sfr", source, 1, 3).is_err());
    let def = definition_at("n.sfr", source, 8, 10).unwrap();
    assert_eq!(def.span.start.line, 3);
}

// ------------------------------------------ with v0.47, v0.50, and v0.51

#[test]
fn a_method_value_that_reads_files_follows_the_declarations() {
    // v0.50: `Doc.load` passed to `map` reads through the narrowed grant.
    let dir = temp_dir("method-value");
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(dir.join("data/in.txt"), "inside").unwrap();
    fs::write(dir.join("secret.txt"), "secret").unwrap();
    let source = format!(
        "\
@allow(read: \"data\")

struct Doc {{
    path: string
}}

impl Doc {{
    load(self: &Doc) -> string {{
        return read_file(clone(self.path)).unwrap_or(\"refused\")
    }}
}}

main {{
    docs := [Doc(path: \"{}\"), Doc(path: \"{}\")]
    echo(map(&docs, Doc.load))
    load := Doc.load
    echo(load(&docs[0]))
}}
",
        lit(&dir.join("data/in.txt")),
        lit(&dir.join("secret.txt"))
    );
    let report = run_at(&dir, &source, &RunOptions::default());
    assert_eq!(ids(&report), ["SFR-E0076"]);
    // Granted the whole directory, the program gets only `data`.
    let report = run_at(&dir, &source, &reading(&[&dir]));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "[\"inside\", \"refused\"]\ninside\n");
    // The call inside the method needs the declaration like any other.
    let undeclared = source
        .replace("@allow(read: \"data\")", "@allow(write)")
        .replace(
            "    load := Doc.load\n",
            "    echo(write_file(\"x\", \"y\"))\n    load := Doc.load\n",
        );
    let report = check_at(&dir, &undeclared);
    assert_eq!(ids(&report), ["SFR-E0075"]);
    assert!(report.diagnostics[0].message.contains("read_file"));
    assert_eq!(report.diagnostics[0].span.start.line, 9);
    // Built-ins are still not values, in a program that declares access too.
    let builtin =
        "@allow(read)\n\nmain {\n    paths := [\"a\"]\n    echo(map(&paths, read_file))\n}\n";
    let report = check_at(&dir, builtin);
    assert_eq!(ids(&report), ["SFR-E0010"]);
    assert!(report.diagnostics[0].message.contains("read_file"));
}

#[test]
fn a_mutable_map_loop_reads_files_under_its_declaration() {
    // v0.51: `read_file` inside `for name, text in &mut texts`.
    let dir = temp_dir("map-loop");
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(dir.join("data/a.txt"), "one").unwrap();
    fs::write(dir.join("data/b.txt"), "two").unwrap();
    let source = format!(
        "\
@allow(read: \"data\")

main {{
    mut texts := {{\"a.txt\": \"\", \"b.txt\": \"\", \"missing.txt\": \"\"}}
    for name, text in &mut texts {{
        text = read_file(\"{}/{{name}}\").unwrap_or(\"?\")
    }}
    echo(texts)
}}
",
        lit(&dir.join("data"))
    );
    let report = run_at(&dir, &source, &RunOptions::default());
    assert_eq!(ids(&report), ["SFR-E0076"]);
    assert_eq!(report.stdout, "");
    let report = run_at(&dir, &source, &reading(&[&dir.join("data")]));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(
        report.stdout,
        "{\"a.txt\": \"one\", \"b.txt\": \"two\", \"missing.txt\": \"?\"}\n"
    );
}

#[test]
fn a_test_file_with_declarations_checks_and_runs_under_sarfar_test() {
    // v0.47: a file of tests without `main` checks, and `run` points at
    // `sarfar test`; its declarations are listed and granted as for `main`.
    let dir = temp_dir("test-file");
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::write(dir.join("data/in.txt"), "inside").unwrap();
    let source = format!(
        "@allow(read: \"data\")\n\ntest \"reads\" {{\n    assert(read_file(\"{}\").is_ok())\n}}\n",
        lit(&dir.join("data/in.txt"))
    );
    let report = check_at(&dir, &source);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.capabilities.len(), 1);
    assert_eq!(report.capabilities[0].dir.as_deref(), Some("data"));
    let report = run_at(&dir, &source, &reading(&[&dir]));
    assert_eq!(ids(&report), ["SFR-E0013"]);
    let fix = report.diagnostics[0].suggested_fix.as_deref().unwrap();
    assert!(fix.contains("sarfar test"), "{fix}");
    let path = main_at(&dir, &source);
    let report = test_source_with(&path, &source, &RunOptions::default(), None);
    assert!(report.tests.is_empty());
    assert_eq!(report.diagnostics[0].id, "SFR-E0076");
    let report = test_source_with(&path, &source, &reading(&[&dir]), None);
    assert!(report.ok, "{:?}", report.diagnostics);
    assert_eq!(report.tests.len(), 1);
}

#[test]
fn declarations_in_a_file_with_lone_cr_line_ends() {
    // v0.47: a lone `\r` ends a line for diagnostics, hover, and the
    // formatter alike.
    let source = "// lone CR\r@allow(read: \"data\")\r\rmain {\r    echo(read_file(\"data/a\"))\r    echo(write_file(\"x\", \"y\"))\r}\r";
    let report = check_source("cr.sfr", source);
    assert_eq!(ids(&report), ["SFR-E0075"]);
    let d = &report.diagnostics[0];
    assert!(d.message.contains("write_file"), "{}", d.message);
    assert_eq!((d.span.start.line, d.span.start.column), (6, 10));
    assert_eq!(d.snippet, "    echo(write_file(\"x\", \"y\"))");
    assert_eq!(report.capabilities[0].span.start.line, 2);
    let (span, markdown) = allow_at("cr.sfr", source, 2, 3).expect("the declaration");
    assert_eq!((span.start.line, span.end.line), (2, 2));
    assert!(markdown.contains("read_file"), "{markdown}");
    let formatted = format_source("cr.sfr", source).unwrap();
    assert!(
        formatted.starts_with("// lone CR\n@allow(read: \"data\")\n\nmain {\n"),
        "{formatted:?}"
    );
}

#[test]
fn everything_a_run_lacks_is_listed_in_the_words_of_its_interface() {
    let dir = temp_dir("lacks");
    fs::create_dir_all(dir.join("data")).unwrap();
    fs::create_dir_all(dir.join("logs")).unwrap();
    let source = "\
@allow(read: \"data\")
@allow(read: \"logs\")
@allow(write)

main {
    echo(read_file(\"a\"))
    echo(write_file(\"b\", \"c\"))
}
";
    let (data, logs) = (shown(&dir.join("data")), shown(&dir.join("logs")));
    let mut options = RunOptions::default();
    let report = run_at(&dir, source, &options);
    assert_eq!(ids(&report), ["SFR-E0076"; 3]);
    let cli = format!(
        "Everything this run lacks: `--allow-read={data} --allow-read={logs} --allow-write[=DIR]`."
    );
    for d in &report.diagnostics {
        let fix = d.suggested_fix.as_deref().unwrap();
        assert!(fix.contains(&cli), "{fix}");
        assert!(!fix.contains("allow_"), "{fix}");
    }
    options.interface = Interface::Mcp;
    let report = run_at(&dir, source, &options);
    // JSON strings to copy: a Windows path's `\` escaped (v0.55).
    let (data, logs) = (serde_json::json!(data), serde_json::json!(logs));
    let mcp = format!(
        "Everything this run lacks: `\"allow_read\": [{data}, {logs}], \"allow_write\": true`."
    );
    for d in &report.diagnostics {
        let fix = d.suggested_fix.as_deref().unwrap();
        assert!(fix.contains(&mcp), "{fix}");
        assert!(!fix.contains("--allow"), "{fix}");
    }
}
