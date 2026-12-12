//! v0.53: editor navigation through import aliases: go to definition,
//! hover, completion after `alias.`, find references, and rename, of the
//! alias and of what it reaches.

use std::fs;
use std::path::{Path, PathBuf};

use sarfarc::{
    completions_at, definition_at, prepare_rename_at, references_at, rename_at, type_at,
    Completion, CompletionKind, Location, TextEdit,
};

fn project(label: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-nsnav-{label}-{}-{}",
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
pub const PI := 3.0

pub struct Circle {
    r: float
}

pub enum Shape {
    Round(r: float),
    Square(side: float)
}

pub area(s: &Shape) -> float {
    return match s {
        Round(r) { PI * r * r }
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

const LAND: &str = "\
pub struct Plot {
    width: int
}

pub area(p: &Plot) -> int {
    return p.width
}
";

const MAIN: &str = "\
import \"geo/shapes.sfr\" as shapes
import \"land.sfr\" as land

area(x: int) -> int {
    return x * x
}

main {
    c: shapes.Circle := shapes.Circle(r: 2.0)
    s := shapes.Shape.Square(side: 3.0)
    echo(shapes.area(&s))
    echo(shapes.twice(&s))
    p := land.Plot(width: 4)
    echo(land.area(&p))
    echo(area(6))
    echo(\"{shapes.PI} {c.r}\")
}
";

struct Setup {
    dir: PathBuf,
    main: String,
    shapes: String,
    land: String,
}

fn setup(label: &str) -> Setup {
    let dir = project(
        label,
        &[
            ("geo/shapes.sfr", SHAPES),
            ("land.sfr", LAND),
            ("main.sfr", MAIN),
        ],
    );
    let name = |p: &str| dir.join(p).to_str().unwrap().to_string();
    Setup {
        main: name("main.sfr"),
        shapes: name("geo/shapes.sfr"),
        land: name("land.sfr"),
        dir,
    }
}

fn file_name(path: &str) -> &str {
    Path::new(path).file_name().unwrap().to_str().unwrap()
}

/// Where the definition of the name at (`needle`, `nth`, `offset`) of the
/// main file is: its file name and start.
fn def(s: &Setup, needle: &str, nth: usize, offset: u32) -> Option<(String, u32, u32)> {
    let (line, column) = pos_of(MAIN, needle, nth, offset);
    definition_at(&s.main, MAIN, line, column).map(|loc: Location| {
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
fn definition_follows_the_alias_and_what_it_names() {
    let s = setup("def");
    // The alias itself, wherever it is used, and in the `import` line.
    let alias = at("main.sfr", MAIN, "as shapes", 0, 3);
    assert_eq!(def(&s, "shapes.area", 0, 0), alias);
    assert_eq!(def(&s, "c: shapes.Circle", 0, 3), alias);
    assert_eq!(def(&s, "as shapes", 0, 3), alias);
    // What it names: functions, types in annotations, variants, constants.
    let area = at("shapes.sfr", SHAPES, "area(s: &Shape)", 0, 0);
    assert_eq!(def(&s, "shapes.area", 0, 7), area);
    let circle = at("shapes.sfr", SHAPES, "Circle {", 0, 0);
    assert_eq!(def(&s, "c: shapes.Circle", 0, 10), circle);
    assert_eq!(def(&s, "= shapes.Circle", 0, 9), circle);
    assert_eq!(
        def(&s, "shapes.Shape.Square", 0, 7),
        at("shapes.sfr", SHAPES, "Shape {", 0, 0)
    );
    assert_eq!(
        def(&s, "shapes.Shape.Square", 0, 13),
        at("shapes.sfr", SHAPES, "Square(side: float)", 0, 0)
    );
    assert_eq!(
        def(&s, "Square(side: 3.0)", 0, 7),
        at("shapes.sfr", SHAPES, "side: float", 0, 0)
    );
    assert_eq!(
        def(&s, "{shapes.PI}", 0, 8),
        at("shapes.sfr", SHAPES, "PI :=", 0, 0)
    );
    assert_eq!(
        def(&s, "c.r}", 0, 2),
        at("shapes.sfr", SHAPES, "r: float\n}", 0, 0)
    );
    // Two libraries' `area`, and the program's own.
    assert_eq!(
        def(&s, "land.area", 0, 5),
        at("land.sfr", LAND, "area(p", 0, 0)
    );
    assert_eq!(
        def(&s, "echo(area(6))", 0, 5),
        at("main.sfr", MAIN, "area(x: int)", 0, 0)
    );
    let _ = fs::remove_dir_all(s.dir);
}

#[test]
fn hover_shows_types_named_through_the_alias() {
    let s = setup("hover");
    let (line, column) = pos_of(MAIN, "echo(shapes.area", 0, 12);
    let (_, ty) = type_at(&s.main, MAIN, line, column).expect("a type");
    assert_eq!(ty, "float");
    let (line, column) = pos_of(MAIN, "area(&s)", 0, 6);
    let (_, ty) = type_at(&s.main, MAIN, line, column).expect("a type");
    assert_eq!(ty, "shapes.Shape");
    let (line, column) = pos_of(MAIN, "{shapes.PI}", 0, 8);
    let (_, ty) = type_at(&s.main, MAIN, line, column).expect("a type");
    assert_eq!(ty, "float");
    let _ = fs::remove_dir_all(s.dir);
}

fn labels(items: &[Completion]) -> Vec<&str> {
    items.iter().map(|c| c.label.as_str()).collect()
}

#[test]
fn completion_after_an_alias_offers_its_pub_items_only() {
    let s = setup("complete");
    let src = MAIN.replace(
        "    echo(area(6))\n",
        "    echo(area(6))\n    x := shapes.\n",
    );
    fs::write(&s.main, &src).unwrap();
    let (line, column) = pos_of(&src, "x := shapes.", 0, 12);
    let got = completions_at(&s.main, &src, line, column);
    let mut names = labels(&got);
    names.sort_unstable();
    assert_eq!(
        names,
        vec!["Circle", "PI", "Shape", "area", "twice"],
        "{got:?}"
    );
    let kind = |label: &str| got.iter().find(|c| c.label == label).unwrap().kind;
    assert_eq!(kind("area"), CompletionKind::Function);
    assert_eq!(kind("Circle"), CompletionKind::Struct);
    assert_eq!(kind("Shape"), CompletionKind::Enum);
    assert_eq!(kind("PI"), CompletionKind::Constant);
    let detail = &got.iter().find(|c| c.label == "area").unwrap().detail;
    assert_eq!(detail, "area(s: &shapes.Shape) -> float");
    // With a prefix typed.
    let src = MAIN.replace(
        "    echo(area(6))\n",
        "    echo(area(6))\n    x := shapes.ar\n",
    );
    let (line, column) = pos_of(&src, "x := shapes.ar", 0, 14);
    assert_eq!(
        labels(&completions_at(&s.main, &src, line, column)),
        vec!["area"]
    );
    // After `alias.Enum.`: its variants.
    let src = MAIN.replace(
        "    echo(area(6))\n",
        "    echo(area(6))\n    x := shapes.Shape.\n",
    );
    let (line, column) = pos_of(&src, "x := shapes.Shape.", 0, 18);
    let got = completions_at(&s.main, &src, line, column);
    assert!(labels(&got).contains(&"Round"), "{got:?}");
    assert!(labels(&got).contains(&"Square"), "{got:?}");
    // A bare name: this file's items and aliases, not the libraries' items.
    let (line, column) = pos_of(MAIN, "echo(area(6))", 0, 5);
    let got = completions_at(&s.main, MAIN, line, column);
    let names = labels(&got);
    assert!(
        names.contains(&"area") && names.contains(&"shapes"),
        "{names:?}"
    );
    assert!(!names.iter().any(|n| n.contains('.')), "{names:?}");
    assert!(
        !names.contains(&"Plot") && !names.contains(&"twice"),
        "{names:?}"
    );
    let alias = got.iter().find(|c| c.label == "shapes").unwrap();
    assert_eq!(alias.kind, CompletionKind::Module);
    assert_eq!(alias.detail, "import \"geo/shapes.sfr\"");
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

#[test]
fn references_reach_through_the_alias_and_the_library_s_own_uses() {
    let s = setup("refs");
    let (line, column) = pos_of(MAIN, "shapes.area", 0, 7);
    let found = references_at(&s.main, MAIN, line, column, true, &[]);
    let mut want = vec![
        at("main.sfr", MAIN, "shapes.area", 0, 7).unwrap(),
        at("shapes.sfr", SHAPES, "area(s: &Shape)", 0, 0).unwrap(),
        at("shapes.sfr", SHAPES, "area(&s)", 0, 0).unwrap(),
    ];
    want.sort();
    assert_eq!(places(&found), want);
    // The alias: its declaration and each use, in this file only.
    let (line, column) = pos_of(MAIN, "shapes.twice", 0, 0);
    let found = references_at(&s.main, MAIN, line, column, true, &[]);
    assert_eq!(found.len(), 7, "{:?}", places(&found));
    assert!(found.iter().all(|l| l.file == s.main));
    // From the library, opened on its own, with main open too.
    let open = vec![(s.main.clone(), MAIN.to_string())];
    let (line, column) = pos_of(SHAPES, "area(&s)", 0, 0);
    let found = references_at(&s.shapes, SHAPES, line, column, false, &open);
    let got = places(&found);
    assert!(
        got.contains(&at("main.sfr", MAIN, "shapes.area", 0, 7).unwrap()),
        "{got:?}"
    );
    assert!(!got.iter().any(|(f, _, _)| f == "land.sfr"), "{got:?}");
    let _ = (&s.land, fs::remove_dir_all(&s.dir));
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
fn renaming_an_item_updates_alias_paths_and_the_library_itself() {
    let s = setup("rename-item");
    let (line, column) = pos_of(MAIN, "shapes.area", 0, 7);
    let edits = rename_at(&s.main, MAIN, line, column, "surface", &[]).expect("renames");
    let edit = |file: &str, src: &str, needle: &str, offset: u32| {
        let (line, column) = pos_of(src, needle, 0, offset);
        (file.to_string(), line, column, "surface".to_string())
    };
    let mut want = vec![
        edit("main.sfr", MAIN, "shapes.area", 7),
        edit("shapes.sfr", SHAPES, "area(s: &Shape)", 0),
        edit("shapes.sfr", SHAPES, "area(&s)", 0),
    ];
    want.sort();
    assert_eq!(by_file(&edits), want);
    // The program's own `area` is renamed alone.
    let (line, column) = pos_of(MAIN, "echo(area(6))", 0, 5);
    let edits = rename_at(&s.main, MAIN, line, column, "square", &[]).expect("renames");
    let got = by_file(&edits);
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(got.iter().all(|(f, _, _, _)| f == "main.sfr"));
    // Renaming to a name the library already has is refused.
    let (line, column) = pos_of(MAIN, "shapes.area", 0, 7);
    let refused = rename_at(&s.main, MAIN, line, column, "twice", &[]).unwrap_err();
    assert!(refused.contains("twice"), "{refused}");
    let _ = fs::remove_dir_all(s.dir);
}

#[test]
fn renaming_the_alias_renames_its_declaration_and_every_path() {
    let s = setup("rename-alias");
    let (line, column) = pos_of(MAIN, "shapes.area", 0, 0);
    assert_eq!(
        prepare_rename_at(&s.main, MAIN, line, column).map(|(_, name)| name),
        Ok("shapes".to_string())
    );
    let edits = rename_at(&s.main, MAIN, line, column, "geo", &[]).expect("renames");
    assert_eq!(edits.len(), 7, "{:?}", by_file(&edits));
    assert!(edits
        .iter()
        .all(|e| e.file == s.main && e.new_text == "geo"));
    let mut text = MAIN.to_string();
    let mut sorted: Vec<&TextEdit> = edits.iter().collect();
    sorted.sort_by_key(|e| std::cmp::Reverse((e.span.start.line, e.span.start.column)));
    for edit in sorted {
        let line_start: usize = text
            .split_inclusive('\n')
            .take(edit.span.start.line as usize - 1)
            .map(str::len)
            .sum();
        let from = line_start + edit.span.start.column as usize - 1;
        let to = line_start + edit.span.end.column as usize - 1;
        text.replace_range(from..to, &edit.new_text);
    }
    assert!(
        text.contains("import \"geo/shapes.sfr\" as geo\n"),
        "{text}"
    );
    assert!(
        text.contains("c: geo.Circle := geo.Circle(r: 2.0)"),
        "{text}"
    );
    assert!(text.contains("{geo.PI}"), "{text}");
    // Only the path still says `shapes`.
    assert_eq!(text.matches("shapes").count(), 1, "{text}");
    // A name the file already uses is refused: another alias, or an item.
    let refused = rename_at(&s.main, MAIN, line, column, "land", &[]).unwrap_err();
    assert!(refused.contains("land"), "{refused}");
    let refused = rename_at(&s.main, MAIN, line, column, "area", &[]).unwrap_err();
    assert!(refused.contains("area"), "{refused}");
    let _ = fs::remove_dir_all(s.dir);
}
