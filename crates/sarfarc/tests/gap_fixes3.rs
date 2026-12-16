//! v0.64: known gaps, fixed. A type an import list brings in is named in
//! messages and hover as the importing file names it; a listed name that
//! clashes with a built-in or the prelude is `SFR-E0085` alone; a file that
//! parses but does not check still has symbols; `SFR-E0044` labels a
//! missing tuple case `missing case`; and `sarfar check` takes a file with
//! `pub` items and no `main` as a library.

use std::fs;
use std::path::{Path, PathBuf};

use sarfarc::{
    check_source, document_symbols, file_symbols, file_symbols_open, import_hover_at, render_human,
    run_source, type_at, workspace_symbols, Report,
};

fn project(label: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-gaps64-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    for (name, text) in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    // macOS keeps temporary directories behind a link.
    sarfarc::paths::canonicalize(&dir).unwrap()
}

fn ids(report: &Report) -> Vec<&str> {
    report.diagnostics.iter().map(|d| d.id.as_str()).collect()
}

fn path_of(dir: &Path, name: &str) -> String {
    dir.join(name).to_str().unwrap().to_string()
}

/// The 1-based line and column of the `nth` `needle` in `src`, moved
/// `offset` characters on.
fn pos_of(src: &str, needle: &str, nth: usize, offset: u32) -> (u32, u32) {
    let index = src.match_indices(needle).nth(nth).expect(needle).0;
    let before = &src[..index];
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap().chars().count() as u32 + 1;
    (line, column + offset)
}

// ------------------------------------------- names an import list brings in

const INNER: &str = "\
pub trait Named {
    name(self: &Self) -> string
}

pub struct Point {
    x: int
}

pub struct Other {
    y: int
}

pub tally(n: int) -> int {
    return n
}
";

