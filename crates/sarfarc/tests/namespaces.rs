//! v0.53: namespaced imports, `import "file.sfr" as name`, and `pub`.

use std::fs;
use std::path::{Path, PathBuf};

use sarfarc::{
    check_source, check_source_with, format_source, render_human, run_source, test_source, Imports,
    Report, RunOptions,
};

fn project(label: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-ns-{label}-{}-{}",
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
    dir
}

fn main_of(dir: &Path) -> (String, String) {
    let main = dir.join("main.sfr");
    let source = fs::read_to_string(&main).unwrap();
    (main.to_str().unwrap().to_string(), source)
}

fn run_main(dir: &Path) -> Report {
    let (path, source) = main_of(dir);
    run_source(&path, &source)
}

fn check_main(dir: &Path) -> Report {
    let (path, source) = main_of(dir);
    check_source(&path, &source)
}

fn ok_output(dir: &Path) -> String {
    let report = run_main(dir);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    report.stdout
}

/// The one diagnostic `report` has, which must have id `id`.
fn only(report: &Report, id: &str) -> sarfarc::Diagnostic {
    assert_eq!(
        report.diagnostics.len(),
        1,
        "{}",
        render_human(&report.diagnostics)
    );
    let diag = report.diagnostics[0].clone();
    assert_eq!(diag.id, id, "{}", render_human(&report.diagnostics));
    diag
}

const SHAPES: &str = "\
// Circles and squares.

pub const PI := 3.0

pub struct Circle {
    r: float
}

pub enum Shape {
    Round(r: float),
    Square(side: float),
    Empty
}

pub trait Area {
    area(self: &Self) -> float
}

impl Area for Circle {
    area(self: &Circle) -> float {
        return PI * self.r * self.r
    }
}

impl Circle {
    unit() -> Circle {
        return Circle(r: 1.0)
    }
}

pub area(s: &Shape) -> float {
    return match s {
        Round(r) { PI * r * r }
        Square(side) { side * side }
        Empty { 0.0 }
    }
}

pub biggest(shapes: &[Shape]) -> float {
    mut best := 0.0
    for s in &shapes {
        // `area` here is this file's own, not the importer's.
        a := area(&s)
        if a > best {
            best = a
        }
    }
    return best
}

helper() -> int {
    return 7
}

pub uses_helper() -> int {
    return helper() * 6
}
";

const LAND: &str = "\
pub struct Plot {
    width: int,
    depth: int
}

pub area(p: &Plot) -> int {
    return p.width * p.depth
}
";

fn two_libraries(label: &str, main: &str) -> PathBuf {
    project(
        label,
        &[
            ("geo/shapes.sfr", SHAPES),
            ("land.sfr", LAND),
            ("main.sfr", main),
        ],
    )
}

#[test]
fn two_libraries_may_both_define_area() {
    let dir = two_libraries(
        "basic",
        "\
import \"geo/shapes.sfr\" as shapes
import \"land.sfr\" as land

// The program's own `area`: neither library's enters this namespace.
area(x: int) -> int {
    return x * x
}

main {
    c := shapes.Circle(r: 2.0)
    echo(c.area())
    s := shapes.Shape.Square(side: 3.0)
    echo(shapes.area(&s))
    p := land.Plot(width: 4, depth: 5)
    echo(land.area(&p))
    echo(area(6))
    echo(shapes.PI)
    all := [shapes.Shape.Round(r: 1.0), s, shapes.Shape.Empty]
    echo(shapes.biggest(&all))
    echo(shapes.uses_helper())
}
",
    );
    assert_eq!(ok_output(&dir), "12.0\n9.0\n20\n36\n3.0\n9.0\n42\n");
}

