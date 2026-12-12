//! v0.20: `import "file.sfr"` across several files.

use std::fs;
use std::path::{Path, PathBuf};

use sarfarc::{
    check_source, check_source_with, format_source, render_human, run_source, run_source_with,
    test_source_with, Imports, RunOptions,
};

fn project(label: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-import-{label}-{}-{}",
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

/// `path` inside a SARFAR string literal: a Windows path's `\` escaped.
fn lit(path: &Path) -> String {
    path.display().to_string().replace('\\', "\\\\")
}

fn run_main(dir: &Path) -> sarfarc::Report {
    let main = dir.join("main.sfr");
    let source = fs::read_to_string(&main).unwrap();
    run_source(main.to_str().unwrap(), &source)
}

fn check_main(dir: &Path) -> sarfarc::Report {
    let main = dir.join("main.sfr");
    let source = fs::read_to_string(&main).unwrap();
    check_source(main.to_str().unwrap(), &source)
}

const GEO: &str = "\
struct Point {
    x: int,
    y: int
}

impl Point {
    dist2(self: &Point) -> int {
        return self.x * self.x + self.y * self.y
    }
}

origin() -> Point {
    return Point(x: 0, y: 0)
}
";

#[test]
fn an_imported_file_provides_its_items() {
    let dir = project(
        "basic",
        &[
            ("geo.sfr", GEO),
            (
                "main.sfr",
                "import \"geo.sfr\"\n\nmain {\n    p := Point(x: 3, y: 4)\n    echo(p.dist2())\n    echo(origin())\n}\n",
            ),
        ],
    );
    let report = run_main(&dir);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "25\nPoint(x: 0, y: 0)\n");
}

#[test]
fn each_file_is_loaded_once_through_chains_diamonds_and_cycles() {
    let dir = project(
        "diamond",
        &[
            ("lib/base.sfr", "base() -> int {\n    return 1\n}\n"),
            ("lib/left.sfr", "import \"base.sfr\"\nleft() -> int {\n    return base() + 10\n}\n"),
            ("lib/right.sfr", "import \"base.sfr\"\nimport \"left.sfr\"\nright() -> int {\n    return base() + 100\n}\n"),
            (
                "main.sfr",
                "import \"lib/left.sfr\"\nimport \"lib/right.sfr\"\n\nmain {\n    echo(left() + right())\n}\n",
            ),
        ],
    );
    let report = run_main(&dir);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "112\n");
}

#[test]
fn a_missing_file_or_an_imported_main_is_an_error() {
    let dir = project(
        "missing",
        &[("main.sfr", "import \"nope.sfr\"\nmain {\n}\n")],
    );
    let report = check_main(&dir);
    let diag = report
        .diagnostics
        .iter()
        .find(|d| d.id == "SFR-E0051")
        .unwrap_or_else(|| panic!("{}", render_human(&report.diagnostics)));
    assert!(diag.message.contains("nope.sfr"), "{}", diag.message);

    let dir = project(
        "main",
        &[
            ("other.sfr", "main {\n    echo(1)\n}\n"),
            ("main.sfr", "import \"other.sfr\"\nmain {\n}\n"),
        ],
    );
    assert!(check_main(&dir)
        .diagnostics
        .iter()
        .any(|d| d.id == "SFR-E0051"));
}

#[test]
fn errors_point_into_the_file_they_are_in() {
    let dir = project(
        "where",
        &[
            (
                "util.sfr",
                "// helpers\n\nbad() -> int {\n    return \"text\"\n}\n",
            ),
            (
                "main.sfr",
                "import \"util.sfr\"\nmain {\n    echo(bad())\n}\n",
            ),
        ],
    );
    let report = check_main(&dir);
    let diag = report
        .diagnostics
        .iter()
        .find(|d| d.id == "SFR-E0008")
        .unwrap_or_else(|| panic!("{}", render_human(&report.diagnostics)));
    assert!(diag.file.ends_with("util.sfr"), "{}", diag.file);
    assert_eq!(diag.span.start.line, 4);
    assert_eq!(diag.snippet, "    return \"text\"");

    // A run-time error inside an imported function too.
    let dir = project(
        "runtime",
        &[
            ("math.sfr", "half(n: int) -> int {\n    return 10 / n\n}\n"),
            (
                "main.sfr",
                "import \"math.sfr\"\nmain {\n    echo(half(0))\n}\n",
            ),
        ],
    );
    let report = run_main(&dir);
    let diag = report
        .diagnostics
        .iter()
        .find(|d| d.id == "SFR-E0019")
        .unwrap_or_else(|| panic!("{}", render_human(&report.diagnostics)));
    assert!(diag.file.ends_with("math.sfr"), "{}", diag.file);
    assert_eq!(diag.span.start.line, 2);

    // And a syntax error.
    let dir = project(
        "syntax",
        &[
            ("broken.sfr", "f() -> int {\n    return (1\n}\n"),
            ("main.sfr", "import \"broken.sfr\"\nmain {\n}\n"),
        ],
    );
    let report = check_main(&dir);
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.file.ends_with("broken.sfr") && d.span.start.line == 3),
        "{}",
        render_human(&report.diagnostics)
    );
}

