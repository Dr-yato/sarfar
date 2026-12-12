//! v0.60: editor navigation through import lists and re-exports: go to
//! definition, hover, completion, references, rename, and symbols.

use std::fs;
use std::path::{Path, PathBuf};

use sarfarc::{
    completions_at, definition_at, file_symbols_open, import_hover_at, references_at, rename_at,
    type_at, Completion, CompletionKind, Location, SymbolKind, TextEdit,
};

fn project(label: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-singlenav-{label}-{}-{}",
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
    sarfarc::paths::canonicalize(&dir).unwrap()
}

/// Line and column (1-based, in Unicode scalars) of the `nth` occurrence of
/// `needle`, moved `offset` scalars into it.
fn pos_of(src: &str, needle: &str, nth: usize, offset: u32) -> (u32, u32) {
    let index = src
        .match_indices(needle)
        .nth(nth)
        .unwrap_or_else(|| panic!("`{needle}` #{nth} not found"))
        .0;
    let before = &src[..index];
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() as u32 + 1;
    (line, column + offset)
}

const SHAPES: &str = "\
pub struct Circle {
    r: float
}

pub enum Shape {
    Round(r: float),
    Square(side: float)
}

pub area(s: &Shape) -> float {
    return match s {
        Round(r) { 3.0 * r * r }
        Square(side) { side * side }
    }
}

pub twice(s: &Shape) -> float {
    return 2.0 * area(&s)
}

helper() -> int {
    return 1
}
";

const MAIN: &str = "\
import \"geo/shapes.sfr\" (area as shape_area, Circle, Shape)

main {
    c: Circle := Circle(r: 2.0)
    s := Shape.Square(side: 3.0)
    echo(shape_area(&s))
    echo(c.r)
}
";

const INNER: &str = "pub area(n: int) -> int {\n    return n * n\n}\n";
const LIB: &str = "pub import \"inner.sfr\" (area)\n";
const USER: &str = "\
import \"lib.sfr\" as lib
import \"inner.sfr\" (area)

main {
    echo(lib.area(2))
    echo(area(3))
}
";

struct Setup {
    dir: PathBuf,
    main: String,
    shapes: String,
}

fn setup(label: &str) -> Setup {
    let dir = project(label, &[("geo/shapes.sfr", SHAPES), ("main.sfr", MAIN)]);
    let name = |p: &str| dir.join(p).to_str().unwrap().to_string();
    Setup {
        main: name("main.sfr"),
        shapes: name("geo/shapes.sfr"),
        dir,
    }
}

fn file_name(path: &str) -> &str {
    Path::new(path).file_name().unwrap().to_str().unwrap()
}

fn def(path: &str, src: &str, needle: &str, nth: usize, offset: u32) -> Option<(String, u32, u32)> {
    let (line, column) = pos_of(src, needle, nth, offset);
    definition_at(path, src, line, column).map(|loc: Location| {
        (
            file_name(&loc.file).to_string(),
            loc.span.start.line,
            loc.span.start.column,
        )
    })
}

fn at(file: &str, src: &str, needle: &str, nth: usize, offset: u32) -> Option<(String, u32, u32)> {
    let (line, column) = pos_of(src, needle, nth, offset);
    Some((file.to_string(), line, column))
}

