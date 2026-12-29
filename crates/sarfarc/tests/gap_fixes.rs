//! v0.54: known gaps, fixed. Fixes that type-check when they are pasted
//! (`SFR-E0010` for a built-in used as a value, `SFR-E0012` for a loop
//! variable), one error instead of two after `SFR-E0043`, completion inside
//! a call that is not closed yet, `sarfar test <dir>` naming a file that did
//! not start, capability paths relative to `root` for `sarfar mcp`, and no
//! `SFR-E0013` for a library file open in an editor.

use std::fs;
use std::path::{Path, PathBuf};

use sarfarc::builtins::Builtin;
use sarfarc::{
    check_source, check_source_open, check_source_with, completions_at, render_human, run_source,
    run_source_with, test_directory, Access, Completion, Imports, Interface, Report, RunOptions,
    TestOptions,
};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-gaps-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    // macOS keeps temporary directories behind a link.
    // Resolved as SARFAR resolves paths: on Windows without `\\?\` (v0.55).
    sarfarc::paths::canonicalize(&dir).unwrap()
}

fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn main_of(body: &str) -> String {
    let mut src = String::from("main {\n");
    for line in body.lines() {
        src.push_str("    ");
        src.push_str(line);
        src.push('\n');
    }
    src.push_str("}\n");
    src
}

fn ids(report: &Report) -> Vec<&str> {
    report.diagnostics.iter().map(|d| d.id.as_str()).collect()
}

fn assert_runs(src: &str, expected: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        report.ok,
        "expected success for\n{src}\ngot\n{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected, "{src}");
}

/// The fix of the one diagnostic with `id` in `src`.
fn fix_of(src: &str, id: &str) -> String {
    let report = check_source("test.sfr", src);
    let found: Vec<_> = report.diagnostics.iter().filter(|d| d.id == id).collect();
    assert_eq!(
        found.len(),
        1,
        "expected one {id} for\n{src}\ngot\n{}",
        render_human(&report.diagnostics)
    );
    found[0].suggested_fix.clone().unwrap()
}

/// The first piece of code in backticks in `fix`.
fn first_code(fix: &str) -> String {
    let start = fix.find('`').expect("code in the fix") + 1;
    let end = start + fix[start..].find('`').expect("closing backtick");
    fix[start..end].to_string()
}

// ------------------------------------------------- SFR-E0010: a built-in as a value

/// The closure that `SFR-E0010`'s fix suggests for the built-in in `src`,
/// written where the built-in was.
fn apply_builtin_fix(src: &str, name: &str) -> String {
    let fix = fix_of(src, "SFR-E0010");
    assert!(fix.starts_with("Wrap it in a closure"), "{fix}");
    let closure = first_code(&fix);
    assert!(closure.starts_with("fn("), "{closure}");
    assert!(closure.contains(&format!("{name}(")), "{closure}");
    let at = src.find(&format!(", {name})")).map_or_else(
        || src.find(&format!(":= {name}\n")).unwrap() + 3,
        |at| at + 2,
    );
    format!("{}{closure}{}", &src[..at], &src[at + name.len()..])
}

#[test]
fn the_closure_for_every_built_in_type_checks_when_pasted() {
    let names: Vec<&str> = Builtin::all()
        // The SQL and the database of these are literals of the call, so no
        // closure stands for all of them (databases.rs).
        // Nor for a question to a person, whose text is one too (approvals.rs).
        .filter(|builtin| !builtin.is_sql() && !builtin.is_approval())
        .map(Builtin::name)
        .filter(|name| !name.contains('.'))
        .collect();
    assert!(names.len() > 50, "{names:?}");
    for name in names {
        let src = main_of(&format!("f := {name}"));
        let mut fixed = apply_builtin_fix(&src, name);
        // v0.76: a file that calls `reveal` declares it, as the fix says.
        if name == "reveal" {
            fixed = format!("@allow(reveal)\n\n{fixed}");
        }
        let report = check_source("test.sfr", &fixed);
        assert!(
            report.ok,
            "the fix for `{name}` does not check:\n{fixed}\n{}",
            render_human(&report.diagnostics)
        );
    }
}