#[test]
fn values_print_with_their_declared_names() {
    let dir = two_libraries(
        "print",
        "\
import \"geo/shapes.sfr\" as shapes

main {
    c := shapes.Circle(r: 2.0)
    echo(c)
    echo(shapes.Shape.Square(side: 1.0))
    e := shapes.Shape.Empty
    echo(e)
    echo(\"{c} and {to_string(e)}\")
    unit := shapes.Circle.unit()
    echo(unit)
}
",
    );
    assert_eq!(
        ok_output(&dir),
        "Circle(r: 2.0)\nShape.Square(side: 1.0)\nShape.Empty\nCircle(r: 2.0) and Shape.Empty\nCircle(r: 1.0)\n"
    );
}

#[test]
fn types_are_written_through_the_alias_in_signatures_and_annotations() {
    let dir = two_libraries(
        "types",
        "\
import \"geo/shapes.sfr\" as shapes

grow(c: shapes.Circle, by: float) -> shapes.Circle {
    return shapes.Circle(r: c.r + by)
}

kinds(xs: &[shapes.Shape]) -> int {
    mut n := 0
    for x in &xs {
        match x {
            Round(r) if r > 1.0 { n = n + 100 }
            Round { n = n + 10 }
            Square { n = n + 1 }
            Empty { }
        }
    }
    return n
}

struct Holder {
    circle: shapes.Circle,
    all: [shapes.Shape],
    by_name: Map[string, shapes.Circle]
}

enum Slot {
    Full(c: shapes.Circle),
    Free
}

main {
    c: shapes.Circle := grow(shapes.Circle.unit(), 1.5)
    echo(c.r)
    xs: [shapes.Shape] := [shapes.Shape.Round(r: 2.0), shapes.Shape.Round(r: 0.5), shapes.Shape.Square(side: 1.0)]
    echo(kinds(&xs))
    h := Holder(circle: c, all: xs, by_name: {\"one\": shapes.Circle(r: 1.0)})
    // A struct in a pattern is named as declared: the field's type says
    // which struct it is.
    match Slot.Full(c: clone(h.circle)) {
        Full(c: Circle(r)) { echo(r) }
        Free { echo(0) }
    }
    f: fn(&shapes.Shape) -> float := shapes.area
    sq := shapes.Shape.Square(side: 2.0)
    echo(f(&sq))
}
",
    );
    assert_eq!(ok_output(&dir), "2.5\n111\n2.5\n4.0\n");
}

#[test]
fn an_item_reached_through_an_alias_is_not_a_bare_name() {
    let dir = two_libraries(
        "bare",
        "import \"land.sfr\" as land\n\nmain {\n    p := Plot(width: 1, depth: 2)\n    echo(area(&p))\n}\n",
    );
    let report = check_main(&dir);
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.id == "SFR-E0041" || d.id == "SFR-E0006" || d.id == "SFR-E0039"),
        "{}",
        render_human(&report.diagnostics)
    );
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.message.contains("area")),
        "{}",
        render_human(&report.diagnostics)
    );
}

#[test]
fn an_import_without_an_alias_keeps_its_v0_20_meaning_and_ignores_pub() {
    // `helper` is not `pub`, but an unaliased import shares one namespace.
    let dir = project(
        "plain",
        &[
            ("land.sfr", LAND),
            (
                "util.sfr",
                "helper() -> int {\n    return 2\n}\n",
            ),
            (
                "main.sfr",
                "import \"land.sfr\"\nimport \"util.sfr\"\n\nmain {\n    p := Plot(width: 3, depth: helper())\n    echo(area(&p))\n}\n",
            ),
        ],
    );
    assert_eq!(ok_output(&dir), "6\n");
    // The same name in two plainly imported files is still SFR-E0007.
    let dir = project(
        "plain-clash",
        &[
            ("a.sfr", "area() -> int {\n    return 1\n}\n"),
            ("b.sfr", "area() -> int {\n    return 2\n}\n"),
            (
                "main.sfr",
                "import \"a.sfr\"\nimport \"b.sfr\"\n\nmain {\n    echo(area())\n}\n",
            ),
        ],
    );
    let report = check_main(&dir);
    assert!(
        report.diagnostics.iter().any(|d| d.id == "SFR-E0007"),
        "{}",
        render_human(&report.diagnostics)
    );
}

