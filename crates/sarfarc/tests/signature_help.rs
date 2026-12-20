//! v0.57: signature help (`signature_help_at`), and completion in a call
//! opened on an earlier line, a gap v0.54 left.

use std::fs;

use sarfarc::{completions_at, signature_help_at, signature_help_at_open, SignatureHelp};

const PROGRAM: &str = "struct Point {
    x: int,
    y: int
}

enum Shape {
    Circle(r: int),
    Rect(w: int, h: int)
}

impl Point {
    origin() -> Point {
        return Point(x: 0, y: 0)
    }

    dist(self: &Point, other: &Point) -> int {
        return abs(self.x - other.x) + abs(self.y - other.y)
    }
}

trait Area {
    area(self: &Self) -> int
}

pick[T: Area](a: T, b: T) -> T {
    return a
}

add(a: int, b: int) -> int {
    return a + b
}

main {
    p := Point(x: 1, y: 2)
    m := {\"a\": 1}
    f := fn(n: int, s: string) -> bool { true }
    LINE
}
";

/// Signature help at the end of `line`, put in place of `LINE`; `line` may
/// span several lines.
fn help(line: &str) -> Option<SignatureHelp> {
    let src = PROGRAM.replace("LINE", line);
    let end = src.find(line).unwrap() + line.len();
    let before = &src[..end];
    let row = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap().chars().count() as u32 + 1;
    signature_help_at("main.sfr", &src, row, column)
}

/// The label, the parameters' texts, and the active parameter.
fn shown(line: &str) -> (String, Vec<String>, usize) {
    let got = help(line).unwrap_or_else(|| panic!("no signature help for {line:?}"));
    for p in &got.parameters {
        assert_eq!(&got.label[p.start..p.end], p.text, "{line}");
    }
    let params = got.parameters.iter().map(|p| p.text.clone()).collect();
    (got.label, params, got.active)
}

#[test]
fn functions_show_their_signature_and_the_argument_being_written() {
    let (label, params, active) = shown("echo(add(1, ");
    assert_eq!(label, "add(a: int, b: int) -> int");
    assert_eq!(params, ["a: int", "b: int"]);
    assert_eq!(active, 1);
    assert_eq!(shown("echo(add(").2, 0);
    assert_eq!(shown("echo(add(1").2, 0);
    // A call that parses already, and one with too many arguments.
    assert_eq!(shown("echo(add(1, 2").2, 1);
    assert_eq!(shown("echo(add(1, 2, ").2, 2);
    // Generic, with its bounds.
    let (label, _, active) = shown("x := pick(p, ");
    assert_eq!(label, "pick[T: Area](a: T, b: T) -> T");
    assert_eq!(active, 1);
}

#[test]
fn methods_take_self_from_the_value_and_associated_functions_do_not() {
    let (label, params, active) = shown("d := p.dist(");
    assert_eq!(label, "dist(self: &Point, other: &Point) -> int");
    assert_eq!(params.len(), 2);
    assert_eq!(active, 1, "the first argument is `other`");
    // Through the type, `self` is an argument like any other.
    assert_eq!(shown("d := Point.dist(&p, ").2, 1);
    assert_eq!(shown("d := Point.dist(").2, 0);
    let (label, params, _) = shown("o := Point.origin(");
    assert_eq!(label, "origin() -> Point");
    assert!(params.is_empty());
}

#[test]
fn the_prelude_and_the_built_ins_have_signatures_too() {
    // The prelude's generic functions, and the brackets of an array inside
    // the call do not count its commas.
    let (label, _, active) = shown("xs := map(&[1, 2, 3], ");
    assert_eq!(label, "map[T, U](xs: &[T], f: fn(T) -> U) -> [U]");
    assert_eq!(active, 1);
    // A method of the prelude's `Option`.
    let (label, _, active) = shown("n := find(\"ab\", \"b\").unwrap_or(");
    assert_eq!(label, "unwrap_or(self: Option[T], fallback: T) -> T");
    assert_eq!(active, 1);
    // A built-in, in the form its first argument calls for.
    assert_eq!(shown("n := len(").0, "len(s: string) -> int");
    assert_eq!(shown("n := len([1, 2]").0, "len(xs: [int]) -> int");
    let (label, _, active) = shown("s := replace(\"a\", \"b\", ");
    assert_eq!(
        label,
        "replace(s: string, old: string, new: string) -> string"
    );
    assert_eq!(active, 2);
    // Inside a string that is not closed yet.
    assert_eq!(shown("n := len(\"abc").0, "len(s: string) -> int");
    // A map's methods, with its key and value types.
    let (label, _, active) = shown("v := m.get(");
    assert_eq!(label, "get(key: string) -> Option[int]");
    assert_eq!(active, 0);
    assert_eq!(
        shown("v := m.insert(\"b\", ").0,
        "insert(key: string, value: int) -> Option[int]"
    );
}

#[test]
fn literals_closures_and_nested_calls() {
    // Struct and variant literals: fields are named, so the field being
    // written is the active one, whatever its place.
    let (label, _, active) = shown("q := Point(y: 1, x");
    assert_eq!(label, "Point(x: int, y: int)");
    assert_eq!(active, 0);
    assert_eq!(shown("q := Point(").2, 0);
    let (label, _, active) = shown("s := Shape.Rect(w: 1, ");
    assert_eq!(label, "Shape.Rect(w: int, h: int)");
    assert_eq!(active, 1);
    // A closure in a local, by its type.
    let (label, params, active) = shown("ok := f(1, ");
    assert_eq!(label, "f(int, string) -> bool");
    assert_eq!(params, ["int", "string"]);
    assert_eq!(active, 1);
    // The innermost call.
    assert_eq!(shown("echo(add(len(").0, "len(s: string) -> int");
    let (label, _, active) = shown("echo(add(len(\"a\"), ");
    assert_eq!(label, "add(a: int, b: int) -> int");
    assert_eq!(active, 1);
}

#[test]
fn a_call_opened_on_an_earlier_line_is_found() {
    let (label, _, active) = shown("total := add(\n        1,\n        ");
    assert_eq!(label, "add(a: int, b: int) -> int");
    assert_eq!(active, 1);
    let (label, _, active) = shown("d := p.dist(\n        ");
    assert_eq!(label, "dist(self: &Point, other: &Point) -> int");
    assert_eq!(active, 1);
}

#[test]
fn nothing_outside_a_call_in_a_block_inside_one_or_after_a_keyword() {
    assert!(help("x := 1").is_none());
    assert!(help("x := add(1, 2)").is_none());
    assert!(help("x := add(1, if true {").is_none());
    assert!(help("echo(").is_none());
    assert!(help("g := fn(").is_none());
    assert!(help("t := (1, ").is_none());
    // Not a position.
    assert!(signature_help_at("main.sfr", PROGRAM, 0, 1).is_none());
    assert!(signature_help_at("main.sfr", PROGRAM, 1, 0).is_none());
    assert!(signature_help_at("main.sfr", PROGRAM, 900, 1).is_none());
}

#[test]
fn a_function_reached_through_an_import_alias() {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-sighelp-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(dir.join("geo")).unwrap();
    let shapes = "pub enum Shape {\n    Square(side: float)\n}\n\npub area(s: &Shape, scale: float) -> float {\n    return scale\n}\n";
    fs::write(dir.join("geo").join("shapes.sfr"), shapes).unwrap();
    let main = "import \"geo/shapes.sfr\" as shapes\n\nmain {\n    s := shapes.Shape.Square(side: 1.0)\n    echo(shapes.area(&s, \n}\n";
    let path = dir.join("main.sfr").display().to_string();
    let column = "    echo(shapes.area(&s, ".chars().count() as u32 + 1;
    let got = signature_help_at_open(&path, main, 5, column, &[]).expect("help");
    assert_eq!(got.label, "area(s: &shapes.Shape, scale: float) -> float");
    assert_eq!(got.active, 1);
    let _ = fs::remove_dir_all(dir);
}

// ------------------------------------------- completion on a later line

const POINTS: &str = "struct Point {
    x: int,
    y: int
}

