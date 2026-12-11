//! v0.41: default field values in struct declarations
//! (`retries: int := 3`) and struct update literals (`Config(retries: 5,
//! ..base)`).

use sarfarc::{check_source, format_source, render_human, run_source, test_source};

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

const CONFIG: &str = "\
struct Config {
    name: string := \"app\",
    retries: int := 3,
    rate: decimal := 0.25d,
    offset: int := -1,
    verbose: bool
}
";

// ---------------------------------------------------------------- defaults

#[test]
fn a_literal_may_leave_out_fields_with_defaults() {
    assert_run(
        &format!(
            "{CONFIG}
main {{
    a := Config(verbose: true)
    b := Config(retries: 9, verbose: false, name: \"cli\")
    echo(a)
    echo(b)
}}
"
        ),
        "Config(name: \"app\", retries: 3, rate: 0.25, offset: -1, verbose: true)\n\
Config(name: \"cli\", retries: 9, rate: 0.25, offset: -1, verbose: false)\n",
    );
}

#[test]
fn a_field_without_a_default_is_still_required() {
    assert_static(
        &format!("{CONFIG}\nmain {{\n    c := Config(retries: 1)\n    echo(c)\n}}\n"),
        "SFR-E0041",
    );
}

#[test]
fn defaults_may_be_arrays_tuples_and_struct_literals_and_each_use_gets_its_own() {
    assert_run(
        "\
struct Point {
    x: int,
    y: int
}

struct Shape {
    origin: Point := Point(x: 0, y: 0),
    tags: [string] := [],
    size: (int, int) := (2 * 3, 4),
    scale: float := 1.5,
    label: string := \"shape\" + \"!\"
}

main {
    mut a := Shape()
    b := Shape(scale: 2.0)
    push(&mut a.tags, \"red\")
    a.origin.x = 7
    echo(a)
    echo(b)
}
",
        "Shape(origin: Point(x: 7, y: 0), tags: [\"red\"], size: (6, 4), scale: 1.5, label: \"shape!\")\n\
Shape(origin: Point(x: 0, y: 0), tags: [], size: (6, 4), scale: 2.0, label: \"shape!\")\n",
    );
}

#[test]
fn a_default_must_have_the_fields_type() {
    assert_static(
        "struct S {\n    n: int := \"three\"\n}\n\nmain {\n    echo(S())\n}\n",
        "SFR-E0008",
    );
}

#[test]
fn a_default_must_be_a_constant() {
    assert_static(
        "struct S {\n    name: string := upper(\"a\")\n}\n\nmain {\n    echo(S())\n}\n",
        "SFR-E0041",
    );
    assert_static(
        "seed() -> int {\n    return 4\n}\n\nstruct S {\n    n: int := seed()\n}\n\nmain {\n    echo(S())\n}\n",
        "SFR-E0041",
    );
    assert_static(
        "struct S {\n    n: int := m\n}\n\nmain {\n    m := 1\n    echo(S())\n}\n",
        "SFR-E0041",
    );
}

#[test]
fn a_struct_literal_inside_a_default_names_every_field() {
    assert_static(
        "\
struct Inner {
    a: int := 1,
    b: int := 2
}

struct Outer {
    inner: Inner := Inner(a: 5)
}

main {
    echo(Outer())
}
",
        "SFR-E0041",
    );
    assert_static(
        "\
struct Tree {
    kids: [Tree] := [Tree()]
}

main {
    echo(Tree())
}
",
        "SFR-E0041",
    );
}