#[test]
fn a_type_from_an_import_list_is_named_as_the_importing_file_names_it() {
    let main = "\
import \"inner.sfr\" (Named, Point as P)

main {
    xs: [dyn Named] := [1..3]
    p: P := 5
    q := P(x: 1)
    echo(q.x)
}
";
    let dir = project("names", &[("inner.sfr", INNER), ("main.sfr", main)]);
    let file = path_of(&dir, "main.sfr");
    let report = check_source(&file, main);
    assert_eq!(ids(&report), ["SFR-E0008", "SFR-E0008"]);
    let human = render_human(&report.diagnostics);
    assert!(!human.contains("inner."), "{human}");
    let first = &report.diagnostics[0];
    assert_eq!(
        first.message,
        "type mismatch: expected `dyn Named`, found `range`"
    );
    assert_eq!(first.expected_type.as_deref(), Some("dyn Named"));
    let second = &report.diagnostics[1];
    assert_eq!(second.message, "type mismatch: expected `P`, found `int`");
    assert_eq!(second.expected_type.as_deref(), Some("P"));
    // Hover names the type the same way.
    let (line, column) = pos_of(main, "q.x", 0, 0);
    let (_, ty) = type_at(&file, main, line, column).expect("a type");
    assert_eq!(ty, "P");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn only_the_importing_files_own_names_change() {
    // A type the file reaches through an alias keeps the alias; one it
    // lists, with an alias too, is named by the list; a file that imports
    // the same type under another name sees its own name.
    let lib = "\
import \"inner.sfr\" (Point as Spot)

pub make() -> Spot {
    s: Spot := true
    return Spot(x: 1)
}
";
    let main = "\
import \"inner.sfr\" as inner (Point)
import \"lib.sfr\" (make)

main {
    p: Point := make()
    o: inner.Other := 1
    bad: Point := \"x\"
    echo(p.x)
    echo(o.y)
    echo(bad.x)
}
";
    let dir = project(
        "own",
        &[("inner.sfr", INNER), ("lib.sfr", lib), ("main.sfr", main)],
    );
    let report = check_source(&path_of(&dir, "main.sfr"), main);
    let messages: Vec<(&str, &str)> = report
        .diagnostics
        .iter()
        .map(|d| (d.file.as_str(), d.message.as_str()))
        .collect();
    let lib_path = path_of(&dir, "lib.sfr");
    let main_path = path_of(&dir, "main.sfr");
    assert_eq!(
        messages,
        [
            (
                lib_path.as_str(),
                "type mismatch: expected `Spot`, found `bool`"
            ),
            (
                main_path.as_str(),
                "type mismatch: expected `inner.Other`, found `int`"
            ),
            (
                main_path.as_str(),
                "type mismatch: expected `Point`, found `string`"
            ),
        ],
        "{}",
        render_human(&report.diagnostics)
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn hovering_a_listed_name_writes_the_head_with_the_files_names() {
    let shapes = "\
pub struct Circle {
    r: float
}

pub area(c: &Circle) -> float {
    return 3.0 * c.r * c.r
}
";
    let main = "\
import \"shapes.sfr\" (area, Circle as Disc)

main {
    d := Disc(r: 1.0)
    echo(area(&d))
}
";
    let dir = project("head", &[("shapes.sfr", shapes), ("main.sfr", main)]);
    let file = path_of(&dir, "main.sfr");
    let (line, column) = pos_of(main, "(area", 0, 1);
    let (_, head) = import_hover_at(&file, main, line, column, &[]).expect("a head");
    assert_eq!(head, "pub area(c: &Disc) -> float");
    let _ = fs::remove_dir_all(dir);
}

// --------------------------------- SFR-E0085 with a built-in or the prelude

#[test]
fn a_listed_name_that_is_a_built_in_or_of_the_prelude_is_sfr_e0085_alone() {
    let dir = project("clash", &[("inner.sfr", INNER)]);
    let file = path_of(&dir, "main.sfr");
    for (source, message) in [
        // `len` is a built-in function, `hex` and `count` of the prelude.
        // No file can declare a function of such a name (SFR-E0007 since
        // v0.74), so a list reaches one only by renaming.
        (
            "import \"inner.sfr\" (tally as len)\n\nmain {\n    echo(len(3))\n    n := len(3) + 1\n    echo(n)\n}\n",
            "`len` is already the name of a built-in function",
        ),
        (
            "import \"inner.sfr\" (tally as count)\n\nmain {\n    echo(count(3))\n}\n",
            "`count` is already the name of a function of the prelude",
        ),
        (
            "import \"inner.sfr\" (tally as hex)\n\nmain {\n    echo(hex(3))\n    f := hex\n    echo(f(1))\n}\n",
            "`hex` is already the name of a function of the prelude",
        ),
    ] {
        let report = check_source(&file, source);
        assert_eq!(
            ids(&report),
            ["SFR-E0085"],
            "{source}\n{}",
            render_human(&report.diagnostics)
        );
        assert_eq!(report.diagnostics[0].message, message);
        assert_eq!(ids(&run_source(&file, source)), ["SFR-E0085"]);
    }
    // A local of that name is still a local, and other mistakes are still
    // reported.
    let source = "import \"inner.sfr\" (tally as len)\n\nmain {\n    len := 2\n    echo(len + 1)\n    x: int := \"no\"\n    echo(x)\n}\n";
    let report = check_source(&file, source);
    assert_eq!(
        ids(&report),
        ["SFR-E0085", "SFR-E0008"],
        "{}",
        render_human(&report.diagnostics)
    );
    // A clash with the file's own item is unchanged: the name is the item's.
    let source = "import \"inner.sfr\" (tally)\n\ntally() -> int {\n    return 1\n}\n\nmain {\n    echo(tally(1))\n}\n";
    let report = check_source(&file, source);
    assert_eq!(ids(&report), ["SFR-E0085", "SFR-E0009"]);
    let _ = fs::remove_dir_all(dir);
}

// ------------------------------------- symbols of a file that does not check

const OPEN_RANGE: &str = "\
struct Point {
    x: int
}

pub add(a: int) -> int {
    return a
}

main {
    r := 1..
    echo(r)
}
";

#[test]
fn a_file_that_parses_but_does_not_check_still_has_symbols() {
    let dir = project("symbols", &[("range.sfr", OPEN_RANGE)]);
    let file = path_of(&dir, "range.sfr");
    assert_eq!(ids(&check_source(&file, OPEN_RANGE)), ["SFR-E0082"]);
    let names = |symbols: Vec<sarfarc::FileSymbol>| -> Vec<String> {
        symbols.into_iter().map(|s| s.name).collect()
    };
    let expected = ["Point", "add", "main"];
    assert_eq!(
        names(file_symbols(&file, OPEN_RANGE).expect("symbols")),
        expected
    );
    assert_eq!(
        names(file_symbols_open(&file, OPEN_RANGE, &[]).expect("symbols")),
        expected
    );
    let outline: Vec<String> = document_symbols(&file, OPEN_RANGE)
        .expect("an outline")
        .into_iter()
        .map(|s| s.name)
        .collect();
    assert_eq!(outline, expected);
    let found = workspace_symbols("add", std::slice::from_ref(&dir), &[]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].name, "add");
    // A file that does not parse still has none.
    let broken = "main {\n    echo(\n";
    assert!(file_symbols(&file, broken).is_none());
    assert!(document_symbols(&file, broken).is_none());
    let _ = fs::remove_dir_all(dir);
}