impl Point {
    norm(self: &Point) -> int {
        return self.x + self.y
    }
}

main {
    points := [Point(x: 1, y: 2)]
    p := Point(x: 3, y: 4)
    LINE
    echo(p)
}
";

/// Completion at the end of `lines`, put in place of `LINE`.
fn complete(lines: &str) -> Vec<String> {
    let src = POINTS.replace("LINE", lines);
    let end = src.find(lines).unwrap() + lines.len();
    let before = &src[..end];
    let row = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap().chars().count() as u32 + 1;
    let mut labels: Vec<String> = completions_at("main.sfr", &src, row, column)
        .into_iter()
        .map(|c| c.label)
        .collect();
    labels.sort();
    labels
}

#[test]
fn completion_works_in_a_call_opened_on_an_earlier_line() {
    // v0.54 repaired only the cursor's line, so these got nothing.
    assert_eq!(
        complete("total := max(\n        1,\n        p."),
        ["norm", "x", "y"]
    );
    assert_eq!(complete("echo(to_string(\n        p."), ["norm", "x", "y"]);
    assert_eq!(
        complete("norms := map(\n        &points,\n        Point."),
        ["norm"]
    );
    assert_eq!(
        complete("total := max(\n        1,\n        poi"),
        ["points"]
    );
    // An array and an index opened earlier.
    assert_eq!(
        complete("xs := [\n        p.x,\n        p."),
        ["norm", "x", "y"]
    );
    // A line ending before the cursor's line, with `\r\n` or a lone `\r`.
    for ending in ["\r\n", "\r"] {
        let lines = "total := max(\n        1,\n        p.";
        let src = POINTS.replace("LINE", lines).replace('\n', ending);
        let got: Vec<String> = completions_at("main.sfr", &src, 17, 11)
            .into_iter()
            .map(|c| c.label)
            .collect();
        assert!(got.contains(&"norm".to_string()), "{ending:?}: {got:?}");
    }
}

