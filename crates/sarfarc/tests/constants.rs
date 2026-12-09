//! v0.36: top-level constants, `const NAME := expr` and
//! `const NAME: type := expr`, whose values are known before the program
//! runs and are copied fresh at every use.

use std::fs;

use sarfarc::{check_source, format_source, render_human, run_source, test_source, type_at};

fn assert_run(src: &str, expected: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        report.ok,
        "expected success, got\n{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected);
}

fn assert_static(src: &str, id: &str) {
    let report = check_source("test.sfr", src);
    assert!(
        report.diagnostics.iter().any(|d| d.id == id),
        "expected {id} in {}",
        render_human(&report.diagnostics)
    );
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert_eq!(executed.stdout, "");
}

// ---------------------------------------------------------------- values

#[test]
fn constants_of_every_simple_type() {
    assert_run(
        "\
const LIMIT := 10
const NAME := \"sarfar\"
const RATE: decimal := 0.2d
const PI := 3.14159
const ON := true

area(r: float) -> float {
    return PI * r * r
}

main {
    echo(LIMIT)
    echo(NAME)
    echo(RATE * 100d)
    echo(area(2.0))
    echo(ON)
}
",
        "10\nsarfar\n20.0\n12.56636\ntrue\n",
    );
}

#[test]
fn a_constant_may_use_other_constants_declared_anywhere() {
    assert_run(
        "\
const GREETING := \"hello, {NAME}\"
const DOUBLE := LIMIT * 2 + -1
const NAME := \"ada\"
const LIMIT := 10
const BIG := DOUBLE > 15 && !false

main {
    echo(GREETING)
    echo(DOUBLE)
    echo(BIG)
}
",
        "hello, ada\n19\ntrue\n",
    );
}