#[test]
fn a_default_cannot_depend_on_a_type_parameter() {
    assert_static(
        "struct Bag[T] {\n    items: [T] := []\n}\n\nmain {\n    b: Bag[int] := Bag()\n    echo(b)\n}\n",
        "SFR-E0041",
    );
    assert_run(
        "\
struct Bag[T] {
    items: [T],
    count: int := 0
}

main {
    b := Bag(items: [\"x\"])
    echo(b)
}
",
        "Bag(items: [\"x\"], count: 0)\n",
    );
}

#[test]
fn enum_variant_fields_have_no_defaults() {
    assert_static(
        "enum E {\n    A(n: int := 1)\n}\n\nmain {\n    echo(1)\n}\n",
        "SFR-E0005",
    );
}

// ---------------------------------------------------------------- update literals

#[test]
fn an_update_literal_takes_the_other_fields_from_a_base() {
    assert_run(
        &format!(
            "{CONFIG}
main {{
    base := Config(name: \"base\", verbose: false)
    fast := Config(retries: 0, verbose: true, ..clone(base))
    echo(fast)
    copy := Config(..base)
    echo(copy)
}}
"
        ),
        "Config(name: \"base\", retries: 0, rate: 0.25, offset: -1, verbose: true)\n\
Config(name: \"base\", retries: 3, rate: 0.25, offset: -1, verbose: false)\n",
    );
}

#[test]
fn the_base_is_moved() {
    assert_static(
        &format!(
            "{CONFIG}
main {{
    base := Config(verbose: true)
    other := Config(retries: 1, ..base)
    echo(base)
}}
"
        ),
        "SFR-E0028",
    );
    assert_static(
        &format!(
            "{CONFIG}
with_retries(c: &Config, n: int) -> Config {{
    return Config(retries: n, ..c)
}}

main {{
    echo(1)
}}
"
        ),
        "SFR-E0034",
    );
    assert_run(
        &format!(
            "{CONFIG}
with_retries(c: &Config, n: int) -> Config {{
    return Config(retries: n, ..clone(c))
}}

main {{
    c := Config(verbose: true)
    echo(with_retries(&c, 7).retries)
    echo(c.retries)
}}
"
        ),
        "7\n3\n",
    );
}

#[test]
fn written_fields_run_first_then_the_base_once() {
    assert_run(
        "\
struct P {
    a: int,
    b: int
}

noisy(tag: string, n: int) -> int {
    echo(tag)
    return n
}

make() -> P {
    echo(\"base\")
    return P(a: 1, b: 2)
}

main {
    p := P(b: noisy(\"b\", 20), ..make())
    echo(p)
}
",
        "b\nbase\nP(a: 1, b: 20)\n",
    );
}

#[test]
fn an_update_literal_works_with_generic_structs() {
    assert_run(
        "\
struct Pair[A, B] {
    first: A,
    second: B
}

main {
    p := Pair(first: 1, second: \"one\")
    q := Pair(first: 2, ..p)
    echo(q)
}
",
        "Pair(first: 2, second: \"one\")\n",
    );
}

#[test]
fn the_base_must_be_the_same_struct() {
    assert_static(
        "\
struct A {
    n: int
}

struct B {
    n: int
}

main {
    a := A(n: 1)
    b := B(..a)
    echo(b)
}
",
        "SFR-E0008",
    );
    assert_static(
        "\
struct Pair[A, B] {
    first: A,
    second: B
}

main {
    p := Pair(first: 1, second: \"one\")
    q := Pair(first: \"two\", ..p)
    echo(q)
}
",
        "SFR-E0008",
    );
}

#[test]
fn only_a_struct_literal_takes_a_base() {
    assert_static(
        "main {\n    o := Option.Some(value: 1)\n    p := Option.Some(..o)\n    echo(p)\n}\n",
        "SFR-E0041",
    );
}

#[test]
fn the_base_comes_last() {
    assert_static(
        "struct P {\n    a: int,\n    b: int\n}\n\nmain {\n    p := P(a: 1, b: 2)\n    q := P(..p, a: 3)\n    echo(q)\n}\n",
        "SFR-E0005",
    );
}

// ------------------------------------------- constants (v0.36), panic (v0.35)

#[test]
fn a_default_may_use_constants() {
    // A default follows the rule for a constant's value: it may name
    // constants, interpolate them, read their elements and fields, and take
    // `..base` from one. Each use reads the constant, even where a local
    // shadows its name.
    let src = "\
const APP := \"shop\"
const PORTS := [8080, 9090]
const ORIGIN := Point(x: 1, y: 2)

struct Point {
    x: int,
    y: int
}

struct Server {
    name: string := \"{APP}-api\",
    port: int := PORTS[1],
    at: Point := Point(y: 5, ..ORIGIN),
    scale: int := ORIGIN.x * 10
}

main {
    APP := \"shadow\"
    echo(APP)
    echo(Server())
    echo(Server(port: 1).port)
}

test \"defaults read constants in a test too\" {
    assert_eq(Server().name, \"shop-api\")
}
";
    assert_run(
        src,
        "shadow\nServer(name: \"shop-api\", port: 9090, at: Point(x: 1, y: 5), scale: 10)\n1\n",
    );
    let report = test_source("test.sfr", src);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.passed, 1);
}

#[test]
fn a_default_is_checked_by_the_constant_rule() {
    // `panic` is a call like any other, so it is no default, nor is a v0.34
    // string built-in, a v0.35 combinator, a function, or a local base.
    for default in [
        "n: int := panic(\"no default\")",
        "s: string := repeated(\"-\", 3)",
        "n: int := Option.Some(value: 1).map(fn(x: int) -> int { x + 1 }).unwrap_or(0)",
        "f: fn() -> int := helper",
        "p: P := P(..base)",
        "f: fn(int) -> int := fn(x: int) -> int { x }",
        "n: int := if true { 1 } else { 2 }",
        "n: int := match 1 { 1 { 2 } else { 3 } }",
        "n: Option[int] := Option.Some(value: Option.Some(value: 1)?)",
    ] {
        let src = format!(
            "helper() -> int {{\n    return 1\n}}\n\nstruct P {{\n    x: int\n}}\n\nstruct S {{\n    {default}\n}}\n\nmain {{\n    base := P(x: 1)\n    echo(base)\n}}\n"
        );
        assert_static(&src, "SFR-E0041");
        let report = check_source("test.sfr", &src);
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.message.starts_with("the default of")
                    && d.message.contains("not a constant")),
            "{default}: {}",
            render_human(&report.diagnostics)
        );
    }
    // Reported at the first part that is not constant, with the reason.
    let report = check_source(
        "test.sfr",
        "struct S {\n    n: int := 1 + panic(\"no\")\n}\n\nmain {\n    echo(S())\n}\n",
    );
    assert_eq!(report.diagnostics.len(), 1);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0041");
    assert!(d.message.contains("default of `n`"), "{}", d.message);
    assert!(d.message.contains("call"), "{}", d.message);
    assert_eq!((d.span.start.line, d.span.start.column), (2, 19));
}

#[test]
fn a_constant_may_leave_out_defaults_and_take_a_constant_base() {
    // Declaration order does not matter, `..BASE` included.
    assert_run(
        "\
struct Config {
    port: int := 1,
    name: string := \"x\"
}

const DEV := Config(name: \"dev\", ..BASE)
const BASE := Config(port: 2)
const ALL := Config()

main {
    echo(DEV)
    echo(BASE)
    echo(ALL)
}
",
        "Config(port: 2, name: \"dev\")\nConfig(port: 2, name: \"x\")\nConfig(port: 1, name: \"x\")\n",
    );
}

#[test]
fn a_constant_base_must_be_a_constant() {
    assert_static(
        "struct C {\n    n: int := 1\n}\n\nf() -> C {\n    return C()\n}\n\nconst X := C(..f())\n\nmain {\n    echo(X)\n}\n",
        "SFR-E0062",
    );
}

#[test]
fn a_constant_that_reaches_itself_through_defaults_is_a_cycle() {
    for src in [
        // Through its own `..base`.
        "struct C {\n    n: int := 1\n}\n\nconst X := C(n: 2, ..X)\n\nmain {\n    echo(X)\n}\n",
        // Through a default it leaves out.
        "struct C {\n    n: int := X.n\n}\n\nconst X := C()\n\nmain {\n    echo(X)\n}\n",
        // Through a default and another constant.
        "struct Outer {\n    inner: Inner := Q\n}\n\nstruct Inner {\n    v: int\n}\n\nconst P := Outer()\nconst Q := Inner(v: P.inner.v)\n\nmain {\n    echo(P)\n}\n",
    ] {
        let report = check_source("test.sfr", src);
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.id == "SFR-E0062" && d.message.contains("depends on itself")),
            "{}",
            render_human(&report.diagnostics)
        );
        assert!(!run_source("test.sfr", src).ok);
    }
}

