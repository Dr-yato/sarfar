//! v0.40: a better `sarfar test`. Excluding tests by name, a step limit so
//! an endless loop fails its test instead of hanging, listing tests without
//! running them, and running every test file under a directory.

use std::fs;
use std::path::{Path, PathBuf};

use sarfarc::{
    declares_tests, list_tests, run_source_with, test_directory, test_source, test_source_opts,
    RunOptions, SuiteReport, TestOptions, DEFAULT_TEST_STEPS,
};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-testing2-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

const THREE: &str = "\
test \"fast add\" {
    assert_eq(1 + 1, 2)
}

test \"slow sum\" {
    mut total := 0
    for i in 0..1000 {
        total = total + i
    }
    assert_eq(total, 499500)
}

test \"fast compare\" {
    assert(2 > 1)
}
";

// ---------------------------------------------------------------- --skip

#[test]
fn skip_leaves_out_tests_whose_name_contains_it() {
    let options = TestOptions {
        skip: vec!["slow".into()],
        ..TestOptions::default()
    };
    let report = test_source_opts("t.sfr", THREE, &options);
    assert!(report.ok);
    let names: Vec<&str> = report.tests.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["fast add", "fast compare"]);
    assert_eq!(report.passed, 2);
    assert_eq!(report.skipped, 1);
    assert_eq!(report.filtered_out, 0);
}

#[test]
fn filter_selects_first_and_skip_then_leaves_out() {
    let options = TestOptions {
        filter: Some("fast".into()),
        skip: vec!["compare".into(), "nothing matches this".into()],
        ..TestOptions::default()
    };
    let report = test_source_opts("t.sfr", THREE, &options);
    let names: Vec<&str> = report.tests.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["fast add"]);
    assert_eq!(report.filtered_out, 1);
    assert_eq!(report.skipped, 1);
}

#[test]
fn a_report_without_skips_still_reads_as_before() {
    let report = test_source("t.sfr", THREE);
    assert_eq!(report.skipped, 0);
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["skipped"], 0);
    // Older reports had no `skipped`; they still read.
    let mut old = json.clone();
    old.as_object_mut().unwrap().remove("skipped");
    let back: sarfarc::TestReport = serde_json::from_value(old).unwrap();
    assert_eq!(back.skipped, 0);
}

// ---------------------------------------------------------------- step limit

const ENDLESS: &str = "\
test \"before\" {
    assert(true)
}

test \"spins\" {
    mut n := 0
    while n >= 0 {
        n = n % 7
    }
}

test \"after\" {
    echo(\"still running\")
}
";

#[test]
fn an_endless_loop_fails_only_its_test() {
    let options = TestOptions {
        max_steps: Some(10_000),
        ..TestOptions::default()
    };
    let report = test_source_opts("t.sfr", ENDLESS, &options);
    let outcomes: Vec<(&str, bool)> = report
        .tests
        .iter()
        .map(|t| (t.name.as_str(), t.ok))
        .collect();
    assert_eq!(
        outcomes,
        [("before", true), ("spins", false), ("after", true)]
    );
    let d = &report.tests[1].diagnostics[0];
    assert_eq!(d.id, "SFR-E0064");
    assert_eq!(d.category, sarfarc::Category::Runtime);
    assert!(d.message.contains("10000"), "{}", d.message);
    assert_eq!(d.span.start.line, 7, "points into the loop: {:?}", d.span);
    assert_eq!(report.tests[2].stdout, "still running\n");
}

#[test]
fn every_test_gets_the_full_limit() {
    // Each of the two tests takes a few thousand steps; together they
    // would pass the limit, but each one alone does not.
    let src = "\
test \"one\" {
    mut t := 0
    for i in 0..500 {
        t = t + i
    }
}

test \"two\" {
    mut t := 0
    for i in 0..500 {
        t = t + i
    }
}
";
    let options = TestOptions {
        max_steps: Some(6_000),
        ..TestOptions::default()
    };
    let report = test_source_opts("t.sfr", src, &options);
    assert!(report.ok, "{:?}", report.tests);
}

#[test]
fn tests_have_a_generous_default_limit_and_programs_none() {
    assert_eq!(DEFAULT_TEST_STEPS, 50_000_000);
    assert_eq!(TestOptions::default().max_steps, None);
    assert_eq!(RunOptions::default().max_steps, None);
    let report = run_source_with(
        "t.sfr",
        "main {\n    mut t := 0\n    for i in 0..100000 {\n        t = t + 1\n    }\n    echo(t)\n}\n",
        &RunOptions::default(),
    );
    assert!(report.ok);
    assert_eq!(report.stdout, "100000\n");
}

#[test]
fn a_program_run_may_set_a_step_limit_too() {
    let options = RunOptions {
        max_steps: Some(500),
        ..RunOptions::default()
    };
    let report = run_source_with(
        "t.sfr",
        "main {\n    echo(\"start\")\n    while true {\n        echo(\"x\")\n    }\n}\n",
        &options,
    );
    assert!(!report.ok);
    assert_eq!(report.diagnostics[0].id, "SFR-E0064");
    assert!(report.stdout.starts_with("start\nx\n"));
}

// ---------------------------------------------------------------- listing

#[test]
fn listing_names_the_tests_without_running_them() {
    let names = list_tests("t.sfr", ENDLESS, &TestOptions::default()).unwrap();
    assert_eq!(names, ["before", "spins", "after"]);
    let options = TestOptions {
        filter: Some("e".into()),
        skip: vec!["aft".into()],
        ..TestOptions::default()
    };
    let names = list_tests("t.sfr", ENDLESS, &options).unwrap();
    assert_eq!(names, ["before"]);
}

