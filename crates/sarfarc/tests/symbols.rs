//! v0.57: the symbols of a file (`file_symbols`, `file_symbols_open`) and
//! of a workspace (`workspace_symbols`), for `sarfar lsp` and `sarfar mcp`.

use std::fs;
use std::path::{Path, PathBuf};

use sarfarc::{
    file_symbols, file_symbols_open, workspace_symbols, FileSymbol, Pos, Span, SymbolKind,
    WorkspaceSymbol,
};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-symbols-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    sarfarc::paths::canonicalize(&dir).unwrap()
}

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let path = name
        .split('/')
        .fold(dir.to_path_buf(), |p, part| p.join(part));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    path
}

/// The span of the `nth` occurrence of `needle` (1-based, scalars).
fn span_of(src: &str, needle: &str, nth: usize) -> Span {
    let index = src
        .match_indices(needle)
        .nth(nth)
        .unwrap_or_else(|| panic!("`{needle}` #{nth} not found"))
        .0;
    let before = &src[..index];
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() as u32 + 1;
    Span::new(
        Pos::new(line, column),
        Pos::new(line, column + needle.chars().count() as u32),
    )
}

fn outline(symbols: &[FileSymbol]) -> Vec<(&str, SymbolKind, &str)> {
    symbols
        .iter()
        .map(|s| (s.name.as_str(), s.kind, s.signature.as_str()))
        .collect()
}

const SRC: &str = "\
import \"geo/shapes.sfr\" as shapes
import \"util.sfr\"

@allow(read)

const LIMIT := 10
pub const GREETING: string := \"hi\"

pub struct Pair[A, B] {
    first: A,
    second: B
}

struct Point {
    x: int,
    y: int := 0
}

enum Mood {
    Happy,
    Sad(level: int, why: string)
}

pub trait Area {
    area(self: &Self) -> int

    twice(self: &Self) -> int {
        return self.area() * 2
    }
}

impl Point {
    origin() -> Point {
        return Point(x: 0)
    }

    dist(self: &Point, other: &Point) -> int {
        return abs(self.x - other.x) + abs(self.y - other.y)
    }
}

impl Area for Point {
    area(self: &Point) -> int {
        return self.x * self.y
    }
}

pub largest[T: Area](xs: &[T], fallback: T) -> T {
    return fallback
}

main {
    echo(LIMIT)
}

test \"adds\" {
    assert(true)
}
";