#[test]
fn panic_as_the_base_takes_the_structs_type() {
    let src = "\
struct P {
    x: int,
    y: int
}

main {
    echo(\"before\")
    p := P(x: 1, ..panic(\"no base\"))
    echo(p)
}
";
    let checked = check_source("test.sfr", src);
    assert!(checked.ok, "{}", render_human(&checked.diagnostics));
    let report = run_source("test.sfr", src);
    assert!(!report.ok);
    assert_eq!(report.stdout, "before\n");
    assert_eq!(report.diagnostics[0].id, "SFR-E0061");
}

#[test]
fn fields_may_share_names_with_built_ins_and_prelude_methods() {
    // A field named like a v0.34 string built-in or a v0.35 prelude method
    // is only a field; the built-in and the method still work beside it.
    assert_run(
        "\
struct Opts {
    words: string := \"to be\",
    expect: int := 2,
    map: Option[int] := Option.Some(value: 3)
}

main {
    o := Opts()
    echo(words(o.words))
    echo(o.expect)
    echo(o.map.map(fn(n: int) -> int { n * 2 }).expect(\"a value\"))
}
",
        "[\"to\", \"be\"]\n2\n6\n",
    );
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_prints_defaults_and_bases() {
    let src = "\
struct Config {
    name: string:=\"app\",
    retries: int := 1+2,
    verbose: bool
}

main {
    base := Config(verbose:true)
    c := Config(retries:5,..base)
    d := Config( .. c )
    echo(d)
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
struct Config {
    name: string := \"app\",
    retries: int := 1 + 2,
    verbose: bool
}

main {
    base := Config(verbose: true)
    c := Config(retries: 5, ..base)
    d := Config(..c)
    echo(d)
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert_run(
        &formatted,
        "Config(name: \"app\", retries: 5, verbose: true)\n",
    );
}

// ---------------------------------------------------------------- with sets (v0.38) and tuple patterns (v0.37)

#[test]
fn set_literals_are_defaults_and_each_use_gets_its_own() {
    assert_run(
        "\
// GUEST needs ADMIN, through the set in a default it leaves out.
const GUEST := Role(name: \"guest\")

struct Role {
    name: string,
    can: Set[string] := {\"read\", ADMIN},
    seen: Set[int] := {},
    limits: (int, Set[int]) := (2, {1, 2})
}

const ADMIN := \"admin\"

main {
    mut viewer := Role(name: \"viewer\")
    mut editor := Role(name: \"editor\", ..clone(viewer))
    editor.can.insert(\"write\")
    viewer.seen.insert(7)
    echo(viewer.can)
    echo(editor.can)
    echo(\"{viewer.seen} {editor.seen} {GUEST.seen}\")
    echo(GUEST.can.union(&editor.can))
    (n, small) := clone(viewer.limits)
    echo(\"{n} {small}\")
}
",
        "{\"admin\", \"read\"}\n{\"admin\", \"read\", \"write\"}\n{7} {} {}\n{\"admin\", \"read\", \"write\"}\n2 {1, 2}\n",
    );
}

#[test]
fn a_constant_that_reaches_itself_through_a_set_default_is_a_cycle() {
    // The set literal in the default `s` names `X`, which `X := C()` leaves
    // out: a cycle, found at the constant, never run.
    let src = "\
struct C {
    n: int := 1,
    s: Set[int] := {X.n}
}

const X := C()

main {
    echo(X.s)
}
";
    assert_static(src, "SFR-E0062");
    let report = check_source("test.sfr", src);
    assert_eq!(report.diagnostics.len(), 1, "{:?}", report.diagnostics);
    assert_eq!(report.diagnostics[0].span.start.line, 6);
}

#[test]
fn a_set_default_follows_the_constant_rule_and_the_fields_type() {
    // A call inside a set default is not a constant expression.
    assert_static(
        "\
label() -> string {
    return \"x\"
}

struct Tagged {
    tags: Set[string] := {label()}
}

main {
    echo(Tagged().tags)
}
",
        "SFR-E0041",
    );
    // A set of the wrong element type.
    assert_static(
        "\
struct Tagged {
    tags: Set[int] := {\"a\"}
}

main {
    echo(Tagged().tags)
}
",
        "SFR-E0008",
    );
    // A map literal is not a set default.
    assert_static(
        "\
struct Tagged {
    tags: Set[int] := {1: 2}
}

main {
    echo(Tagged().tags)
}
",
        "SFR-E0008",
    );
}

#[test]
fn tuple_patterns_take_apart_values_built_with_defaults_and_a_base() {
    assert_run(
        "\
struct Window {
    title: string,
    size: (int, int) := (800, 600),
    pos: (int, int) := (0, 0)
}

main {
    w := Window(title: \"main\")
    big := Window(title: \"big\", size: (1920, 1080), ..clone(w))
    for win in [clone(w), clone(big)] {
        match win.size {
            (800, h) { echo(\"{win.title}: default width, {h} high\") }
            (wide, _) { echo(\"{win.title}: {wide} wide\") }
        }
    }
    match (big, true) {
        (Window(size: (1920, h), pos: (0, _)), true) { echo(\"full hd, {h}, from the base's pos\") }
        (_, _) { echo(\"not\") }
    }
    (x, y) := clone(w.pos)
    echo(\"{x} {y}\")
    for (title, (width, height)) in [(clone(w.title), clone(w.size))] {
        echo(\"{title} {width}x{height}\")
    }
    // A tuple taken apart into the fields of a literal with a base.
    (name, size) := (\"small\", (320, 200))
    small := Window(title: name, size: size, ..Window(title: \"\"))
    echo(small)
}
",
        "main: default width, 600 high\nbig: 1920 wide\nfull hd, 1080, from the base's pos\n0 0\nmain 800x600\nWindow(title: \"small\", size: (320, 200), pos: (0, 0))\n",
    );
}