#[test]
fn using_an_item_that_is_not_pub_through_an_alias_is_sfr_e0077() {
    let dir = two_libraries(
        "private",
        "import \"geo/shapes.sfr\" as shapes\n\nmain {\n    echo(shapes.helper())\n}\n",
    );
    let diag = only(&check_main(&dir), "SFR-E0077");
    assert!(diag.message.contains("helper"), "{}", diag.message);
    assert!(diag.message.contains("pub"), "{}", diag.message);
    assert_eq!(diag.category, sarfarc::Category::Name);
    // The span is the member's name, in the importing file.
    assert!(diag.file.ends_with("main.sfr"), "{}", diag.file);
    assert_eq!((diag.span.start.line, diag.span.start.column), (4, 17));
    assert_eq!((diag.span.end.line, diag.span.end.column), (4, 23));
    assert!(diag.suggested_fix.unwrap().contains("pub"));

    // In `{...}` of a text over several lines (v0.92), where a name that
    // is not there at all ended in an error of the interpreter.
    let dir = two_libraries(
        "private-lines",
        "import \"geo/shapes.sfr\" as shapes\n\nmain {\n    echo(\"\"\"\n        {shapes.helper()}\n        \"\"\")\n}\n",
    );
    let diag = only(&check_main(&dir), "SFR-E0077");
    assert_eq!((diag.span.start.line, diag.span.start.column), (5, 17));
    let dir = two_libraries(
        "missing-lines",
        "import \"geo/shapes.sfr\" as shapes\n\nmain {\n    echo(\"\"\"\n        {shapes.nothing_like_it()}\n        \"\"\")\n}\n",
    );
    only(&check_main(&dir), "SFR-E0006");

    // In a type, an `impl` header, and a bound too.
    let private = "struct Secret {\n    n: int\n}\n\ntrait Hidden {\n    go(self: &Self) -> int\n}\n\nconst LIMIT := 3\n";
    let dir = project(
        "private-kinds",
        &[
            ("lib.sfr", private),
            (
                "main.sfr",
                "import \"lib.sfr\" as lib\n\nshow(s: lib.Secret) -> int {\n    return s.n\n}\n\nstruct Mine {\n    n: int\n}\n\nimpl lib.Hidden for Mine {\n    go(self: &Mine) -> int {\n        return self.n\n    }\n}\n\nrun[T: lib.Hidden](x: &T) -> int {\n    return x.go()\n}\n\nmain {\n    echo(lib.LIMIT)\n}\n",
            ),
        ],
    );
    let report = check_main(&dir);
    let lines: Vec<u32> = report
        .diagnostics
        .iter()
        .filter(|d| d.id == "SFR-E0077")
        .map(|d| d.span.start.line)
        .collect();
    assert_eq!(
        lines,
        vec![3, 11, 17, 22],
        "{}",
        render_human(&report.diagnostics)
    );
}

#[test]
fn a_name_the_file_does_not_declare_is_sfr_e0006() {
    let dir = two_libraries(
        "unknown",
        "import \"geo/shapes.sfr\" as shapes\n\nmain {\n    echo(shapes.volume(1))\n}\n",
    );
    let diag = only(&check_main(&dir), "SFR-E0006");
    assert!(diag.message.contains("volume"), "{}", diag.message);
    assert!(diag.message.contains("shapes"), "{}", diag.message);
    // The fix lists what the alias can reach.
    let fix = diag.suggested_fix.unwrap();
    assert!(fix.contains("`area`") && !fix.contains("`helper`"), "{fix}");
}

#[test]
fn alias_clashes_are_sfr_e0078() {
    // With a local, a parameter, or a closure parameter of the same file.
    let dir = two_libraries(
        "clash-local",
        "import \"land.sfr\" as land\n\nsize(land: int) -> int {\n    return land\n}\n\nmain {\n    land := 3\n    f := fn(land: int) { land }\n    echo(size(f(land)))\n}\n",
    );
    let report = check_main(&dir);
    let clashes: Vec<u32> = report
        .diagnostics
        .iter()
        .filter(|d| d.id == "SFR-E0078")
        .map(|d| d.span.start.line)
        .collect();
    assert_eq!(
        clashes,
        vec![3, 8, 9],
        "{}",
        render_human(&report.diagnostics)
    );
    assert!(report.diagnostics[0].message.contains("alias"));

    // With an item of the program, the prelude, or a built-in.
    for (alias, what) in [
        ("Holder", "struct"),
        ("Option", "enum"),
        ("len", "built-in"),
    ] {
        let dir = two_libraries(
            "clash-item",
            &format!("import \"land.sfr\" as {alias}\n\nstruct Holder {{\n    n: int\n}}\n\nmain {{\n    echo(1)\n}}\n"),
        );
        let diag = only(&check_main(&dir), "SFR-E0078");
        assert!(diag.message.contains(what), "{alias}: {}", diag.message);
        assert_eq!(diag.span.start.line, 1);
    }
    // That clash is reported once, at the import: the bare name still
    // means the item.
    let dir = two_libraries(
        "clash-used",
        "import \"land.sfr\" as twice\n\ntwice(x: int) -> int {\n    return 2 * x\n}\n\nmain {\n    echo(twice(4))\n}\n",
    );
    let report = check_main(&dir);
    assert_eq!(
        report.diagnostics.len(),
        1,
        "{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.diagnostics[0].span.start.line, 1);

    // Two files under one alias in one file.
    let dir = two_libraries(
        "clash-twice",
        "import \"land.sfr\" as lib\nimport \"geo/shapes.sfr\" as lib\n\nmain {\n    echo(1)\n}\n",
    );
    let diag = only(&check_main(&dir), "SFR-E0078");
    assert_eq!(diag.span.start.line, 2);
    // The same file twice under one alias is fine.
    let dir = two_libraries(
        "same-twice",
        "import \"land.sfr\" as lib\nimport \"land.sfr\" as lib\n\nmain {\n    p := lib.Plot(width: 2, depth: 2)\n    echo(lib.area(&p))\n}\n",
    );
    assert_eq!(ok_output(&dir), "4\n");

    // An alias alone is not a value.
    let dir = two_libraries(
        "clash-value",
        "import \"land.sfr\" as land\n\nmain {\n    x := land\n    echo(1)\n}\n",
    );
    let diag = only(&check_main(&dir), "SFR-E0078");
    assert!(diag.message.contains("not a value"), "{}", diag.message);
}

#[test]
fn a_library_sees_its_own_items_first_and_locals_still_shadow_them() {
    let lib = "\
scale() -> int {
    return 10
}

pub struct Box {
    n: int
}

impl Box {
    make(n: int) -> Box {
        return Box(n: n * scale())
    }
}

pub run() -> int {
    // A local named like the file's own function hides it, as anywhere.
    scale := fn(x: int) { x + 1 }
    b := Box.make(2)
    return scale(b.n)
}

pub local_type() -> int {
    Box := 5
    return Box
}
";
    let dir = project(
        "own",
        &[
            ("lib.sfr", lib),
            (
                "main.sfr",
                "import \"lib.sfr\" as lib\n\nscale() -> int {\n    return 1000\n}\n\nmain {\n    echo(lib.run())\n    echo(lib.local_type())\n    echo(scale())\n}\n",
            ),
        ],
    );
    assert_eq!(ok_output(&dir), "21\n5\n1000\n");
}