#[test]
fn definition_and_hover_go_through_the_list() {
    let s = setup("def");
    let area = at("shapes.sfr", SHAPES, "area(s: &Shape)", 0, 0);
    // The name in the list, the name after `as`, and a use.
    assert_eq!(def(&s.main, MAIN, "(area as", 0, 1), area);
    assert_eq!(def(&s.main, MAIN, "shape_area,", 0, 0), area);
    assert_eq!(def(&s.main, MAIN, "shape_area(&s)", 0, 0), area);
    let circle = at("shapes.sfr", SHAPES, "Circle {", 0, 0);
    assert_eq!(def(&s.main, MAIN, "Circle, Shape", 0, 0), circle);
    assert_eq!(def(&s.main, MAIN, "c: Circle", 0, 3), circle);
    assert_eq!(def(&s.main, MAIN, "= Circle(", 0, 2), circle);
    assert_eq!(
        def(&s.main, MAIN, "Shape.Square(side: 3.0)", 0, 6),
        at("shapes.sfr", SHAPES, "Square(side: float)", 0, 0)
    );
    assert_eq!(
        def(&s.main, MAIN, "c.r)", 0, 2),
        at("shapes.sfr", SHAPES, "r: float\n}", 0, 0)
    );
    // Hover: a call has its type, as through an alias; a name in the
    // list, its item's head.
    let (line, column) = pos_of(MAIN, "shape_area(&s)", 0, 0);
    let (_, ty) = type_at(&s.main, MAIN, line, column).expect("a type");
    assert_eq!(ty, "float");
    let (line, column) = pos_of(MAIN, "c.r)", 0, 0);
    let (_, ty) = type_at(&s.main, MAIN, line, column).expect("a type");
    // As the file names it (v0.64).
    assert_eq!(ty, "Circle");
    let (line, column) = pos_of(MAIN, "(area as", 0, 2);
    let (span, head) = import_hover_at(&s.main, MAIN, line, column, &[]).expect("a head");
    assert_eq!(head, "pub area(s: &Shape) -> float");
    assert_eq!((span.start.line, span.start.column), (1, 26));
    let (line, column) = pos_of(MAIN, "Circle, Shape", 0, 0);
    let (_, head) = import_hover_at(&s.main, MAIN, line, column, &[]).expect("a head");
    assert_eq!(head, "pub struct Circle");
    let (line, column) = pos_of(MAIN, "main {", 0, 0);
    assert!(import_hover_at(&s.main, MAIN, line, column, &[]).is_none());
    let _ = fs::remove_dir_all(s.dir);
}

fn labels(items: &[Completion]) -> Vec<&str> {
    items.iter().map(|c| c.label.as_str()).collect()
}

#[test]
fn completion_offers_the_files_pub_names_inside_a_list() {
    let s = setup("complete");
    for (line_text, typed) in [
        ("import \"geo/shapes.sfr\" (", ""),
        ("import \"geo/shapes.sfr\" (Circle, tw", "tw"),
        ("import \"geo/shapes.sfr\" as shapes (Circle, ", ""),
        ("pub import \"geo/shapes.sfr\" (", ""),
    ] {
        let src = format!("{line_text}\n\nmain {{\n}}\n");
        let column = line_text.chars().count() as u32 + 1;
        let got = completions_at(&s.main, &src, 1, column);
        let mut names = labels(&got);
        names.sort_unstable();
        let want: Vec<&str> = ["Circle", "Shape", "area", "twice"]
            .into_iter()
            .filter(|n| n.starts_with(typed))
            .collect();
        assert_eq!(names, want, "{line_text}: {got:?}");
    }
    let src = "import \"geo/shapes.sfr\" (\n\nmain {\n}\n";
    let got = completions_at(&s.main, src, 1, 26);
    let kind = |label: &str| got.iter().find(|c| c.label == label).unwrap().kind;
    assert_eq!(kind("area"), CompletionKind::Function);
    assert_eq!(kind("Circle"), CompletionKind::Struct);
    // A bare name: the names the list brings, under the name the file uses.
    let (line, column) = pos_of(MAIN, "echo(shape_area", 0, 5);
    let got = completions_at(&s.main, MAIN, line, column);
    let names = labels(&got);
    assert!(
        names.contains(&"shape_area") && names.contains(&"Circle"),
        "{names:?}"
    );
    assert!(
        !names.contains(&"twice") && !names.contains(&"area"),
        "{names:?}"
    );
    let detail = &got.iter().find(|c| c.label == "shape_area").unwrap().detail;
    assert_eq!(detail, "area(s: &shapes.Shape) -> float");
    let _ = fs::remove_dir_all(s.dir);
}

/// File name and start of each location, sorted.
fn places(found: &[Location]) -> Vec<(String, u32, u32)> {
    let mut out: Vec<(String, u32, u32)> = found
        .iter()
        .map(|loc| {
            (
                file_name(&loc.file).to_string(),
                loc.span.start.line,
                loc.span.start.column,
            )
        })
        .collect();
    out.sort();
    out
}

fn by_file(edits: &[TextEdit]) -> Vec<(String, u32, u32, String)> {
    let mut out: Vec<(String, u32, u32, String)> = edits
        .iter()
        .map(|e| {
            (
                file_name(&e.file).to_string(),
                e.span.start.line,
                e.span.start.column,
                e.new_text.clone(),
            )
        })
        .collect();
    out.sort();
    out
}