// ------------------------------------------------------ with v0.56 `dyn`

const DYN: &str = "trait Shape {
    area(self: &Self) -> int

    scaled(self: &Self, by: int) -> int {
        return self.area() * by
    }
}

struct Circle {
    r: int
}

impl Shape for Circle {
    area(self: &Circle) -> int {
        return 3 * self.r * self.r
    }
}

struct Group {
    items: [dyn Shape]
}

total(shapes: &[dyn Shape], scale: int) -> int {
    mut sum := 0
    for s in &shapes {
        sum = sum + s.scaled(scale)
    }
    return sum
}

main {
    s: dyn Shape := Circle(r: 1)
    LINE
}
";

/// `DYN` with `line` in place of `LINE`, and the position at its end.
fn dyn_at(line: &str) -> (String, u32, u32) {
    let src = DYN.replace("LINE", line);
    let end = src.find(line).unwrap() + line.len();
    let before = &src[..end];
    let row = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap().chars().count() as u32 + 1;
    (src, row, column)
}

#[test]
fn a_method_called_on_a_dyn_value_shows_the_traits_signature() {
    // Added at integration with v0.56: the trait declares what a `dyn`
    // value's method takes, so the help shows the trait's signature, a
    // default method's too, and skips `self`, which the value gives.
    for (line, label, active) in [
        ("echo(s.scaled(", "scaled(self: &Self, by: int) -> int", 1),
        (
            "echo(s.scaled(2, ",
            "scaled(self: &Self, by: int) -> int",
            2,
        ),
        ("echo(s.area(", "area(self: &Self) -> int", 1),
        (
            "echo(total(&[s], ",
            "total(shapes: &[dyn Shape], scale: int) -> int",
            1,
        ),
    ] {
        let (src, row, column) = dyn_at(line);
        let got = signature_help_at("main.sfr", &src, row, column)
            .unwrap_or_else(|| panic!("no signature help for {line:?}"));
        assert_eq!((got.label.as_str(), got.active), (label, active), "{line}");
    }
    // The outline shows `dyn` types as written, and the value's type and
    // completion after it are the trait's.
    let (src, row, column) = dyn_at("echo(s.area())");
    let symbols = sarfarc::file_symbols("main.sfr", &src).unwrap();
    let signatures: Vec<&str> = symbols.iter().map(|s| s.signature.as_str()).collect();
    assert!(
        signatures.contains(&"total(shapes: &[dyn Shape], scale: int) -> int"),
        "{signatures:?}"
    );
    let group = symbols.iter().find(|s| s.name == "Group").unwrap();
    assert_eq!(group.children[0].signature, "items: [dyn Shape]");
    let s = column - "s.area())".chars().count() as u32;
    let (_, ty) = sarfarc::type_at("main.sfr", &src, row, s).unwrap();
    assert_eq!(ty, "dyn Shape");
    let (src, row, column) = dyn_at("echo(total(&[s], 2) + s.");
    let mut labels: Vec<String> = completions_at("main.sfr", &src, row, column)
        .into_iter()
        .map(|c| c.label)
        .collect();
    labels.sort_unstable();
    assert_eq!(labels, ["area", "scaled"]);
}

/// v0.63: every label of the help at the end of `line`, and the index of
/// the active one.
fn overloads(line: &str) -> (Vec<String>, usize, usize) {
    let got = help(line).unwrap_or_else(|| panic!("no signature help for {line:?}"));
    for signature in &got.signatures {
        for p in &signature.parameters {
            assert_eq!(&signature.label[p.start..p.end], p.text, "{line}");
        }
    }
    let labels = got.signatures.iter().map(|s| s.label.clone()).collect();
    (labels, got.active_signature, got.active)
}