#[test]
fn a_files_items_and_members_have_kinds_signatures_and_spans() {
    let symbols = file_symbols("main.sfr", SRC).expect("it parses");
    assert_eq!(
        outline(&symbols),
        [
            (
                "shapes",
                SymbolKind::Module,
                "import \"geo/shapes.sfr\" as shapes"
            ),
            ("LIMIT", SymbolKind::Constant, "const LIMIT"),
            (
                "GREETING",
                SymbolKind::Constant,
                "pub const GREETING: string"
            ),
            ("Pair", SymbolKind::Struct, "pub struct Pair[A, B]"),
            ("Point", SymbolKind::Struct, "struct Point"),
            ("Mood", SymbolKind::Enum, "enum Mood"),
            ("Area", SymbolKind::Trait, "pub trait Area"),
            ("impl Point", SymbolKind::Impl, "impl Point"),
            (
                "impl Area for Point",
                SymbolKind::Impl,
                "impl Area for Point"
            ),
            (
                "largest",
                SymbolKind::Function,
                "pub largest[T: Area](xs: &[T], fallback: T) -> T"
            ),
            ("main", SymbolKind::Main, "main"),
            ("test \"adds\"", SymbolKind::Test, "test \"adds\""),
        ]
    );
    // A plain import and `@allow` declare nothing.
    let by_name = |name: &str| symbols.iter().find(|s| s.name == name).unwrap();
    assert_eq!(
        outline(&by_name("Pair").children),
        [
            ("first", SymbolKind::Field, "first: A"),
            ("second", SymbolKind::Field, "second: B"),
        ]
    );
    assert_eq!(
        outline(&by_name("Point").children),
        [
            ("x", SymbolKind::Field, "x: int"),
            ("y", SymbolKind::Field, "y: int"),
        ]
    );
    assert_eq!(
        outline(&by_name("Mood").children),
        [
            ("Happy", SymbolKind::Variant, "Happy"),
            ("Sad", SymbolKind::Variant, "Sad(level: int, why: string)"),
        ]
    );
    assert_eq!(
        outline(&by_name("Area").children),
        [
            ("area", SymbolKind::Method, "area(self: &Self) -> int"),
            ("twice", SymbolKind::Method, "twice(self: &Self) -> int"),
        ]
    );
    assert_eq!(
        outline(&by_name("impl Point").children),
        [
            ("origin", SymbolKind::Function, "origin() -> Point"),
            (
                "dist",
                SymbolKind::Method,
                "dist(self: &Point, other: &Point) -> int"
            ),
        ]
    );
    // Every symbol is in the file asked about, with its whole declaration
    // and its name.
    let point = by_name("Point");
    assert_eq!(point.file, "main.sfr");
    assert_eq!(point.name_span, span_of(SRC, "Point", 0));
    assert_eq!(point.span.start, Pos::new(14, 1));
    assert_eq!(point.span.end, Pos::new(17, 2));
    let y = &point.children[1];
    assert_eq!(
        y.name_span,
        span_of(SRC, "y: int := 0", 0).start_with_len(1)
    );
    let shapes = by_name("shapes");
    assert_eq!(
        shapes.name_span,
        span_of(SRC, "shapes\n", 0).start_with_len(6)
    );
    assert_eq!(shapes.span.start, Pos::new(1, 1));
    assert!(
        shapes.children.is_empty(),
        "read alone, the file has no imports"
    );
    let main = by_name("main");
    assert_eq!(main.name_span, span_of(SRC, "main {", 0).start_with_len(4));
    assert_eq!(main.span.end.line, 54);
    let test = by_name("test \"adds\"");
    assert_eq!(test.name_span, span_of(SRC, "\"adds\"", 0));
    let dist = &by_name("impl Point").children[1];
    assert_eq!(dist.name_span, span_of(SRC, "dist", 0));
    assert_eq!(dist.span.start, dist.name_span.start);
}

trait StartWithLen {
    fn start_with_len(self, len: u32) -> Span;
}

impl StartWithLen for Span {
    fn start_with_len(self, len: u32) -> Span {
        Span::new(
            self.start,
            Pos::new(self.start.line, self.start.column + len),
        )
    }
}