// ------------------------------------------------- SFR-E0044 on a tuple

#[test]
fn a_missing_tuple_case_is_labelled_missing_case() {
    let source = "main {\n    t := (true, false)\n    match t {\n        (true, _) {\n            echo(1)\n        }\n    }\n}\n";
    let report = check_source("tuple.sfr", source);
    assert_eq!(ids(&report), ["SFR-E0044"]);
    let diag = &report.diagnostics[0];
    assert_eq!(diag.missing_case.as_deref(), Some("(false, _)"));
    // Kept for JSON consumers of v0.37 to v0.63.
    assert_eq!(diag.actual_type.as_deref(), Some("(false, _)"));
    let human = render_human(&report.diagnostics);
    assert!(human.contains("  = missing case: (false, _)\n"), "{human}");
    assert!(!human.contains("actual type"), "{human}");
    let json: serde_json::Value = serde_json::to_value(diag).unwrap();
    assert_eq!(json["missing_case"], "(false, _)");
    assert_eq!(json["actual_type"], "(false, _)");
    // An enum keeps its missing variants under `actual type`, and other
    // diagnostics have no `missing_case` in their JSON.
    let source = "enum Mood {\n    Happy,\n    Sad\n}\n\nmain {\n    m := Mood.Happy\n    match m {\n        Happy {\n            echo(1)\n        }\n    }\n}\n";
    let report = check_source("enum.sfr", source);
    assert_eq!(ids(&report), ["SFR-E0044"]);
    assert!(report.diagnostics[0].missing_case.is_none());
    let human = render_human(&report.diagnostics);
    assert!(human.contains("  = actual type: Sad\n"), "{human}");
    let json: serde_json::Value = serde_json::to_value(&report.diagnostics[0]).unwrap();
    assert!(json.get("missing_case").is_none(), "{json}");
}

// ------------------------------------------------- a library under `check`

#[test]
fn check_takes_a_file_with_pub_items_and_no_main_as_a_library() {
    let lib = "pub add(a: int, b: int) -> int {\n    return a + b\n}\n";
    let report = check_source("lib.sfr", lib);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    // Each kind of `pub` item makes a library, and so does a re-export.
    for item in [
        "pub const LIMIT := 3\n",
        "pub struct P {\n    x: int\n}\n",
        "pub enum Color {\n    Red\n}\n",
        "pub trait Named {\n    name(self: &Self) -> string\n}\n",
    ] {
        let report = check_source("lib.sfr", item);
        assert!(report.ok, "{item}\n{}", render_human(&report.diagnostics));
    }
    let dir = project("library", &[("inner.sfr", INNER)]);
    let file = path_of(&dir, "lib.sfr");
    let reexport = "pub import \"inner.sfr\" (Point)\n";
    let report = check_source(&file, reexport);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let _ = fs::remove_dir_all(dir);
    // A library is still checked.
    let broken = "pub add(a: int) -> int {\n    return \"no\"\n}\n";
    assert_eq!(ids(&check_source("lib.sfr", broken)), ["SFR-E0008"]);
    // Running it still needs `main`.
    assert_eq!(ids(&run_source("lib.sfr", lib)), ["SFR-E0013"]);
    // No `pub` item: still a program without `main`.
    for program in [
        "",
        "// notes\n",
        "add(a: int) -> int {\n    return a\n}\n",
        "struct P {\n    x: int\n}\n",
    ] {
        assert_eq!(
            ids(&check_source("prog.sfr", program)),
            ["SFR-E0013"],
            "{program:?}"
        );
    }
}