#[test]
fn listing_does_not_type_check_but_needs_the_program_to_parse() {
    let names = list_tests(
        "t.sfr",
        "test \"typed wrong\" {\n    x: int := \"no\"\n}\n",
        &TestOptions::default(),
    )
    .unwrap();
    assert_eq!(names, ["typed wrong"]);
    let errors = list_tests("t.sfr", "test \"open\" {\n", &TestOptions::default()).unwrap_err();
    assert_eq!(errors[0].id, "SFR-E0005");
}

#[test]
fn listing_includes_tests_in_imported_files() {
    let dir = temp_dir("list-imports");
    write(&dir, "lib.sfr", "test \"in lib\" {\n    assert(true)\n}\n");
    write(
        &dir,
        "main.sfr",
        "import \"lib.sfr\"\n\ntest \"in main\" {\n    assert(true)\n}\n",
    );
    let main = dir.join("main.sfr");
    let source = fs::read_to_string(&main).unwrap();
    let names = list_tests(main.to_str().unwrap(), &source, &TestOptions::default()).unwrap();
    assert_eq!(names, ["in lib", "in main"]);
    let _ = fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------- directories

#[test]
fn declares_tests_looks_for_a_test_block() {
    assert!(declares_tests("t.sfr", THREE));
    assert!(!declares_tests("t.sfr", "main {\n    echo(1)\n}\n"));
    // A file that does not parse is judged by its lines.
    assert!(declares_tests("t.sfr", "test \"broken\" {\n    echo(\n"));
    assert!(!declares_tests("t.sfr", "main {\n    echo(\n"));
    // `test` as a function name is not a test block.
    assert!(!declares_tests(
        "t.sfr",
        "test(n: int) -> int {\n    return n\n}\n\nmain {\n    echo(test(1))\n}\n"
    ));
}

#[test]
fn a_directory_runs_every_file_that_has_tests() {
    let dir = temp_dir("dir");
    write(&dir, "a.sfr", "test \"a passes\" {\n    assert(true)\n}\n");
    write(
        &dir,
        "sub/b.sfr",
        "test \"b passes\" {\n    assert(true)\n}\n\ntest \"b fails\" {\n    assert_eq(1, 2)\n}\n",
    );
    // No tests, and broken: not part of the run.
    write(&dir, "c.sfr", "main {\n    echo(nope)\n}\n");
    // Tests, but does not check: counts as a failed file.
    write(&dir, "d.sfr", "test \"d\" {\n    x: int := \"no\"\n}\n");
    write(&dir, "notes.txt", "test \"not sarfar\" {\n}\n");
    write(
        &dir,
        ".hidden/e.sfr",
        "test \"hidden\" {\n    assert(false)\n}\n",
    );
    let suite = test_directory(&dir, &TestOptions::default());
    let files: Vec<String> = suite
        .files
        .iter()
        .map(|f| {
            Path::new(&f.file)
                .strip_prefix(&dir)
                .unwrap()
                .display()
                .to_string()
        })
        .collect();
    // Joined with the platform's separator (v0.55): `sub\b.sfr` on Windows.
    let b = Path::new("sub").join("b.sfr").display().to_string();
    assert_eq!(files, ["a.sfr", "d.sfr", b.as_str()]);
    assert!(!suite.ok);
    assert_eq!(suite.passed, 2);
    assert_eq!(suite.failed, 1);
    assert_eq!(suite.files_failed, 1);
    assert_eq!(suite.files[1].report.diagnostics[0].id, "SFR-E0008");
    assert_eq!(
        suite.files[2].report.tests[1].diagnostics[0].id,
        "SFR-E0059"
    );
    assert_eq!(suite.exit_code(), 1);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_directory_applies_the_options_to_every_file() {
    let dir = temp_dir("dir-options");
    write(&dir, "one.sfr", THREE);
    write(&dir, "two.sfr", ENDLESS);
    let options = TestOptions {
        filter: Some("f".into()),
        skip: vec!["compare".into()],
        max_steps: Some(10_000),
        ..TestOptions::default()
    };
    let suite = test_directory(&dir, &options);
    // one.sfr: "fast add" runs, "fast compare" is skipped, "slow sum" has
    // no `f`. two.sfr: "before" and "after" run, "spins" has no `f`.
    assert_eq!(suite.passed, 3);
    assert_eq!(suite.failed, 0);
    assert_eq!(suite.skipped, 1);
    assert_eq!(suite.filtered_out, 2);
    assert!(suite.ok);
    assert_eq!(suite.exit_code(), 0);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn an_empty_directory_passes_with_no_files() {
    let dir = temp_dir("empty");
    let suite = test_directory(&dir, &TestOptions::default());
    assert!(suite.ok);
    assert!(suite.files.is_empty());
    assert_eq!(suite.exit_code(), 0);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_suite_report_round_trips_through_json() {
    let dir = temp_dir("json");
    write(&dir, "a.sfr", "test \"x\" {\n    assert_eq(1, 2)\n}\n");
    let suite = test_directory(&dir, &TestOptions::default());
    let json = serde_json::to_string(&suite).unwrap();
    let back: SuiteReport = serde_json::from_str(&json).unwrap();
    assert_eq!(back, suite);
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["ok"], false);
    assert_eq!(value["failed"], 1);
    assert_eq!(value["files_failed"], 0);
    assert_eq!(value["files"][0]["report"]["tests"][0]["name"], "x");
    let _ = fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------- what counts

fn limited(steps: u64) -> TestOptions {
    TestOptions {
        max_steps: Some(steps),
        ..TestOptions::default()
    }
}

/// The one diagnostic of the test called `name`, which must have failed.
fn failure<'a>(report: &'a sarfarc::TestReport, name: &str) -> &'a sarfarc::Diagnostic {
    let test = report
        .tests
        .iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| panic!("no test `{name}` in {:?}", report.tests));
    assert!(!test.ok, "`{name}` passed");
    &test.diagnostics[0]
}

#[test]
fn recursion_without_a_loop_is_counted_too() {
    // Never deeper than 40 calls, so the recursion limit never stops it,
    // but 2^40 calls would never end in practice.
    let src = "\
grow(depth: int) -> int {
    if depth == 0 {
        return 1
    }
    return grow(depth - 1) + grow(depth - 1)
}

test \"grows\" {
    echo(grow(40))
}
";
    let report = test_source_opts("t.sfr", src, &limited(10_000));
    let d = failure(&report, "grows");
    assert_eq!(d.id, "SFR-E0064");
    assert_eq!(d.span.start.line, 5, "points at the call: {:?}", d.span);
}