#[test]
fn a_file_that_does_not_parse_has_no_symbols_but_one_whose_import_fails_does() {
    assert!(file_symbols("main.sfr", "main {\n    x := (\n}\n").is_none());
    assert!(file_symbols("main.sfr", "main {\n    echo(\"open\n}\n").is_none());
    // `geo/shapes.sfr` is not there: the file still parses on its own.
    let symbols = file_symbols_open("main.sfr", SRC, &[]).expect("it parses");
    assert_eq!(symbols.len(), 12);
    assert_eq!(symbols[1].signature, "const LIMIT");
    assert!(symbols[0].children.is_empty());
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

helper() -> int {
    return 1
}
";

#[test]
fn with_its_program_loaded_constants_get_their_type_and_aliases_their_items() {
    let dir = temp_dir("alias");
    let shapes = write(&dir, "geo/shapes.sfr", SHAPES);
    let main = "import \"geo/shapes.sfr\" as shapes\n\nconst SIDES := 4\nconst RATE := 1.5d\n\nmain {\n    echo(shapes.area(&shapes.Shape.Square(side: 2.0)))\n}\n";
    let path = dir.join("main.sfr").display().to_string();
    let symbols = file_symbols_open(&path, main, &[]).expect("symbols");
    assert_eq!(symbols[1].signature, "const SIDES: int");
    assert_eq!(symbols[2].signature, "const RATE: decimal");
    let module = &symbols[0];
    assert_eq!(module.kind, SymbolKind::Module);
    // Only the `pub` items, by the names this file writes for them, in the
    // file that declares them.
    assert_eq!(
        outline(&module.children),
        [
            ("shapes.Circle", SymbolKind::Struct, "pub struct Circle"),
            ("shapes.PI", SymbolKind::Constant, "pub const PI: float"),
            ("shapes.Shape", SymbolKind::Enum, "pub enum Shape"),
            (
                "shapes.area",
                SymbolKind::Function,
                "pub area(s: &shapes.Shape) -> float"
            ),
        ]
    );
    let area = &module.children[3];
    assert_eq!(Path::new(&area.file), shapes);
    assert_eq!(area.name_span, span_of(SHAPES, "area", 0));
    let shape = &module.children[2];
    assert_eq!(
        outline(&shape.children),
        [
            ("Round", SymbolKind::Variant, "Round(r: float)"),
            ("Square", SymbolKind::Variant, "Square(side: float)"),
        ]
    );
    assert_eq!(Path::new(&shape.children[1].file), shapes);
    assert_eq!(shape.children[1].name_span, span_of(SHAPES, "Square", 0));
    // An open, unsaved version of the library is what the alias reaches.
    let edited = SHAPES.replace("pub area(", "pub surface(");
    let open = vec![(shapes.display().to_string(), edited)];
    let symbols = file_symbols_open(&path, main, &open).expect("symbols");
    let names: Vec<&str> = symbols[0]
        .children
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert!(names.contains(&"shapes.surface"), "{names:?}");
    let _ = fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------- workspace

fn search(query: &str, roots: &[PathBuf], open: &[(String, String)]) -> Vec<WorkspaceSymbol> {
    workspace_symbols(query, roots, open)
}

fn names(found: &[WorkspaceSymbol]) -> Vec<(&str, Option<&str>)> {
    found
        .iter()
        .map(|s| (s.name.as_str(), s.container.as_deref()))
        .collect()
}

#[test]
fn workspace_symbols_rank_exact_prefix_substring_qualified_and_in_order_matches() {
    let dir = temp_dir("rank");
    write(
        &dir,
        "main.sfr",
        "struct Point {\n    x: int\n}\n\nstruct PointList {\n    items: [Point]\n}\n\norigin_point() -> Point {\n    return Point(x: 0)\n}\n\nimpl Point {\n    norm(self: &Point) -> int {\n        return self.x\n    }\n}\n\nmain {\n    echo(1)\n}\n",
    );
    let roots = [dir.clone()];
    assert_eq!(
        names(&search("point", &roots, &[])),
        [
            ("Point", None),
            ("PointList", None),
            ("origin_point", None),
            // `Point.x`, `PointList.items`, and `Point.norm` by their
            // container.
            ("items", Some("PointList")),
            ("norm", Some("Point")),
            ("x", Some("Point")),
        ]
    );
    // Case does not matter; letters in order do.
    assert_eq!(names(&search("PNTL", &roots, &[])), [("PointList", None)]);
    assert_eq!(
        names(&search("point.x", &roots, &[])),
        [("x", Some("Point"))]
    );
    assert!(search("zebra", &roots, &[]).is_empty());
    // An empty query lists everything; an `impl` block is not a symbol of
    // its own.
    let all = search("", &roots, &[]);
    assert_eq!(all.len(), 7, "{:?}", names(&all));
    assert!(all.iter().all(|s| s.kind != SymbolKind::Impl));
    let norm = all.iter().find(|s| s.name == "norm").unwrap();
    assert_eq!(norm.kind, SymbolKind::Method);
    assert_eq!(norm.signature, "norm(self: &Point) -> int");
    assert_eq!(Path::new(&norm.file), dir.join("main.sfr"));
    assert_eq!(norm.name_span.start, Pos::new(14, 5));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn workspace_symbols_read_open_files_their_imports_and_the_files_under_the_roots() {
    let base = temp_dir("files");
    let root = base.join("root");
    write(&root, "a.sfr", "alpha() -> int {\n    return 1\n}\n");
    write(
        &root,
        "lib/deep/b.sfr",
        "pub beta() -> int {\n    return 2\n}\n",
    );
    // Hidden directories, other extensions, files that do not parse, and
    // files that are not text are left out.
    write(
        &root,
        ".cache/hidden.sfr",
        "gamma() -> int {\n    return 3\n}\n",
    );
    write(&root, "notes.txt", "delta() -> int {\n    return 4\n}\n");
    write(&root, "broken.sfr", "epsilon( -> int {\n");
    fs::write(root.join("binary.sfr"), [0xff, 0xfe, b'z', b'(']).unwrap();
    // A file outside the roots, read only because an open file imports it.
    write(
        &base,
        "elsewhere/dep.sfr",
        "zeta() -> int {\n    return 6\n}\n",
    );
    write(
        &base,
        "elsewhere/never.sfr",
        "eta() -> int {\n    return 7\n}\n",
    );
    let app = base.join("elsewhere").join("app.sfr");
    let open = vec![
        (
            app.display().to_string(),
            "import \"dep.sfr\"\n\nmain {\n    echo(zeta())\n}\n".to_string(),
        ),
        // An unsaved file in the root, and an open version of `a.sfr` that
        // differs from the disk: the editor's text wins.
        (
            root.join("new.sfr").display().to_string(),
            "theta() -> int {\n    return 8\n}\n".to_string(),
        ),
        (
            root.join("a.sfr").display().to_string(),
            "alpha_two() -> int {\n    return 1\n}\n".to_string(),
        ),
    ];
    let found = search("", std::slice::from_ref(&root), &open);
    let mut got: Vec<(&str, PathBuf)> = found
        .iter()
        .map(|s| (s.name.as_str(), PathBuf::from(&s.file)))
        .collect();
    got.sort();
    assert_eq!(
        got,
        [
            ("alpha_two", root.join("a.sfr")),
            ("beta", root.join("lib").join("deep").join("b.sfr")),
            ("main", app.clone()),
            ("theta", root.join("new.sfr")),
            ("zeta", base.join("elsewhere").join("dep.sfr")),
        ]
    );
    // Without the open files, only what is on disk under the root.
    let found = search("", std::slice::from_ref(&root), &[]);
    let names: Vec<&str> = found.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["alpha", "beta"]);
    // A root that is not there is skipped.
    assert!(search("", &[base.join("missing")], &[]).is_empty());
    let _ = fs::remove_dir_all(base);
}

// Unix only: making a symbolic link on Windows needs administrator rights
// or Developer Mode.
#[cfg(unix)]
#[test]
fn workspace_symbols_stay_inside_the_roots_through_links() {
    let base = temp_dir("links");
    let root = base.join("root");
    write(&root, "main.sfr", "inside() -> int {\n    return 1\n}\n");
    write(
        &base,
        "outside/far.sfr",
        "far_away() -> int {\n    return 2\n}\n",
    );
    // A link to a file outside the root, and to a directory outside it,
    // are not followed out; a link to a file inside is the same file.
    std::os::unix::fs::symlink(base.join("outside/far.sfr"), root.join("far.sfr")).unwrap();
    std::os::unix::fs::symlink(base.join("outside"), root.join("out")).unwrap();
    std::os::unix::fs::symlink(root.join("main.sfr"), root.join("again.sfr")).unwrap();
    let found = search("", std::slice::from_ref(&root), &[]);
    let got: Vec<(&str, &str)> = found
        .iter()
        .map(|s| (s.name.as_str(), s.file.as_str()))
        .collect();
    let inside = root.join("again.sfr").display().to_string();
    assert_eq!(got, [("inside", inside.as_str())]);
    let _ = fs::remove_dir_all(base);
}
