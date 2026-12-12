//! v0.60: importing single names, `import "geo/shapes.sfr" (area, Circle)`,
//! and re-exports, `pub import "inner.sfr" (area)`.

use std::fs;
use std::path::{Path, PathBuf};

use sarfarc::{
    check_source, check_source_with, format_source, render_human, run_source, Imports, Report,
    RunOptions,
};

fn project(label: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-single-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    write(&dir, files);
    sarfarc::paths::canonicalize(&dir).unwrap()
}

fn write(dir: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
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

    grow(self: &Circle, by: float) -> Circle {
        return Circle(r: self.r + by)
    }
}

pub area(s: &Shape) -> float {
    return match s {
        Round(r) { PI * r * r }
        Square(side) { side * side }
        Empty { helper() }
    }
}

pub total(shapes: &[Shape]) -> float {
    mut sum := 0.0
    for s in &shapes {
        sum = sum + area(&s)
    }
    return sum
}

helper() -> float {
    return 0.0
}
";

fn with_shapes(label: &str, main: &str) -> PathBuf {
    project(label, &[("geo/shapes.sfr", SHAPES), ("main.sfr", main)])
}

#[test]
fn single_names_are_used_by_their_bare_names() {
    let dir = with_shapes(
        "bare",
        "\
import \"geo/shapes.sfr\" (area, Circle, Shape, PI, Area)

main {
    c: Circle := Circle(r: 2.0)
    s := Shape.Square(side: 1.5)
    parts: [Shape] := [Shape.Round(r: 1.0), s, Shape.Empty]
    for part in &parts {
        echo(area(&part))
    }
    echo(PI)
    echo(c.area())
    echo(Circle.unit().grow(1.0))
    echo(c.r)
    match Shape.Round(r: 2.0) {
        Round(r) { echo(\"round {r}\") }
        else { echo(\"other\") }
    }
}
",
    );
    assert_eq!(
        ok_output(&dir),
        "3.0\n2.25\n0.0\n3.0\n12.0\nCircle(r: 2.0)\n2.0\nround 2.0\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_file_imported_only_by_single_names_keeps_its_own_namespace() {
    // The program declares its own `helper` and `total`: shapes.sfr's do not
    // clash with them, and what is not listed is not a name here.
    let dir = with_shapes(
        "own",
        "\
import \"geo/shapes.sfr\" (area, Shape)

helper() -> int {
    return 41
}

total(n: int) -> int {
    return n + 1
}

main {
    s := Shape.Square(side: 2.0)
    echo(area(&s))
    echo(total(helper()))
}
",
    );
    assert_eq!(ok_output(&dir), "4.0\n42\n");
    let report = check_source(
        dir.join("main.sfr").to_str().unwrap(),
        "import \"geo/shapes.sfr\" (area)\n\nmain {\n    echo(PI)\n}\n",
    );
    only(&report, "SFR-E0006");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn as_gives_an_imported_name_another_name() {
    let dir = with_shapes(
        "rename",
        "\
import \"geo/shapes.sfr\" (area as shape_area, Shape as Form, Circle)

area(x: int) -> int {
    return x * x
}

main {
    sq := Form.Square(side: 3.0)
    echo(shape_area(&sq))
    echo(area(3))
    f: Form := Form.Empty
    echo(f)
}
",
    );
    // Printed values keep the declared name.
    assert_eq!(ok_output(&dir), "9.0\n9\nShape.Empty\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_list_may_follow_an_alias() {
    let dir = with_shapes(
        "alias",
        "\
import \"geo/shapes.sfr\" as shapes (area)

main {
    s := shapes.Shape.Square(side: 2.0)
    echo(area(&s))
    echo(shapes.area(&s))
    echo(shapes.PI)
}
",
    );
    assert_eq!(ok_output(&dir), "4.0\n4.0\n3.0\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_name_that_is_not_pub_is_sfr_e0077_and_an_unknown_one_sfr_e0006() {
    let dir = with_shapes(
        "vis",
        "import \"geo/shapes.sfr\" (helper)\n\nmain {\n    echo(helper())\n}\n",
    );
    let diag = only(&check_main(&dir), "SFR-E0077");
    assert!(diag.file.ends_with("main.sfr"), "{diag:?}");
    assert_eq!((diag.span.start.line, diag.span.start.column), (1, 26));
    assert!(
        diag.message.contains("`helper` is not `pub`"),
        "{}",
        diag.message
    );
    fs::write(
        dir.join("main.sfr"),
        "import \"geo/shapes.sfr\" (aera)\n\nmain {\n    echo(1)\n}\n",
    )
    .unwrap();
    let diag = only(&check_main(&dir), "SFR-E0006");
    assert!(
        diag.message.contains("declares no `aera`"),
        "{}",
        diag.message
    );
    let fix = diag.suggested_fix.unwrap();
    assert!(
        fix.contains("`Area`, `Circle`, `PI`, `Shape`, `area`, `total`"),
        "{fix}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn imported_names_that_clash_are_sfr_e0085() {
    let dir = project(
        "clash",
        &[
            ("geo/shapes.sfr", SHAPES),
            ("land.sfr", "pub area(n: int) -> int {\n    return n\n}\n"),
            ("main.sfr", "main {\n}\n"),
        ],
    );
    let main = dir.join("main.sfr").to_str().unwrap().to_string();
    let clash = |source: &str| {
        let report = check_source(&main, source);
        let diag = only(&report, "SFR-E0085");
        (diag.message, diag.suggested_fix.unwrap_or_default())
    };
    // With an item of the file.
    let (message, fix) = clash(
        "import \"geo/shapes.sfr\" (area)\n\narea() -> int {\n    return 1\n}\n\nmain {\n}\n",
    );
    assert!(message.contains("`area` is already"), "{message}");
    assert!(fix.contains("area as"), "{fix}");
    // With a name another import brings.
    let (message, _) =
        clash("import \"geo/shapes.sfr\" (area)\nimport \"land.sfr\" (area)\n\nmain {\n}\n");
    assert!(message.contains("`area`"), "{message}");
    // With a built-in function or type.
    clash("import \"geo/shapes.sfr\" (area as len)\n\nmain {\n}\n");
    clash("import \"geo/shapes.sfr\" (Circle as Map)\n\nmain {\n}\n");
    // In the shared namespace, with an item another file declares there.
    let (message, _) =
        clash("import \"land.sfr\"\nimport \"geo/shapes.sfr\" (area)\n\nmain {\n}\n");
    assert!(message.contains("of this program"), "{message}");
    // With an alias of the file.
    clash("import \"land.sfr\" as land\nimport \"geo/shapes.sfr\" (area as land)\n\nmain {\n}\n");
    // The same item twice is one name.
    let report = check_source(
        &main,
        "import \"geo/shapes.sfr\" (area)\nimport \"geo/shapes.sfr\" (area, PI)\n\nmain {\n    echo(PI)\n}\n",
    );
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    // A local hides an imported name, as it hides an item.
    let report = check_source(
        &main,
        "import \"geo/shapes.sfr\" (PI)\n\nmain {\n    PI := 1\n    echo(PI + 1)\n}\n",
    );
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_library_may_import_names_that_the_program_also_declares() {
    // In a file imported only by name or alias, imported names hide the
    // shared namespace's, as its own items do.
    let lib = "\
import \"geo/shapes.sfr\" (area, Shape)

pub doubled(side: float) -> float {
    s := Shape.Square(side: side)
    return 2.0 * area(&s)
}
";
    let dir = project(
        "library",
        &[
            ("geo/shapes.sfr", SHAPES),
            ("lib.sfr", lib),
            (
                "main.sfr",
                "import \"lib.sfr\" (doubled)\n\narea() -> int {\n    return 5\n}\n\nmain {\n    echo(doubled(3.0))\n    echo(area())\n}\n",
            ),
        ],
    );
    assert_eq!(ok_output(&dir), "18.0\n5\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn traits_trait_objects_methods_and_method_values_come_with_their_names() {
    let dir = with_shapes(
        "traits",
        "\
import \"geo/shapes.sfr\" (Area, Circle)

struct Square {
    side: float
}

impl Area for Square {
    area(self: &Square) -> float {
        return self.side * self.side
    }
}

biggest[T: Area](xs: &[T]) -> float {
    mut best := 0.0
    for x in &xs {
        if x.area() > best {
            best = x.area()
        }
    }
    return best
}

main {
    all: [dyn Area] := [Circle(r: 1.0), Square(side: 3.0)]
    for a in &all {
        echo(a.area())
    }
    cs := [Circle(r: 1.0), Circle(r: 2.0)]
    echo(biggest(&cs))
    echo(map(&cs, Circle.area))
    make := Circle.unit
    echo(make())
}
",
    );
    assert_eq!(
        ok_output(&dir),
        "3.0\n9.0\n12.0\n[3.0, 12.0]\nCircle(r: 1.0)\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn diagnostics_name_an_imported_item_as_the_file_names_it() {
    let dir = with_shapes(
        "messages",
        "import \"geo/shapes.sfr\" (Circle)\n\nmain {\n    x: int := Circle(r: 1.0)\n    echo(x)\n}\n",
    );
    // Since v0.64 by the name the file uses, not by its file's (`shapes.`).
    let diag = only(&check_main(&dir), "SFR-E0008");
    assert_eq!(
        diag.message,
        "type mismatch: expected `int`, found `Circle`"
    );
    // A fix is an edit to this file, so it writes the name the file uses.
    fs::write(
        dir.join("main.sfr"),
        "import \"geo/shapes.sfr\" (Circle as Disc)\n\nmain {\n    c := Disc(r: 1.0)\n    c.nope()\n}\n",
    )
    .unwrap();
    let diag = only(&check_main(&dir), "SFR-E0040");
    assert!(diag.message.contains("`Disc`"), "{}", diag.message);
    assert!(!diag.message.contains("shapes."), "{}", diag.message);
    let fix = diag.suggested_fix.unwrap();
    assert!(fix.contains("impl Disc {"), "{fix}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn ownership_is_unchanged_for_imported_types() {
    let dir = with_shapes(
        "moves",
        "import \"geo/shapes.sfr\" (Circle)\n\nmain {\n    c := Circle(r: 1.0)\n    d := c\n    echo(c)\n    echo(d)\n}\n",
    );
    only(&check_main(&dir), "SFR-E0028");
    let _ = fs::remove_dir_all(dir);
}

// ------------------------------------------------------------ re-exports

const INNER: &str = "\
pub struct Circle {
    r: float
}

pub area(c: &Circle) -> float {
    return 3.0 * c.r * c.r
}

secret() -> int {
    return 1
}
";

const LIB: &str = "\
pub import \"inner.sfr\" (area, Circle as Disc)

pub unit() -> Disc {
    return Disc(r: 1.0)
}
";

#[test]
fn a_re_export_is_part_of_the_library_pub_items() {
    let dir = project(
        "reexport",
        &[
            ("inner.sfr", INNER),
            ("lib.sfr", LIB),
            (
                "main.sfr",
                "\
import \"lib.sfr\" as lib
import \"lib.sfr\" (Disc, area as disc_area)

main {
    d: lib.Disc := lib.Disc(r: 2.0)
    echo(lib.area(&d))
    u := lib.unit()
    echo(disc_area(&u))
    e: Disc := Disc(r: 1.0)
    echo(e)
}
",
            ),
        ],
    );
    assert_eq!(ok_output(&dir), "12.0\n3.0\nCircle(r: 1.0)\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn re_exports_chain_through_several_libraries() {
    let dir = project(
        "chain",
        &[
            ("inner.sfr", INNER),
            ("mid.sfr", "pub import \"inner.sfr\" (area, Circle)\n"),
            ("outer.sfr", "pub import \"mid.sfr\" (area as size, Circle)\n"),
            (
                "main.sfr",
                "import \"outer.sfr\" (size, Circle)\n\nmain {\n    c := Circle(r: 1.0)\n    echo(size(&c))\n}\n",
            ),
        ],
    );
    assert_eq!(ok_output(&dir), "3.0\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_plain_import_does_not_make_a_re_export_a_bare_name() {
    // A plain import joins the file's own items to the shared namespace;
    // names it imports stay its own.
    let dir = project(
        "plain",
        &[
            ("inner.sfr", INNER),
            ("lib.sfr", LIB),
            (
                "main.sfr",
                "import \"lib.sfr\"\n\nmain {\n    u := unit()\n    echo(area(&u))\n}\n",
            ),
        ],
    );
    let report = check_main(&dir);
    let diag = &report.diagnostics[0];
    assert_eq!(
        diag.id,
        "SFR-E0006",
        "{}",
        render_human(&report.diagnostics)
    );
    assert!(diag.message.contains("`area`"), "{}", diag.message);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn re_export_problems_are_sfr_e0077_and_sfr_e0086() {
    let dir = project(
        "reexport-bad",
        &[
            ("inner.sfr", INNER),
            ("lib.sfr", "pub import \"inner.sfr\" (secret)\n"),
            ("a.sfr", "pub import \"b.sfr\" (x)\n"),
            ("b.sfr", "pub import \"a.sfr\" (x)\n"),
            ("main.sfr", "main {\n}\n"),
        ],
    );
    let main = dir.join("main.sfr").to_str().unwrap().to_string();
    // Re-exporting what is not `pub`.
    let report = check_source(&main, "import \"lib.sfr\" as lib\n\nmain {\n}\n");
    let diag = only(&report, "SFR-E0077");
    assert!(diag.file.ends_with("lib.sfr"), "{diag:?}");
    // A cycle: each re-export is reported.
    let report = check_source(&main, "import \"a.sfr\" (x)\n\nmain {\n}\n");
    let ids: Vec<&str> = report.diagnostics.iter().map(|d| d.id.as_str()).collect();
    assert!(
        ids.iter().all(|id| *id == "SFR-E0086") && ids.len() == 2,
        "{}",
        render_human(&report.diagnostics)
    );
    assert!(report.diagnostics[0].message.contains("cycle"));
    // `pub` before an import without a list.
    for source in [
        "pub import \"inner.sfr\" as inner\n\nmain {\n}\n",
        "pub import \"inner.sfr\"\n\nmain {\n}\n",
    ] {
        let diag = only(&check_source(&main, source), "SFR-E0086");
        assert!(
            diag.message.contains("re-exports the names it lists"),
            "{}",
            diag.message
        );
    }
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_list_is_one_or_more_names() {
    for source in [
        "import \"x.sfr\" ()\n\nmain {\n}\n",
        "import \"x.sfr\" (a,, b)\n\nmain {\n}\n",
        "import \"x.sfr\" (a as)\n\nmain {\n}\n",
        "import \"x.sfr\" (a b)\n\nmain {\n}\n",
    ] {
        let report = check_source("main.sfr", source);
        assert_eq!(report.diagnostics[0].id, "SFR-E0005", "{source}");
    }
}

#[test]
fn the_formatter_keeps_lists_in_their_order() {
    let src = "\
pub import \"inner.sfr\" (area, Circle as Disc)
import \"geo/shapes.sfr\" as shapes (total, Shape)
import \"land.sfr\" // the land

main {
    echo(1)
}
";
    assert_eq!(format_source("main.sfr", src).unwrap(), src);
    // A list over several lines comes out on one, as written otherwise.
    let messy = "import   \"a.sfr\"  (  zeta ,\n    alpha   as  a,\n)\n\nmain {\n}\n";
    assert_eq!(
        format_source("main.sfr", messy).unwrap(),
        "import \"a.sfr\" (zeta, alpha as a)\n\nmain {\n}\n"
    );
    // A comment inside such a list is kept, above it.
    let commented =
        "import \"a.sfr\" ( // first\n    zeta, // the last\n    alpha\n)\n\nmain {\n}\n";
    assert_eq!(
        format_source("main.sfr", commented).unwrap(),
        "// the last\nimport \"a.sfr\" (zeta, alpha) // first\n\nmain {\n}\n"
    );
}

#[test]
fn a_library_imported_by_name_keeps_its_own_allow_lines() {
    let reader = "\
@allow(read: \"data/\")

pub first_line(path: string) -> string {
    return trim(read_file(path).unwrap_or(\"refused\"))
}
";
    let main =
        "import \"io/reader.sfr\" (first_line)\n\nmain {\n    echo(first_line(args()[0]))\n}\n";
    let dir = project("allow", &[("io/reader.sfr", reader), ("main.sfr", main)]);
    let diag = only(&check_main(&dir), "SFR-E0075");
    assert!(diag.file.ends_with("reader.sfr"), "{diag:?}");
    fs::write(
        dir.join("main.sfr"),
        format!("@allow(read: \"data/\")\n\n{main}"),
    )
    .unwrap();
    let report = check_main(&dir);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn single_names_work_from_a_dependency() {
    let manifest = |name: &str, deps: &str| {
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n{deps}")
    };
    let dir = project(
        "dep",
        &[
            ("geo/sarfar.toml", &manifest("geo", "")),
            ("geo/shapes.sfr", SHAPES),
            (
                "app/sarfar.toml",
                &manifest("app", "\n[dependencies]\ngeo = { path = \"../geo\" }\n"),
            ),
            (
                "app/main.sfr",
                "import \"geo:shapes.sfr\" (area, Shape)\n\nmain {\n    s := Shape.Square(side: 2.0)\n    echo(area(&s))\n}\n",
            ),
        ],
    );
    assert_eq!(ok_output(&dir.join("app")), "4.0\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn new_ids_are_reported_through_a_root() {
    let dir = with_shapes("root", "main {\n}\n");
    let options = RunOptions {
        imports: Imports::Under(dir.clone()),
        ..RunOptions::default()
    };
    let report = check_source_with(
        "main.sfr",
        "import \"geo/shapes.sfr\" (area)\n\narea() -> int {\n    return 1\n}\n\nmain {\n}\n",
        &options,
    );
    let diag = only(&report, "SFR-E0085");
    assert_eq!(diag.file, "main.sfr");
    let _ = fs::remove_dir_all(dir);
}

// ------------------------------------- with v0.56, v0.57, v0.58, and v0.59
//
// Added at integration.

const RANGE_INNER: &str = "pub const WEEK := 1..=7\n\npub trait Named {\n    name(self: &Self) -> string\n}\n\npub total(xs: &[dyn Named]) -> int {\n    return len(xs)\n}\n";

const RANGE_APP: &str = "import \"geo:lib.sfr\" (DAYS, Named, total)\n\nstruct P {\n    n: string\n}\n\nimpl Named for P {\n    name(self: &P) -> string {\n        return clone(self.n)\n    }\n}\n\nmain {\n    echo(DAYS)\n    echo(len(step(DAYS, 2)))\n    xs: [dyn Named] := [P(n: \"a\"), P(n: \"b\")]\n    echo(total(&xs))\n    echo(map(&xs, fn(x) { x.name() }))\n}\n";

/// A package `app` that lists names a dependency `geo` re-exports from its
/// own `inner.sfr`.
fn app_and_reexporting_geo(label: &str, app: &str) -> PathBuf {
    project(
        label,
        &[
            ("geo/sarfar.toml", "[package]\nname = \"geo\"\nversion = \"0.1.0\"\n"),
            ("geo/inner.sfr", RANGE_INNER),
            (
                "geo/lib.sfr",
                "pub import \"inner.sfr\" (WEEK as DAYS, Named, total)\n",
            ),
            (
                "app/sarfar.toml",
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\ngeo = { path = \"../geo\" }\n",
            ),
            ("app/main.sfr", app),
        ],
    )
}

#[test]
fn a_dependency_re_exports_a_range_constant_and_a_trait_used_as_dyn() {
    let dir = app_and_reexporting_geo("dyn-range", RANGE_APP);
    assert_eq!(ok_output(&dir.join("app")), "1..=7\n4\n2\n[\"a\", \"b\"]\n");
    // `range` and `dyn` stay what they are under the new name: a range
    // implements no trait, even one listed by name.
    let bad = "import \"geo:lib.sfr\" (DAYS, Named)\n\nmain {\n    n: dyn Named := DAYS\n}\n";
    write(&dir, &[("app/main.sfr", bad)]);
    only(&check_main(&dir.join("app")), "SFR-E0008");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn signature_help_and_symbols_know_listed_and_renamed_names() {
    let dir = app_and_reexporting_geo("signature", RANGE_APP);
    let main = dir.join("app").join("main.sfr");
    let path = main.to_str().unwrap().to_string();
    // Signature help on a listed function, and on one renamed in the list.
    let at = |src: &str, needle: &str| {
        let index = src.find(needle).unwrap() + needle.len();
        let before = &src[..index];
        let line = before.matches('\n').count() as u32 + 1;
        let col = before.rsplit('\n').next().unwrap().chars().count() as u32 + 1;
        sarfarc::signature_help_at(&path, src, line, col).map(|h| h.label)
    };
    // A type from a file imported only with lists is named with that
    // file's name as its prefix, as in messages (`inner.Named`).
    assert_eq!(
        at(RANGE_APP, "echo(total(").as_deref(),
        Some("total(xs: &[dyn inner.Named]) -> int")
    );
    let renamed = RANGE_APP
        .replace("(DAYS, Named, total)", "(DAYS, Named, total as tally)")
        .replace("echo(total(&xs))", "echo(tally(&xs))");
    assert_eq!(
        at(&renamed, "echo(tally(").as_deref(),
        Some("tally(xs: &[dyn inner.Named]) -> int")
    );
    // A prelude function's name is taken: `total as count` is SFR-E0085.
    let prelude = renamed.replace("tally", "count");
    let report = check_source(&path, &prelude);
    assert!(
        report.diagnostics.iter().any(|d| d.id == "SFR-E0085"),
        "{}",
        render_human(&report.diagnostics)
    );
    // The outline lists the import with its names; workspace symbols find
    // the dependency's items under the package root.
    let symbols = sarfarc::file_symbols_open(&path, RANGE_APP, &[]).unwrap();
    assert_eq!(
        symbols[0].signature,
        "import \"geo:lib.sfr\" (DAYS, Named, total)"
    );
    let found: Vec<(String, String)> =
        sarfarc::workspace_symbols("WEEK", std::slice::from_ref(&dir), &[])
            .into_iter()
            .map(|s| (s.name, s.file))
            .collect();
    let inner = dir.join("geo").join("inner.sfr").display().to_string();
    assert_eq!(found, [("WEEK".to_string(), inner)]);
    let _ = fs::remove_dir_all(dir);
}
