//! v0.39: editor navigation in the library: go to definition, completion,
//! and document symbols, which `sarfar lsp` serves.

use std::fs;

use sarfarc::{
    completions_at, definition_at, document_symbols, type_at, Completion, CompletionKind,
    SymbolKind,
};

/// Line and column (1-based, in Unicode scalars) of the `nth` occurrence of
/// `needle`, moved `offset` scalars into it.
fn pos_of(src: &str, needle: &str, nth: usize, offset: u32) -> (u32, u32) {
    let index = src
        .match_indices(needle)
        .nth(nth)
        .unwrap_or_else(|| panic!("`{needle}` #{nth} not found"))
        .0;
    let before = &src[..index];
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() as u32 + 1;
    (line, column + offset)
}

/// Where the definition of the name at (`needle`, `nth`, `offset`) starts.
fn def(src: &str, needle: &str, nth: usize, offset: u32) -> Option<(u32, u32)> {
    let (line, column) = pos_of(src, needle, nth, offset);
    definition_at("main.sfr", src, line, column).map(|loc| {
        assert_eq!(loc.file, "main.sfr");
        (loc.span.start.line, loc.span.start.column)
    })
}

const SRC: &str = "\
struct Point {
    x: int,
    y: int
}

impl Point {
    origin() -> Point {
        return Point(x: 0, y: 0)
    }

    dist2(self: &Point) -> int {
        return self.x * self.x + self.y * self.y
    }
}

enum Shape {
    Circle(r: int),
    Empty
}

trait Area {
    area(self: &Self) -> int
}

impl Area for Point {
    area(self: &Point) -> int {
        return 0
    }
}

double(n: int) -> int {
    return n * 2
}

total[T: Area](items: &[T]) -> int {
    mut sum := 0
    for item in &items {
        sum = sum + item.area()
    }
    return sum
}

main {
    p := Point.origin()
    n := double(p.dist2())
    s := Shape.Circle(r: n)
    e := Shape.Empty
    q := Point(x: 1, y: 2)
    echo(p.x + q.y)
    {
        n := 5
        echo(n)
    }
    echo(n)
    f := fn(k: int) -> int { k + n }
    echo(f(1))
    match s {
        Circle(r) {
            echo(r)
        }
        else {
            echo(0)
        }
    }
}
";

// ---------------------------------------------------------------- definition

#[test]
fn a_call_goes_to_its_function() {
    assert_eq!(
        def(SRC, "double(p.", 0, 0),
        Some(pos_of(SRC, "double(n:", 0, 0))
    );
}

#[test]
fn methods_and_associated_functions_go_to_their_impl() {
    assert_eq!(
        def(SRC, "dist2())", 0, 0),
        Some(pos_of(SRC, "dist2(self", 0, 0))
    );
    assert_eq!(
        def(SRC, "Point.origin()", 0, 6),
        Some(pos_of(SRC, "origin() ->", 0, 0))
    );
}

#[test]
fn types_variants_and_fields_go_to_their_declarations() {
    let point = Some(pos_of(SRC, "struct Point", 0, 7));
    assert_eq!(def(SRC, "Point(x: 1", 0, 0), point);
    assert_eq!(def(SRC, "Point.origin()", 0, 0), point);
    assert_eq!(def(SRC, "impl Point", 0, 5), point);
    // Written as a type.
    assert_eq!(def(SRC, "&Point) -> int", 0, 1), point);
    assert_eq!(
        def(SRC, "Shape.Circle", 0, 0),
        Some(pos_of(SRC, "enum Shape", 0, 5))
    );
    assert_eq!(
        def(SRC, "Shape.Circle", 0, 6),
        Some(pos_of(SRC, "Circle(r: int)", 0, 0))
    );
    assert_eq!(
        def(SRC, "Shape.Empty", 0, 6),
        Some(pos_of(SRC, "Empty\n}", 0, 0))
    );
    let x_field = Some(pos_of(SRC, "x: int", 0, 0));
    assert_eq!(def(SRC, "x: 1, y: 2", 0, 0), x_field);
    assert_eq!(def(SRC, "p.x + q.y", 0, 2), x_field);
    assert_eq!(def(SRC, "q.y)", 0, 2), Some(pos_of(SRC, "y: int", 0, 0)));
}

#[test]
fn traits_and_methods_through_a_bound_go_to_the_trait() {
    let area = Some(pos_of(SRC, "trait Area", 0, 6));
    assert_eq!(def(SRC, "impl Area", 0, 5), area);
    assert_eq!(def(SRC, "T: Area", 0, 3), area);
    assert_eq!(
        def(SRC, "item.area()", 0, 5),
        Some(pos_of(SRC, "area(self: &Self)", 0, 0))
    );
}

#[test]
fn locals_and_parameters_go_to_the_binding_in_scope() {
    let outer_n = Some(pos_of(SRC, "n := double", 0, 0));
    let inner_n = Some(pos_of(SRC, "n := 5", 0, 0));
    assert_eq!(def(SRC, "echo(n)", 0, 5), inner_n);
    assert_eq!(def(SRC, "echo(n)", 1, 5), outer_n);
    assert_eq!(def(SRC, "k + n", 0, 0), Some(pos_of(SRC, "k: int", 0, 0)));
    assert_eq!(def(SRC, "k + n", 0, 4), outer_n);
    assert_eq!(
        def(SRC, "in &items", 0, 4),
        Some(pos_of(SRC, "items: &[T]", 0, 0))
    );
    assert_eq!(
        def(SRC, "item.area", 0, 0),
        Some(pos_of(SRC, "item in", 0, 0))
    );
    assert_eq!(
        def(SRC, "sum + item", 0, 0),
        Some(pos_of(SRC, "sum := 0", 0, 0))
    );
    assert_eq!(def(SRC, "echo(r)", 0, 5), Some(pos_of(SRC, "r) {", 0, 0)));
    assert_eq!(def(SRC, "f(1)", 0, 0), Some(pos_of(SRC, "f := fn", 0, 0)));
    // A name at its own binding is its own definition.
    assert_eq!(
        def(SRC, "q := Point", 0, 0),
        Some(pos_of(SRC, "q := Point", 0, 0))
    );
}