#[test]
fn steps_inside_called_functions_count() {
    // Each call does a little work and returns; the loop that makes the
    // calls is in the test, the work is not.
    let src = "\
work(n: int) -> int {
    mut t := 0
    for i in 0..n {
        t = t + i
    }
    return t
}

test \"calls\" {
    mut total := 0
    repeat 1000 {
        total = total + work(100)
    }
}
";
    let report = test_source_opts("t.sfr", src, &limited(20_000));
    assert_eq!(failure(&report, "calls").id, "SFR-E0064");
    // The same test passes when it has room.
    let report = test_source_opts("t.sfr", src, &limited(10_000_000));
    assert!(report.ok, "{:?}", report.tests);
}

/// An array literal `[0, 1, ..., n - 1]`.
fn numbers(n: usize) -> String {
    let items: Vec<String> = (0..n).map(|i| i.to_string()).collect();
    format!("[{}]", items.join(", "))
}

#[test]
fn work_done_by_the_prelude_counts_and_is_reported_at_the_programs_call() {
    // `map`, `fold`, and `sort_by` loop inside the prelude; the limit still
    // stops them, and the diagnostic points at the test's own line, not
    // into the prelude.
    let xs = numbers(100);
    let src = format!(
        "\
test \"maps\" {{
    xs := {xs}
    ys := map(&xs, fn(x: int) -> int {{ x * 2 }})
    echo(len(ys))
}}

test \"sorts\" {{
    mut xs := {xs}
    sort_by(&mut xs, fn(a: int, b: int) -> bool {{ a > b }})
}}

test \"folds\" {{
    xs := {xs}
    echo(fold(&xs, 0, fn(a: int, b: int) -> int {{ a + b }}))
}}
"
    );
    let report = test_source_opts("t.sfr", &src, &limited(400));
    for (name, line) in [("maps", 3), ("sorts", 9), ("folds", 14)] {
        let d = failure(&report, name);
        assert_eq!(d.id, "SFR-E0064", "{name}");
        assert_eq!(d.span.start.line, line, "{name}: {:?}", d.span);
        assert_eq!(d.file, "t.sfr", "{name}");
    }
    // With room, the same tests pass.
    let report = test_source_opts("t.sfr", &src, &limited(1_000_000));
    assert!(report.ok, "{:?}", report.tests);
}

#[test]
fn recursion_through_the_prelude_is_counted_and_never_reported_inside_it() {
    // Each level calls `fold`, whose closure calls the next level: the
    // work is all in calls made by the prelude.
    let src = "\
grow(depth: int) -> int {
    if depth == 0 {
        return 1
    }
    xs := [depth, depth]
    return fold(&xs, 0, fn(acc: int, x: int) -> int { acc + grow(x - 1) })
}

test \"grows through fold\" {
    echo(grow(40))
}
";
    for steps in [1_000, 1_001, 1_002, 1_003, 5_000, 77_777] {
        let report = test_source_opts("t.sfr", src, &limited(steps));
        let d = failure(&report, "grows through fold");
        assert_eq!(d.id, "SFR-E0064");
        assert_eq!(d.file, "t.sfr");
        assert!(
            (1..=11).contains(&d.span.start.line),
            "{steps}: points into the prelude: {:?}",
            d.span
        );
        assert!(!d.snippet.trim().is_empty(), "{steps}");
    }
}

#[test]
fn an_endless_closure_called_by_the_prelude_is_stopped_inside_the_closure() {
    let src = "\
test \"spins in a closure\" {
    xs := [1, 2, 3]
    ys := map(&xs, fn(x: int) -> int {
        mut n := x
        while n > 0 {
            n = n + 1 - 1
        }
        return n
    })
}
";
    let report = test_source_opts("t.sfr", src, &limited(10_000));
    let d = failure(&report, "spins in a closure");
    assert_eq!(d.id, "SFR-E0064");
    assert_eq!(d.span.start.line, 5, "{:?}", d.span);
}

#[test]
fn every_kind_of_loop_is_stopped() {
    let src = "\
test \"while\" {
    while true {
    }
}