#[test]
fn the_closure_has_the_built_ins_own_types() {
    let fix = fix_of(&main_of("f := read_file"), "SFR-E0010");
    assert!(
        fix.contains("`fn(path: string) -> Result[string, string] { read_file(path) }`"),
        "{fix}"
    );
    let fix = fix_of(&main_of("f := sort"), "SFR-E0010");
    assert!(
        fix.contains("`fn(xs: &mut [int]) -> int { sort(&mut xs) }`"),
        "{fix}"
    );
    let fix = fix_of(&main_of("f := args"), "SFR-E0010");
    assert!(fix.contains("`fn() -> [string] { args() }`"), "{fix}");
    let fix = fix_of(&main_of("f := write_file"), "SFR-E0010");
    assert!(
        fix.contains("-> Result[int, string] { write_file(path, text) }"),
        "{fix}"
    );
}

#[test]
fn the_expected_function_type_picks_the_closure() {
    // `map` knows its element type, so `len` of a string or of an array.
    let src = main_of("words := [\"a\", \"bb\"]\nlens := map(&words, len)\necho(lens)");
    assert_runs(&apply_builtin_fix(&src, "len"), "[1, 2]\n");
    let src = main_of("rows := [[1], [2, 3]]\nlens := map(&rows, len)\necho(lens)");
    let fixed = apply_builtin_fix(&src, "len");
    assert!(
        fixed.contains("fn(xs: [int]) -> int { len(xs) }"),
        "{fixed}"
    );
    assert_runs(&fixed, "[1, 2]\n");
    let src = main_of("xs := [1.5, 2.25]\nshown := map(&xs, to_string)\necho(shown)");
    let fixed = apply_builtin_fix(&src, "to_string");
    assert!(fixed.contains("fn(x: float) -> string"), "{fixed}");
    assert_runs(&fixed, "[\"1.5\", \"2.25\"]\n");
    // An annotation: `abs` on a float, `sort` through a borrow.
    let src = main_of("f: fn(float) -> float := abs\necho(f(-1.5))");
    let fixed = apply_builtin_fix(&src, "abs");
    assert!(
        fixed.contains("fn(x: float) -> float { abs(x) }"),
        "{fixed}"
    );
    assert_runs(&fixed, "1.5\n");
    let src = main_of(
        "f: fn(&mut [string]) -> int := sort\nmut names := [\"b\", \"a\"]\necho(f(&mut names))\necho(names)",
    );
    let fixed = apply_builtin_fix(&src, "sort");
    assert!(fixed.contains("fn(xs: &mut [string]) -> int"), "{fixed}");
    assert_runs(&fixed, "2\n[\"a\", \"b\"]\n");
    let src = main_of("f: fn(&string) -> int := len\ns := \"abc\"\necho(f(&s))");
    assert_runs(&apply_builtin_fix(&src, "len"), "3\n");
    // A type that does not fit the built-in keeps its own signature.
    let fix = fix_of(&main_of("f: fn(bool) -> int := len"), "SFR-E0010");
    assert!(fix.contains("`fn(s: string) -> int { len(s) }`"), "{fix}");
}

// ------------------------------------------------- SFR-E0012: a loop variable

#[test]
fn assigning_a_loop_variable_never_suggests_declaring_it_mut() {
    for body in [
        "xs := [1, 2]\nfor x in xs {\n    x = 3\n}",
        "for i in 0..3 {\n    i = 2\n}",
        "mut m := {1: 1}\nfor k, v in &mut m {\n    k = 2\n}",
        "ys := [1]\nfor i, y in ys {\n    i = 3\n}",
        "ps := [(1, 2)]\nfor (a, b) in ps {\n    a = 3\n}",
        "s: Set[int] := {1, 2}\nfor v in s {\n    v = 1\n}",
    ] {
        let src = main_of(body);
        let fix = fix_of(&src, "SFR-E0012");
        assert!(!fix.contains("Declare it with `mut`"), "{src}\n{fix}");
        assert!(fix.contains("loop variable"), "{src}\n{fix}");
    }
}

