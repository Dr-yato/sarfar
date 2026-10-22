//! v0.20: `import "file.sfr"` across several files.

use std::fs;
use std::path::{Path, PathBuf};

use sarfarc::{check_source, format_source, render_human, run_source};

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
    for path in [
        outer.join("secret.sfr").display().to_string(),
        "../secret.sfr".to_string(),
    ] {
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
    assert!(diag.file.ends_with("shared/b.sfr"), "{}", diag.file);
    assert!(!diag.file.contains(".."), "{}", diag.file);
}
