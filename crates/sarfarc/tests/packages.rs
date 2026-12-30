//! v0.59: packages. A manifest, `sarfar.toml`, dependencies on local
//! paths imported as `name:path`, and a lockfile, `sarfar.lock`.

use std::fs;
use std::path::{Path, PathBuf};

use sarfarc::package::{
    check_lock, find_manifest, lock_entries, package_files, package_hash, parse_lock, render_lock,
    Graph, LockCheck, Manifest,
};
use sarfarc::{
    check_package_source, check_source, check_source_with, format_source, render_human, run_source,
    test_source, Imports, Report, RunOptions,
};

fn tree(label: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-pkg-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    write(&dir, files);
    // Resolved, as the paths SARFAR shows and compares are.
    sarfarc::paths::canonicalize(&dir).unwrap()
}

fn write(dir: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

fn manifest(name: &str, deps: &[(&str, &str)]) -> String {
    let mut text = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n");
    if !deps.is_empty() {
        text.push_str("\n[dependencies]\n");
        for (dep, path) in deps {
            text.push_str(&format!("{dep} = {{ path = \"{path}\" }}\n"));
        }
    }
    text
}

const SHAPES: &str = "pub struct Circle {\n    r: int\n}\n\npub area(c: &Circle) -> int {\n    return 3 * c.r * c.r\n}\n\nhelper() -> int {\n    return 1\n}\n";

/// `app` beside `geo`, which `app` depends on.
fn app_and_geo(label: &str, main: &str) -> PathBuf {
    let geo_toml = manifest("geo", &[]);
    let app_toml = manifest("app", &[("geo", "../geo")]);
    tree(
        label,
        &[
            ("geo/sarfar.toml", &geo_toml),
            ("geo/shapes.sfr", SHAPES),
            ("app/sarfar.toml", &app_toml),
            ("app/main.sfr", main),
        ],
    )
}

fn run_file(path: &Path) -> Report {
    let source = fs::read_to_string(path).unwrap();
    run_source(path.to_str().unwrap(), &source)
}

fn check_file(path: &Path) -> Report {
    let source = fs::read_to_string(path).unwrap();
    check_source(path.to_str().unwrap(), &source)
}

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

fn parse_errors(text: &str) -> Vec<sarfarc::Diagnostic> {
    Manifest::parse("sarfar.toml", text).unwrap_err()
}

#[test]
fn a_manifest_names_the_package_its_version_main_and_dependencies() {
    let text = "# The app.\n[package]\nname = \"app\"\nversion = \"1.2.3\"\nmain = \"src/main.sfr\"\n\n[dependencies]\ngeo = { path = \"../geo\" }\nunits = { path = 'vendor/units' }  # a literal string\n";
    let parsed = Manifest::parse("sarfar.toml", text).unwrap();
    assert_eq!(parsed.name, "app");
    assert_eq!(parsed.version, "1.2.3");
    assert_eq!(parsed.main_file(), "src/main.sfr");
    let deps: Vec<(&str, &str)> = parsed
        .dependencies
        .iter()
        .map(|d| (d.name.as_str(), d.path.as_str()))
        .collect();
    assert_eq!(deps, [("geo", "../geo"), ("units", "vendor/units")]);
    assert_eq!(
        (
            parsed.dependencies[0].name_span.start.line,
            parsed.dependencies[0].name_span.start.column
        ),
        (8, 1)
    );
    // `main` is optional, and so are dependencies.
    let plain = Manifest::parse("sarfar.toml", &manifest("geo", &[])).unwrap();
    assert_eq!(plain.main_file(), "main.sfr");
    assert!(plain.dependencies.is_empty());
}

#[test]
fn unknown_keys_and_malformed_toml_are_sfr_e0083_with_the_file_and_line() {
    let cases: &[(&str, u32, u32, &str)] = &[
        // Not TOML of the subset: the first problem, with its column.
        ("[package\nname = \"a\"\n", 1, 9, "expected `]`"),
        ("[package]\nname = \"app\nversion = \"0.1.0\"\n", 2, 12, "not closed"),
        ("[package]\nname = \"app\"\nname = \"b\"\nversion = \"0.1.0\"\n", 3, 1, "given twice"),
        // Unknown keys and tables.
        ("[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n", 4, 1, "unknown key `edition` in `[package]`"),
        ("[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dev-dependencies]\n", 4, 2, "unknown table `[dev-dependencies]`"),
        ("name = \"app\"\n[package]\nname = \"app\"\nversion = \"0.1.0\"\n", 1, 1, "outside a table"),
        // Values.
        ("[package]\nname = \"2d\"\nversion = \"0.1.0\"\n", 2, 8, "not a package name"),
        ("[package]\nname = \"app\"\nversion = \"1.0\"\n", 3, 11, "not a version"),
        ("[package]\nname = \"app\"\nversion = 1\n", 3, 11, "must be a string"),
        ("[package]\nname = \"app\"\nversion = \"0.1.0\"\nmain = \"../x.sfr\"\n", 4, 8, "not a file inside the package"),
        ("[package]\nname = \"app\"\n", 1, 1, "has no `version`"),
        ("[dependencies]\n", 1, 1, "no `[package]` table"),
        // Dependencies: local paths only, no registry, no network.
        ("[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\ngeo = \"1.0\"\n", 5, 7, "must be an inline table with a `path`"),
        ("[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\ngeo = { version = \"1.0\" }\n", 5, 9, "unknown key `version` in dependency `geo`"),
        ("[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\ngeo = { path = \"../geo\", git = \"https://x\" }\n", 5, 26, "unknown key `git`"),
        ("[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\ngeo = {}\n", 5, 1, "has no `path`"),
        ("[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nx = { path = \"../x\" }\n", 5, 1, "one character long"),
    ];
    for (text, line, column, words) in cases {
        let errors = parse_errors(text);
        let first = &errors[0];
        assert_eq!(first.id, "SFR-E0083", "{text:?}");
        assert_eq!(first.file, "sarfar.toml");
        assert_eq!(
            (first.span.start.line, first.span.start.column),
            (*line, *column),
            "{text:?}: {}",
            first.message
        );
        assert!(first.message.contains(words), "{text:?}: {}", first.message);
        assert!(first.suggested_fix.is_some(), "{text:?}");
        assert_eq!(first.docs, "docs/diagnostics.md#sfr-e0083");
        assert_eq!(first.category, sarfarc::Category::Package);
    }
    // A registry dependency's fix says there is none.
    let errors = parse_errors(
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\ngeo = \"1.0\"\n",
    );
    let fix = errors[0].suggested_fix.as_deref().unwrap();
    assert!(fix.contains("geo = { path = \"../geo\" }"), "{fix}");
    assert!(fix.contains("no registry"), "{fix}");
}

#[test]
fn an_import_of_a_dependency_resolves_inside_it_with_alias_and_pub() {
    let dir = app_and_geo(
        "alias",
        "import \"geo:shapes.sfr\" as shapes\n\nmain {\n    c := shapes.Circle(r: 2)\n    echo(shapes.area(&c))\n}\n",
    );
    let report = run_file(&dir.join("app/main.sfr"));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "12\n");
    // An item that is not `pub`, through the alias: SFR-E0077, as for any
    // aliased file.
    let main = dir.join("app/main.sfr");
    fs::write(
        &main,
        "import \"geo:shapes.sfr\" as shapes\n\nmain {\n    echo(shapes.helper())\n}\n",
    )
    .unwrap();
    let diag = only(&check_file(&main), "SFR-E0077");
    assert_eq!(diag.file, main.to_str().unwrap());
    // A plain import keeps its v0.20 meaning: one shared namespace.
    fs::write(
        &main,
        "import \"geo:shapes.sfr\"\n\nmain {\n    c := Circle(r: 1)\n    echo(area(&c))\n    echo(helper())\n}\n",
    )
    .unwrap();
    let report = run_file(&main);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "3\n1\n");
    // The formatter keeps the path as written.
    let source = "import \"geo:shapes.sfr\" as shapes\n\nmain {\n    echo(1)\n}\n";
    assert_eq!(format_source("main.sfr", source).unwrap(), source);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn types_and_ownership_of_a_dependencys_items_are_checked_as_any_others() {
    // A wrong argument type, named through the alias.
    let dir = app_and_geo(
        "types",
        "import \"geo:shapes.sfr\" as shapes\n\nmain {\n    echo(shapes.area(1))\n}\n",
    );
    let main = dir.join("app/main.sfr");
    let diag = only(&check_file(&main), "SFR-E0008");
    assert!(diag.message.contains("&shapes.Circle"), "{}", diag.message);
    // A dependency's struct moves like any struct.
    fs::write(
        &main,
        "import \"geo:shapes.sfr\" as shapes\n\nkeep(c: shapes.Circle) -> int {\n    return [c][0].r\n}\n\nmain {\n    c := shapes.Circle(r: 2)\n    echo(keep(c))\n    echo(shapes.area(&c))\n}\n",
    )
    .unwrap();
    let diag = only(&check_file(&main), "SFR-E0028");
    assert_eq!(diag.span.start.line, 10);
    // Cloned, both uses are fine, and the interpreter runs the dependency's
    // code.
    fs::write(
        &main,
        "import \"geo:shapes.sfr\" as shapes\n\nkeep(c: shapes.Circle) -> int {\n    return [c][0].r\n}\n\nmain {\n    c := shapes.Circle(r: 2)\n    echo(keep(clone(c)))\n    echo(shapes.area(&c))\n    echo(c)\n}\n",
    )
    .unwrap();
    let report = run_file(&main);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "2\n12\nCircle(r: 2)\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_dependency_found_from_a_subdirectory_and_its_own_directories() {
    // The manifest is found above the file's directory, and a path after
    // the colon may name a directory of the dependency.
    let geo_toml = manifest("geo", &[]);
    let app_toml = manifest("app", &[("geo", "../geo")]);
    let dir = tree(
        "subdir",
        &[
            ("geo/sarfar.toml", &geo_toml),
            ("geo/lib/shapes.sfr", SHAPES),
            ("app/sarfar.toml", &app_toml),
            (
                "app/tools/main.sfr",
                "import \"geo:lib/shapes.sfr\" as shapes\n\nmain {\n    c := shapes.Circle(r: 1)\n    echo(shapes.area(&c))\n}\n",
            ),
        ],
    );
    let report = run_file(&dir.join("app").join("tools").join("main.sfr"));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "3\n");
    assert_eq!(
        find_manifest(&dir.join("app").join("tools")),
        Some(dir.join("app").join("sarfar.toml"))
    );
    assert_eq!(find_manifest(&dir), None);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn an_unknown_dependency_is_sfr_e0084_with_the_ones_declared() {
    let dir = app_and_geo(
        "unknown",
        "import \"geom:shapes.sfr\" as shapes\n\nmain {\n    echo(1)\n}\n",
    );
    let main = dir.join("app/main.sfr");
    let diag = only(&check_file(&main), "SFR-E0084");
    assert_eq!(diag.file, main.to_str().unwrap());
    assert_eq!((diag.span.start.line, diag.span.start.column), (1, 1));
    assert!(
        diag.message
            .contains("`geom` is not a dependency of the package `app`"),
        "{}",
        diag.message
    );
    let fix = diag.suggested_fix.unwrap();
    assert!(fix.contains("declares `geo`"), "{fix}");
    assert!(fix.contains("geom = { path = \"../geom\" }"), "{fix}");
    assert_eq!(diag.category, sarfarc::Category::Package);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_dependency_that_is_missing_or_not_a_package_is_sfr_e0084_in_the_manifest() {
    let main = "main {\n    echo(1)\n}\n";
    // The dependency's path, files to write first, and words of the message.
    type Case<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a str);
    let cases: &[Case] = &[
        ("../nope", &[], "does not exist"),
        ("../plain", &[("plain/a.sfr", "")], "has no sarfar.toml"),
        ("../file.txt", &[("file.txt", "")], "is not a directory"),
        (
            "../other",
            &[(
                "other/sarfar.toml",
                "[package]\nname = \"other\"\nversion = \"0.1.0\"\n",
            )],
            "is the package `other`",
        ),
        (".", &[], "is this package itself"),
    ];
    for (path, extra, words) in cases {
        let app_toml = manifest("app", &[("geo", path)]);
        let dir = tree(
            "missing",
            &[("app/sarfar.toml", &app_toml), ("app/main.sfr", main)],
        );
        write(&dir, extra);
        let diag = only(&check_file(&dir.join("app/main.sfr")), "SFR-E0084");
        assert!(diag.file.ends_with("sarfar.toml"), "{}", diag.file);
        assert_eq!(
            (diag.span.start.line, diag.span.start.column),
            (6, 16),
            "{path}"
        );
        assert!(diag.message.contains(words), "{path}: {}", diag.message);
        assert!(diag.snippet.contains("geo = { path"), "{}", diag.snippet);
        let _ = fs::remove_dir_all(dir);
    }
    // A dependency's own manifest problems are its own: SFR-E0083 there.
    let app_toml = manifest("app", &[("geo", "../geo")]);
    let dir = tree(
        "broken-dep",
        &[
            ("app/sarfar.toml", &app_toml),
            ("app/main.sfr", main),
            ("geo/sarfar.toml", "[package]\nname = \"geo\"\n"),
        ],
    );
    let diag = only(&check_file(&dir.join("app/main.sfr")), "SFR-E0083");
    assert_eq!(
        diag.file,
        dir.join("geo").join("sarfar.toml").display().to_string()
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_dependencys_files_cannot_import_outside_the_dependency() {
    let geo_toml = manifest("geo", &[]);
    let app_toml = manifest("app", &[("geo", "../geo")]);
    let dir = tree(
        "escape",
        &[
            ("geo/sarfar.toml", &geo_toml),
            ("geo/shapes.sfr", "import \"../app/secret.sfr\"\n"),
            ("app/sarfar.toml", &app_toml),
            ("app/secret.sfr", "pub const KEY := 1\n"),
            (
                "app/main.sfr",
                "import \"geo:shapes.sfr\"\n\nmain {\n    echo(1)\n}\n",
            ),
        ],
    );
    let main = dir.join("app/main.sfr");
    let diag = only(&check_file(&main), "SFR-E0051");
    assert!(
        diag.message.contains("outside the package `geo`"),
        "{}",
        diag.message
    );
    assert_eq!(
        diag.file,
        dir.join("geo").join("shapes.sfr").display().to_string()
    );
    // Nor can a path after the colon leave it.
    fs::write(
        &main,
        "import \"geo:../app/secret.sfr\"\n\nmain {\n    echo(1)\n}\n",
    )
    .unwrap();
    let diag = only(&check_file(&main), "SFR-E0051");
    assert!(
        diag.message.contains("outside the dependency `geo`"),
        "{}",
        diag.message
    );
    // A missing file inside the dependency is an import problem.
    fs::write(&main, "import \"geo:nope.sfr\"\n\nmain {\n    echo(1)\n}\n").unwrap();
    let diag = only(&check_file(&main), "SFR-E0051");
    assert!(diag.message.contains("no such file"), "{}", diag.message);
    assert!(diag
        .suggested_fix
        .unwrap()
        .contains("root of the dependency `geo`"),);
    fs::write(&main, "import \"geo:\"\n\nmain {\n    echo(1)\n}\n").unwrap();
    let diag = only(&check_file(&main), "SFR-E0051");
    assert!(
        diag.message.contains("names no file of `geo`"),
        "{}",
        diag.message
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn imports_inside_a_package_stay_inside_its_root_and_outside_one_nothing_changes() {
    let files: &[(&str, &str)] = &[
        ("lib.sfr", "pub const ANSWER := 42\n"),
        (
            "tools/report.sfr",
            "import \"../lib.sfr\"\n\nmain {\n    echo(ANSWER)\n}\n",
        ),
    ];
    // Outside a package: the directory of the file you run, as before.
    let dir = tree("root-rule", files);
    let diag = only(&check_file(&dir.join("tools/report.sfr")), "SFR-E0051");
    assert!(
        diag.message.contains("outside the program's directory"),
        "{}",
        diag.message
    );
    // Inside one: the package's root.
    write(&dir, &[("sarfar.toml", &manifest("app", &[]))]);
    let report = run_file(&dir.join("tools/report.sfr"));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "42\n");
    // But not past it.
    let outside = dir.join("tools/escape.sfr");
    fs::write(
        &outside,
        "import \"../../x.sfr\"\n\nmain {\n    echo(1)\n}\n",
    )
    .unwrap();
    let diag = only(&check_file(&outside), "SFR-E0051");
    assert!(
        diag.message.contains("no such file") || diag.message.contains("outside the package `app`"),
        "{}",
        diag.message
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn dependency_syntax_outside_a_package() {
    // No manifest: `geo:` names a dependency there is no package for.
    let dir = tree(
        "no-package",
        &[(
            "main.sfr",
            "import \"geo:shapes.sfr\"\n\nmain {\n    echo(1)\n}\n",
        )],
    );
    let diag = only(&check_file(&dir.join("main.sfr")), "SFR-E0084");
    assert!(
        diag.message.contains("not in a package"),
        "{}",
        diag.message
    );
    assert!(diag.suggested_fix.unwrap().contains("sarfar.toml"));
    let _ = fs::remove_dir_all(dir);
}

// Unix only: a file name cannot hold `:` on Windows.
#[cfg(unix)]
#[test]
fn outside_a_package_a_file_whose_name_has_a_colon_is_imported_as_before() {
    let dir = tree(
        "colon",
        &[
            ("notes:v2.sfr", "pub const N := 2\n"),
            (
                "main.sfr",
                "import \"notes:v2.sfr\"\n\nmain {\n    echo(N)\n}\n",
            ),
        ],
    );
    let report = run_file(&dir.join("main.sfr"));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "2\n");
    // In a package, `notes:` is a dependency, and `./` names the file.
    write(&dir, &[("sarfar.toml", &manifest("app", &[]))]);
    only(&check_file(&dir.join("main.sfr")), "SFR-E0084");
    fs::write(
        dir.join("main.sfr"),
        "import \"./notes:v2.sfr\"\n\nmain {\n    echo(N)\n}\n",
    )
    .unwrap();
    let report = run_file(&dir.join("main.sfr"));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn dependencies_of_dependencies_are_their_own() {
    // app -> geo -> units. geo imports `units:`; app may not, since units
    // is not its dependency.
    let dir = tree(
        "transitive",
        &[
            ("units/sarfar.toml", &manifest("units", &[])),
            ("units/len.sfr", "pub const CM := 100\n"),
            ("geo/sarfar.toml", &manifest("geo", &[("units", "../units")])),
            (
                "geo/shapes.sfr",
                "import \"units:len.sfr\" as units\n\npub meters(cm: int) -> int {\n    return cm / units.CM\n}\n",
            ),
            ("app/sarfar.toml", &manifest("app", &[("geo", "../geo")])),
            (
                "app/main.sfr",
                "import \"geo:shapes.sfr\" as geo\n\nmain {\n    echo(geo.meters(300))\n}\n",
            ),
        ],
    );
    let main = dir.join("app/main.sfr");
    let report = run_file(&main);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "3\n");
    fs::write(
        &main,
        "import \"units:len.sfr\"\n\nmain {\n    echo(CM)\n}\n",
    )
    .unwrap();
    let diag = only(&check_file(&main), "SFR-E0084");
    assert!(
        diag.message
            .contains("`units` is not a dependency of the package `app`"),
        "{}",
        diag.message
    );
    // The lock lists both, sorted by name, with paths from app's root.
    let graph = Graph::load(&dir.join("app").join("sarfar.toml"), "sarfar.toml", None).unwrap();
    let entries = lock_entries(&graph);
    let names: Vec<(&str, &str)> = entries
        .iter()
        .map(|e| (e.name.as_str(), e.path.as_str()))
        .collect();
    assert_eq!(names, [("geo", "../geo"), ("units", "../units")]);
    // Two different packages may not share a name.
    write(
        &dir,
        &[
            ("other/sarfar.toml", &manifest("units", &[])),
            (
                "app/sarfar.toml",
                &manifest("app", &[("geo", "../geo"), ("units", "../other")]),
            ),
        ],
    );
    let diag = only(&check_file(&main), "SFR-E0084");
    assert!(
        diag.message
            .contains("two different packages are named `units`"),
        "{}",
        diag.message
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_dependencys_declarations_must_be_covered_by_the_main_file() {
    // The v0.52 rule for imports, across packages.
    let dir = app_and_geo(
        "allow",
        "import \"geo:cache.sfr\" as cache\n\nmain {\n    echo(cache.load())\n}\n",
    );
    write(
        &dir,
        &[(
            "geo/cache.sfr",
            "@allow(read: \"cache/\")\n\npub load() -> string {\n    return read_file(\"cache/x\").unwrap_or(\"none\")\n}\n",
        )],
    );
    let main = dir.join("app/main.sfr");
    let diag = only(&check_file(&main), "SFR-E0075");
    assert!(diag.message.contains("cache/"), "{}", diag.message);
    let covered = format!("@allow(read)\n\n{}", fs::read_to_string(&main).unwrap());
    fs::write(&main, covered).unwrap();
    let report = check_file(&main);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn under_a_root_a_dependency_outside_it_is_refused_and_one_inside_works() {
    // As `sarfar mcp` reads a program: only under `root`.
    let dir = app_and_geo(
        "mcp-root",
        "import \"geo:shapes.sfr\" as shapes\n\nmain {\n    c := shapes.Circle(r: 1)\n    echo(shapes.area(&c))\n}\n",
    );
    let root = dir.join("app");
    let source = fs::read_to_string(root.join("main.sfr")).unwrap();
    let options = RunOptions {
        imports: Imports::Under(root.clone()),
        ..RunOptions::default()
    };
    let report = check_source_with("main.sfr", &source, &options);
    let diag = only(&report, "SFR-E0084");
    assert!(diag.message.contains("outside `root`"), "{}", diag.message);
    // Shown relative to root, never as the path root resolves to.
    assert_eq!(diag.file, "sarfar.toml");
    assert!(
        !diag.message.contains(dir.to_str().unwrap()),
        "{}",
        diag.message
    );
    // Inside root, it resolves.
    write(
        &root,
        &[
            ("vendor/geo/sarfar.toml", &manifest("geo", &[])),
            ("vendor/geo/shapes.sfr", SHAPES),
            ("sarfar.toml", &manifest("app", &[("geo", "vendor/geo")])),
        ],
    );
    let report = sarfarc::run_source_with("main.sfr", &source, &options);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "3\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_package_file_without_main_is_a_library_when_the_package_is_checked() {
    let dir = tree(
        "library",
        &[
            ("sarfar.toml", &manifest("app", &[])),
            (
                "lib.sfr",
                "pub double(n: int) -> int {\n    return n * 2\n}\n",
            ),
            ("empty.sfr", ""),
        ],
    );
    for name in ["lib.sfr", "empty.sfr"] {
        let path = dir.join(name);
        let source = fs::read_to_string(&path).unwrap();
        let report = check_package_source(path.to_str().unwrap(), &source);
        assert!(report.ok, "{name}: {}", render_human(&report.diagnostics));
        // Checked as one file, `lib.sfr` is a library too, since it has a
        // `pub` item (v0.64); `empty.sfr` is SFR-E0013, as before.
        if name == "lib.sfr" {
            let report = check_file(&path);
            assert!(report.ok, "{}", render_human(&report.diagnostics));
        } else {
            only(&check_file(&path), "SFR-E0013");
        }
    }
    let path = dir.join("broken.sfr");
    fs::write(&path, "pub f() -> int {\n    return \"x\"\n}\n").unwrap();
    let report = check_package_source(
        path.to_str().unwrap(),
        "pub f() -> int {\n    return \"x\"\n}\n",
    );
    only(&report, "SFR-E0008");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn the_files_of_a_package_leave_out_hidden_directories_and_other_packages() {
    let dir = tree(
        "files",
        &[
            ("sarfar.toml", &manifest("app", &[])),
            ("main.sfr", ""),
            ("lib/a.sfr", ""),
            (".hidden/b.sfr", ""),
            ("vendor/geo/sarfar.toml", &manifest("geo", &[])),
            ("vendor/geo/shapes.sfr", ""),
            ("notes.txt", ""),
        ],
    );
    let files: Vec<PathBuf> = package_files(&dir).into_iter().map(|(p, _)| p).collect();
    assert_eq!(files, [dir.join("lib").join("a.sfr"), dir.join("main.sfr")]);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn the_lock_records_each_dependency_and_notices_a_change() {
    let dir = app_and_geo("lock", "main {\n    echo(1)\n}\n");
    let app = dir.join("app");
    let graph = Graph::load(&app.join("sarfar.toml"), "sarfar.toml", None).unwrap();
    let entries = lock_entries(&graph);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "geo");
    assert_eq!(entries[0].version, "0.1.0");
    assert_eq!(entries[0].path, "../geo");
    assert!(
        entries[0].hash.starts_with("sha256:"),
        "{}",
        entries[0].hash
    );
    assert_eq!(entries[0].hash.len(), "sha256:".len() + 64);
    let lock = app.join("sarfar.lock");
    assert_eq!(check_lock(&lock, &entries), LockCheck::Missing);
    let text = render_lock(&entries);
    // The stable format: a header, the format's version, one line each.
    assert_eq!(
        text,
        format!(
            "# sarfar.lock: the dependencies this package was last checked with (v0.59).\n\
             # Written by `sarfar lock`, and by `sarfar check`, `run`, and `test` when it is missing and they succeed.\n\
             # A hash notices a change to a dependency's files; it is not a signature.\n\
             version = 1\n\n[packages]\ngeo = {{ version = \"0.1.0\", path = \"../geo\", hash = \"{}\" }}\n",
            entries[0].hash
        )
    );
    assert_eq!(parse_lock(&text).unwrap(), entries);
    fs::write(&lock, &text).unwrap();
    assert_eq!(check_lock(&lock, &entries), LockCheck::Current);

    // Line ends do not count; the contents, the manifest, and new files do.
    let shapes = dir.join("geo/shapes.sfr");
    fs::write(&shapes, SHAPES.replace('\n', "\r\n")).unwrap();
    assert_eq!(package_hash(&dir.join("geo")), entries[0].hash);
    fs::write(&shapes, SHAPES.replace("3 *", "4 *")).unwrap();
    let changed = lock_entries(&graph);
    match check_lock(&lock, &changed) {
        LockCheck::Stale(what) => assert_eq!(what, ["`geo`: its files changed"]),
        other => panic!("{other:?}"),
    }
    fs::write(&shapes, SHAPES).unwrap();
    assert_eq!(package_hash(&dir.join("geo")), entries[0].hash);
    fs::write(dir.join("geo/more.sfr"), "").unwrap();
    assert_ne!(package_hash(&dir.join("geo")), entries[0].hash);
    fs::remove_file(dir.join("geo/more.sfr")).unwrap();
    fs::write(
        dir.join("geo/sarfar.toml"),
        "[package]\nname = \"geo\"\nversion = \"0.2.0\"\n",
    )
    .unwrap();
    let graph = Graph::load(&app.join("sarfar.toml"), "sarfar.toml", None).unwrap();
    match check_lock(&lock, &lock_entries(&graph)) {
        LockCheck::Stale(what) => assert_eq!(
            what,
            ["`geo`: its version is 0.2.0 (locked 0.1.0), its files changed"]
        ),
        other => panic!("{other:?}"),
    }
    // A dependency added or removed.
    fs::write(&lock, render_lock(&[])).unwrap();
    match check_lock(&lock, &lock_entries(&graph)) {
        LockCheck::Stale(what) => assert_eq!(what, ["`geo` is a new dependency"]),
        other => panic!("{other:?}"),
    }
    fs::write(&lock, &text).unwrap();
    match check_lock(&lock, &[]) {
        LockCheck::Stale(what) => assert_eq!(what, ["`geo` is no longer a dependency"]),
        other => panic!("{other:?}"),
    }
    // A lock that is not in the format is stale, not an error.
    fs::write(&lock, "version = 1\n[nope]\n").unwrap();
    match check_lock(&lock, &[]) {
        LockCheck::Stale(what) => {
            assert!(what[0].contains("not in the expected format"), "{what:?}")
        }
        other => panic!("{other:?}"),
    }
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_test_file_of_a_package_tests_with_its_dependencies() {
    let dir = app_and_geo("tests", "main {\n    echo(1)\n}\n");
    let path = dir.join("app/shapes_test.sfr");
    let source = "import \"geo:shapes.sfr\" as shapes\n\ntest \"area\" {\n    c := shapes.Circle(r: 1)\n    assert_eq(shapes.area(&c), 3)\n}\n";
    fs::write(&path, source).unwrap();
    let report = test_source(path.to_str().unwrap(), source);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.passed, 1);
    let _ = fs::remove_dir_all(dir);
}

// ------------------------------------------- with v0.56, v0.57, and v0.58
//
// Added at integration: a dependency built with the features of the
// releases before this one.

const GEO_DYN: &str = "pub trait Shape {\n    area(self: &Self) -> int\n\n    describe(self: &Self) -> string {\n        return \"area {self.area()}\"\n    }\n}\n\npub struct Square {\n    side: int\n}\n\nimpl Shape for Square {\n    area(self: &Square) -> int {\n        return self.side * self.side\n    }\n}\n\ntrait Hidden {\n    name(self: &Self) -> string\n}\n\npub const SIDES := 1..=4\n\npub const EVENS := 0..10\n\npub total(shapes: &[dyn Shape]) -> int {\n    mut sum := 0\n    for s in &shapes {\n        sum = sum + s.area()\n    }\n    return sum\n}\n";

const APP_DYN: &str = "import \"geo:shapes.sfr\" as geo\n\nstruct Dot {\n    n: int\n}\n\nimpl geo.Shape for Dot {\n    area(self: &Dot) -> int {\n        return self.n\n    }\n}\n\nmain {\n    xs: [dyn geo.Shape] := [geo.Square(side: 3), Dot(n: 20)]\n    echo(geo.total(&xs))\n    for x in &xs {\n        echo(x.describe())\n    }\n    echo(geo.SIDES)\n    echo(len(geo.SIDES))\n    for i in step(geo.EVENS, 4) {\n        echo(i)\n    }\n    echo(contains(geo.EVENS, 9))\n}\n";

/// `app`, whose main is `main`, beside a `geo` whose shapes.sfr is
/// [`GEO_DYN`].
fn app_and_dyn_geo(label: &str, main: &str) -> PathBuf {
    let geo_toml = manifest("geo", &[]);
    let app_toml = manifest("app", &[("geo", "../geo")]);
    tree(
        label,
        &[
            ("geo/sarfar.toml", &geo_toml),
            ("geo/shapes.sfr", GEO_DYN),
            ("app/sarfar.toml", &app_toml),
            ("app/main.sfr", main),
        ],
    )
}

#[test]
fn a_dependencys_trait_is_a_dyn_and_its_range_constants_are_values() {
    let dir = app_and_dyn_geo("dyn", APP_DYN);
    let report = run_file(&dir.join("app/main.sfr"));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(
        report.stdout,
        "29\narea 9\narea 20\n1..=4\n4\n0\n4\n8\ntrue\n"
    );
    // A trait the dependency keeps to itself is SFR-E0077 as a `dyn` too.
    let hidden = "import \"geo:shapes.sfr\" as geo\n\nmain {\n    h: [dyn geo.Hidden] := []\n    echo(len(h))\n}\n";
    fs::write(dir.join("app/main.sfr"), hidden).unwrap();
    let report = check_file(&dir.join("app/main.sfr"));
    assert!(
        report.diagnostics.iter().any(|d| d.id == "SFR-E0077"),
        "{}",
        render_human(&report.diagnostics)
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn symbols_follow_a_dependency_import_and_show_it_as_written() {
    let dir = app_and_dyn_geo("symbols", APP_DYN);
    let main = dir.join("app").join("main.sfr");
    let main_path = main.to_str().unwrap().to_string();
    let shapes = dir
        .join("geo")
        .join("shapes.sfr")
        .to_str()
        .unwrap()
        .to_string();
    let symbols = sarfarc::file_symbols_open(&main_path, APP_DYN, &[]).unwrap();
    let module = &symbols[0];
    assert_eq!(module.name, "geo");
    assert_eq!(module.signature, "import \"geo:shapes.sfr\" as geo");
    let children: Vec<(&str, &str, &str)> = module
        .children
        .iter()
        .map(|c| (c.name.as_str(), c.signature.as_str(), c.file.as_str()))
        .collect();
    assert_eq!(
        children,
        [
            ("geo.EVENS", "pub const EVENS: range", shapes.as_str()),
            ("geo.SIDES", "pub const SIDES: range", shapes.as_str()),
            ("geo.Shape", "pub trait Shape", shapes.as_str()),
            ("geo.Square", "pub struct Square", shapes.as_str()),
            (
                "geo.total",
                "pub total(shapes: &[dyn geo.Shape]) -> int",
                shapes.as_str()
            ),
        ]
    );
    // Workspace symbols: a root holding both packages lists both, and a
    // root elsewhere still reaches the dependency through the open file.
    let names = |found: Vec<sarfarc::WorkspaceSymbol>| -> Vec<(String, String)> {
        found.into_iter().map(|s| (s.name, s.file)).collect()
    };
    let main_file = main.display().to_string();
    assert_eq!(
        names(sarfarc::workspace_symbols(
            "total",
            std::slice::from_ref(&dir),
            &[]
        )),
        [("total".to_string(), shapes.clone())]
    );
    assert!(names(sarfarc::workspace_symbols(
        "Dot",
        std::slice::from_ref(&dir),
        &[]
    ))
    .contains(&("Dot".to_string(), main_file.clone())));
    let elsewhere = dir.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    let open = [(main_path.clone(), APP_DYN.to_string())];
    assert_eq!(
        names(sarfarc::workspace_symbols("SIDES", &[elsewhere], &open)),
        [("SIDES".to_string(), shapes.clone())]
    );
    let _ = fs::remove_dir_all(dir);
}