#[test]
fn constants_may_hold_arrays_tuples_maps_structs_and_variants() {
    assert_run(
        "\
struct Point {
    x: int,
    y: int
}

enum Color {
    Red,
    Green
}

const PRIMES := [2, 3, 5, 7]
const ORIGIN := Point(x: 0, y: 0)
const FAVORITE := Color.Green
const PAIR := (1, \"one\")
const NOTHING: Option[int] := Option.None
const SOME := Option.Some(value: PRIMES[1])
const TABLE := {\"a\": 1, \"b\": 2}

total(xs: &[int]) -> int {
    return fold(&xs, 0, fn(a: int, b: int) -> int { a + b })
}

main {
    echo(PRIMES[2])
    echo(total(&PRIMES))
    for p in PRIMES {
        echo(p)
    }
    echo(ORIGIN.x)
    echo(FAVORITE)
    echo(PAIR.1)
    echo(NOTHING)
    echo(SOME)
    echo(TABLE.get(\"b\").unwrap_or(0))
}
",
        "5\n17\n2\n3\n5\n7\n0\nColor.Green\none\nOption.None\nOption.Some(value: 3)\n2\n",
    );
}

#[test]
fn every_use_is_a_fresh_copy_so_nothing_moves() {
    assert_run(
        "\
const WORD := \"hey\"
const LIST := [1, 2]

take(s: string) -> int {
    return len(s)
}

main {
    echo(take(WORD))
    echo(take(WORD))
    mut copy := LIST
    push(&mut copy, 3)
    echo(copy)
    echo(LIST)
    repeat 2 {
        echo(take(WORD))
    }
}
",
        "3\n3\n[1, 2, 3]\n[1, 2]\n3\n3\n",
    );
}

#[test]
fn a_local_may_shadow_a_constant() {
    assert_run(
        "\
const LIMIT := 10

main {
    echo(LIMIT)
    {
        LIMIT := 3
        echo(LIMIT)
    }
    echo(LIMIT)
}
",
        "10\n3\n10\n",
    );
}

#[test]
fn constants_work_in_closures_generics_and_tests() {
    let src = "\
const STEP := 5

first[T](xs: &[T]) -> T {
    return clone(xs[0])
}

const STEPS := [STEP, STEP * 2]

main {
    add := fn(n: int) -> int { n + STEP }
    echo(add(1))
    echo(first(&STEPS))
}

test \"step\" {
    assert_eq(STEP, 5)
    assert_eq(STEPS, [5, 10])
}
";
    assert_run(src, "6\n5\n");
    let report = test_source("test.sfr", src);
    assert!(report.ok, "{:?}", report.tests);
    assert_eq!(report.passed, 1);
}

#[test]
fn constants_cross_imports() {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-constants-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("config.sfr"),
        "const PORT := 8080\nconst HOST := \"localhost\"\n",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    let src = "import \"config.sfr\"\n\nmain {\n    echo(\"{HOST}:{PORT}\")\n}\n";
    fs::write(&main, src).unwrap();
    let report = run_source(main.to_str().unwrap(), src);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "localhost:8080\n");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn an_overflow_in_a_constant_is_reported_when_the_program_starts() {
    let report = run_source(
        "test.sfr",
        "const BIG := 9223372036854775807 + 1\n\nmain {\n    echo(1)\n}\n",
    );
    assert!(!report.ok);
    assert_eq!(report.stdout, "");
    assert_eq!(report.diagnostics[0].id, "SFR-E0020");
    assert_eq!(report.diagnostics[0].span.start.line, 1);
}

#[test]
fn an_error_in_a_constant_stops_every_test() {
    let src = "\
const RATIO := 10 / 0

main {
    echo(RATIO)
}

test \"first\" {
    assert_eq(1, 1)
}

test \"second\" {
    echo(\"never\")
}
";
    let report = test_source("test.sfr", src);
    assert!(!report.ok);
    assert!(report.diagnostics.is_empty());
    assert_eq!(report.failed, 2);
    for test in &report.tests {
        assert_eq!(test.stdout, "");
        assert_eq!(test.diagnostics[0].id, "SFR-E0019");
        assert_eq!(test.diagnostics[0].span.start.line, 1);
    }
}

#[test]
fn a_constant_value_may_read_elements_and_fields_of_constants() {
    assert_run(
        "\
struct Point {
    x: int,
    y: int
}

const ORIGIN := Point(x: 3, y: 4)
const PAIR := (ORIGIN.y, \"four\")
const GRID := [[1, 2], [3, 4]]
const LAST := 1
const CORNER := GRID[LAST][LAST - 1] + ORIGIN.x + PAIR.0

main {
    echo(CORNER)
    mut total := 0
    for i in 0..2 {
        for j in 0..=LAST {
            total = total + GRID[i][j] * GRID[LAST][j]
        }
    }
    echo(total)
    echo(GRID[LAST])
    echo(PAIR.1)
}
",
        "10\n36\n[3, 4]\nfour\n",
    );
}

#[test]
fn hover_knows_a_constants_type() {
    let src = "const LIMIT := 10\n\nmain {\n    echo(LIMIT)\n}\n";
    let (_, ty) = type_at("test.sfr", src, 4, 10).expect("a type at LIMIT");
    assert_eq!(ty, "int");
}

#[test]
fn a_program_may_name_a_constant_like_a_prelude_function() {
    assert_run("const count := 3\n\nmain {\n    echo(count)\n}\n", "3\n");
}

// ---------------------------------------------------------------- errors

#[test]
fn a_constant_value_must_be_known_before_the_program_runs() {
    for init in [
        "len(\"abc\")",
        "helper",
        "fn(n: int) -> int { n }",
        "if true { 1 } else { 2 }",
        "parse_int(\"1\")?",
        "missing",
    ] {
        let src = format!(
            "helper(n: int) -> int {{\n    return n\n}}\n\nconst X := {init}\n\nmain {{\n    echo(1)\n}}\n"
        );
        assert_static(&src, "SFR-E0062");
    }
}

#[test]
fn constants_cannot_refer_to_each_other_in_a_cycle() {
    assert_static(
        "const A := B + 1\nconst B := A * 2\n\nmain {\n    echo(A)\n}\n",
        "SFR-E0062",
    );
    assert_static("const A := A\n\nmain {\n    echo(1)\n}\n", "SFR-E0062");
}

#[test]
fn constants_share_the_namespace_of_functions_and_types() {
    assert_static(
        "const go := 1\n\ngo() -> int {\n    return 2\n}\n\nmain {\n    echo(1)\n}\n",
        "SFR-E0007",
    );
    assert_static(
        "const A := 1\nconst A := 2\n\nmain {\n    echo(A)\n}\n",
        "SFR-E0007",
    );
    assert_static(
        "struct Point {\n    x: int\n}\n\nconst Point := 1\n\nmain {\n    echo(1)\n}\n",
        "SFR-E0007",
    );
}

#[test]
fn a_constant_cannot_be_changed() {
    assert_static(
        "const LIMIT := 1\n\nmain {\n    LIMIT = 2\n}\n",
        "SFR-E0012",
    );
    assert_static(
        "const LIST := [1]\n\nmain {\n    LIST[0] = 2\n}\n",
        "SFR-E0012",
    );
    assert_static(
        "const LIST := [1]\n\nmain {\n    push(&mut LIST, 2)\n}\n",
        "SFR-E0033",
    );
}

#[test]
fn a_constant_has_the_type_it_declares() {
    assert_static(
        "const X: int := \"one\"\n\nmain {\n    echo(X)\n}\n",
        "SFR-E0008",
    );
    assert_static(
        "const X := 1\n\nmain {\n    s: string := X\n}\n",
        "SFR-E0008",
    );
}

#[test]
fn a_constant_is_not_a_function() {
    assert_static("const X := 1\n\nmain {\n    echo(X(2))\n}\n", "SFR-E0010");
}

#[test]
fn a_constant_named_like_a_built_in_takes_the_name() {
    // Like a function of the same name, the constant wins in the program...
    assert_static(
        "const max := 10\n\nmain {\n    echo(max(1, 2))\n}\n",
        "SFR-E0010",
    );
    // ...while the prelude keeps calling the built-ins it uses.
    assert_run(
        "\
const push := 1
const len := 2
const panic := 3

main {
    xs := [1, 2, 3]
    echo(map(&xs, fn(n: int) -> int { n * push }))
    echo(Option.Some(value: len).expect(\"a value\"))
    echo(panic)
}
",
        "[1, 2, 3]\n2\n3\n",
    );
}

#[test]
fn the_first_part_that_is_not_constant_is_reported() {
    let report = check_source(
        "test.sfr",
        "const X := 1 + len(\"abc\")\n\nmain {\n    echo(X)\n}\n",
    );
    assert_eq!(report.diagnostics.len(), 1);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0062");
    assert_eq!(d.category, sarfarc::Category::Structure);
    assert!(d.message.contains("constant `X`"), "{}", d.message);
    assert!(d.message.contains("call"), "{}", d.message);
    assert_eq!((d.span.start.line, d.span.start.column), (1, 16));

    let report = check_source(
        "test.sfr",
        "const A := C\nconst B := A\nconst C := B\n\nmain {\n    echo(A)\n}\n",
    );
    assert_eq!(report.diagnostics.len(), 1);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0062");
    assert!(d.message.contains("depends on itself"), "{}", d.message);
}

#[test]
fn a_positional_struct_in_a_constant_is_the_usual_struct_error() {
    let src = "\
struct Point {
    x: int,
    y: int
}

const ORIGIN := Point(0, 0)

main {
    echo(ORIGIN.x)
}
";
    assert_static(src, "SFR-E0041");
    let report = check_source("test.sfr", src);
    assert!(report.diagnostics.iter().all(|d| d.id != "SFR-E0062"));
}

#[test]
fn constants_in_an_imported_file_are_checked_there() {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-constants-bad-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("config.sfr"), "const PORT := parse_int(\"80\")\n").unwrap();
    let main = dir.join("main.sfr");
    let src = "import \"config.sfr\"\n\nmain {\n    echo(1)\n}\n";
    fs::write(&main, src).unwrap();
    let report = check_source(main.to_str().unwrap(), src);
    assert_eq!(report.diagnostics.len(), 1);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0062");
    assert!(d.file.ends_with("config.sfr"), "{}", d.file);
    assert_eq!(d.span.start.line, 1);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn const_is_a_reserved_word() {
    assert_static("main {\n    const := 1\n}\n", "SFR-E0005");
    assert_static("const := 1\n\nmain {\n    echo(1)\n}\n", "SFR-E0005");
}

#[test]
fn a_misplaced_or_misspelled_constant_is_one_parse_error() {
    for (src, needle) in [
        ("const X = 1\n\nmain {\n    echo(X)\n}\n", "`:=`"),
        ("const X\n\nmain {\n    echo(1)\n}\n", "`:=`"),
        ("const X :=\n\nmain {\n    echo(1)\n}\n", "value"),
        ("main {\n    const X := 1\n    echo(X)\n}\n", "top level"),
    ] {
        let report = check_source("test.sfr", src);
        assert_eq!(
            report.diagnostics.len(),
            1,
            "{src}\n{}",
            render_human(&report.diagnostics)
        );
        let d = &report.diagnostics[0];
        assert_eq!(d.id, "SFR-E0005");
        assert!(
            d.message.contains(needle) || d.suggested_fix.as_deref().unwrap_or("").contains(needle),
            "{src}: {} / {:?}",
            d.message,
            d.suggested_fix
        );
    }
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_prints_constants() {
    let src = "\
// settings
const   LIMIT:int:=10 // the most
const NAMES := [ \"a\",\"b\" ]

main {
    echo(LIMIT)
    echo(NAMES)
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
// settings
const LIMIT: int := 10 // the most
const NAMES := [\"a\", \"b\"]

main {
    echo(LIMIT)
    echo(NAMES)
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert_run(&formatted, "10\n[\"a\", \"b\"]\n");
}