#[test]
fn a_name_defined_in_two_files_is_a_duplicate() {
    let dir = project(
        "dup",
        &[
            ("a.sfr", "f() -> int {\n    return 1\n}\n"),
            (
                "main.sfr",
                "import \"a.sfr\"\nf() -> int {\n    return 2\n}\nmain {\n}\n",
            ),
        ],
    );
    assert!(check_main(&dir)
        .diagnostics
        .iter()
        .any(|d| d.id == "SFR-E0007"));
}

#[test]
fn imports_must_be_at_the_top_level() {
    let report = check_source("t.sfr", "main {\n    import \"x.sfr\"\n}\n");
    assert!(report.diagnostics.iter().any(|d| d.id == "SFR-E0005"));
    let report = check_source("t.sfr", "main {\n    import := 1\n}\n");
    assert!(report.diagnostics.iter().any(|d| d.id == "SFR-E0005"));
}

#[test]
fn the_formatter_keeps_imports() {
    let src = "import   \"geo.sfr\"\n\nmain {\n    echo(1)\n}\n";
    assert_eq!(
        format_source("t.sfr", src).unwrap(),
        "import \"geo.sfr\"\n\nmain {\n    echo(1)\n}\n"
    );
}

#[test]
fn messages_use_the_imported_file_s_own_line_numbers() {
    // Found in review: the duplicate message printed the internal offset.
    let dir = project(
        "dupline",
        &[
            (
                "dup.sfr",
                "f() -> int {\n    x := 1\n    x := 2\n    return x\n}\n",
            ),
            ("main.sfr", "import \"dup.sfr\"\nmain {\n}\n"),
        ],
    );
    let report = check_main(&dir);
    let diag = report
        .diagnostics
        .iter()
        .find(|d| d.id == "SFR-E0007")
        .unwrap_or_else(|| panic!("{}", render_human(&report.diagnostics)));
    assert!(diag.message.contains("line 2"), "{}", diag.message);
}

#[test]
fn imports_stay_inside_the_program_s_directory() {
    // Found in review: an absolute path or `..` read any file, and syntax
    // errors then showed its contents.
    let outer = project(
        "outer",
        &[("secret.sfr", "f() -> int {\n    return 1\n}\n")],
    );
    let inner = outer.join("app");
    fs::create_dir_all(&inner).unwrap();
    for path in [lit(&outer.join("secret.sfr")), "../secret.sfr".to_string()] {
        fs::write(
            inner.join("main.sfr"),
            format!("import \"{path}\"\nmain {{\n}}\n"),
        )
        .unwrap();
        let report = check_main(&inner);
        let diag = report
            .diagnostics
            .iter()
            .find(|d| d.id == "SFR-E0051")
            .unwrap_or_else(|| panic!("{path}: {}", render_human(&report.diagnostics)));
        assert!(diag.message.contains("outside"), "{}", diag.message);
    }
    // `..` that stays inside is fine, and the path shown is tidy.
    let dir = project(
        "inside",
        &[
            (
                "lib/a.sfr",
                "import \"../shared/b.sfr\"\na() -> int {\n    return b()\n}\n",
            ),
            ("shared/b.sfr", "b() -> int {\n    return \"x\"\n}\n"),
            ("main.sfr", "import \"lib/a.sfr\"\nmain {\n}\n"),
        ],
    );
    let report = check_main(&dir);
    let diag = report
        .diagnostics
        .iter()
        .find(|d| d.id == "SFR-E0008")
        .unwrap_or_else(|| panic!("{}", render_human(&report.diagnostics)));
    // By component, so `shared\b.sfr` on Windows counts (v0.55).
    assert!(
        Path::new(&diag.file).ends_with("shared/b.sfr"),
        "{}",
        diag.file
    );
    assert!(!diag.file.contains(".."), "{}", diag.file);
}

fn imports(imports: Imports) -> RunOptions {
    RunOptions {
        imports,
        ..RunOptions::default()
    }
}