#[test]
fn methods_and_trait_impls_of_imported_types_are_global() {
    let dir = two_libraries(
        "traits",
        "\
import \"geo/shapes.sfr\" as shapes

struct Square {
    side: float
}

// The library's trait, implemented here for this file's type.
impl shapes.Area for Square {
    area(self: &Square) -> float {
        return self.side * self.side
    }
}

// This file's trait, implemented for the library's type.
trait Describe {
    describe(self: &Self) -> string
}

impl Describe for shapes.Circle {
    describe(self: &shapes.Circle) -> string {
        return \"circle of {self.r}\"
    }
}

total[T: shapes.Area](xs: &[T]) -> float {
    mut sum := 0.0
    for x in &xs {
        sum = sum + x.area()
    }
    return sum
}

main {
    squares := [Square(side: 1.0), Square(side: 2.0)]
    echo(total(&squares))
    circles := [shapes.Circle(r: 1.0)]
    echo(total(&circles))
    c := shapes.Circle.unit()
    echo(c.describe())
    echo(c.area())
}
",
    );
    assert_eq!(ok_output(&dir), "5.0\n3.0\ncircle of 1.0\n3.0\n");
}

#[test]
fn ownership_and_borrowing_need_no_new_rules() {
    let dir = two_libraries(
        "moves",
        "import \"geo/shapes.sfr\" as shapes\n\nkeep(c: shapes.Circle) -> float {\n    return c.r\n}\n\nmain {\n    c := shapes.Circle(r: 1.0)\n    echo(keep(c))\n    echo(c.r)\n}\n",
    );
    let diag = only(&check_main(&dir), "SFR-E0028");
    assert_eq!(diag.span.start.line, 10);
    let dir = two_libraries(
        "borrows",
        "import \"geo/shapes.sfr\" as shapes\n\ngrow(c: &mut shapes.Circle) -> float {\n    c.r = c.r * 2.0\n    return c.r\n}\n\nmain {\n    mut c := shapes.Circle(r: 1.0)\n    echo(grow(&mut c))\n    s := shapes.Shape.Round(r: c.r)\n    echo(shapes.area(&s))\n    echo(shapes.area(&s))\n}\n",
    );
    assert_eq!(ok_output(&dir), "2.0\n12.0\n12.0\n");
}

#[test]
fn diagnostics_name_items_through_the_alias_and_point_at_their_file() {
    let dir = two_libraries(
        "messages",
        "import \"geo/shapes.sfr\" as shapes\n\nmain {\n    c: shapes.Circle := 1\n    echo(c)\n}\n",
    );
    let diag = only(&check_main(&dir), "SFR-E0008");
    assert!(diag.message.contains("shapes.Circle"), "{}", diag.message);
    // An error inside the library points at the library's own lines.
    let broken = "pub area() -> int {\n    return \"no\"\n}\n";
    let dir = project(
        "lib-error",
        &[
            ("lib.sfr", broken),
            (
                "main.sfr",
                "import \"lib.sfr\" as lib\n\nmain {\n    echo(lib.area())\n}\n",
            ),
        ],
    );
    let diag = only(&check_main(&dir), "SFR-E0008");
    assert!(diag.file.ends_with("lib.sfr"), "{}", diag.file);
    assert_eq!(diag.span.start.line, 2);
    assert_eq!(diag.snippet, "    return \"no\"");
}