test \"while with continue\" {
    mut n := 0
    while n < 10 {
        n = 0
        continue
    }
}

test \"repeat\" {
    repeat 1000000000 {
    }
}

test \"for over a range\" {
    for i in 0..1000000000 {
    }
}

test \"for over a range with continue\" {
    for i in 0..1000000000 {
        continue
    }
}

test \"for over an array\" {
    xs := XS
    for x in &xs {
    }
}

test \"for over a map\" {
    m := {1: 2, 3: 4}
    while true {
        for k in clone(m) {
            continue
        }
    }
}
"
    .replace("XS", &numbers(3_000));
    let report = test_source_opts("t.sfr", &src, &limited(1_000));
    assert_eq!(report.tests.len(), 7);
    for test in &report.tests {
        assert!(!test.ok, "{} passed", test.name);
        assert_eq!(test.diagnostics[0].id, "SFR-E0064", "{}", test.name);
    }
}

#[test]
fn a_test_in_an_imported_file_that_never_ends_points_at_that_file() {
    let dir = temp_dir("steps-import");
    write(
        &dir,
        "lib.sfr",
        "test \"spins in lib\" {\n    while true {\n    }\n}\n",
    );
    write(
        &dir,
        "main.sfr",
        "import \"lib.sfr\"\n\ntest \"in main\" {\n    assert(true)\n}\n",
    );
    let main = dir.join("main.sfr");
    let source = fs::read_to_string(&main).unwrap();
    let report = test_source_opts(main.to_str().unwrap(), &source, &limited(1_000));
    let d = failure(&report, "spins in lib");
    assert_eq!(d.id, "SFR-E0064");
    assert!(d.file.ends_with("lib.sfr"), "{}", d.file);
    assert_eq!(d.span.start.line, 2);
    assert!(report.tests[1].ok);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn the_limit_comes_from_the_test_options_then_the_run_options() {
    let spin = "test \"spins\" {\n    while true {\n    }\n}\n";
    // The run options' limit is used when the test options have none.
    let options = TestOptions {
        run: RunOptions {
            max_steps: Some(321),
            ..RunOptions::default()
        },
        ..TestOptions::default()
    };
    let report = test_source_opts("t.sfr", spin, &options);
    assert!(failure(&report, "spins").message.contains("321"));
    // The test options' own limit wins.
    let options = TestOptions {
        max_steps: Some(123),
        ..options
    };
    let report = test_source_opts("t.sfr", spin, &options);
    assert!(failure(&report, "spins").message.contains("123"));
}

// ---------------------------------------------------------------- directories, more

#[test]
fn hidden_files_are_left_out_but_a_hidden_directory_given_by_name_runs() {
    let dir = temp_dir("hidden");
    write(&dir, "a.sfr", "test \"a\" {\n    assert(true)\n}\n");
    write(&dir, ".b.sfr", "test \"b\" {\n    assert(false)\n}\n");
    write(&dir, ".cache/c.sfr", "test \"c\" {\n    assert(false)\n}\n");
    let suite = test_directory(&dir, &TestOptions::default());
    assert_eq!(suite.files.len(), 1, "{:?}", suite.files);
    assert!(suite.ok);
    // Asked for by name, a hidden directory is run like any other.
    let suite = test_directory(&dir.join(".cache"), &TestOptions::default());
    assert_eq!(suite.files.len(), 1);
    assert_eq!(suite.failed, 1);
    let _ = fs::remove_dir_all(dir);
}

// Unix only: making a symbolic link on Windows needs administrator
// rights or Developer Mode, and a link there is a file link or a
// directory link, so `std` has no one call for it.
#[cfg(unix)]
#[test]
fn symbolic_links_to_directories_are_not_followed() {
    let dir = temp_dir("links");
    let outside = temp_dir("links-outside");
    write(&outside, "far.sfr", "test \"far\" {\n    assert(true)\n}\n");
    write(&dir, "near.sfr", "test \"near\" {\n    assert(true)\n}\n");
    write(
        &dir,
        "sub/deep.sfr",
        "test \"deep\" {\n    assert(true)\n}\n",
    );
    std::os::unix::fs::symlink(&outside, dir.join("elsewhere")).unwrap();
    // A link back up would loop forever if it were followed.
    std::os::unix::fs::symlink(&dir, dir.join("sub/up")).unwrap();
    // Even when its name ends in .sfr.
    std::os::unix::fs::symlink(&outside, dir.join("looks-like.sfr")).unwrap();
    // A link to a file is a file.
    std::os::unix::fs::symlink(outside.join("far.sfr"), dir.join("linked.sfr")).unwrap();
    let suite = test_directory(&dir, &TestOptions::default());
    let files: Vec<String> = suite
        .files
        .iter()
        .map(|f| {
            Path::new(&f.file)
                .strip_prefix(&dir)
                .unwrap()
                .display()
                .to_string()
        })
        .collect();
    assert_eq!(files, ["linked.sfr", "near.sfr", "sub/deep.sfr"]);
    assert!(suite.ok, "{suite:?}");
    let _ = fs::remove_dir_all(dir);
    let _ = fs::remove_dir_all(outside);
}

#[test]
fn a_file_with_tests_that_does_not_parse_fails_as_a_whole() {
    let dir = temp_dir("parse");
    write(&dir, "a.sfr", "test \"a\" {\n    assert(true)\n}\n");
    write(
        &dir,
        "broken.sfr",
        "test \"fine\" {\n    assert(true)\n}\n\ntest \"open\" {\n    echo(\n",
    );
    let suite = test_directory(&dir, &TestOptions::default());
    assert_eq!(suite.files.len(), 2);
    let broken = &suite.files[1];
    assert!(broken.file.ends_with("broken.sfr"));
    assert!(broken.report.tests.is_empty(), "none of its tests ran");
    assert!(!broken.report.diagnostics.is_empty());
    assert_eq!(suite.files_failed, 1);
    assert_eq!(suite.passed, 1);
    assert!(!suite.ok);
    assert_eq!(suite.exit_code(), 1);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_test_file_imported_by_another_runs_its_tests_in_both() {
    let dir = temp_dir("imported");
    write(
        &dir,
        "lib.sfr",
        "double(n: int) -> int {\n    return n * 2\n}\n\ntest \"lib doubles\" {\n    assert_eq(double(2), 4)\n}\n",
    );
    write(
        &dir,
        "uses.sfr",
        "import \"lib.sfr\"\n\ntest \"uses double\" {\n    assert_eq(double(3), 6)\n}\n",
    );
    let suite = test_directory(&dir, &TestOptions::default());
    let names: Vec<Vec<&str>> = suite
        .files
        .iter()
        .map(|f| f.report.tests.iter().map(|t| t.name.as_str()).collect())
        .collect();
    assert_eq!(
        names,
        [vec!["lib doubles"], vec!["lib doubles", "uses double"]]
    );
    assert_eq!(suite.passed, 3);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn an_endless_test_in_one_file_does_not_stop_the_other_files() {
    let dir = temp_dir("dir-steps");
    write(&dir, "a_spin.sfr", ENDLESS);
    write(
        &dir,
        "b_after.sfr",
        "test \"later file\" {\n    assert(true)\n}\n",
    );
    let suite = test_directory(&dir, &limited(10_000));
    assert_eq!(suite.files.len(), 2);
    assert_eq!(suite.failed, 1);
    assert_eq!(suite.passed, 3);
    assert_eq!(
        suite.files[0].report.tests[1].diagnostics[0].id,
        "SFR-E0064"
    );
    assert!(suite.files[1].report.ok);
    assert_eq!(suite.exit_code(), 1);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_file_that_cannot_be_read_is_reported_and_exits_3() {
    let dir = temp_dir("unreadable");
    write(&dir, "a.sfr", "test \"a\" {\n    assert(true)\n}\n");
    // Not UTF-8, so it cannot be read as source.
    fs::write(dir.join("b.sfr"), [0xff, 0xfe, b't', b'e', b's', b't']).unwrap();
    let suite = test_directory(&dir, &TestOptions::default());
    assert_eq!(suite.files.len(), 2);
    assert_eq!(suite.files[1].report.diagnostics[0].id, "SFR-E0024");
    assert_eq!(suite.files_failed, 1);
    assert_eq!(suite.passed, 1);
    assert_eq!(suite.exit_code(), 3);
    let _ = fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------- constants (v0.36)

#[test]
fn constants_are_computed_before_the_test_and_do_not_use_its_steps() {
    // Computing BIG takes more steps than the test does; together they
    // take more than the limit. Since v0.79 constants are held to the
    // limit too, as all straight-line code is; the count for the test
    // starts again once they are done.
    let src = format!(
        "\
const BIG := {}

test \"small\" {{
    mut t := 0
    for i in 0..10 {{
        t = t + i
    }}
    assert_eq(t, 45)
    assert_eq(BIG[299], 299)
}}
",
        numbers(300)
    );
    let report = test_source_opts("t.sfr", &src, &limited(350));
    assert!(report.ok, "{:?}", report.tests);
    let report = test_source_opts("t.sfr", &src, &limited(200));
    assert_eq!(report.tests[0].diagnostics[0].id, "SFR-E0064");
}

#[test]
fn an_error_in_a_constant_fails_the_tests_of_its_file_only() {
    let dir = temp_dir("dir-constants");
    write(
        &dir,
        "a.sfr",
        "const RATIO := 10 / 0\n\ntest \"one\" {\n    assert(true)\n}\n\ntest \"two\" {\n    echo(\"never\")\n}\n",
    );
    write(
        &dir,
        "b.sfr",
        "const LIMIT := 3\n\ntest \"three\" {\n    assert_eq(LIMIT, 3)\n}\n",
    );
    let suite = test_directory(&dir, &TestOptions::default());
    assert_eq!(suite.files.len(), 2);
    let bad = &suite.files[0].report;
    // The file checked; each of its tests stopped where the constant failed.
    assert!(bad.diagnostics.is_empty());
    assert_eq!(bad.failed, 2);
    for test in &bad.tests {
        assert_eq!(test.stdout, "");
        assert_eq!(test.diagnostics[0].id, "SFR-E0019");
        assert_eq!(test.diagnostics[0].span.start.line, 1);
    }
    assert!(suite.files[1].report.ok);
    assert_eq!((suite.passed, suite.failed, suite.files_failed), (1, 2, 0));
    assert_eq!(suite.exit_code(), 1);
    let _ = fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------- work inside one step

#[test]
fn copying_a_big_value_counts_a_step_per_element() {
    // `clone(xs)` copies 10,000 strings in one op. Counted as one step,
    // a loop of such copies could run for hours under the limit.
    let src = "\
test \"copies forever\" {
    xs := chars(repeated(\"ab\", 5000))
    mut n := 0
    while n < 100 {
        copy := clone(xs)
        n = n + 1
    }
}

test \"copies a few times\" {
    xs := chars(repeated(\"ab\", 5000))
    mut n := 0
    while n < 5 {
        copy := clone(xs)
        n = n + 1
    }
}
";
    let report = test_source_opts("t.sfr", src, &limited(100_000));
    let d = failure(&report, "copies forever");
    assert_eq!(d.id, "SFR-E0064");
    assert_eq!(d.span.start.line, 4, "points at the loop: {:?}", d.span);
    assert!(report.tests[1].ok, "{:?}", report.tests[1]);
}

#[test]
fn built_ins_count_the_size_of_what_they_build_or_reorder() {
    let src = "\
test \"builds text\" {
    mut n := 0
    while n < 300 {
        s := repeated(\"x\", 1000000)
        n = n + 1
    }
}

test \"joins\" {
    mut n := 0
    while n < 300 {
        s := join([repeated(\"x\", 500000), repeated(\"y\", 500000)], \"\")
        n = n + 1
    }
}

test \"sorts in place\" {
    mut xs := chars(repeated(\"ba\", 5000))
    mut n := 0
    while n < 100 {
        sort(&mut xs)
        reverse(&mut xs)
        n = n + 1
    }
}

test \"a few of each\" {
    s := repeated(\"x\", 1000000)
    mut xs := chars(repeated(\"ba\", 500))
    sort(&mut xs)
    assert_eq(len(s), 1000000)
}
";
    let report = test_source_opts("t.sfr", src, &limited(100_000));
    for (name, line) in [("builds text", 3), ("joins", 11), ("sorts in place", 20)] {
        let d = failure(&report, name);
        assert_eq!(d.id, "SFR-E0064", "{name}");
        assert_eq!(d.span.start.line, line, "{name}: {:?}", d.span);
    }
    assert!(report.tests[3].ok, "{:?}", report.tests[3]);
}

#[test]
fn lending_or_reading_one_element_of_a_big_value_is_not_charged_for_all_of_it() {
    let src = "\
grow(xs: &mut [string]) -> int {
    return push(&mut xs, \"z\")
}

test \"loans and element reads\" {
    mut xs := chars(repeated(\"ab\", 5000))
    mut n := 0
    while n < 1000 {
        grow(&mut xs)
        first := clone(xs[0])
        n = n + 1
    }
    assert_eq(len(xs), 11000)
}
";
    let report = test_source_opts("t.sfr", src, &limited(100_000));
    assert!(report.ok, "{:?} {:?}", report.diagnostics, report.tests);
}

// ---------------------------------------------------------------- directories, review

#[test]
fn a_directory_that_cannot_be_read_is_reported_and_exits_3() {
    let dir = temp_dir("dir-missing");
    let missing = dir.join("missing");
    let suite = test_directory(&missing, &TestOptions::default());
    assert_eq!(suite.files.len(), 1, "{suite:?}");
    assert_eq!(suite.files[0].file, missing.display().to_string());
    assert_eq!(suite.files[0].report.diagnostics[0].id, "SFR-E0024");
    assert_eq!(suite.files_failed, 1);
    assert!(!suite.ok);
    assert_eq!(suite.exit_code(), 3);
    let _ = fs::remove_dir_all(dir);
}

// Unix only: it takes away a directory's read permission with
// `chmod 000`. Windows has no such mode bits (its read-only attribute
// does not stop a directory being listed), and its access lists are not
// in `std`.
#[cfg(unix)]
#[test]
fn a_subdirectory_that_cannot_be_read_is_reported_not_skipped() {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp_dir("dir-locked");
    write(&dir, "a.sfr", "test \"a\" {\n    assert(true)\n}\n");
    write(&dir, "locked/b.sfr", "test \"b\" {\n    assert(false)\n}\n");
    let locked = dir.join("locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let readable_anyway = fs::read_dir(&locked).is_ok();
    let suite = test_directory(&dir, &TestOptions::default());
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    let _ = fs::remove_dir_all(&dir);
    if readable_anyway {
        // Running as root: permissions do not stop it. The missing-directory
        // test covers the same path.
        return;
    }
    assert_eq!(suite.files.len(), 2, "{suite:?}");
    assert_eq!(suite.files[1].file, locked.display().to_string());
    assert_eq!(suite.files[1].report.diagnostics[0].id, "SFR-E0024");
    assert_eq!(suite.exit_code(), 3);
}

// Unix only: it makes a named pipe in a directory with `mkfifo`. On
// Windows named pipes live under `\\.\pipe\`, never in a directory a
// walk could reach.
#[cfg(unix)]
#[test]
fn only_regular_files_are_read_so_a_pipe_cannot_hang_the_run() {
    let dir = temp_dir("dir-fifo");
    write(&dir, "a.sfr", "test \"a\" {\n    assert(true)\n}\n");
    let made = std::process::Command::new("mkfifo")
        .arg(dir.join("pipe.sfr"))
        .status();
    if !made.is_ok_and(|status| status.success()) {
        let _ = fs::remove_dir_all(&dir);
        return;
    }
    let (send, receive) = std::sync::mpsc::channel();
    let walked = dir.clone();
    std::thread::spawn(move || {
        let _ = send.send(test_directory(&walked, &TestOptions::default()));
    });
    let suite = receive
        .recv_timeout(std::time::Duration::from_secs(30))
        .expect("the run hung reading a named pipe");
    assert_eq!(suite.files.len(), 1, "{suite:?}");
    assert!(suite.files[0].file.ends_with("a.sfr"));
    assert!(suite.ok);
    let _ = fs::remove_dir_all(dir);
}

/// `d` and a character that is not Unicode, as a file name: the byte
/// `\xff` on Unix, an unpaired surrogate on Windows, whose NTFS takes any
/// UTF-16 (v0.55).
#[cfg(all(unix, not(target_os = "macos")))]
fn not_unicode_name() -> std::ffi::OsString {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::OsStr::from_bytes(b"d\xff").to_os_string()
}

#[cfg(windows)]
fn not_unicode_name() -> std::ffi::OsString {
    use std::os::windows::ffi::OsStringExt;
    std::ffi::OsString::from_wide(&[u16::from(b'd'), 0xd800])
}

// Not on macOS: its file systems (APFS, HFS+) refuse a name that is not
// UTF-8, so such a path cannot be made there (v0.48).
#[cfg(any(windows, all(unix, not(target_os = "macos"))))]
#[test]
fn a_path_that_is_not_utf8_is_reported_and_the_rest_still_run() {
    let dir = temp_dir("dir-bytes");
    write(&dir, "a.sfr", "test \"a\" {\n    assert(true)\n}\n");
    let odd = dir.join(not_unicode_name());
    fs::create_dir_all(&odd).unwrap();
    fs::write(odd.join("lib.sfr"), "one() -> int {\n    return 1\n}\n").unwrap();
    fs::write(
        odd.join("b.sfr"),
        "import \"lib.sfr\"\n\ntest \"b\" {\n    assert_eq(one(), 1)\n}\n",
    )
    .unwrap();
    let suite = test_directory(&dir, &TestOptions::default());
    assert_eq!(suite.files.len(), 2, "{suite:?}");
    assert!(suite.files[0].report.ok);
    let odd_file = &suite.files[1];
    assert!(odd_file.file.ends_with("b.sfr"), "{}", odd_file.file);
    let d = &odd_file.report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0024", "{d:?}");
    assert!(d.message.contains("UTF-8"), "{}", d.message);
    assert_eq!(suite.passed, 1);
    assert_eq!(suite.exit_code(), 3);
    let _ = fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------- tuple patterns (v0.37) and sets (v0.38)

#[test]
fn taking_tuples_apart_counts_the_size_of_what_is_copied() {
    // A `match` on a tuple, a `for` loop with a tuple pattern, and `:=`
    // with one each copy a tuple holding 10,000 strings every time round.
    let src = "\
test \"matches forever\" {
    xs := chars(repeated(\"ab\", 5000))
    mut n := 0
    while n < 100 {
        match (xs, n % 2) {
            (all, 0) { n = n + 1 }
            (_, k) { n = n + k }
        }
    }
}

test \"loops over pairs forever\" {
    pairs := [(chars(repeated(\"ab\", 5000)), 1)]
    mut total := 0
    while total < 100 {
        for (items, one) in &pairs {
            total = total + one
        }
    }
}

test \"unpacks forever\" {
    pair := (chars(repeated(\"ab\", 5000)), 1)
    mut total := 0
    while total < 100 {
        (items, one) := clone(pair)
        total = total + one
    }
}

test \"a few of each\" {
    xs := chars(repeated(\"ab\", 5000))
    match (xs, 1) {
        (all, 1) { assert_eq(len(all), 10000) }
        _ { assert(false) }
    }
    pairs := [(clone(xs), 1)]
    for (items, one) in &pairs {
        assert_eq(len(items), 10000)
    }
    (items, one) := clone(pairs[0])
    assert_eq(one, 1)
}
";
    // "a few of each" takes about 100,080 steps: since v0.79 straight-line
    // code is held to the limit too, so the limit is above that.
    let report = test_source_opts("t.sfr", src, &limited(200_000));
    for name in [
        "matches forever",
        "loops over pairs forever",
        "unpacks forever",
    ] {
        assert_eq!(failure(&report, name).id, "SFR-E0064", "{name}");
    }
    assert!(report.tests[3].ok, "{:?}", report.tests[3]);
    // Without a limit, the same work runs to the end.
    let report = test_source("t.sfr", &src.replace("< 100", "< 3"));
    assert!(report.ok, "{:?} {:?}", report.diagnostics, report.tests);
}

/// Two sets of 10,000 numbers, `a` and `b`, which share half of them.
const BIG_SETS: &str = "
    mut a: Set[int] := {}
    mut b: Set[int] := {}
    for i in 0..10000 {
        a.insert(i)
        b.insert(i + 5000)
    }
";

#[test]
fn set_operations_count_the_size_of_the_sets_they_read_and_build() {
    let src = format!(
        "\
test \"unions forever\" {{{BIG_SETS}
    mut n := 0
    while n < 100 {{
        both := a.union(&b)
        n = n + 1
    }}
}}

test \"intersections forever\" {{{BIG_SETS}
    mut n := 0
    while n < 100 {{
        shared := a.intersection(&b)
        n = n + 1
    }}
}}

test \"differences forever\" {{{BIG_SETS}
    mut n := 0
    while n < 100 {{
        left := a.difference(&b)
        n = n + 1
    }}
}}

test \"copies forever\" {{{BIG_SETS}
    mut n := 0
    while n < 100 {{
        copy := clone(a)
        n = n + 1
    }}
}}

test \"lists values forever\" {{{BIG_SETS}
    mut n := 0
    while n < 100 {{
        all := a.values()
        n = n + 1
    }}
}}

test \"a few of each\" {{{BIG_SETS}
    assert_eq(a.union(&b).len(), 15000)
    assert_eq(a.intersection(&b).len(), 5000)
    assert_eq(a.difference(&b).len(), 5000)
    assert_eq(clone(a).len(), 10000)
    assert_eq(len(a.values()), 10000)
}}
"
    );
    let report = test_source_opts("t.sfr", &src, &limited(1_000_000));
    for name in [
        "unions forever",
        "intersections forever",
        "differences forever",
        "copies forever",
        "lists values forever",
    ] {
        let d = failure(&report, name);
        assert_eq!(d.id, "SFR-E0064", "{name}");
        assert_eq!(
            d.span.start.line,
            line_of_loop(&src, name),
            "{name}: {:?}",
            d.span
        );
    }
    assert!(report.tests[5].ok, "{:?}", report.tests[5]);
}

/// The line of the first `while` in the test called `name`, from 1.
fn line_of_loop(src: &str, name: &str) -> u32 {
    let start = src.find(&format!("test \"{name}\"")).unwrap();
    let at = start + src[start..].find("    while").unwrap();
    src[..at].lines().count() as u32 + 1
}

#[test]
fn set_methods_that_do_not_walk_the_set_are_not_charged_for_its_size() {
    // `has`, `insert`, `remove`, and `len` on a set of 10,000 numbers, 10,000
    // times each: a step or a few each, as for `push` on an array.
    let src = format!(
        "\
test \"looks up\" {{{BIG_SETS}
    mut found := 0
    for i in 0..10000 {{
        if a.has(i * 2) {{
            found = found + 1
        }}
        b.remove(i)
        b.insert(i)
        found = found + a.len() - 10000
    }}
    assert_eq(found, 5000)
}}
"
    );
    let report = test_source_opts("t.sfr", &src, &limited(1_000_000));
    assert!(report.ok, "{:?} {:?}", report.diagnostics, report.tests);
}

#[test]
fn listing_reads_files_with_tuple_patterns_and_sets() {
    let src = "\
crossing(green: bool, walkers: bool) -> string {
    return match (green, walkers) {
        (true, false) { \"go\" }
        (true, true) { \"wait\" }
        (false, _) { \"stop\" }
    }
}

test \"tuple arms\" {
    assert_eq(crossing(true, false), \"go\")
}

test \"sets in patterns\" {
    for (name, tags) in [(\"a\", {1, 2}), (\"b\", {3})] {
        assert(tags.len() > 0)
    }
    (s, _) := ({\"x\"}, 1)
    assert(s.has(\"x\"))
}
";
    let names = list_tests("t.sfr", src, &TestOptions::default()).unwrap();
    assert_eq!(names, ["tuple arms", "sets in patterns"]);
    let options = TestOptions {
        skip: vec!["arms".into()],
        ..TestOptions::default()
    };
    assert_eq!(
        list_tests("t.sfr", src, &options).unwrap(),
        ["sets in patterns"]
    );
    assert!(declares_tests("t.sfr", src));
    let report = test_source_opts("t.sfr", src, &limited(DEFAULT_TEST_STEPS));
    assert!(report.ok, "{:?} {:?}", report.diagnostics, report.tests);
}

// ---------------------------------------------------------------- or-patterns, ranges, and `@` (v0.42)

#[test]
fn or_patterns_and_at_bindings_count_the_size_of_what_they_copy() {
    // `whole @` copies the whole subject, and an or-pattern's alternatives
    // read it again: with 10,000 strings in it, each time round costs
    // thousands of steps.
    let src = "\
test \"binds the whole forever\" {
    xs := chars(repeated(\"ab\", 5000))
    mut n := 0
    while n < 100 {
        match (xs, n % 2) {
            whole @ (_, 0) | (_, 1) { n = n + 1 }
            (_, _) { n = n + 1 }
        }
    }
}

test \"tries alternatives forever\" {
    xs := chars(repeated(\"ab\", 5000))
    mut n := 0
    while n < 100 {
        match (xs, n % 3) {
            (items, 2) | (items, 1) { n = n + 1 }
            (items, _) { n = n + len(items) - 9999 }
        }
    }
}

test \"ranges on ints stay cheap\" {
    mut n := 0
    mut small := 0
    while n < 1000 {
        match n {
            ..=-1 | 100.. { small = small }
            0..=9 | 10..100 { small = small + 1 }
            _ { small = small }
        }
        n = n + 1
    }
    assert_eq(small, 100)
}

test \"a few of each\" {
    xs := chars(repeated(\"ab\", 5000))
    match (xs, 1) {
        whole @ (items, 0) | (items, 1) { assert_eq(len(whole.0), len(items)) }
        (_, _) { assert(false) }
    }
}
";
    let report = test_source_opts("t.sfr", src, &limited(100_000));
    for name in ["binds the whole forever", "tries alternatives forever"] {
        let d = failure(&report, name);
        assert_eq!(d.id, "SFR-E0064", "{name}");
        assert_eq!(
            d.span.start.line,
            line_of_loop(src, name),
            "{name}: {:?}",
            d.span
        );
    }
    assert!(report.tests[2].ok, "{:?}", report.tests[2]);
    assert!(report.tests[3].ok, "{:?}", report.tests[3]);
}