#[test]
fn a_built_in_with_several_forms_shows_them_all_until_its_first_argument_says_which() {
    // v0.63: before any argument, every form, the first one active.
    let (labels, active_signature, active) = overloads("ok := contains(");
    assert_eq!(
        labels,
        [
            "contains(s: string, part: string) -> bool",
            "contains(xs: [T], value: T) -> bool",
            "contains(r: range, n: int) -> bool",
        ]
    );
    assert_eq!((active_signature, active), (0, 0));
    assert_eq!(
        overloads("n := len(").0,
        [
            "len(s: string) -> int",
            "len(xs: [T]) -> int",
            "len(r: range) -> int",
        ]
    );
    // The first argument picks the form, which shows its types.
    let (labels, active_signature, active) = overloads("ok := contains([1, 2], ");
    assert_eq!(
        labels[active_signature],
        "contains(xs: [int], value: int) -> bool"
    );
    assert_eq!((active_signature, active), (1, 1));
    assert_eq!(labels.len(), 3);
    let (labels, active_signature, _) = overloads("n := len(0..3");
    assert_eq!(labels[active_signature], "len(r: range) -> int");
    assert_eq!(active_signature, 2);
    let (labels, active_signature, _) = overloads("ok := contains(\"abc\", ");
    assert_eq!(
        labels[active_signature],
        "contains(s: string, part: string) -> bool"
    );
    assert_eq!(active_signature, 0);
    // The other built-ins with forms by type.
    assert_eq!(
        overloads("x := abs(").0,
        [
            "abs(n: int) -> int",
            "abs(x: float) -> float",
            "abs(d: decimal) -> decimal",
            "abs(m: money) -> money",
        ]
    );
    let (labels, active_signature, _) = overloads("x := max(1.5, ");
    assert_eq!(labels[active_signature], "max(a: float, b: float) -> float");
    assert_eq!(
        overloads("x := slice(").0,
        [
            "slice(s: string, start: int, end: int) -> string",
            "slice(xs: [T], start: int, end: int) -> [T]",
        ]
    );
    // A built-in with one form, and a function, have one signature.
    assert_eq!(overloads("s := replace(").0.len(), 1);
    assert_eq!(overloads("echo(add(").0.len(), 1);
}

#[test]
fn the_formatting_built_ins_of_v0_61_show_their_forms_too() {
    // Added at integration: `to_fixed` takes a `float` or a `decimal`, and
    // `group_digits` an `int`, a `decimal`, or a `money` (v0.61), so they
    // list their forms as `len` and `contains` do.
    let (labels, active_signature, _) = overloads("s := to_fixed(");
    assert_eq!(
        labels,
        [
            "to_fixed(x: float, places: int) -> string",
            "to_fixed(d: decimal, places: int) -> string",
            // v0.71: a decimal's rounding may be named.
            "to_fixed(d: decimal, places: int, r: Rounding) -> string",
        ]
    );
    assert_eq!(active_signature, 0);
    assert_eq!(overloads("s := to_fixed(1.5d, ").1, 1);
    let (labels, _, _) = overloads("s := group_digits(");
    assert_eq!(
        labels,
        [
            "group_digits(n: int, sep: string) -> string",
            "group_digits(d: decimal, sep: string) -> string",
            "group_digits(m: money, sep: string) -> string",
        ]
    );
    assert_eq!(overloads("s := group_digits(money(1d, \"USD\"), ").1, 2);
    // One form only: `hex` of the prelude, `to_base`.
    assert_eq!(overloads("s := hex(").0.len(), 1);
    assert_eq!(overloads("s := to_base(").0.len(), 1);
}