#[test]
fn one_file_under_two_aliases_is_one_set_of_items() {
    let wrapper = "import \"land.sfr\" as plots\n\npub twice(p: &plots.Plot) -> int {\n    return 2 * plots.area(&p)\n}\n";
    let dir = project(
        "two-aliases",
        &[
            ("land.sfr", LAND),
            ("wrapper.sfr", wrapper),
            (
                "main.sfr",
                "import \"land.sfr\" as land\nimport \"wrapper.sfr\" as wrapper\n\nmain {\n    p := land.Plot(width: 2, depth: 3)\n    echo(wrapper.twice(&p))\n}\n",
            ),
        ],
    );
    assert_eq!(ok_output(&dir), "12\n");
}

#[test]
fn one_alias_in_two_files_for_two_different_files_keeps_them_apart() {
    // `util` in main.sfr is a/util.sfr; in lib.sfr it is b/util.sfr. A
    // multi-file library aliases its own helper files this way.
    let lib =
        "import \"b/util.sfr\" as util\n\npub value() -> int {\n    return util.value() * 10\n}\n";
    let dir = project(
        "same-alias",
        &[
            ("a/util.sfr", "pub value() -> int {\n    return 1\n}\n"),
            ("b/util.sfr", "pub value() -> int {\n    return 2\n}\n"),
            ("lib.sfr", lib),
            (
                "main.sfr",
                "import \"a/util.sfr\" as util\nimport \"lib.sfr\" as lib\n\nmain {\n    echo(util.value())\n    echo(lib.value())\n}\n",
            ),
        ],
    );
    assert_eq!(ok_output(&dir), "1\n20\n");
}

#[test]
fn a_plain_import_inside_a_library_joins_the_shared_namespace() {
    let lib = "import \"util.sfr\"\n\npub doubled() -> int {\n    return 2 * base()\n}\n";
    let dir = project(
        "nested-plain",
        &[
            ("util.sfr", "base() -> int {\n    return 21\n}\n"),
            ("lib.sfr", lib),
            (
                "main.sfr",
                "import \"lib.sfr\" as lib\n\nmain {\n    echo(lib.doubled())\n    echo(base())\n}\n",
            ),
        ],
    );
    assert_eq!(ok_output(&dir), "42\n21\n");
}

#[test]
fn pub_is_only_for_top_level_items_and_stays_a_name_elsewhere() {
    for (src, line) in [
        ("pub main {\n    echo(1)\n}\n", 1),
        ("pub impl Foo {\n}\nmain {\n}\n", 1),
        ("struct P {\n    pub x: int\n}\nmain {\n}\n", 2),
        ("struct P {\n    x: int\n}\nimpl P {\n    pub get(self: &P) -> int {\n        return self.x\n    }\n}\nmain {\n}\n", 5),
    ] {
        let report = check_source("main.sfr", src);
        let diag = report
            .diagnostics
            .iter()
            .find(|d| d.id == "SFR-E0005")
            .unwrap_or_else(|| panic!("{src}: {}", render_human(&report.diagnostics)));
        assert!(diag.message.contains("pub"), "{}", diag.message);
        assert_eq!(diag.span.start.line, line, "{src}");
    }
    // A function and a local named `pub`; `pub` items in the file you run.
    let src = "pub(x: int) -> int {\n    return x + 1\n}\n\npub struct P {\n    x: int\n}\n\npub const N := 2\n\nmain {\n    pub := pub(N)\n    echo(P(x: pub))\n}\n";
    let report = run_source("main.sfr", src);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "P(x: 3)\n");
}

#[test]
fn a_library_cannot_declare_a_built_in_type_either() {
    let dir = project(
        "builtin-type",
        &[
            ("lib.sfr", "pub struct Map {\n    n: int\n}\n"),
            (
                "main.sfr",
                "import \"lib.sfr\" as lib\n\nmain {\n    echo(1)\n}\n",
            ),
        ],
    );
    let diag = only(&check_main(&dir), "SFR-E0007");
    assert!(diag.file.ends_with("lib.sfr"), "{}", diag.file);
}

#[test]
fn tests_and_constants_of_a_library_work_through_the_alias() {
    let lib = "pub const SIZES := [1, 2, 3]\n\npub total() -> int {\n    mut n := 0\n    for s in SIZES {\n        n = n + s\n    }\n    return n\n}\n\ntest \"total adds the sizes\" {\n    assert_eq(total(), 6)\n}\n";
    let dir = project(
        "lib-tests",
        &[
            ("lib.sfr", lib),
            (
                "main.sfr",
                "import \"lib.sfr\" as lib\n\nconst MORE := lib.SIZES\n\ntest \"main sees the library\" {\n    assert_eq(len(MORE), 3)\n    assert_eq(lib.total(), 6)\n}\n",
            ),
        ],
    );
    let (path, source) = main_of(&dir);
    let report = test_source(&path, &source);
    assert!(report.ok, "{:?}", report);
    assert_eq!(report.passed, 2, "{:?}", report);
}