#[test]
fn an_element_is_changed_in_place_with_a_mut_loop() {
    let fix = fix_of(
        &main_of("mut xs := [1, 2]\nfor x in xs {\n    x = x + 1\n}"),
        "SFR-E0012",
    );
    assert!(fix.contains("`for x in &mut xs`"), "{fix}");
    assert!(fix.contains("`mut x2 := x`"), "{fix}");
    // What the fix says works.
    assert_runs(
        &main_of("mut xs := [1, 2]\nfor x in &mut xs {\n    x = x + 1\n}\necho(xs)"),
        "[2, 3]\n",
    );
    assert_runs(
        &main_of("xs := [1, 2]\nfor x in xs {\n    mut x2 := x\n    x2 = x2 + 1\n    echo(x2)\n}"),
        "2\n3\n",
    );
    // `xs` itself must be `mut` to lend it so.
    let fix = fix_of(
        &main_of("xs := [1, 2]\nfor x in xs {\n    x = x + 1\n}"),
        "SFR-E0012",
    );
    assert!(fix.contains("declare `xs` with `mut`"), "{fix}");
    // With a position, and for a map's values.
    let fix = fix_of(
        &main_of("mut ys := [1]\nfor i, y in ys {\n    y = 3\n}"),
        "SFR-E0012",
    );
    assert!(fix.contains("`for i, y in &mut ys`"), "{fix}");
    let fix = fix_of(
        &main_of("mut m := {\"a\": 1}\nfor k, v in m {\n    v = 2\n}"),
        "SFR-E0012",
    );
    assert!(fix.contains("`for k, v in &mut m`"), "{fix}");
    // A field of a by-value element.
    let src = "struct P {\n    x: int\n}\n\nmain {\n    mut ps := [P(x: 1)]\n    for p in ps {\n        p.x = 2\n    }\n}\n";
    let fix = fix_of(src, "SFR-E0012");
    assert!(fix.contains("`for p in &mut ps`"), "{fix}");
}

#[test]
fn a_counter_a_position_or_a_key_is_copied_into_a_mut_local() {
    for (body, name) in [
        ("for i in 0..3 {\n    i = 2\n}", "i"),
        ("mut ys := [1]\nfor i, y in &mut ys {\n    i = 3\n}", "i"),
        ("mut m := {1: 1}\nfor k, v in &mut m {\n    k = 2\n}", "k"),
        ("for x in [1, 2] {\n    x = 3\n}", "x"),
    ] {
        let fix = fix_of(&main_of(body), "SFR-E0012");
        assert!(fix.contains(&format!("`mut {name}2 := {name}`")), "{fix}");
        assert!(!fix.contains("&mut"), "{body}\n{fix}");
    }
    // The copy takes a name that is free.
    let fix = fix_of(
        &main_of("i2 := 0\nfor i in 0..3 {\n    i = i2\n}"),
        "SFR-E0012",
    );
    assert!(fix.contains("`mut i3 := i`"), "{fix}");
}

#[test]
fn a_part_of_an_element_is_written_through_the_whole_element() {
    let fix = fix_of(
        &main_of("mut ps := [(1, (2, 3))]\nfor (a, (b, c)) in ps {\n    c = 4\n}"),
        "SFR-E0012",
    );
    assert!(fix.contains("`for p in &mut ps`"), "{fix}");
    assert!(fix.contains("`p.1.1 = ...`"), "{fix}");
    assert_runs(
        &main_of("mut ps := [(1, (2, 3))]\nfor p in &mut ps {\n    p.1.1 = 4\n}\necho(ps)"),
        "[(1, (2, 4))]\n",
    );
    let fix = fix_of(
        &main_of("mut m := {1: (2, 3)}\nfor k, (a, b) in m {\n    a = 4\n}"),
        "SFR-E0012",
    );
    assert!(fix.contains("`for k, value in &mut m`"), "{fix}");
    assert!(fix.contains("`value.0 = ...`"), "{fix}");
}

#[test]
fn a_shared_loop_borrow_suggests_a_mut_loop() {
    let fix = fix_of(
        &main_of("mut xs := [1]\nfor x in &xs {\n    x = 2\n}"),
        "SFR-E0033",
    );
    assert!(fix.contains("`for x in &mut xs`"), "{fix}");
    assert!(!fix.contains("parameter"), "{fix}");
}

// ------------------------------------------------- SFR-E0043, then nothing else

#[test]
fn a_mut_loop_taken_apart_reports_only_that() {
    for body in [
        "mut ps := [(1, 2)]\nfor (a, b) in &mut ps {\n    a = 5\n}",
        "mut ps := [(1, (2, 3))]\nfor (a, (b, c)) in &mut ps {\n    c = 5\n    a = b\n}",
        "mut m := {1: (2, 3)}\nfor k, (a, b) in &mut m {\n    b = 5\n}",
    ] {
        let report = check_source("test.sfr", &main_of(body));
        assert_eq!(
            ids(&report),
            ["SFR-E0043"],
            "{body}\n{}",
            render_human(&report.diagnostics)
        );
    }
}

// ------------------------------------------------- completion in an unclosed call

const POINTS: &str = "struct Point {
    x: int,
    y: int
}

impl Point {
    origin() -> Point {
        return Point(x: 0, y: 0)
    }