#[test]
fn the_money_built_ins_of_v0_70_show_their_rounding() {
    // The `Rounding` is the last parameter. v0.71: `mul` also has a form
    // for two decimals, with places.
    let (labels, active_signature, active) = overloads("x := mul(money(1d, \"EUR\"), 0.19d, ");
    assert_eq!(
        labels,
        [
            "mul(m: money, by: decimal, r: Rounding) -> money",
            "mul(a: decimal, b: decimal, places: int, r: Rounding) -> decimal"
        ]
    );
    assert_eq!(active_signature, 0);
    assert_eq!(active, 2);
    // `by` and the two parts of a share show the types they are given.
    // v0.71: `div` has a form for money and one for two decimals.
    let (labels, active_signature, _) = overloads("x := div(money(1d, \"EUR\"), 3, ");
    assert_eq!(
        labels,
        [
            "div(m: money, by: int, r: Rounding) -> money",
            "div(a: decimal, b: decimal, places: int, r: Rounding) -> decimal",
        ]
    );
    assert_eq!(active_signature, 0);
    assert_eq!(
        overloads("x := prorate(").0,
        ["prorate(m: money, part: int, whole: int, r: Rounding) -> money"]
    );
    assert_eq!(
        overloads("x := prorate(money(1d, \"EUR\"), 1.5d, ").0,
        ["prorate(m: money, part: decimal, whole: decimal, r: Rounding) -> money"]
    );
    assert_eq!(
        overloads("x := prorate(money(1d, \"EUR\"), money(1d, \"USD\"), ").0,
        ["prorate(m: money, part: money, whole: money, r: Rounding) -> money"]
    );
    // v0.71: `ratio` names its places and its rounding.
    assert_eq!(
        overloads("x := ratio(").0,
        ["ratio(a: money, b: money, places: int, r: Rounding) -> decimal"]
    );
    assert_eq!(
        overloads("x := convert(").0,
        ["convert(m: money, code: string, rate: decimal, r: Rounding) -> money"]
    );
    assert_eq!(
        overloads("x := convert_div(money(1d, \"USD\"), \"EUR\", ").0,
        ["convert_div(m: money, code: string, rate: decimal, r: Rounding) -> money"]
    );
    assert_eq!(
        overloads("x := convert_div(money(1d, \"USD\"), \"EUR\", 1d, ").2,
        3
    );
    assert_eq!(
        overloads("x := allocate(").0,
        ["allocate(m: money, weights: [int]) -> [money]"]
    );
    assert_eq!(
        overloads("x := allocate(money(1d, \"EUR\"), [0.5d, 0.5d]").0,
        ["allocate(m: money, weights: [decimal]) -> [money]"]
    );
    assert_eq!(
        overloads("x := sign(").0,
        [
            "sign(n: int) -> int",
            "sign(d: decimal) -> int",
            "sign(m: money) -> int",
        ]
    );
    assert_eq!(overloads("x := sign(money(1d, \"EUR\")").1, 2);
    // `split` of money has its `Leftover`.
    let (labels, active_signature, active) = overloads("x := split(money(1d, \"EUR\"), 3, ");
    assert_eq!(
        labels,
        [
            "split(s: string, sep: string) -> [string]",
            "split(m: money, parts: int, leftover: Leftover) -> [money]",
        ]
    );
    assert_eq!((active_signature, active), (1, 2));
    // `round_to` and `money` have a shorter and a longer form; the longer
    // one is in use once its `Rounding` is being written.
    let (labels, active_signature, _) = overloads("x := round_to(");
    assert_eq!(
        labels,
        [
            "round_to(d: decimal, places: int) -> decimal",
            "round_to(d: decimal, places: int, r: Rounding) -> decimal",
            "round_to(m: money, places: int, r: Rounding) -> money",
        ]
    );
    assert_eq!(active_signature, 0);
    assert_eq!(overloads("x := round_to(1.5d, ").1, 0);
    let (_, active_signature, active) = overloads("x := round_to(1.5d, 0, ");
    assert_eq!((active_signature, active), (1, 2));
    assert_eq!(overloads("x := round_to(money(1d, \"EUR\"), ").1, 2);
    let (labels, active_signature, _) = overloads("x := money(1.005d, ");
    assert_eq!(
        labels,
        [
            "money(value: decimal, code: string) -> money",
            "money(value: decimal, code: string, r: Rounding) -> money",
        ]
    );
    assert_eq!(active_signature, 0);
    let (_, active_signature, active) = overloads("x := money(1.005d, \"EUR\", ");
    assert_eq!((active_signature, active), (1, 2));
}

#[test]
fn the_division_built_ins_of_v0_71_show_their_places_and_rounding() {
    // `div` of two decimals: its form is active once the first argument
    // is a decimal, and the places and the rounding are its last two.
    let (labels, active_signature, active) = overloads("x := div(10d, 3d, 2, ");
    assert_eq!(
        labels[active_signature],
        "div(a: decimal, b: decimal, places: int, r: Rounding) -> decimal"
    );
    assert_eq!((active_signature, active), (1, 3));
    assert_eq!(overloads("x := div(").1, 0);
    // `to_int` of a decimal may name its rounding.
    let (labels, _, _) = overloads("n := to_int(");
    assert_eq!(
        labels,
        [
            "to_int(x: float) -> int",
            "to_int(d: decimal) -> int",
            "to_int(d: decimal, r: Rounding) -> int",
        ]
    );
    assert_eq!(overloads("n := to_int(2.5d").1, 1);
    let (_, _, active) = overloads("x := ratio(money(1d, \"EUR\"), money(3d, \"EUR\"), 4, ");
    assert_eq!(active, 3);
}