#[test]
fn imports_can_be_refused_for_source_that_is_not_a_file() {
    // v0.44: `sarfar mcp` gets source as text. Without a directory to
    // import from, every import is refused, and nothing is read, even when
    // the named file exists next to the process.
    let dir = project("refused", &[("geo.sfr", GEO)]);
    let src = format!(
        "import \"{}\"\nimport \"geo.sfr\"\n\nmain {{\n    echo(origin().dist2())\n}}\n",
        lit(&dir.join("geo.sfr"))
    );
    let refused = imports(Imports::Denied);
    for report in [
        check_source_with("<source>", &src, &refused),
        run_source_with("<source>", &src, &refused),
    ] {
        assert!(!report.ok);
        assert_eq!(report.stdout, "");
        assert_eq!(
            report.diagnostics.len(),
            2,
            "{}",
            render_human(&report.diagnostics)
        );
        for (diag, line) in report.diagnostics.iter().zip([1, 2]) {
            assert_eq!(diag.id, "SFR-E0051");
            assert_eq!(diag.file, "<source>");
            assert_eq!(diag.span.start.line, line);
            assert!(
                diag.message.contains("no directory to import from"),
                "{}",
                diag.message
            );
        }
    }
    let tested = test_source_with("<source>", &src, &refused, None);
    assert_eq!(tested.diagnostics[0].id, "SFR-E0051");
}

#[test]
fn imports_can_be_resolved_against_a_chosen_directory() {
    // The main file's path is then only a name to show; its imports come
    // from the directory, and must stay inside it.
    let dir = project(
        "under",
        &[
            ("geo.sfr", GEO),
            (
                "lib/twice.sfr",
                "import \"../geo.sfr\"\ntwice(n: int) -> int {\n    return n * 2\n}\n",
            ),
        ],
    );
    let under = imports(Imports::Under(dir.clone()));
    let src = "import \"geo.sfr\"\nimport \"lib/twice.sfr\"\n\nmain {\n    p := Point(x: 3, y: 4)\n    echo(twice(p.dist2()))\n}\n";
    let report = run_source_with("shown/elsewhere.sfr", src, &under);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "50\n");

    let bad = "import \"geo.sfr\"\n\nmain {\n    x: int := \"no\"\n}\n";
    let report = check_source_with("shown.sfr", bad, &under);
    assert_eq!(report.diagnostics[0].id, "SFR-E0008");
    assert_eq!(report.diagnostics[0].file, "shown.sfr");
    assert_eq!(report.diagnostics[0].snippet, "    x: int := \"no\"");

    let tests = "import \"geo.sfr\"\n\ntest \"origin\" {\n    assert_eq(origin().dist2(), 0)\n}\n";
    let report = test_source_with("t.sfr", tests, &under, None);
    assert!(report.ok, "{report:?}");
    assert_eq!(report.passed, 1);

    let app = dir.join("lib");
    let escape = check_source_with(
        "main.sfr",
        "import \"../geo.sfr\"\nmain {\n}\n",
        &imports(Imports::Under(app)),
    );
    assert_eq!(escape.diagnostics[0].id, "SFR-E0051");
    assert!(
        escape.diagnostics[0].message.contains("outside"),
        "{}",
        escape.diagnostics[0].message
    );
}

// ------------------------------------------------- editor buffers (v0.47)

const UNSAVED_MAIN: &str = "import \"util.sfr\"\n\nmain {\n    echo(double(2))\n}\n";
const UNSAVED_UTIL: &str =
    "double(n: int) -> int {\n    return n * 2\n}\n\ntest \"doubles\" {\n    assert_eq(double(2), 4)\n}\n";