#[test]
fn the_formatter_keeps_aliases_pub_and_qualified_names() {
    let src = "\
import \"geo/shapes.sfr\" as shapes
import \"land.sfr\"

pub const LIMIT: int := 3

pub struct Pair[A, B] {
    a: A,
    b: B
}

pub enum Kind {
    One,
    Two(n: shapes.Circle)
}

pub trait Named {
    name(self: &Self) -> string
}

impl shapes.Area for Pair {
    area(self: &Pair[float, float]) -> float {
        return self.a * self.b
    }
}

pub sum[T: shapes.Area + Named](xs: &[T], m: Map[string, shapes.Shape]) -> shapes.Shape {
    s := shapes.Shape.Square(side: 1.0)
    c := shapes.Circle(r: shapes.PI)
    e := shapes.Shape.Empty
    return shapes.Shape.Round(r: shapes.area(&s))
}

main {
    echo(\"{shapes.PI}\")
}
";
    let formatted = format_source("main.sfr", src).expect("formats");
    assert_eq!(formatted, src);
    // `pub` and `as` written oddly come out canonical.
    let messy = "import   \"a.sfr\"   as   a\npub   struct P {\n    x: int\n}\nmain {\n}\n";
    assert_eq!(
        format_source("main.sfr", messy).unwrap(),
        "import \"a.sfr\" as a\npub struct P {\n    x: int\n}\nmain {\n}\n"
    );
}

#[test]
fn sfr_e0077_is_reported_through_sarfar_check_with_a_root() {
    let dir = two_libraries("root", "");
    let options = RunOptions {
        imports: Imports::Under(dir.clone()),
        ..RunOptions::default()
    };
    let report = check_source_with(
        "main.sfr",
        "import \"geo/shapes.sfr\" as shapes\n\nmain {\n    echo(shapes.helper())\n}\n",
        &options,
    );
    let diag = only(&report, "SFR-E0077");
    assert_eq!(diag.file, "main.sfr");
    // Without a root, nothing is read.
    let report = check_source_with(
        "main.sfr",
        "import \"geo/shapes.sfr\" as shapes\n\nmain {\n    echo(1)\n}\n",
        &RunOptions {
            imports: Imports::Denied,
            ..RunOptions::default()
        },
    );
    only(&report, "SFR-E0051");
}

// ------------------------- with editor buffers, @allow, method values, maps

/// Line and column (1-based) of the first `needle` in `src`, moved `offset`
/// characters into it.
fn pos_in(src: &str, needle: &str, offset: u32) -> (u32, u32) {
    let index = src.find(needle).unwrap_or_else(|| panic!("`{needle}`"));
    let before = &src[..index];
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() as u32 + 1;
    (line, column + offset)
}

#[test]
fn an_unsaved_file_imported_with_an_alias_is_read_from_its_buffer() {
    // v0.47: the language server reads an imported file that is open from
    // the editor's text, saved or not. The alias pass runs on that text.
    let main = "\
import \"geo/shapes.sfr\" as shapes

main {
    s := shapes.Shape.Square(side: 3.0)
    echo(shapes.area(&s))
    c := shapes.Circle.unit()
    echo(c.r)
}
";
    let dir = project("ns-unsaved", &[("main.sfr", main)]);
    // The library paths are compared below, so the directory is resolved
    // first (on macOS the temporary directory is behind a link).
    let dir = sarfarc::paths::canonicalize(&dir).unwrap();
    let main_path = dir.join("main.sfr").to_str().unwrap().to_string();
    let lib = dir
        .join("geo")
        .join("shapes.sfr")
        .to_str()
        .unwrap()
        .to_string();
    let open = vec![(lib.clone(), SHAPES.to_string())];
    let (report, files) = sarfarc::check_source_open(&main_path, main, &open);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(files, [main_path.clone(), lib.clone()]);
    // `check` and `run` read the disk only.
    only(&check_source(&main_path, main), "SFR-E0051");
    // Through the alias, an item of the buffer that is not `pub`.
    let private = main.replace("echo(c.r)", "echo(shapes.helper())");
    let (report, _) = sarfarc::check_source_open(&main_path, &private, &open);
    let diag = only(&report, "SFR-E0077");
    assert_eq!(
        (diag.file.as_str(), diag.span.start.line),
        (main_path.as_str(), 7)
    );
    // An error inside the buffer points at the buffer's own line.
    let broken = SHAPES.replace("return 7", "return \"seven\"");
    let (report, _) =
        sarfarc::check_source_open(&main_path, main, &[(lib.clone(), broken.clone())]);
    let diag = only(&report, "SFR-E0008");
    assert_eq!(diag.file, lib);
    assert_eq!(diag.snippet, "    return \"seven\"");
    // Navigation reads the buffer too: `area` in `shapes.area` is the
    // library's, hover names its type through the alias, and completion
    // after `shapes.` offers the buffer's `pub` items only.
    let (line, column) = pos_in(main, "shapes.area", 7);
    let found =
        sarfarc::definition_at_open(&main_path, main, line, column, &open).expect("a definition");
    assert_eq!(found.file, lib);
    assert_eq!(found.span.start.line, pos_in(SHAPES, "pub area", 0).0);
    assert!(sarfarc::definition_at(&main_path, main, line, column).is_none());
    let (line, column) = pos_in(main, "echo(c.r)", 5);
    let (_, ty) = sarfarc::type_at_open(&main_path, main, line, column, &open).expect("a type");
    assert_eq!(ty, "shapes.Circle");
    let typing = main.replace("echo(c.r)", "x := shapes.");
    let (line, column) = pos_in(&typing, "x := shapes.", 12);
    let mut labels: Vec<String> =
        sarfarc::completions_at_open(&main_path, &typing, line, column, &open)
            .into_iter()
            .map(|c| c.label)
            .collect();
    labels.sort();
    assert_eq!(
        labels,
        [
            "Area",
            "Circle",
            "PI",
            "Shape",
            "area",
            "biggest",
            "uses_helper"
        ]
    );
    let _ = fs::remove_dir_all(dir);
}

const READER: &str = "\
@allow(read: \"data/\")

pub first_line(path: string) -> string {
    return trim(read_file(path).unwrap_or(\"refused\"))
}
";

#[test]
fn a_library_imported_with_an_alias_keeps_its_own_allow_lines() {
    // v0.52: every file declares what its own code uses, and the file you
    // run covers its imports' declarations. An alias changes neither.
    let main = "\
import \"io/reader.sfr\" as reader

@allow(read: \"data/\")

main {
    echo(reader.first_line(args()[0]))
    echo(reader.first_line(args()[1]))
}
";
    let dir = project(
        "ns-allow",
        &[
            ("io/reader.sfr", READER),
            ("data/in.txt", "hello\n"),
            ("secret.txt", "no\n"),
            ("main.sfr", main),
        ],
    );
    let main_path = dir.join("main.sfr").to_str().unwrap().to_string();
    assert!(check_main(&dir).ok);
    // Not granted: nothing runs.
    let report = run_main(&dir);
    assert_eq!(report.diagnostics[0].id, "SFR-E0076");
    assert_eq!(report.stdout, "");
    // A wider grant is narrowed to the declaration, also for the library.
    let options = RunOptions {
        read: sarfarc::Access::Everywhere,
        args: ["data/in.txt", "secret.txt"]
            .iter()
            .map(|file| dir.join(file).to_str().unwrap().to_string())
            .collect(),
        ..RunOptions::default()
    };
    let report = sarfarc::run_source_with(&main_path, main, &options);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "hello\nrefused\n");
    // The file you run must cover the library's declaration.
    let bare = main.replace("@allow(read: \"data/\")\n\n", "");
    let diag = only(&check_source(&main_path, &bare), "SFR-E0075");
    assert!(diag.file.ends_with("reader.sfr"), "{diag:?}");
    assert!(diag.message.contains("not covered"), "{}", diag.message);
    // The main file's declaration does not stand in for the library's own.
    fs::write(
        dir.join("io/reader.sfr"),
        READER.replace("@allow(read: \"data/\")\n\n", ""),
    )
    .unwrap();
    let report = check_main(&dir);
    let calls: Vec<_> = report
        .diagnostics
        .iter()
        .filter(|d| d.file.ends_with("reader.sfr"))
        .collect();
    assert_eq!(calls.len(), 1, "{}", render_human(&report.diagnostics));
    assert_eq!(calls[0].id, "SFR-E0075");
    assert!(
        calls[0].message.contains("without declaring"),
        "{}",
        calls[0].message
    );
    // `check` lists the declarations of the file you run.
    fs::write(dir.join("io/reader.sfr"), READER).unwrap();
    let listed = check_main(&dir).capabilities;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].dir.as_deref(), Some("data/"));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn method_values_are_named_through_the_alias() {
    // v0.50: `Type.method` is a value; through an alias, `shapes.Circle.area`.
    let dir = two_libraries(
        "method-values",
        "\
import \"geo/shapes.sfr\" as shapes

main {
    make := shapes.Circle.unit
    area := shapes.Circle.area
    c := make()
    echo(area(&c))
    circles := [shapes.Circle(r: 1.0), shapes.Circle(r: 2.0)]
    echo(map(&circles, shapes.Circle.area))
    measure := shapes.area
    square := shapes.Shape.Square(side: 2.0)
    echo(measure(&square))
}
",
    );
    assert_eq!(ok_output(&dir), "3.0\n[3.0, 12.0]\n4.0\n");
    // A bound method is a value since v0.65; an associated function taken
    // from a value is SFR-E0073, and its fix writes the alias in this file.
    let (path, _) = main_of(&dir);
    let source = "\
import \"geo/shapes.sfr\" as shapes

main {
    c := shapes.Circle.unit()
    f := c.area
    echo(f())
    g := c.unit
}
";
    let diag = only(&check_source(&path, source), "SFR-E0073");
    let fix = diag.suggested_fix.unwrap();
    assert!(fix.contains("`shapes.Circle.unit`"), "{fix}");
}

#[test]
fn a_fix_inside_a_library_writes_its_items_as_the_library_does() {
    // Messages name a library's items through the alias, but a suggested
    // fix is an edit to the library, where the alias is not a name.
    let library = "\
pub struct Circle {
    r: float
}

pub enum Shape {
    Round(c: Circle),
    Empty
}

impl Circle {
    area(self: &Circle) -> float {
        return 3.0 * self.r * self.r
    }
}

impl Circle {
    unit() -> Circle {
        return Circle(r: 1.0)
    }
}

pub bad(c: Circle) -> float {
    f := c.unit
    g := Circle.unit().area
    e: Shape := Shape.Round
    return Circle.nope(c)
}
";
    let dir = project(
        "ns-fix",
        &[
            ("lib.sfr", library),
            (
                "main.sfr",
                "import \"lib.sfr\" as geo\n\nmain {\n    echo(geo.Shape.Empty)\n}\n",
            ),
        ],
    );
    let report = check_main(&dir);
    let found: Vec<(&str, &str, &str)> = report
        .diagnostics
        .iter()
        .map(|d| {
            (
                d.id.as_str(),
                d.message.as_str(),
                d.suggested_fix.as_deref().unwrap_or(""),
            )
        })
        .collect();
    assert_eq!(found.len(), 4, "{found:?}");
    assert_eq!(found[0].0, "SFR-E0073");
    assert!(found[0].1.contains("`geo.Circle.unit`"), "{}", found[0].1);
    assert!(found[0].2.contains("`Circle.unit`"), "{}", found[0].2);
    assert!(!found[0].2.contains("geo."), "{}", found[0].2);
    // v0.65: a bound method's receiver must be a local.
    assert_eq!(found[1].0, "SFR-E0091");
    assert!(
        found[1].2.contains("`r := Circle.unit()`"),
        "{}",
        found[1].2
    );
    assert!(
        found[2].2.contains("`Shape.Round(c: ...)`"),
        "{}",
        found[2].2
    );
    assert!(!found[2].2.contains("geo."), "{}", found[2].2);
    assert!(
        found[3].2.contains("`impl Circle { ... }`"),
        "{}",
        found[3].2
    );
    for (_, _, fix) in &found {
        assert!(!fix.contains("geo."), "{fix}");
    }
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_mut_map_loop_changes_values_of_an_aliased_type() {
    // v0.51: `for key, value in &mut m`, with values whose type is reached
    // through an alias, in the program and in a library function it calls.
    let dir = project(
        "ns-map-loop",
        &[
            ("geo/shapes.sfr", SHAPES),
            (
                "grow.sfr",
                "\
import \"geo/shapes.sfr\" as shapes

pub every(m: &mut Map[string, shapes.Circle], by: float) -> int {
    for name, c in &mut m {
        c.r = c.r * by
    }
    return m.len()
}
",
            ),
            (
                "main.sfr",
                "\
import \"geo/shapes.sfr\" as shapes
import \"grow.sfr\" as grow

main {
    mut m := {\"b\": shapes.Circle(r: 2.0), \"a\": shapes.Circle.unit()}
    for name, c in &mut m {
        c.r = c.r + 1.0
    }
    echo(grow.every(&mut m, 10.0))
    echo(m)
    for name, c in &m {
        echo(\"{name}: {c.area()}\")
    }
}
",
            ),
        ],
    );
    assert_eq!(
        ok_output(&dir),
        "2\n{\"a\": Circle(r: 20.0), \"b\": Circle(r: 30.0)}\na: 1200.0\nb: 2700.0\n"
    );
    let _ = fs::remove_dir_all(dir);
}