#[test]
fn references_and_rename_reach_the_list() {
    let s = setup("refs");
    let open = vec![(s.main.clone(), MAIN.to_string())];
    // From the library, with the program open: the list names it; the
    // local name after `as` does not spell it.
    let (line, column) = pos_of(SHAPES, "area(s: &Shape)", 0, 0);
    let found = references_at(&s.shapes, SHAPES, line, column, true, &open);
    let mut want = vec![
        at("main.sfr", MAIN, "area as", 0, 0).unwrap(),
        at("shapes.sfr", SHAPES, "area(s: &Shape)", 0, 0).unwrap(),
        at("shapes.sfr", SHAPES, "area(&s)", 0, 0).unwrap(),
    ];
    want.sort();
    assert_eq!(places(&found), want);
    // Renaming the item updates the list and keeps `as shape_area`.
    let edits = rename_at(&s.shapes, SHAPES, line, column, "size", &open).unwrap();
    let new = |file: &str, src: &str, needle: &str| {
        let (l, c) = pos_of(src, needle, 0, 0);
        (file.to_string(), l, c, "size".to_string())
    };
    let mut want = vec![
        new("main.sfr", MAIN, "area as"),
        new("shapes.sfr", SHAPES, "area(s: &Shape)"),
        new("shapes.sfr", SHAPES, "area(&s)"),
    ];
    want.sort();
    assert_eq!(by_file(&edits), want);
    // The name after `as` is the file's own: renaming it stays in the file.
    let (line, column) = pos_of(MAIN, "shape_area(&s)", 0, 0);
    let edits = rename_at(&s.main, MAIN, line, column, "measure", &[]).unwrap();
    let got = by_file(&edits);
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(got
        .iter()
        .all(|(f, _, _, t)| f == "main.sfr" && t == "measure"));
    let _ = fs::remove_dir_all(s.dir);
}

#[test]
fn a_name_imported_without_as_is_renamed_everywhere() {
    let dir = project(
        "rename-bare",
        &[("inner.sfr", INNER), ("lib.sfr", LIB), ("main.sfr", USER)],
    );
    let main = dir.join("main.sfr").to_str().unwrap().to_string();
    // Through the re-export, `lib.area` is inner.sfr's.
    assert_eq!(
        def(&main, USER, "lib.area", 0, 4),
        at("inner.sfr", INNER, "area", 0, 0)
    );
    assert_eq!(
        def(&main, USER, "echo(area", 0, 5),
        at("inner.sfr", INNER, "area", 0, 0)
    );
    // Inside a list, a library's re-exports are among its `pub` names.
    let src = "import \"lib.sfr\" (\n\nmain {\n}\n";
    let got = completions_at(&main, src, 1, 19);
    assert_eq!(labels(&got), vec!["area"], "{got:?}");
    let (line, column) = pos_of(USER, "echo(area", 0, 5);
    let edits = rename_at(&main, USER, line, column, "square", &[]).unwrap();
    let got = by_file(&edits);
    let mut want = vec![
        ("inner.sfr".to_string(), 1, 5, "square".to_string()),
        ("lib.sfr".to_string(), 1, 25, "square".to_string()),
        ("main.sfr".to_string(), 2, 21, "square".to_string()),
        ("main.sfr".to_string(), 5, 14, "square".to_string()),
        ("main.sfr".to_string(), 6, 10, "square".to_string()),
    ];
    want.sort();
    assert_eq!(got, want);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn symbols_show_what_a_list_imports() {
    let s = setup("symbols");
    let symbols = file_symbols_open(&s.main, MAIN, &[]).unwrap();
    let import = &symbols[0];
    assert_eq!(import.kind, SymbolKind::Module);
    assert_eq!(import.name, "geo/shapes.sfr");
    assert_eq!(
        import.signature,
        "import \"geo/shapes.sfr\" (area as shape_area, Circle, Shape)"
    );
    let children: Vec<(&str, SymbolKind, &str, &str)> = import
        .children
        .iter()
        .map(|c| {
            (
                c.name.as_str(),
                c.kind,
                c.signature.as_str(),
                file_name(&c.file),
            )
        })
        .collect();
    assert_eq!(
        children,
        vec![
            (
                "shape_area",
                SymbolKind::Function,
                "pub area(s: &shapes.Shape) -> float",
                "shapes.sfr"
            ),
            (
                "Circle",
                SymbolKind::Struct,
                "pub struct Circle",
                "shapes.sfr"
            ),
            ("Shape", SymbolKind::Enum, "pub enum Shape", "shapes.sfr"),
        ]
    );
    let _ = fs::remove_dir_all(s.dir);
}