#[test]
fn an_editor_buffer_is_imported_even_when_it_is_not_on_disk() {
    // v0.47: the language server's loader prefers the editor's text, also
    // for a file that was never saved. `check` and `run` read the disk only.
    let dir = project("unsaved", &[("main.sfr", UNSAVED_MAIN)]);
    let main = dir.join("main.sfr");
    let main_path = main.to_str().unwrap();
    let util = dir.join("util.sfr").to_str().unwrap().to_string();
    let open = vec![(util.clone(), UNSAVED_UTIL.to_string())];
    let (report, files) = sarfarc::check_source_open(main_path, UNSAVED_MAIN, &open);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(files.len(), 2, "{files:?}");
    assert_eq!(files[0], main_path);
    assert!(files[1].ends_with("util.sfr"), "{files:?}");
    for report in [
        check_source(main_path, UNSAVED_MAIN),
        run_source(main_path, UNSAVED_MAIN),
    ] {
        assert_eq!(report.diagnostics[0].id, "SFR-E0051");
        assert!(report.diagnostics[0].message.contains("no such file"));
    }
    // An error in the buffer points at the buffer's own lines.
    let broken = vec![(
        util.clone(),
        "\n\ndouble(n: int) -> int {\n    return \"no\"\n}\n".to_string(),
    )];
    let (report, _) = sarfarc::check_source_open(main_path, UNSAVED_MAIN, &broken);
    let d = &report.diagnostics[0];
    assert_eq!(
        (d.id.as_str(), d.span.start.line),
        ("SFR-E0008", 4),
        "{d:?}"
    );
    assert!(d.file.ends_with("util.sfr"), "{d:?}");
    assert_eq!(d.snippet, "    return \"no\"");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_buffer_takes_the_place_of_the_file_on_disk() {
    let dir = project(
        "buffer-wins",
        &[
            ("main.sfr", UNSAVED_MAIN),
            (
                "util.sfr",
                "double(n: int) -> int {\n    return \"old\"\n}\n",
            ),
        ],
    );
    let main = dir.join("main.sfr");
    let main_path = main.to_str().unwrap();
    assert!(!check_source(main_path, UNSAVED_MAIN).ok);
    let open = vec![(
        dir.join("util.sfr").to_str().unwrap().to_string(),
        UNSAVED_UTIL.to_string(),
    )];
    assert!(
        sarfarc::check_source_open(main_path, UNSAVED_MAIN, &open)
            .0
            .ok
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_buffer_outside_the_program_directory_is_still_refused() {
    // The directory rule is the same for buffers: an unsaved file outside
    // the main file's directory is not imported.
    let dir = project(
        "buffer-outside",
        &[(
            "app/main.sfr",
            "import \"../util.sfr\"\n\nmain {\n    echo(double(2))\n}\n",
        )],
    );
    let main = dir.join("app/main.sfr");
    let source = fs::read_to_string(&main).unwrap();
    let open = vec![(
        dir.join("util.sfr").to_str().unwrap().to_string(),
        UNSAVED_UTIL.to_string(),
    )];
    let (report, _) = sarfarc::check_source_open(main.to_str().unwrap(), &source, &open);
    assert_eq!(report.diagnostics[0].id, "SFR-E0051");
    assert!(
        report.diagnostics[0].message.contains("outside"),
        "{report:?}"
    );
    // A buffer that is not imported changes nothing.
    let (report, _) = sarfarc::check_source_open(
        dir.join("app/other.sfr").to_str().unwrap(),
        "main {\n    echo(1)\n}\n",
        &open,
    );
    assert!(report.ok);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn navigation_reads_unsaved_imports_from_their_buffers() {
    let dir = project("unsaved-nav", &[("main.sfr", UNSAVED_MAIN)]);
    let main = dir.join("main.sfr");
    let main_path = main.to_str().unwrap();
    let util = dir.join("util.sfr").to_str().unwrap().to_string();
    let open = vec![(util.clone(), UNSAVED_UTIL.to_string())];
    // `double` in `echo(double(2))`: line 4, column 10.
    let found = sarfarc::definition_at_open(main_path, UNSAVED_MAIN, 4, 10, &open)
        .expect("a definition in the buffer");
    assert!(found.file.ends_with("util.sfr"), "{found:?}");
    assert_eq!((found.span.start.line, found.span.start.column), (1, 1));
    assert!(sarfarc::definition_at(main_path, UNSAVED_MAIN, 4, 10).is_none());
    let (_, ty) = sarfarc::type_at_open(main_path, UNSAVED_MAIN, 4, 16, &open).expect("a type");
    assert_eq!(ty, "int");
    let labels: Vec<String> = sarfarc::completions_at_open(main_path, UNSAVED_MAIN, 4, 13, &open)
        .into_iter()
        .map(|c| c.label)
        .collect();
    assert!(labels.contains(&"double".to_string()), "{labels:?}");
    let (_, name) =
        sarfarc::prepare_rename_at_open(main_path, UNSAVED_MAIN, 4, 10, &open).expect("renamable");
    assert_eq!(name, "double");
    let found = sarfarc::references_at(main_path, UNSAVED_MAIN, 4, 10, true, &open);
    let mut files: Vec<bool> = found.iter().map(|loc| loc.file == util).collect();
    files.sort_unstable();
    assert_eq!(files, [false, true, true], "{found:?}");
    let edits = sarfarc::rename_at(main_path, UNSAVED_MAIN, 4, 10, "twice", &open).unwrap();
    assert_eq!(
        edits.iter().filter(|e| e.file == util).count(),
        2,
        "{edits:?}"
    );
    let _ = fs::remove_dir_all(dir);
}