#[test]
fn a_definition_in_an_imported_file_names_that_file() {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-nav-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("geo.sfr"),
        "// shapes\n\nstruct Disk {\n    r: int\n}\n\narea_of(d: &Disk) -> int {\n    return 3 * d.r * d.r\n}\n",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    let src = "import \"geo.sfr\"\n\nmain {\n    d := Disk(r: 2)\n    echo(area_of(&d))\n}\n";
    fs::write(&main, src).unwrap();
    let path = main.to_str().unwrap();
    let (line, column) = pos_of(src, "area_of(&d)", 0, 0);
    let loc = definition_at(path, src, line, column).expect("a definition");
    assert!(loc.file.ends_with("geo.sfr"), "{}", loc.file);
    assert_eq!((loc.span.start.line, loc.span.start.column), (7, 1));
    let (line, column) = pos_of(src, "Disk(r", 0, 0);
    let loc = definition_at(path, src, line, column).expect("a definition");
    assert!(loc.file.ends_with("geo.sfr"), "{}", loc.file);
    assert_eq!((loc.span.start.line, loc.span.start.column), (3, 8));
    // The imported file's names complete too.
    let (line, column) = pos_of(src, "area_of(&d)", 0, 2);
    let got = completions_at(path, src, line, column);
    assert!(labels(&got).contains(&"area_of"), "{got:?}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn nothing_is_found_off_a_name_or_in_code_that_does_not_parse() {
    assert_eq!(def(SRC, "    p := Point.origin()", 0, 0), None);
    assert_eq!(def(SRC, "echo(0)", 0, 0), None, "`echo` is a keyword");
    let broken = "main {\n    x := (1\n    echo(x)\n}\n";
    assert!(definition_at("main.sfr", broken, 3, 10).is_none());
}

#[test]
fn a_program_with_type_errors_still_navigates() {
    let src = "main {\n    x: int := \"text\"\n    echo(x)\n}\n";
    assert_eq!(def(src, "echo(x)", 0, 5), Some(pos_of(src, "x: int", 0, 0)));
}

// ---------------------------------------------------------------- completion

fn labels(items: &[Completion]) -> Vec<&str> {
    items.iter().map(|c| c.label.as_str()).collect()
}

fn complete_at_end_of(src: &str, needle: &str) -> Vec<Completion> {
    let (line, column) = pos_of(src, needle, 0, needle.chars().count() as u32);
    completions_at("main.sfr", src, line, column)
}

#[test]
fn names_complete_from_keywords_built_ins_items_and_locals_in_scope() {
    let src = "helper(a: int) -> int {\n    return a\n}\n\nmain {\n    first := 1\n    PREFIX\n    second := 2\n}\n";
    let with = |prefix: &str| src.replace("PREFIX", prefix);
    let got = complete_at_end_of(&with("he"), "    he");
    assert!(labels(&got).contains(&"helper"), "{:?}", labels(&got));
    let helper = got.iter().find(|c| c.label == "helper").unwrap();
    assert_eq!(helper.kind, CompletionKind::Function);
    assert_eq!(helper.detail, "helper(a: int) -> int");
    let got = complete_at_end_of(&with("fi"), "    fi");
    assert!(labels(&got).contains(&"first"), "{:?}", labels(&got));
    let got = complete_at_end_of(&with("s"), "    s\n");
    let got_labels = labels(&got);
    assert!(
        !got_labels.contains(&"second"),
        "declared later: {got_labels:?}"
    );
    for wanted in ["split", "sort", "struct", "string", "sqrt"] {
        assert!(got_labels.contains(&wanted), "{wanted} in {got_labels:?}");
    }
    assert!(
        got_labels.iter().all(|l| l.starts_with('s')),
        "{got_labels:?}"
    );
    let got = complete_at_end_of(&with("wh"), "    wh");
    let w = got.iter().find(|c| c.label == "while").expect("while");
    assert_eq!(w.kind, CompletionKind::Keyword);
}

const MEMBERS: &str = "\
struct Point {
    x: int,
    y: int
}

impl Point {
    origin() -> Point {
        return Point(x: 0, y: 0)
    }

    dist2(self: &Point) -> int {
        return self.x * self.x
    }
}

enum Shape {
    Circle(r: int),
    Empty
}

main {
    p := Point(x: 1, y: 2)
    m := {\"a\": 1}
    TARGET
}
";

#[test]
fn after_a_dot_come_the_fields_and_methods_of_the_value() {
    let src = MEMBERS.replace("TARGET", "p.");
    let got = complete_at_end_of(&src, "    p.");
    let mut names = labels(&got);
    names.sort_unstable();
    assert_eq!(names, ["dist2", "x", "y"], "{got:?}");
    assert_eq!(
        got.iter().find(|c| c.label == "x").unwrap().kind,
        CompletionKind::Field
    );
    assert_eq!(
        got.iter().find(|c| c.label == "dist2").unwrap().kind,
        CompletionKind::Method
    );
    let src = MEMBERS.replace("TARGET", "echo(p.d)");
    let got = complete_at_end_of(&src, "p.d");
    assert_eq!(labels(&got), ["dist2"], "{got:?}");
    let src = MEMBERS.replace("TARGET", "m.");
    let got = complete_at_end_of(&src, "    m.");
    for wanted in ["insert", "get", "has", "keys", "values", "len", "remove"] {
        assert!(labels(&got).contains(&wanted), "{wanted} in {got:?}");
    }
}

#[test]
fn after_a_type_name_come_its_variants_and_functions() {
    let src = MEMBERS.replace("TARGET", "Shape.");
    let got = complete_at_end_of(&src, "    Shape.");
    let mut names = labels(&got);
    names.sort_unstable();
    assert_eq!(names, ["Circle", "Empty"], "{got:?}");
    assert!(got.iter().all(|c| c.kind == CompletionKind::Variant));
    let src = MEMBERS.replace("TARGET", "Point.");
    let got = complete_at_end_of(&src, "    Point.");
    assert!(labels(&got).contains(&"origin"), "{got:?}");
}

#[test]
fn completion_in_code_that_does_not_parse_is_empty() {
    let src = "main {\n    x := (1 +\n}\n";
    assert!(completions_at("main.sfr", src, 2, 14).is_empty());
}

// ---------------------------------------------------------------- symbols

#[test]
fn document_symbols_list_items_with_their_members() {
    let symbols = document_symbols("main.sfr", SRC).expect("symbols");
    let top: Vec<(&str, SymbolKind)> = symbols.iter().map(|s| (s.name.as_str(), s.kind)).collect();
    assert_eq!(
        top,
        [
            ("Point", SymbolKind::Struct),
            ("impl Point", SymbolKind::Impl),
            ("Shape", SymbolKind::Enum),
            ("Area", SymbolKind::Trait),
            ("impl Area for Point", SymbolKind::Impl),
            ("double", SymbolKind::Function),
            ("total", SymbolKind::Function),
            ("main", SymbolKind::Main),
        ]
    );
    let children = |i: usize| -> Vec<(&str, SymbolKind)> {
        symbols[i]
            .children
            .iter()
            .map(|s| (s.name.as_str(), s.kind))
            .collect()
    };
    assert_eq!(
        children(0),
        [("x", SymbolKind::Field), ("y", SymbolKind::Field)]
    );
    assert_eq!(
        children(1),
        [
            ("origin", SymbolKind::Function),
            ("dist2", SymbolKind::Method)
        ]
    );
    assert_eq!(
        children(2),
        [
            ("Circle", SymbolKind::Variant),
            ("Empty", SymbolKind::Variant)
        ]
    );
    assert_eq!(children(3), [("area", SymbolKind::Method)]);
    let point = &symbols[0];
    assert_eq!(
        (point.name_span.start.line, point.name_span.start.column),
        (1, 8)
    );
    assert_eq!((point.span.start.line, point.span.end.line), (1, 4));
    assert_eq!(symbols[5].detail.as_deref(), Some("double(n: int) -> int"));
    assert!(document_symbols("main.sfr", "main {\n    x := (\n}\n").is_none());
}

#[test]
fn tests_are_symbols_too() {
    let symbols = document_symbols("t.sfr", "test \"adds\" {\n    assert(true)\n}\n").unwrap();
    assert_eq!(symbols.len(), 1);
    assert_eq!(symbols[0].name, "test \"adds\"");
    assert_eq!(symbols[0].kind, SymbolKind::Test);
}

// ---------------------------------------------------------------- edge cases

const EDGES: &str = "\
struct Point {
    x: int,
    y: int
}

struct Line {
    a: Point,
    b: Point
}

enum Shape {
    Circle(r: int),
    Square(side: int),
    Empty
}

trait Label {
    label(self: &Self) -> string

    framed(self: &Self) -> string {
        return \"[\" + self.label() + \"]\"
    }
}

trait Other {
    label(self: &Self) -> string
}

impl Label for Point {
    label(self: &Point) -> string {
        return \"point\"
    }
}

impl Other for Point {
    label(self: &Point) -> string {
        return \"other\"
    }
}

impl Label for int {
    label(self: &int) -> string {
        return \"#{self}\"
    }
}