    norm(self: &Point) -> int {
        return self.x + self.y
    }
}

main {
    points := [Point(x: 1, y: 2)]
    p := Point(x: 3, y: 4)
    LINE
    echo(p)
}
";

/// Completion at the end of `line`, put in place of `LINE`.
fn complete_line(line: &str) -> Vec<Completion> {
    let src = POINTS.replace("LINE", line);
    let row = src.lines().position(|l| l.ends_with(line)).unwrap() as u32 + 1;
    let column = 4 + line.chars().count() as u32 + 1;
    completions_at("main.sfr", &src, row, column)
}

fn labels(items: &[Completion]) -> Vec<&str> {
    let mut labels: Vec<&str> = items.iter().map(|c| c.label.as_str()).collect();
    labels.sort_unstable();
    labels
}

#[test]
fn completion_works_inside_a_call_that_is_not_closed() {
    // A type: its associated functions and methods.
    for line in [
        "norms := map(&points, Point.",
        "echo(map(&points, Point.",
        "echo(len(map(&points, Point.",
    ] {
        let got = complete_line(line);
        assert!(labels(&got).contains(&"norm"), "{line}: {:?}", labels(&got));
        assert!(
            labels(&got).contains(&"origin"),
            "{line}: {:?}",
            labels(&got)
        );
    }
    // A value: its fields and methods.
    for line in ["echo(p.", "echo(to_string(p.", "total := max(p.x, p."] {
        let got = complete_line(line);
        assert_eq!(labels(&got), ["norm", "x", "y"], "{line}");
    }
    // A prefix after the dot, and a name with no dot.
    assert_eq!(labels(&complete_line("echo(p.n")), ["norm"]);
    let got = complete_line("echo(max(1, poi");
    assert_eq!(labels(&got), ["points"]);
    // An unclosed index and array.
    assert_eq!(labels(&complete_line("echo([p.")), ["norm", "x", "y"]);
    assert_eq!(
        labels(&complete_line("echo(points[0].")),
        ["norm", "x", "y"]
    );
}

#[test]
fn completion_in_an_unclosed_call_with_crlf_and_lone_cr_line_ends() {
    // v0.54's repair closes the cursor's line in a copy. An editor on
    // Windows sends `\r\n` (v0.55 checks files out with `\n`, but a buffer
    // is the editor's), and a lone `\r` ends a line too (v0.47): the repair
    // must cut the line before its break and keep the break.
    for ending in ["\r\n", "\r"] {
        for (line, expected) in [
            ("echo(map(&points, Point.", vec!["norm", "origin"]),
            ("echo(to_string(p.", vec!["norm", "x", "y"]),
            ("echo(p.n", vec!["norm"]),
        ] {
            let lf = POINTS.replace("LINE", line);
            let row = lf.lines().position(|l| l.ends_with(line)).unwrap() as u32 + 1;
            let column = 4 + line.chars().count() as u32 + 1;
            let src = lf.replace('\n', ending);
            let got = completions_at("main.sfr", &src, row, column);
            let names = labels(&got);
            for name in &expected {
                assert!(names.contains(name), "{ending:?} {line}: {names:?}");
            }
        }
    }
}

// ------------------------------------------------- `sarfar test <dir>`: did not start

#[test]
fn a_file_refused_its_capabilities_does_not_start() {
    let dir = temp_dir("start");
    fs::create_dir_all(dir.join("data")).unwrap();
    write(
        &dir,
        "a.sfr",
        "@allow(read: \"data/\")\n\ntest \"reads\" {\n    assert(read_file(\"data/none\").is_err())\n}\n",
    );
    write(&dir, "b.sfr", "test \"b\" {\n    x: int := \"no\"\n}\n");
    write(&dir, "c.sfr", "test \"c\" {\n    assert(true)\n}\n");
    let suite = test_directory(&dir, &TestOptions::default());
    let json = serde_json::to_value(&suite).unwrap();
    let status = |i: usize| json["files"][i]["report"]["status"].clone();
    assert_eq!(status(0), "does_not_start", "{json}");
    assert_eq!(status(1), "does_not_check", "{json}");
    assert_eq!(status(2), "ran", "{json}");
    assert_eq!(json["files_failed"], 2);
    assert_eq!(json["files_not_started"], 1);
    assert_eq!(suite.files[0].report.diagnostics[0].id, "SFR-E0076");
    // Granted, it runs.
    let options = TestOptions {
        run: RunOptions {
            read: Access::Everywhere,
            ..RunOptions::default()
        },
        ..TestOptions::default()
    };
    let json = serde_json::to_value(test_directory(&dir, &options)).unwrap();
    assert_eq!(json["files"][0]["report"]["status"], "ran", "{json}");
    assert_eq!(json["files_not_started"], 0);
    let _ = fs::remove_dir_all(dir);
}

// ------------------------------------------------- `root`-relative paths for MCP

fn mcp_options(root: &Path) -> RunOptions {
    RunOptions {
        imports: Imports::Under(root.to_path_buf()),
        interface: Interface::Mcp,
        ..RunOptions::default()
    }
}

#[test]
fn under_a_root_capability_paths_are_relative_to_it() {
    let root = temp_dir("root");
    fs::create_dir_all(root.join("data/in")).unwrap();
    let shown = root.display().to_string();
    let src = "@allow(read: \"./data//in/\")\n@allow(write: \".\")\n\nmain {\n    echo(read_file(\"in.txt\"))\n    echo(write_file(\"out.txt\", \"\"))\n}\n";
    let report = check_source_with("<source>", src, &mcp_options(&root));
    let paths: Vec<Option<&str>> = report
        .capabilities
        .iter()
        .map(|c| c.path.as_deref())
        .collect();
    // Written with the platform's separator (v0.55): `data\in` on Windows.
    let data_in = Path::new("data").join("in").display().to_string();
    assert_eq!(paths, [Some(data_in.as_str()), Some(".")]);
    // Refused: the fix names the directory under `root`, and pasting it works.
    let report = run_source_with("<source>", src, &mcp_options(&root));
    assert_eq!(ids(&report), ["SFR-E0076", "SFR-E0076"]);
    for d in &report.diagnostics {
        let text = format!("{} {}", d.message, d.suggested_fix.as_deref().unwrap());
        assert!(!text.contains(&shown), "{text}");
    }
    let fix = report.diagnostics[0].suggested_fix.as_deref().unwrap();
    // A JSON string to paste, its `\` escaped on Windows (v0.55).
    let argument = format!("\"allow_read\": [{}]", serde_json::json!(data_in));
    assert!(fix.contains(&argument), "{fix}");
    // A directory that is not there is named under `root` too.
    let missing = "@allow(read: \"nope/\")\n\nmain {\n    echo(read_file(\"in.txt\"))\n}\n";
    let report = run_source_with("<source>", missing, &mcp_options(&root));
    let message = &report.diagnostics[0].message;
    assert!(message.contains("`nope`"), "{message}");
    assert!(!message.contains(&shown), "{message}");
    // The CLI keeps the paths it showed.
    let file = root.join("main.sfr");
    let report = check_source(&file.display().to_string(), src);
    assert_eq!(
        report.capabilities[0].path.as_deref(),
        Some(root.join("data").join("in").display().to_string().as_str())
    );
    let _ = fs::remove_dir_all(root);
}

// ------------------------------------------------- SFR-E0013 in an editor

#[test]
fn an_editor_treats_a_file_with_items_and_no_main_as_a_library() {
    let lib =
        "struct Point {\n    x: int\n}\n\nadd(a: int, b: int) -> int {\n    return a + b\n}\n";
    let (report, _) = check_source_open("lib.sfr", lib, &[]);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    // Each kind of item makes a library.
    for item in [
        "const LIMIT := 3\n",
        "enum Color {\n    Red\n}\n",
        "trait Named {\n    name(self: &Self) -> string\n}\n",
        "struct P {\n    x: int\n}\n\nimpl P {\n    get(self: &P) -> int {\n        return self.x\n    }\n}\n",
    ] {
        let (report, _) = check_source_open("lib.sfr", item, &[]);
        assert!(report.ok, "{item}\n{}", render_human(&report.diagnostics));
    }
    // A library is still checked.
    let broken = "add(a: int) -> int {\n    return \"no\"\n}\n";
    let (report, _) = check_source_open("lib.sfr", broken, &[]);
    assert_eq!(ids(&report), ["SFR-E0008"]);
    // Nothing declared: still no `main`.
    for nothing in ["", "// notes\n"] {
        let (report, _) = check_source_open("empty.sfr", nothing, &[]);
        assert_eq!(ids(&report), ["SFR-E0013"], "{nothing:?}");
    }
    // `sarfar check` and `sarfar run` keep SFR-E0013.
    assert_eq!(ids(&check_source("lib.sfr", lib)), ["SFR-E0013"]);
    assert_eq!(ids(&run_source("lib.sfr", lib)), ["SFR-E0013"]);
}