show[T: Other](item: &T) -> string {
    return item.label()
}

double(n: int) -> int {
    // double it: not a use of `double`
    return n * 2
}

describe(s: &Shape) -> string {
    return match s {
        Circle(r: radius) { \"circle {radius}\" }
        Square(side) { \"square {side}\" }
        Empty { \"empty\" }
    }
}

main {
    mut p := Point(x: 1, y: 2)
    x := 10
    p.x = x
    mut line := Line(a: Point(x: 0, y: 0), b: Point(x: 5, y: 5))
    line.b.y = x
    echo(p.framed())
    n := 7
    echo(n.label())
    echo(show(&p))
    echo(\"double, {double(n)}\")
    o := Option.Some(value: Shape.Circle(r: 1))
    match o {
        Some(value: Circle(r)) {
            echo(r)
        }
        Some(value: Empty) {
            echo(0)
        }
        else {
            echo(1)
        }
    }
    double := 3
    echo(double)
    {
        x := x + 1
        echo(x)
    }
    for x in 0..3 {
        echo(x)
    }
    echo(x)
}
";

#[test]
fn a_name_in_a_comment_or_a_string_is_not_a_use() {
    assert_eq!(def(EDGES, "double it", 0, 0), None);
    assert_eq!(def(EDGES, "double`", 0, 0), None);
    assert_eq!(def(EDGES, "double, {", 0, 0), None);
    // An interpolation is code.
    assert_eq!(
        def(EDGES, "double(n)}", 0, 0),
        Some(pos_of(EDGES, "double(n: int)", 0, 0))
    );
}

#[test]
fn an_assignment_through_fields_goes_to_the_fields() {
    // `x` after `p.` is the field, even with a local `x` in scope.
    assert_eq!(
        def(EDGES, "p.x = x", 0, 2),
        Some(pos_of(EDGES, "x: int", 0, 0))
    );
    assert_eq!(
        def(EDGES, "p.x = x", 0, 6),
        Some(pos_of(EDGES, "x := 10", 0, 0))
    );
    assert_eq!(
        def(EDGES, "p.x = x", 0, 0),
        Some(pos_of(EDGES, "mut p", 0, 4))
    );
    assert_eq!(
        def(EDGES, "line.b.y", 0, 5),
        Some(pos_of(EDGES, "b: Point", 0, 0))
    );
    assert_eq!(
        def(EDGES, "line.b.y", 0, 7),
        Some(pos_of(EDGES, "y: int", 0, 0))
    );
}

#[test]
fn match_arms_go_to_their_variants_and_fields() {
    assert_eq!(
        def(EDGES, "Circle(r: radius)", 0, 0),
        Some(pos_of(EDGES, "Circle(r: int)", 0, 0))
    );
    assert_eq!(
        def(EDGES, "r: radius)", 0, 0),
        Some(pos_of(EDGES, "r: int", 0, 0))
    );
    let radius = Some(pos_of(EDGES, "radius)", 0, 0));
    assert_eq!(def(EDGES, "radius)", 0, 0), radius);
    assert_eq!(def(EDGES, "radius}", 0, 0), radius);
    assert_eq!(
        def(EDGES, "Empty { \"empty\"", 0, 0),
        Some(pos_of(EDGES, "Empty\n}", 0, 0))
    );
    // Nested patterns (v0.31): a variant, a unit variant, and a binding.
    assert_eq!(
        def(EDGES, "Circle(r)) {", 0, 0),
        Some(pos_of(EDGES, "Circle(r: int)", 0, 0))
    );
    assert_eq!(
        def(EDGES, "Empty) {", 0, 0),
        Some(pos_of(EDGES, "Empty\n}", 0, 0))
    );
    assert_eq!(
        def(EDGES, "echo(r)", 0, 5),
        Some(pos_of(EDGES, "r)) {", 0, 0))
    );
    // `Some` and its field are the prelude's: no file to go to.
    assert_eq!(def(EDGES, "Some(value: Circle", 0, 0), None);
}

#[test]
fn a_method_through_a_bound_goes_to_that_bounds_trait() {
    assert_eq!(
        def(EDGES, "item.label()", 0, 5),
        Some(pos_of(EDGES, "label(self: &Self) -> string\n}", 0, 0))
    );
    // Inside a default method, `self` has its own trait's methods.
    assert_eq!(
        def(EDGES, "self.label() +", 0, 5),
        Some(pos_of(EDGES, "label(self: &Self) -> string\n\n", 0, 0))
    );
}

#[test]
fn default_methods_and_methods_of_built_in_types_are_found() {
    assert_eq!(
        def(EDGES, "p.framed()", 0, 2),
        Some(pos_of(EDGES, "framed(self", 0, 0))
    );
    assert_eq!(
        def(EDGES, "n.label()", 0, 2),
        Some(pos_of(EDGES, "label(self: &int)", 0, 0))
    );
}

#[test]
fn shadowing_follows_scopes() {
    // A local named like a function hides it from that point on.
    assert_eq!(
        def(EDGES, "echo(double)", 0, 5),
        Some(pos_of(EDGES, "double := 3", 0, 0))
    );
    assert_eq!(
        def(EDGES, "double(n)}", 0, 0),
        Some(pos_of(EDGES, "double(n: int)", 0, 0))
    );
    // `x := x + 1`: the new `x` is not in scope in its own initializer.
    let outer = Some(pos_of(EDGES, "x := 10", 0, 0));
    let inner = Some(pos_of(EDGES, "x := x + 1", 0, 0));
    assert_eq!(def(EDGES, "x + 1", 0, 0), outer);
    assert_eq!(def(EDGES, "echo(x)", 0, 5), inner);
    // The loop variable, then the outer `x` again after the loop.
    assert_eq!(
        def(EDGES, "echo(x)", 1, 5),
        Some(pos_of(EDGES, "x in 0..3", 0, 0))
    );
    assert_eq!(def(EDGES, "echo(x)", 2, 5), outer);
}

#[test]
fn columns_count_unicode_scalars_not_bytes() {
    // Before `k`: an emoji (4 bytes, 2 UTF-16 units) and `é` (2 bytes).
    let src = "main {\n    t := (\"😀é\", fn(k: int) -> int { k * 2 })\n    echo(t.0)\n}\n";
    let k = pos_of(src, "k: int", 0, 0);
    assert_eq!(k, (2, 20));
    assert_eq!(def(src, "k * 2", 0, 0), Some(k));
    assert_eq!(def(src, "t.0", 0, 0), Some(pos_of(src, "t :=", 0, 0)));
}

#[test]
fn methods_and_fields_in_an_imported_file_name_that_file() {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-nav-methods-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("geo.sfr"),
        "struct Disk {\n    r: int\n}\n\nimpl Disk {\n    area(self: &Disk) -> int {\n        return 3 * self.r * self.r\n    }\n}\n",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    let src = "import \"geo.sfr\"\n\nmain {\n    d := Disk(r: 2)\n    echo(d.area() + d.r)\n}\n";
    fs::write(&main, src).unwrap();
    let path = main.to_str().unwrap();
    let at = |needle: &str, offset: u32| {
        let (line, column) = pos_of(src, needle, 0, offset);
        let loc = definition_at(path, src, line, column).expect("a definition");
        assert!(loc.file.ends_with("geo.sfr"), "{}", loc.file);
        (loc.span.start.line, loc.span.start.column)
    };
    assert_eq!(at("d.area", 2), (6, 5));
    assert_eq!(at("d.r)", 2), (2, 5));
    assert_eq!(at("r: 2", 0), (2, 5));
    // A local of the main file stays in the main file.
    let (line, column) = pos_of(src, "d.area", 0, 0);
    let loc = definition_at(path, src, line, column).unwrap();
    assert_eq!(loc.file, path);
    assert_eq!((loc.span.start.line, loc.span.start.column), (4, 5));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_shorthand_pattern_field_goes_to_the_field_and_a_value_arm_binds() {
    // `Circle(r)` binds `r`; on the pattern itself, `r` is also the field.
    assert_eq!(
        def(EDGES, "r)) {", 0, 0),
        Some(pos_of(EDGES, "r: int", 0, 0))
    );
    let src = "main {\n    k := 3\n    match k {\n        0 {\n            echo(0)\n        }\n        n {\n            echo(n)\n        }\n    }\n}\n";
    assert_eq!(
        def(src, "echo(n)", 0, 5),
        Some(pos_of(src, "        n {", 0, 8))
    );
    assert_eq!(def(src, "match k", 0, 6), Some(pos_of(src, "k := 3", 0, 0)));
}

#[test]
fn locals_complete_with_their_types() {
    let src = "main {\n    first := 1\n    names := [\"a\"]\n    fi\n}\n";
    let got = complete_at_end_of(src, "    fi");
    let first = got.iter().find(|c| c.label == "first").expect("first");
    assert_eq!(first.kind, CompletionKind::Variable);
    assert_eq!(first.detail, "int");
    let src = src.replace("    fi\n", "    na\n");
    let got = complete_at_end_of(&src, "    na");
    let names = got.iter().find(|c| c.label == "names").expect("names");
    assert_eq!(names.detail, "[string]");
}

#[test]
fn after_a_dot_in_an_assignment_come_the_fields_too() {
    let src = MEMBERS.replace("TARGET", "mut q := Point(x: 0, y: 0)\n    q.y = 3");
    let (line, column) = pos_of(&src, "q.y = 3", 0, 2);
    let got = completions_at("main.sfr", &src, line, column);
    let mut names = labels(&got);
    names.sort_unstable();
    assert_eq!(names, ["dist2", "x", "y"], "{got:?}");
}

#[test]
fn through_a_bound_come_that_traits_methods() {
    let src = "trait Area {\n    area(self: &Self) -> int\n}\n\ntrait Other {\n    other(self: &Self) -> int\n}\n\ntotal[T: Area](x: &T) -> int {\n    return x.\n}\n\nmain {\n}\n";
    let got = complete_at_end_of(src, "return x.");
    assert_eq!(labels(&got), ["area"], "{got:?}");
    assert_eq!(got[0].detail, "area(self: &Self) -> int");
}

#[test]
fn after_a_dot_on_a_tuple_come_its_positions() {
    let src = "main {\n    t := (1, \"a\")\n    t.\n}\n";
    let got = complete_at_end_of(src, "    t.");
    let shown: Vec<(&str, &str)> = got
        .iter()
        .map(|c| (c.label.as_str(), c.detail.as_str()))
        .collect();
    assert_eq!(shown, [("0", "int"), ("1", "string")], "{got:?}");
    assert!(got.iter().all(|c| c.kind == CompletionKind::Field));
}

// ---------------------------------------------------------------- constants

const CONSTS: &str = "\
struct Point {
    x: int,
    y: int
}

const LIMIT := 3
const ORIGIN: Point := Point(x: 0, y: LIMIT)
const NAMES := [\"a\", \"b\"]

limit_twice(n: int) -> int {
    LIMIT := n
    return LIMIT * 2
}

main {
    echo(LIMIT + ORIGIN.x)
    {
        LIMIT := 10
        echo(LIMIT)
    }
    echo(len(NAMES))
    echo(limit_twice(LIMIT))
}
";

#[test]
fn a_constant_goes_to_its_declaration() {
    let limit = Some(pos_of(CONSTS, "LIMIT := 3", 0, 0));
    assert_eq!(limit, Some((6, 7)));
    assert_eq!(def(CONSTS, "LIMIT + ORIGIN", 0, 0), limit);
    assert_eq!(def(CONSTS, "LIMIT))", 0, 0), limit);
    // In another constant's value, and at its own declaration.
    assert_eq!(def(CONSTS, "LIMIT)\nconst", 0, 0), limit);
    assert_eq!(def(CONSTS, "LIMIT := 3", 0, 2), limit);
    assert_eq!(
        def(CONSTS, "ORIGIN.x", 0, 0),
        Some(pos_of(CONSTS, "ORIGIN:", 0, 0))
    );
    assert_eq!(
        def(CONSTS, "NAMES))", 0, 0),
        Some(pos_of(CONSTS, "NAMES :=", 0, 0))
    );
    // A field of a constant, and a field named in a constant's value.
    let x_field = Some(pos_of(CONSTS, "x: int", 0, 0));
    assert_eq!(def(CONSTS, "ORIGIN.x", 0, 7), x_field);
    assert_eq!(def(CONSTS, "x: 0", 0, 0), x_field);
    // A type written in a constant's declaration.
    assert_eq!(
        def(CONSTS, "Point :=", 0, 0),
        Some(pos_of(CONSTS, "struct Point", 0, 7))
    );
}

#[test]
fn a_local_shadows_a_constant() {
    assert_eq!(
        def(CONSTS, "echo(LIMIT)", 0, 5),
        Some(pos_of(CONSTS, "LIMIT := 10", 0, 0))
    );
    assert_eq!(
        def(CONSTS, "LIMIT * 2", 0, 0),
        Some(pos_of(CONSTS, "LIMIT := n", 0, 0))
    );
    // Before the local and after its block, the constant.
    assert_eq!(
        def(CONSTS, "LIMIT + ORIGIN", 0, 0),
        Some(pos_of(CONSTS, "LIMIT := 3", 0, 0))
    );
    assert_eq!(
        def(CONSTS, "LIMIT))", 0, 0),
        Some(pos_of(CONSTS, "LIMIT := 3", 0, 0))
    );
}

#[test]
fn a_constant_in_an_imported_file_names_that_file() {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-nav-const-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("config.sfr"),
        "// settings\nconst HOST := \"localhost\"\nconst PORT: int := 8080\n",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    let src = "import \"config.sfr\"\n\nmain {\n    echo(\"{HOST}:{PORT}\")\n}\n";
    fs::write(&main, src).unwrap();
    let path = main.to_str().unwrap();
    let at = |needle: &str| {
        let (line, column) = pos_of(src, needle, 0, 0);
        let loc = definition_at(path, src, line, column).expect("a definition");
        assert!(loc.file.ends_with("config.sfr"), "{}", loc.file);
        (loc.span.start.line, loc.span.start.column)
    };
    assert_eq!(at("HOST}"), (2, 7));
    assert_eq!(at("PORT}"), (3, 7));
    let (line, column) = pos_of(src, "PORT}", 0, 2);
    let got = completions_at(path, src, line, column);
    let port = got.iter().find(|c| c.label == "PORT").expect("PORT");
    assert_eq!(port.kind, CompletionKind::Constant);
    assert_eq!(port.detail, "int");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn constants_complete_with_their_types() {
    let src = CONSTS.replace(
        "    echo(len(NAMES))\n",
        "    echo(len(NAMES))\n    PREFIX\n",
    );
    let at = |prefix: &str| {
        complete_at_end_of(&src.replace("PREFIX", prefix), &format!("    {prefix}\n"))
    };
    let got = at("LI");
    let limit = got.iter().find(|c| c.label == "LIMIT").expect("LIMIT");
    assert_eq!(limit.kind, CompletionKind::Constant);
    assert_eq!(limit.detail, "int");
    let got = at("OR");
    let origin = got.iter().find(|c| c.label == "ORIGIN").expect("ORIGIN");
    assert_eq!(origin.detail, "Point");
    let got = at("NA");
    let names = got.iter().find(|c| c.label == "NAMES").expect("NAMES");
    assert_eq!(names.detail, "[string]");
    // `const` is a keyword.
    let got = at("co");
    let keyword = got.iter().find(|c| c.label == "const").expect("const");
    assert_eq!(keyword.kind, CompletionKind::Keyword);
    // The fields and methods of a constant's value.
    let got = at("ORIGIN.");
    let mut names = labels(&got);
    names.sort_unstable();
    assert_eq!(names, ["x", "y"], "{got:?}");
}

#[test]
fn constants_are_document_symbols() {
    let symbols = document_symbols("main.sfr", CONSTS).expect("symbols");
    let top: Vec<(&str, SymbolKind)> = symbols.iter().map(|s| (s.name.as_str(), s.kind)).collect();
    assert_eq!(
        top,
        [
            ("Point", SymbolKind::Struct),
            ("LIMIT", SymbolKind::Constant),
            ("ORIGIN", SymbolKind::Constant),
            ("NAMES", SymbolKind::Constant),
            ("limit_twice", SymbolKind::Function),
            ("main", SymbolKind::Main),
        ]
    );
    let origin = &symbols[2];
    assert_eq!(
        (origin.name_span.start.line, origin.name_span.start.column),
        (7, 7)
    );
    assert_eq!(
        (
            origin.span.start.line,
            origin.span.start.column,
            origin.span.end.line
        ),
        (7, 1, 7)
    );
    // A written type is the detail.
    assert_eq!(origin.detail.as_deref(), Some("Point"));
    assert!(symbols[1].children.is_empty());
}

// ---------------------------------------------------------------- review fixes

#[test]
fn a_declarations_own_name_is_its_definition() {
    // Found in review: on the name of a method, field, or variant that
    // shares it with another item, go to definition jumped to that item.
    let src = "\
struct Circle {
    r: int
}

enum Shape {
    Circle(r: int),
    Empty
}

area(c: &Circle) -> int {
    return c.r
}

struct Box {
    area: int
}

impl Box {
    area(self: &Box) -> int {
        return self.area
    }
}

trait Sized {
    area(self: &Self) -> int
}

main {
    c := Circle(r: 1)
    echo(area(&c))
}
";
    for (needle, nth) in [
        ("area(self: &Box)", 0),
        ("area: int", 0),
        ("Circle(r: int)", 0),
        ("r: int)", 0),
        ("area(self: &Self)", 0),
        ("area(c: &Circle)", 0),
        ("Circle {", 0),
        ("Shape {", 0),
        ("Sized {", 0),
    ] {
        let here = pos_of(src, needle, nth, 0);
        assert_eq!(def(src, needle, nth, 1), Some(here), "{needle}");
    }
    // Uses still go to what they name.
    assert_eq!(
        def(src, "area(&c)", 0, 0),
        Some(pos_of(src, "area(c: &Circle)", 0, 0))
    );
    assert_eq!(
        def(src, "self.area", 0, 5),
        Some(pos_of(src, "area: int", 0, 0))
    );
    assert_eq!(
        def(src, "Circle(r: 1)", 0, 0),
        Some(pos_of(src, "struct Circle", 0, 7))
    );
}

#[test]
fn positions_outside_the_text_find_nothing() {
    // Found in review: completion read line 0 and column 0, which do not
    // exist (positions are 1-based), as line 1 and column 1.
    let src = "main {\n    x := 1\n    ma\n}\n";
    assert!(completions_at("main.sfr", src, 0, 3).is_empty());
    assert!(completions_at("main.sfr", src, 3, 0).is_empty());
    assert!(completions_at("main.sfr", src, 99, 1).is_empty());
    assert!(definition_at("main.sfr", src, 0, 1).is_none());
    assert!(definition_at("main.sfr", src, 2, 0).is_none());
    assert!(definition_at("main.sfr", src, 99, 1).is_none());
    assert!(definition_at("main.sfr", src, 2, 99).is_none());
    // Just after a name is still on it.
    let got = completions_at("main.sfr", src, 3, 7);
    assert!(labels(&got).contains(&"main"), "{got:?}");
    assert_eq!(
        definition_at("main.sfr", src, 2, 6).map(|l| l.span.start),
        Some(sarfarc::Pos::new(2, 5))
    );
}

#[test]
fn shadowing_a_parameter_and_closures_follow_scopes() {
    let src = "\
const K := 1

scale(n: int, k: int) -> int {
    {
        n := n * 2
        echo(n)
    }
    f := fn(k: int) -> int { k + n + K }
    return f(n)
}

main {
    echo(scale(1, 2))
}
";
    let param = Some(pos_of(src, "n: int", 0, 0));
    let inner = Some(pos_of(src, "n := n", 0, 0));
    assert_eq!(def(src, "n * 2", 0, 0), param);
    assert_eq!(def(src, "echo(n)", 0, 5), inner);
    assert_eq!(def(src, "f(n)", 0, 2), param);
    // A closure's parameter shadows the function's; what it captures is outside.
    assert_eq!(
        def(src, "k + n", 0, 0),
        Some(pos_of(src, "k: int) -> int {", 1, 0))
    );
    assert_eq!(def(src, "n + K", 0, 0), param);
    assert_eq!(def(src, "K }", 0, 0), Some(pos_of(src, "K := 1", 0, 0)));
}

#[test]
fn windows_line_endings_navigate() {
    let lf = "struct P {\n    v: int\n}\n\nmain {\n    x := P(v: 1)\n    echo(x.v)\n}\n";
    let crlf = lf.replace('\n', "\r\n");
    let (line, column) = pos_of(lf, "x.v", 0, 2);
    let loc = definition_at("main.sfr", &crlf, line, column).expect("a definition");
    assert_eq!(loc.span.start, sarfarc::Pos::new(2, 5));
    let symbols = document_symbols("main.sfr", &crlf).expect("symbols");
    assert_eq!(symbols[0].span.end, sarfarc::Pos::new(3, 2));
    let typing = crlf.replace("echo(x.v)", "x.");
    let (line, column) = pos_of(lf, "x.v", 0, 2);
    assert_eq!(
        labels(&completions_at("main.sfr", &typing, line, column)),
        ["v"]
    );
}

// ---------------------------------------------------------------- tuple patterns and sets

const PATTERNS: &str = "\
enum Shape {
    Circle(r: int),
    Line(from: (int, int), to: (int, int)),
    Dot
}

struct Tag {
    label: string
}

main {
    n := 100
    pairs := [(1, \"a\"), (2, \"b\")]
    for (n, name) in &pairs {
        echo(n)
        echo(name)
    }
    echo(n)
    for i, (k, (w, _)) in [(1, (2, 3))] {
        echo(i + k + w)
    }
    (q, (r2, _)) := (7, (8, 9))
    echo(q + r2)
    t := (Shape.Circle(r: 2), true)
    match t {
        (Circle(r), true) {
            echo(r)
        }
        (Dot, flag) {
            echo(flag)
        }
        other {
            echo(other.1)
        }
    }
    label := match (q, to_string(q)) {
        (0, s) { s }
        (x, _) { to_string(x) }
    }
    echo(label)
    shape := Shape.Line(from: (0, 1), to: (2, 3))
    match shape {
        Line(from: (a, _), to: (_, b)) {
            echo(a + b)
        }
        else {
            echo(0)
        }
    }
    tag := Tag(label: \"red\")
    tags := {clone(tag.label), \"blue\"}
    for v in &tags {
        echo(v)
    }
}
";

#[test]
fn names_bound_by_tuple_patterns_go_to_their_binding() {
    let src = PATTERNS;
    // `for (n, name) in &pairs`: the loop's `n` hides the outer one.
    let loop_n = Some(pos_of(src, "for (n, name)", 0, 5));
    assert_eq!(def(src, "echo(n)", 0, 5), loop_n);
    assert_eq!(
        def(src, "echo(name)", 0, 5),
        Some(pos_of(src, "name) in", 0, 0))
    );
    assert_eq!(
        def(src, "echo(n)", 1, 5),
        Some(pos_of(src, "n := 100", 0, 0))
    );
    // On a name in the pattern itself: that binding.
    assert_eq!(def(src, "for (n, name)", 0, 5), loop_n);
    // `for i, (k, (w, _))` and `(q, (r2, _)) :=`, nested.
    assert_eq!(
        def(src, "i + k + w", 0, 0),
        Some(pos_of(src, "i, (k", 0, 0))
    );
    assert_eq!(
        def(src, "i + k + w", 0, 4),
        Some(pos_of(src, "k, (w", 0, 0))
    );
    assert_eq!(
        def(src, "i + k + w", 0, 8),
        Some(pos_of(src, "w, _)) in", 0, 0))
    );
    assert_eq!(def(src, "q + r2", 0, 0), Some(pos_of(src, "(q, (r2", 0, 1)));
    assert_eq!(
        def(src, "q + r2", 0, 4),
        Some(pos_of(src, "r2, _)) :=", 0, 0))
    );
    // `_` binds nothing.
    assert_eq!(def(src, "w, _)) in", 0, 3), None);
}

#[test]
fn tuple_arms_go_to_their_bindings_and_variants() {
    let src = PATTERNS;
    // `(Circle(r), true)`: the variant, the field, and the binding.
    assert_eq!(
        def(src, "(Circle(r), true)", 0, 1),
        Some(pos_of(src, "Circle(r: int)", 0, 0))
    );
    assert_eq!(
        def(src, "(Circle(r), true)", 0, 8),
        Some(pos_of(src, "r: int", 0, 0))
    );
    assert_eq!(
        def(src, "echo(r)", 0, 5),
        Some(pos_of(src, "(Circle(r), true)", 0, 8))
    );
    // `(Dot, flag)`: a unit variant, then a binding.
    assert_eq!(
        def(src, "(Dot, flag)", 0, 1),
        Some(pos_of(src, "Dot\n}", 0, 0))
    );
    assert_eq!(
        def(src, "echo(flag)", 0, 5),
        Some(pos_of(src, "flag) {", 0, 0))
    );
    // A name arm binds the whole tuple.
    assert_eq!(
        def(src, "echo(other.1)", 0, 5),
        Some(pos_of(src, "other {", 0, 0))
    );
    // `match (q, to_string(q))`, used as a value.
    assert_eq!(def(src, "{ s }", 0, 2), Some(pos_of(src, "s) { s }", 0, 0)));
    assert_eq!(
        def(src, "to_string(x)", 0, 10),
        Some(pos_of(src, "x, _) {", 0, 0))
    );
    assert_eq!(
        def(src, "(q, to_string", 0, 1),
        Some(pos_of(src, "(q, (r2", 0, 1))
    );
    // Tuple patterns after `field:`.
    assert_eq!(
        def(src, "Line(from: (a", 0, 5),
        Some(pos_of(src, "from: (int, int)", 0, 0))
    );
    assert_eq!(
        def(src, "echo(a + b)", 0, 5),
        Some(pos_of(src, "a, _), to:", 0, 0))
    );
    assert_eq!(
        def(src, "echo(a + b)", 0, 9),
        Some(pos_of(src, "b)) {", 0, 0))
    );
}

#[test]
fn sets_navigate_and_complete() {
    let src = PATTERNS;
    // A field inside a set literal, and a loop over a set.
    assert_eq!(
        def(src, "tag.label), \"blue\"", 0, 4),
        Some(pos_of(src, "label: string", 0, 0))
    );
    assert_eq!(
        def(src, "echo(v)", 0, 5),
        Some(pos_of(src, "v in &tags", 0, 0))
    );
    // After `tags.`: the set methods; set methods are not names of their own.
    let typing = src.replace("        echo(v)\n", "        echo(v)\n        tags.\n");
    let got = complete_at_end_of(&typing, "        tags.");
    let mut names = labels(&got);
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "difference",
            "has",
            "insert",
            "intersection",
            "len",
            "remove",
            "union",
            "values"
        ],
        "{got:?}"
    );
    assert!(got.iter().all(|c| c.kind == CompletionKind::Method));
    let typing = src.replace("        echo(v)\n", "        echo(v)\n        x\n");
    let got = complete_at_end_of(&typing, "        x");
    assert!(
        !labels(&got)
            .iter()
            .any(|l| l.starts_with("Set.") || l.starts_with("Map.")),
        "{:?}",
        labels(&got)
    );
}

#[test]
fn names_from_tuple_patterns_complete_with_their_types() {
    let typing = PATTERNS.replace("        echo(name)\n", "        echo(name)\n        n\n");
    let (line, column) = pos_of(&typing, "        n\n", 0, 9);
    let got = completions_at("main.sfr", &typing, line, column);
    let name = got.iter().find(|c| c.label == "name").expect("name");
    assert_eq!(name.kind, CompletionKind::Variable);
    assert_eq!(name.detail, "string");
    // One `n`: the loop's hides the outer one.
    let n: Vec<&Completion> = got.iter().filter(|c| c.label == "n").collect();
    assert_eq!(n.len(), 1, "{got:?}");
    assert_eq!(n[0].detail, "int");
    // The element's hidden name is not a completion.
    assert!(
        !labels(&got).iter().any(|l| l.starts_with('$')),
        "{:?}",
        labels(&got)
    );
    let typing = PATTERNS.replace("    echo(q + r2)\n", "    echo(q + r2)\n    r\n");
    let (line, column) = pos_of(&typing, "    r\n", 0, 5);
    let got = completions_at("main.sfr", &typing, line, column);
    let r2 = got.iter().find(|c| c.label == "r2").expect("r2");
    assert_eq!(r2.detail, "int");
}

// ---------------------------------------------------------------- v0.41: defaults and `..base`

const DEFAULTS: &str = "\
const PORT := 8080
const NAME := \"api\"

struct Settings {
    name: string := NAME,
    port: int := PORT + 1,
    tags: Set[string] := {NAME},
    range: (int, int) := (0, PORT)
}

main {
    base := Settings(name: \"web\")
    dev := Settings(port: 9000, ..base)
    echo(dev.port)
}
";

#[test]
fn defaults_and_base_literals_navigate() {
    let src = DEFAULTS;
    // A field written beside `..base` goes to the field.
    assert_eq!(
        def(src, "port: 9000", 0, 0),
        Some(pos_of(src, "port: int", 0, 0))
    );
    // The name after `..` goes to its binding, also inside a call.
    assert_eq!(def(src, "..base", 0, 2), Some(pos_of(src, "base :=", 0, 0)));
    let cloned = src.replace("..base)", "..clone(base))");
    assert_eq!(
        def(&cloned, "clone(base)", 0, 6),
        Some(pos_of(&cloned, "base :=", 0, 0))
    );
    assert_eq!(
        def(&cloned, "Settings(port", 0, 0),
        Some(pos_of(&cloned, "Settings {", 0, 0))
    );
    // Constants named in a default go to the constant, also in a set
    // literal (v0.38) and a tuple (v0.32).
    assert_eq!(
        def(src, "PORT + 1", 0, 0),
        Some(pos_of(src, "PORT :=", 0, 0))
    );
    assert_eq!(def(src, "{NAME}", 0, 1), Some(pos_of(src, "NAME :=", 0, 0)));
    assert_eq!(def(src, "PORT)", 0, 0), Some(pos_of(src, "PORT :=", 0, 0)));
    assert_eq!(def(src, "NAME,", 0, 0), Some(pos_of(src, "NAME :=", 0, 0)));
    // A field read on a value built from defaults and a base.
    assert_eq!(
        def(src, "dev.port", 0, 4),
        Some(pos_of(src, "port: int", 0, 0))
    );
}

#[test]
fn names_complete_inside_a_base_and_a_default() {
    let src = DEFAULTS.replace("..base)", "..b)");
    let (line, column) = pos_of(&src, "..b)", 0, 3);
    let got: Vec<String> = completions_at("main.sfr", &src, line, column)
        .into_iter()
        .map(|c| c.label)
        .filter(|label| label.starts_with('b'))
        .collect();
    assert!(got.contains(&"base".to_string()), "{got:?}");
    let src = DEFAULTS.replace("port: int := PORT + 1", "port: int := PO");
    let (line, column) = pos_of(&src, ":= PO", 0, 5);
    let got: Vec<String> = completions_at("main.sfr", &src, line, column)
        .into_iter()
        .map(|c| c.label)
        .collect();
    assert!(got.contains(&"PORT".to_string()), "{got:?}");
    // After the `..` of a range (v0.28) comes a name too, not a member.
    let src = "main {\n    limit := 3\n    for i in 0..li {\n        echo(i)\n    }\n}\n";
    let (line, column) = pos_of(src, "..li", 0, 4);
    let got: Vec<String> = completions_at("main.sfr", src, line, column)
        .into_iter()
        .map(|c| c.label)
        .collect();
    assert!(got.contains(&"limit".to_string()), "{got:?}");
}

#[test]
fn defaults_show_in_document_symbols_as_fields() {
    let symbols = document_symbols("main.sfr", DEFAULTS).expect("symbols");
    let settings = symbols
        .iter()
        .find(|s| s.name == "Settings")
        .expect("Settings");
    let fields: Vec<&str> = settings.children.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(fields, ["name", "port", "tags", "range"]);
}

// ---------------------------------------------------------------- v0.42: or-patterns, ranges, and `@`

const OR_AT: &str = "\
enum Shape {
    Circle(r: int),
    Square(side: int),
    Empty,
    Dot
}

size(s: &Shape) -> int {
    return match s {
        Circle(r: n) | Square(side: n) { n }
        Empty | Dot { 0 }
    }
}

main {
    p := (3, 0)
    match p {
        (x, 0) | (0, x) {
            echo(x)
        }
        (a @ 1..=9, b @ 10.. | ..0) {
            echo(a + b)
        }
        whole @ (_, _) {
            echo(whole.0)
        }
    }
    o: Option[int] := Option.Some(value: 4)
    match o {
        all @ Some(value: v @ 1..=9) {
            echo(\"{v} {all}\")
        }
        else {
            echo(0)
        }
    }
}
";

#[test]
fn names_bound_by_or_patterns_go_to_the_first_alternative() {
    let src = OR_AT;
    let first = pos_of(src, "(x, 0)", 0, 1);
    // A use in the body, the name in the second alternative, and the name
    // in the first all go to the first alternative's binding.
    assert_eq!(def(src, "echo(x)", 0, 5), Some(first));
    assert_eq!(def(src, "(0, x)", 0, 4), Some(first));
    assert_eq!(def(src, "(x, 0)", 0, 1), Some(first));
    // Across variants: `n` is bound by both `Circle(r: n)` and `Square(side: n)`.
    let n = pos_of(src, "r: n)", 0, 3);
    assert_eq!(def(src, "n) {", 0, 0), Some(n));
    assert_eq!(def(src, "{ n }", 0, 2), Some(n));
}

#[test]
fn variants_and_fields_inside_or_patterns_go_to_their_declarations() {
    let src = OR_AT;
    assert_eq!(
        def(src, "Square(side: n)", 0, 0),
        Some(pos_of(src, "Square(side: int)", 0, 0))
    );
    assert_eq!(
        def(src, "side: n)", 0, 0),
        Some(pos_of(src, "side: int", 0, 0))
    );
    assert_eq!(
        def(src, "Empty | Dot", 0, 0),
        Some(pos_of(src, "Empty,", 0, 0))
    );
    assert_eq!(
        def(src, "Empty | Dot", 0, 8),
        Some(pos_of(src, "Dot\n", 0, 0))
    );
    // `Some` is the prelude's, which has no file to go to.
    assert_eq!(def(src, "Some(value: v", 0, 0), None);
}

#[test]
fn at_names_go_to_their_binding() {
    let src = OR_AT;
    assert_eq!(
        def(src, "a + b", 0, 0),
        Some(pos_of(src, "a @ 1..=9", 0, 0))
    );
    assert_eq!(def(src, "a + b", 0, 4), Some(pos_of(src, "b @ 10", 0, 0)));
    assert_eq!(
        def(src, "whole.0", 0, 0),
        Some(pos_of(src, "whole @", 0, 0))
    );
    assert_eq!(
        def(src, "{v} {all}", 0, 1),
        Some(pos_of(src, "v @ 1", 0, 0))
    );
    assert_eq!(
        def(src, "{v} {all}", 0, 5),
        Some(pos_of(src, "all @", 0, 0))
    );
    // The `@` name itself is its own definition.
    assert_eq!(def(src, "all @", 0, 0), Some(pos_of(src, "all @", 0, 0)));
}

#[test]
fn names_from_or_and_at_patterns_complete_once_with_their_types() {
    let src = OR_AT.replace(
        "            echo(x)\n",
        "            echo(x)\n            x\n",
    );
    let (line, column) = pos_of(&src, "            x\n", 0, 13);
    let got = completions_at("main.sfr", &src, line, column);
    let xs: Vec<&Completion> = got.iter().filter(|c| c.label == "x").collect();
    assert_eq!(xs.len(), 1, "{got:?}");
    assert_eq!(xs[0].detail, "int");
    let src = OR_AT.replace(
        "            echo(whole.0)\n",
        "            echo(whole.0)\n            wh\n",
    );
    let (line, column) = pos_of(&src, "            wh\n", 0, 14);
    let got = completions_at("main.sfr", &src, line, column);
    let whole: Vec<&Completion> = got.iter().filter(|c| c.label == "whole").collect();
    assert_eq!(whole.len(), 1, "{got:?}");
    assert_eq!(whole[0].detail, "(int, int)");
}

// ---------------------------------------------------------------- v0.45

const INFERRED: &str = "\
struct Item {
    name: string,
    price: int
}

main {
    items := [Item(name: \"tea\", price: 3), Item(name: \"cake\", price: 5)]
    cheap := filter(&items, fn(item) { item.price < 4 })
    total := fold(&items, 0, fn(sum, item) {
        sum + item.price
    })
    echo(\"{len(cheap)} {total}\")
}
";

#[test]
fn parameters_a_closure_leaves_untyped_navigate_like_typed_ones() {
    // A use goes to the parameter, and the parameter to itself.
    let first = pos_of(INFERRED, "item) { item", 0, 0);
    assert_eq!(def(INFERRED, "item.price < 4", 0, 0), Some(first));
    assert_eq!(def(INFERRED, "item) { item", 0, 0), Some(first));
    let sum = pos_of(INFERRED, "sum, item)", 0, 0);
    assert_eq!(def(INFERRED, "sum + item", 0, 0), Some(sum));
    assert_eq!(
        def(INFERRED, "item.price\n", 0, 0),
        Some(pos_of(INFERRED, "item) {\n", 0, 0))
    );
    // A field through an inferred parameter goes to the field.
    assert_eq!(
        def(INFERRED, "item.price < 4", 0, 5),
        Some(pos_of(INFERRED, "price: int", 0, 0))
    );
    // Completion offers the parameters with the types the checker inferred,
    // and the members of an inferred parameter after a dot.
    let src = INFERRED.replace(
        "        sum + item.price\n",
        "        sum + item.price\n        su\n",
    );
    let (line, column) = pos_of(&src, "        su\n", 0, 10);
    let got = completions_at("main.sfr", &src, line, column);
    let sums: Vec<&Completion> = got.iter().filter(|c| c.label == "sum").collect();
    assert_eq!(sums.len(), 1, "{got:?}");
    assert_eq!(sums[0].detail, "int");
    let src = INFERRED.replace(
        "        sum + item.price\n",
        "        sum + item.price\n        it\n",
    );
    let (line, column) = pos_of(&src, "        it\n", 0, 10);
    let got = completions_at("main.sfr", &src, line, column);
    let items: Vec<&Completion> = got.iter().filter(|c| c.label == "item").collect();
    assert_eq!(items.len(), 1, "{got:?}");
    assert_eq!(items[0].detail, "Item");
    let src = INFERRED.replace("item.price < 4", "item.pr");
    let (line, column) = pos_of(&src, "item.pr", 0, 7);
    let got = completions_at("main.sfr", &src, line, column);
    assert!(labels(&got).contains(&"price"), "{got:?}");
}

// ---------------------------------------------------------------- v0.46

const MONEY: &str = "\
trait Label {
    label(self: &Self) -> string
}

impl Label for money {
    label(self: &money) -> string {
        return \"[{self}]\"
    }
}

main {
    total := money(100.00d, \"USD\")
    parts := split(total, 3, Leftover.Spread)
    shares := allocate(total, [1, 2])
    echo(total.label())
    echo(\"{parts} {shares} {amount(total)} {currency(total)}\")
}
";

#[test]
fn money_built_ins_complete_and_hover_and_its_trait_methods_navigate() {
    // The new built-ins are offered by name.
    for name in [
        "money",
        "parse_money",
        "amount",
        "currency",
        "allocate",
        "convert",
        "split",
    ] {
        let typed = format!("    {}", &name[..2]);
        let src = MONEY.replace(
            "    echo(total.label())\n",
            &format!("    echo(total.label())\n{typed}\n"),
        );
        let got = complete_at_end_of(&src, &typed);
        let found = got.iter().find(|c| c.label == name);
        assert!(found.is_some(), "{name} missing from {:?}", labels(&got));
        assert_eq!(found.unwrap().kind, CompletionKind::Function, "{name}");
    }
    // Hover gives the type of each call.
    let at = |needle: &str, offset: u32| {
        let (line, column) = pos_of(MONEY, needle, 0, offset);
        type_at("main.sfr", MONEY, line, column).map(|(_, ty)| ty)
    };
    // v0.75: with the currency of the literal code.
    assert_eq!(at("money(100.00d", 0).as_deref(), Some("money[USD]"));
    assert_eq!(
        at("split(total, 3, Leftover.Spread)", 0).as_deref(),
        Some("[money[USD]]")
    );
    assert_eq!(at("allocate(total", 0).as_deref(), Some("[money[USD]]"));
    assert_eq!(at("amount(total)", 0).as_deref(), Some("decimal"));
    assert_eq!(at("currency(total)", 0).as_deref(), Some("string"));
    // A trait method of `money` (v0.29 rules) is found from a call, and
    // completes after a dot, as for `int`.
    assert_eq!(
        def(MONEY, "total.label()", 0, 6),
        Some(pos_of(MONEY, "label(self: &money)", 0, 0))
    );
    let src = MONEY.replace(
        "    echo(total.label())\n",
        "    echo(total.label())\n    total.la\n",
    );
    let got = complete_at_end_of(&src, "    total.la");
    assert!(labels(&got).contains(&"label"), "{:?}", labels(&got));
}

// ---------------------------------------------------------------- v0.50

const METHOD_VALUES: &str = "\
trait Label {
    label(self: &Self) -> string
}

impl Label for int {
    label(self: &int) -> string {
        return \"#{self}\"
    }
}

struct Point {
    x: int,
    y: int
}

impl Point {
    origin() -> Point {
        return Point(x: 0, y: 0)
    }

    norm(self: &Point) -> int {
        return self.x * self.x + self.y * self.y
    }
}

main {
    points := [Point.origin(), Point(x: 3, y: 4)]
    echo(map(&points, Point.norm))
    make := Point.origin
    nums := [1, 2]
    echo(map(&nums, int.label))
    echo(make())
}
";

#[test]
fn method_values_go_to_their_declaration_and_hover_shows_their_type() {
    let src = METHOD_VALUES;
    // From the method's name, and from the type's name before it.
    assert_eq!(
        def(src, "Point.norm", 0, 6),
        Some(pos_of(src, "norm(self", 0, 0))
    );
    assert_eq!(
        def(src, "Point.norm", 0, 0),
        Some(pos_of(src, "Point {", 0, 0))
    );
    assert_eq!(
        def(src, "Point.origin\n", 0, 7),
        Some(pos_of(src, "origin()", 0, 0))
    );
    // A trait method of a built-in type, through the type's name.
    assert_eq!(
        def(src, "int.label", 0, 4),
        Some(pos_of(src, "label(self: &int)", 0, 0))
    );
    let at = |needle: &str, offset: u32| {
        let (line, column) = pos_of(src, needle, 0, offset);
        type_at("main.sfr", src, line, column).map(|(_, ty)| ty)
    };
    // The method's own type, although `map` lends it each element.
    assert_eq!(at("Point.norm", 7).as_deref(), Some("fn(&Point) -> int"));
    assert_eq!(at("Point.origin\n", 7).as_deref(), Some("fn() -> Point"));
    assert_eq!(at("int.label", 5).as_deref(), Some("fn(&int) -> string"));
}

#[test]
fn completion_after_a_type_name_still_lists_its_functions_where_a_value_goes() {
    // `Point.` as an argument, where a method value is about to be written.
    let src = METHOD_VALUES.replace(
        "    echo(make())\n",
        "    echo(make())\n    echo(map(&points, Point.no))\n",
    );
    let got = complete_at_end_of(&src, "map(&points, Point.no");
    assert_eq!(labels(&got), vec!["norm"]);
    assert_eq!(got[0].kind, CompletionKind::Method);
    let src = METHOD_VALUES.replace("    echo(make())\n", "    echo(make())\n    f := Point.\n");
    let got = complete_at_end_of(&src, "f := Point.");
    let names = labels(&got);
    assert!(
        names.contains(&"norm") && names.contains(&"origin"),
        "{names:?}"
    );
    // Just after the dot, with the call closed as an editor closes it.
    let src = METHOD_VALUES.replace(
        "    echo(make())\n",
        "    echo(make())\n    echo(count(&points, Point.))\n",
    );
    let got = complete_at_end_of(&src, "count(&points, Point.");
    let names = labels(&got);
    assert!(
        names.contains(&"norm") && names.contains(&"origin"),
        "{names:?}"
    );
    // After a built-in type's name: its trait methods.
    let src = METHOD_VALUES.replace("    echo(make())\n", "    echo(make())\n    g := int.\n");
    let got = complete_at_end_of(&src, "g := int.");
    assert_eq!(labels(&got), vec!["label"]);
}
