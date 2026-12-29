//! v0.43: find references and rename in the library, which `sarfar lsp`
//! serves. References are exactly the places whose definition (v0.39) is
//! the declaration; a rename changes those places, and is refused when the
//! renamed program would mean something else.

use std::collections::{BTreeSet, HashMap};
use std::fs;

use sarfarc::lexer::{lex, StringPiece, Token, TokenKind};
use sarfarc::{
    definition_at, prepare_rename_at, references_at, rename_at, run_source, Location, TextEdit,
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

/// The positions of several (`needle`, `nth`, `offset`), sorted.
fn all_at(src: &str, places: &[(&str, usize, u32)]) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = places
        .iter()
        .map(|(needle, nth, offset)| pos_of(src, needle, *nth, *offset))
        .collect();
    out.sort_unstable();
    out
}

fn starts(locations: &[Location]) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = locations
        .iter()
        .map(|loc| (loc.span.start.line, loc.span.start.column))
        .collect();
    out.sort_unstable();
    out
}

/// Where the references of the name at (`needle`, `nth`, `offset`) start.
fn refs(src: &str, needle: &str, nth: usize, offset: u32, include: bool) -> Vec<(u32, u32)> {
    let (line, column) = pos_of(src, needle, nth, offset);
    let found = references_at("main.sfr", src, line, column, include, &[]);
    assert!(found.iter().all(|loc| loc.file == "main.sfr"), "{found:?}");
    starts(&found)
}

/// `src` with `edits` applied; columns are Unicode scalars.
fn apply(src: &str, edits: &[&TextEdit]) -> String {
    let offset = |line: u32, column: u32| -> usize {
        let mut start = 0;
        for _ in 1..line {
            start += src[start..].find('\n').unwrap() + 1;
        }
        start
            + src[start..]
                .chars()
                .take(column as usize - 1)
                .map(char::len_utf8)
                .sum::<usize>()
    };
    let mut sorted = edits.to_vec();
    sorted.sort_by_key(|e| std::cmp::Reverse((e.span.start.line, e.span.start.column)));
    let mut out = src.to_string();
    for edit in sorted {
        let from = offset(edit.span.start.line, edit.span.start.column);
        let to = offset(edit.span.end.line, edit.span.end.column);
        out.replace_range(from..to, &edit.new_text);
    }
    out
}

fn rename(src: &str, needle: &str, nth: usize, offset: u32, new: &str) -> Result<String, String> {
    let (line, column) = pos_of(src, needle, nth, offset);
    let edits = rename_at("main.sfr", src, line, column, new, &[])?;
    assert!(edits.iter().all(|e| e.file == "main.sfr"), "{edits:?}");
    Ok(apply(src, &edits.iter().collect::<Vec<_>>()))
}

/// The renamed program, which must print what the original prints.
fn renamed(src: &str, needle: &str, nth: usize, offset: u32, new: &str) -> String {
    let out = rename(src, needle, nth, offset, new).unwrap_or_else(|e| panic!("refused: {e}"));
    let before = run_source("main.sfr", src);
    let after = run_source("main.sfr", &out);
    assert!(before.ok, "{:?}", before.diagnostics);
    assert!(after.ok, "{out}\n{:?}", after.diagnostics);
    assert_eq!(before.stdout, after.stdout, "{out}");
    out
}

fn refused(src: &str, needle: &str, nth: usize, offset: u32, new: &str) -> String {
    match rename(src, needle, nth, offset, new) {
        Ok(out) => panic!("renaming to `{new}` should be refused, got:\n{out}"),
        Err(message) => message,
    }
}

const SHAPES: &str = "\
struct Point {
    x: int,
    y: int
}

struct Size {
    x: int,
    w: int
}

impl Point {
    norm(self: &Point) -> int {
        return self.x * self.x + self.y * self.y
    }
}

impl Size {
    norm(self: &Size) -> int {
        return self.x * self.w
    }
}

enum Shape {
    Circle(r: int),
    Square(side: int),
    Empty
}

area(s: &Shape) -> int {
    return match s {
        Circle(r) { 3 * r * r }
        Square(side: d) { d * d }
        Empty { 0 }
    }
}

main {
    x := 3
    p := Point(x: x, y: 4)
    q := Size(x: 1, w: 2)
    // x and norm in a comment stay
    echo(\"x is {x}, norm {p.norm()}\")
    echo(p.x + q.x + p.norm() + q.norm())
    o := Option.Some(value: Shape.Circle(r: x))
    match o {
        Some(value: Circle(r)) {
            echo(r)
        }
        else {
            e := Shape.Empty
            echo(area(&e))
        }
    }
    s := Shape.Square(side: 2)
    echo(area(&s))
}
";

const SHADOW: &str = "\
main {
    total := 1
    {
        total := 2
        echo(total)
    }
    add := fn(k: int) -> int { k + total }
    echo(add(total))
    for total in 0..2 {
        echo(total)
    }
    echo(\"{total}\")
}
";

const TRAITS: &str = "\
trait Area {
    area(self: &Self) -> int

    twice(self: &Self) -> int {
        return 2 * self.area()
    }
}

struct Sq {
    s: int
}

impl Area for Sq {
    area(self: &Sq) -> int {
        return self.s * self.s
    }
}

impl Area for int {
    area(self: &int) -> int {
        return self + 1
    }
}

add[T: Area](items: &[T]) -> int {
    mut n := 0
    for item in &items {
        n = n + item.area()
    }
    return n
}

main {
    q := Sq(s: 3)
    k := 4
    echo(q.area() + k.area() + q.twice())
    sqs := [Sq(s: 1), Sq(s: 2)]
    echo(add(&sqs))
}
";

// ---------------------------------------------------------------- references

#[test]
fn references_of_a_local_follow_shadowing() {
    let outer = all_at(
        SHADOW,
        &[
            ("total := 1", 0, 0),
            ("k + total", 0, 4),
            ("add(total)", 0, 4),
            ("{total}", 0, 1),
        ],
    );
    assert_eq!(refs(SHADOW, "k + total", 0, 4, true), outer);
    assert_eq!(refs(SHADOW, "total := 1", 0, 0, true), outer);
    let without = all_at(
        SHADOW,
        &[("k + total", 0, 4), ("add(total)", 0, 4), ("{total}", 0, 1)],
    );
    assert_eq!(refs(SHADOW, "{total}", 0, 1, false), without);
    // The block's own `total`, and the loop's.
    assert_eq!(
        refs(SHADOW, "echo(total)", 0, 5, true),
        all_at(SHADOW, &[("total := 2", 0, 0), ("echo(total)", 0, 5)])
    );
    assert_eq!(
        refs(SHADOW, "echo(total)", 1, 5, true),
        all_at(SHADOW, &[("total in", 0, 0), ("echo(total)", 1, 5)])
    );
}

#[test]
fn same_named_fields_on_different_structs_are_different_symbols() {
    assert_eq!(
        refs(SHAPES, "p.x", 0, 2, true),
        all_at(
            SHAPES,
            &[
                ("x: int", 0, 0),
                ("self.x", 0, 5),
                ("self.x", 1, 5),
                ("Point(x:", 0, 6),
                ("p.x", 0, 2),
            ]
        )
    );
    assert_eq!(
        refs(SHAPES, "q.x", 0, 2, true),
        all_at(
            SHAPES,
            &[
                ("x: int", 1, 0),
                ("self.x", 2, 5),
                ("Size(x:", 0, 5),
                ("q.x", 0, 2),
            ]
        )
    );
    let out = renamed(SHAPES, "p.x", 0, 2, "px");
    assert!(out.contains("struct Point {\n    px: int,"), "{out}");
    assert!(out.contains("self.px * self.px + self.y"), "{out}");
    assert!(out.contains("Point(px: x, y: 4)"), "{out}");
    assert!(out.contains("p.px + q.x"), "{out}");
    assert!(out.contains("struct Size {\n    x: int,"), "{out}");
    assert!(out.contains("return self.x * self.w"), "{out}");
    assert!(out.contains("Size(x: 1, w: 2)"), "{out}");
}

#[test]
fn same_named_methods_on_different_types_are_different_symbols() {
    assert_eq!(
        refs(SHAPES, "p.norm()", 1, 2, true),
        all_at(
            SHAPES,
            &[
                ("norm(self: &Point)", 0, 0),
                ("p.norm()", 0, 2),
                ("p.norm()", 1, 2),
            ]
        )
    );
    assert_eq!(
        refs(SHAPES, "q.norm()", 0, 2, false),
        all_at(SHAPES, &[("q.norm()", 0, 2)])
    );
    let out = renamed(SHAPES, "norm(self: &Point)", 0, 0, "length");
    assert!(out.contains("length(self: &Point)"), "{out}");
    assert!(out.contains("norm(self: &Size)"), "{out}");
    assert!(out.contains("norm {p.length()}"), "{out}");
    assert!(out.contains("p.length() + q.norm()"), "{out}");
    assert!(out.contains("// x and norm in a comment stay"), "{out}");
}

#[test]
fn comments_and_string_text_are_untouched_and_interpolations_are_renamed() {
    assert_eq!(
        refs(SHAPES, "x := 3", 0, 0, true),
        all_at(
            SHAPES,
            &[
                ("x := 3", 0, 0),
                ("x: x", 0, 3),
                ("{x}", 0, 1),
                ("r: x)", 0, 3),
            ]
        )
    );
    let out = renamed(SHAPES, "{x}", 0, 1, "n");
    assert!(out.contains("    n := 3\n"), "{out}");
    assert!(out.contains("Point(x: n, y: 4)"), "{out}");
    assert!(out.contains("echo(\"x is {n}, norm {p.norm()}\")"), "{out}");
    assert!(out.contains("Shape.Circle(r: n)"), "{out}");
    assert!(out.contains("// x and norm in a comment stay"), "{out}");
    assert!(out.contains("p.x + q.x"), "{out}");
}

#[test]
fn non_ascii_text_before_a_name_keeps_columns_right() {
    let src = "main {\n    v := 2\n    // é😀 v in a comment\n    echo(\"😀é {v} v\")\n    t := (\"😀\", v)\n    echo(t.1 + v)\n}\n";
    assert_eq!(pos_of(src, "{v}", 0, 1), (4, 15));
    assert_eq!(
        refs(src, "v := 2", 0, 0, true),
        all_at(
            src,
            &[
                ("v := 2", 0, 0),
                ("{v}", 0, 1),
                ("\"😀\", v)", 0, 5),
                ("t.1 + v", 0, 6),
            ]
        )
    );
    let out = renamed(src, "t.1 + v", 0, 6, "value");
    assert_eq!(
        out,
        "main {\n    value := 2\n    // é😀 v in a comment\n    echo(\"😀é {value} v\")\n    t := (\"😀\", value)\n    echo(t.1 + value)\n}\n"
    );
}

#[test]
fn references_of_a_trait_method_are_its_uses_through_the_trait() {
    // Through a bound and in a default method: the trait's method.
    assert_eq!(
        refs(TRAITS, "item.area()", 0, 5, true),
        all_at(
            TRAITS,
            &[
                ("area(self: &Self)", 0, 0),
                ("self.area()", 0, 5),
                ("item.area()", 0, 5),
            ]
        )
    );
    // On a value of a known type: that type's method.
    assert_eq!(
        refs(TRAITS, "q.area()", 0, 2, true),
        all_at(TRAITS, &[("area(self: &Sq)", 0, 0), ("q.area()", 0, 2)])
    );
}

// ---------------------------------------------------------------- rename

#[test]
fn renaming_a_field_or_a_local_keeps_literals_and_patterns_correct() {
    // The field: `Circle(r)` binds a local `r`, which keeps its name.
    let out = renamed(SHAPES, "Circle(r: int)", 0, 7, "radius");
    assert!(out.contains("Circle(radius: int),"), "{out}");
    assert!(out.contains("Circle(radius: r) { 3 * r * r }"), "{out}");
    assert!(out.contains("Shape.Circle(radius: x)"), "{out}");
    assert!(out.contains("Some(value: Circle(radius: r)) {"), "{out}");
    assert!(out.contains("echo(r)"), "{out}");
    // The local `r` of `area`: the field keeps its name.
    let out = renamed(SHAPES, "3 * r", 0, 4, "rad");
    assert!(out.contains("Circle(r: rad) { 3 * rad * rad }"), "{out}");
    assert!(out.contains("Some(value: Circle(r)) {"), "{out}");
    assert!(out.contains("echo(r)"), "{out}");
    // The local `r` of `main`, bound in a nested pattern.
    let out = renamed(SHAPES, "echo(r)", 0, 5, "got");
    assert!(out.contains("Some(value: Circle(r: got)) {"), "{out}");
    assert!(out.contains("echo(got)"), "{out}");
    assert!(out.contains("Circle(r) { 3 * r * r }"), "{out}");
    // A local may take the name of the field it binds.
    let out = renamed(SHAPES, "d * d", 0, 0, "side");
    assert!(out.contains("Square(side: side) { side * side }"), "{out}");
    // A local in a struct literal: `Point(x: x)`.
    let out = renamed(SHAPES, "Point(x: x", 0, 9, "first");
    assert!(out.contains("Point(x: first, y: 4)"), "{out}");
    // Types and variants.
    let out = renamed(SHAPES, "struct Point", 0, 7, "Vec2");
    assert!(out.contains("struct Vec2 {"), "{out}");
    assert!(out.contains("impl Vec2 {"), "{out}");
    assert!(out.contains("norm(self: &Vec2)"), "{out}");
    assert!(out.contains("p := Vec2(x: x, y: 4)"), "{out}");
    let out = renamed(SHAPES, "Empty {", 0, 0, "Blank");
    assert!(out.contains("    Blank\n}"), "{out}");
    assert!(out.contains("Blank { 0 }"), "{out}");
    assert!(out.contains("e := Shape.Blank"), "{out}");
    let out = renamed(SHAPES, "area(&s)", 0, 0, "surface");
    assert!(out.contains("surface(s: &Shape) -> int"), "{out}");
    assert!(out.contains("echo(surface(&e))"), "{out}");
    assert!(out.contains("echo(surface(&s))"), "{out}");
}

#[test]
fn renaming_a_trait_method_renames_it_in_every_impl() {
    for (needle, offset) in [("item.area()", 5), ("area(self: &Sq)", 0), ("k.area()", 2)] {
        let out = renamed(TRAITS, needle, 0, offset, "size");
        for want in [
            "size(self: &Self) -> int\n",
            "return 2 * self.size()",
            "size(self: &Sq) -> int",
            "size(self: &int) -> int",
            "n = n + item.size()",
            "echo(q.size() + k.size() + q.twice())",
        ] {
            assert!(out.contains(want), "{want} in:\n{out}");
        }
        assert!(!out.contains("area("), "{out}");
        assert!(out.contains("trait Area {"), "{out}");
    }
    // The trait itself.
    let out = renamed(TRAITS, "T: Area", 0, 3, "Measured");
    assert!(out.contains("trait Measured {"), "{out}");
    assert!(out.contains("impl Measured for Sq {"), "{out}");
    assert!(out.contains("impl Measured for int {"), "{out}");
    assert!(out.contains("add[T: Measured]"), "{out}");
}

#[test]
fn rename_refuses_names_that_are_not_names_or_are_keywords() {
    for bad in ["", "2x", "a-b", "x y", "é", "naïve", "x.y"] {
        let message = refused(SHADOW, "total := 1", 0, 0, bad);
        assert!(message.contains("not a valid name"), "{bad}: {message}");
    }
    for keyword in ["while", "int", "main", "match", "true", "fn", "const"] {
        let message = refused(SHADOW, "total := 1", 0, 0, keyword);
        assert!(message.contains("keyword"), "{keyword}: {message}");
    }
    for reserved in ["self", "Self"] {
        let message = refused(SHADOW, "total := 1", 0, 0, reserved);
        assert!(message.contains("reserved"), "{reserved}: {message}");
    }
    // `self` itself is not renamed either.
    let message = refused(SHAPES, "self.y", 0, 0, "me");
    assert!(message.contains("`self`"), "{message}");
    // Renaming to the same name changes nothing.
    assert_eq!(rename(SHADOW, "total := 1", 0, 0, "total").unwrap(), SHADOW);
}

#[test]
fn rename_refuses_a_name_already_taken_in_the_same_scope_or_namespace() {
    let message = refused(SHAPES, "p.x", 0, 2, "y");
    assert!(
        message.contains("field `y` is already declared"),
        "{message}"
    );
    let message = refused(SHAPES, "Circle(r: int)", 0, 0, "Square");
    assert!(message.contains("already"), "{message}");
    let message = refused(SHAPES, "x := 3", 0, 0, "q");
    assert!(
        message.contains("already defined in this scope"),
        "{message}"
    );
    let message = refused(SHAPES, "area(&s)", 0, 0, "Point");
    assert!(message.contains("already defined"), "{message}");
    let message = refused(SHAPES, "struct Size", 0, 7, "Shape");
    assert!(message.contains("already defined"), "{message}");
    let methods = "struct C {\n    n: int\n}\n\nimpl C {\n    get(self: &C) -> int {\n        return self.n\n    }\n\n    put(self: &C) -> int {\n        return self.n + 1\n    }\n}\n\nmain {\n    c := C(n: 1)\n    echo(c.get() + c.put())\n}\n";
    let message = refused(methods, "c.get()", 0, 2, "put");
    assert!(
        message.contains("already has a function named `put`"),
        "{message}"
    );
    // Every message names both names.
    assert!(
        message.contains("`get`") && message.contains("`put`"),
        "{message}"
    );
    // Variants and methods of one type share a namespace; so do traits and types.
    let moods = "enum Mood {\n    Happy,\n    Sad\n}\n\nimpl Mood {\n    flip(self: &Mood) -> int {\n        return 1\n    }\n}\n\nmain {\n    m := Mood.Happy\n    echo(m.flip())\n}\n";
    let message = refused(moods, "m.flip()", 0, 2, "Sad");
    assert!(
        message.contains("already has a variant named `Sad`"),
        "{message}"
    );
    let message = refused(moods, "Sad\n", 0, 0, "flip");
    assert!(
        message.contains("already has a variant named `flip`"),
        "{message}"
    );
    let message = refused(TRAITS, "T: Area", 0, 3, "Sq");
    assert!(
        message.contains("`Sq` is already defined as a type"),
        "{message}"
    );
}

#[test]
fn a_program_with_a_type_error_can_still_be_renamed() {
    let src = "main {\n    x: int := \"text\"\n    echo(x)\n}\n";
    let out = rename(src, "echo(x)", 0, 5, "y").unwrap();
    assert_eq!(out, "main {\n    y: int := \"text\"\n    echo(y)\n}\n");
}

#[test]
fn rename_refuses_to_change_what_another_name_means() {
    let src = "double(n: int) -> int {\n    return n * 2\n}\n\nmain {\n    a := 1\n    {\n        b := 2\n        echo(a + b)\n    }\n    k := 3\n    xs := [1, 2]\n    echo(double(k) + len(xs))\n}\n";
    // `a` would be hidden by the inner `b` where it is used.
    let message = refused(src, "a := 1", 0, 0, "b");
    assert!(message.contains("line 9"), "{message}");
    // The inner `b` would hide the outer `a` it uses.
    let message = refused(src, "b := 2", 0, 0, "a");
    assert!(message.contains("line 9"), "{message}");
    // A function renamed after a local in scope where it is called.
    let message = refused(src, "double(k)", 0, 0, "k");
    assert!(message.contains("line 13"), "{message}");
    // A function renamed after a built-in: since v0.74 no function may
    // have that name at all (SFR-E0007), whether the program calls the
    // built-in or not.
    let message = refused(src, "double(k)", 0, 0, "len");
    assert!(
        message.contains("`len` is a built-in function"),
        "{message}"
    );
    // The same names where nothing would change are fine.
    let out = renamed(src, "b := 2", 0, 0, "k");
    assert!(out.contains("k := 2\n        echo(a + k)"), "{out}");
    let out = renamed(src, "double(k)", 0, 0, "twice");
    assert!(
        out.contains("twice(n: int)") && out.contains("twice(k)"),
        "{out}"
    );
}

#[test]
fn built_ins_and_the_prelude_cannot_be_renamed() {
    let src = "main {\n    xs := [1, 2]\n    ys := map(&xs, fn(v: int) -> int { v + 1 })\n    o := Option.Some(value: len(ys))\n    match o {\n        Some(value: n) {\n            echo(n)\n        }\n        else {\n            echo(0)\n        }\n    }\n}\n";
    let message = refused(src, "len(ys)", 0, 0, "size");
    assert!(message.contains("built-in"), "{message}");
    for (needle, offset) in [("Option.Some", 0), ("Option.Some", 7), ("map(&xs", 0)] {
        let message = refused(src, needle, 0, offset, "other");
        assert!(message.contains("prelude"), "{needle}: {message}");
        let (line, column) = pos_of(src, needle, 0, offset);
        assert!(prepare_rename_at("main.sfr", src, line, column).is_err());
    }
    // References of a prelude item are still its uses here.
    assert_eq!(
        refs(src, "Some(value: n)", 0, 0, true),
        all_at(src, &[("Option.Some", 0, 7), ("Some(value: n)", 0, 0)])
    );
}

#[test]
fn prepare_rename_gives_the_name_or_says_why_not() {
    let (line, column) = pos_of(SHAPES, "{x}", 0, 1);
    let (span, placeholder) = prepare_rename_at("main.sfr", SHAPES, line, column).unwrap();
    assert_eq!(placeholder, "x");
    assert_eq!((span.start.line, span.start.column), (line, column));
    assert_eq!((span.end.line, span.end.column), (line, column + 1));
    // Inside the name, not only at its start.
    let (line, column) = pos_of(SHAPES, "p.norm()", 1, 4);
    let (span, placeholder) = prepare_rename_at("main.sfr", SHAPES, line, column).unwrap();
    assert_eq!(placeholder, "norm");
    assert_eq!(span.start.column, column - 2);
    for (needle, offset) in [
        ("echo(p.x", 0),        // a keyword
        ("x and norm", 0),      // a comment
        ("x is", 0),            // the text of a string
        ("self.x * self.w", 0), // `self`
        ("    x := 3", 0),      // not on a name
    ] {
        let (line, column) = pos_of(SHAPES, needle, 0, offset);
        let got = prepare_rename_at("main.sfr", SHAPES, line, column);
        assert!(got.is_err(), "{needle}: {got:?}");
    }
    let broken = "main {\n    x := (1\n    echo(x)\n}\n";
    let message = prepare_rename_at("main.sfr", broken, 3, 10).unwrap_err();
    assert!(message.contains("parse"), "{message}");
}

// ---------------------------------------------------------------- with v0.37 to v0.42

/// Or-, range, `@`, and tuple patterns (v0.37, v0.42), a set (v0.38), and
/// defaults and a `..base` literal (v0.41).
const PATTERNS: &str = "\
enum Shape {
    Circle(r: int),
    Ring(r: int, inner: int),
    Square(side: int),
    Empty
}

const UNIT := 1

struct Window {
    title: string,
    size: (int, int) := (800, 600),
    count: int := UNIT
}

size(s: &Shape) -> int {
    return match s {
        Circle(r: n) | Square(side: n) { n }
        Ring(r, inner) { r - inner }
        Empty { 0 }
    }
}

radius(s: &Shape) -> int {
    return match s {
        Circle(r: got) | Ring(r: got) { got }
        else { 0 }
    }
}

main {
    w := Window(title: \"a\")
    big := Window(title: \"b\", count: 3 + UNIT, ..clone(w))
    match (big.count, big.size) {
        (c @ 1..=9, (wide, _)) | (c @ 10.., (_, wide)) {
            echo(\"{c} {wide}\")
        }
        (c, _) { echo(c) }
    }
    tags := {\"red\", \"blue\"}
    if tags.has(\"red\") {
        echo(tags.len())
    }
    for t in &tags {
        echo(t)
    }
    pair := (tags, w.count)
    match pair {
        (seen, 1 | 2) | (seen, 10..) { echo(seen.len()) }
        whole @ (_, _) { echo(whole.1) }
    }
    shapes := [Shape.Circle(r: 2), Shape.Ring(r: 5, inner: 1), Shape.Square(side: 3), Shape.Empty]
    for s in shapes {
        echo(\"{size(&s)} {radius(&s)}\")
    }
}
";

#[test]
fn renaming_a_name_bound_in_every_alternative_renames_all_of_them() {
    // `n`, from a use and from the second alternative: both bindings.
    let all_n = all_at(
        PATTERNS,
        &[("n) | Square", 0, 0), ("side: n)", 0, 6), ("{ n }", 0, 2)],
    );
    assert_eq!(refs(PATTERNS, "{ n }", 0, 2, true), all_n);
    assert_eq!(refs(PATTERNS, "side: n)", 0, 6, true), all_n);
    let out = renamed(PATTERNS, "side: n)", 0, 6, "length");
    assert!(
        out.contains("Circle(r: length) | Square(side: length) { length }"),
        "{out}"
    );
    // `c @` in each alternative of a tuple or-pattern, and `wide` inside.
    let out = renamed(PATTERNS, "{c} {wide}", 0, 1, "hits");
    assert!(
        out.contains("(hits @ 1..=9, (wide, _)) | (hits @ 10.., (_, wide)) {"),
        "{out}"
    );
    assert!(out.contains("echo(\"{hits} {wide}\")"), "{out}");
    // The next arm's `c` is another local.
    assert!(out.contains("(c, _) { echo(c) }"), "{out}");
    let out = renamed(PATTERNS, "(_, wide)", 0, 4, "w2");
    assert!(
        out.contains("(c @ 1..=9, (w2, _)) | (c @ 10.., (_, w2)) {"),
        "{out}"
    );
    assert!(out.contains("echo(\"{c} {w2}\")"), "{out}");
    // A set-typed element bound in both alternatives, and an `@` name.
    let out = renamed(PATTERNS, "seen.len()", 0, 0, "kept");
    assert!(
        out.contains("(kept, 1 | 2) | (kept, 10..) { echo(kept.len()) }"),
        "{out}"
    );
    let out = renamed(PATTERNS, "whole.1", 0, 0, "both");
    assert!(out.contains("both @ (_, _) { echo(both.1) }"), "{out}");
    // Renaming a field renames it in its own alternative only.
    let out = renamed(PATTERNS, "Ring(r: int", 0, 5, "outer");
    assert!(
        out.contains("Circle(r: n) | Square(side: n) { n }"),
        "{out}"
    );
    assert!(out.contains("Ring(outer: r, inner) { r - inner }"), "{out}");
    assert!(
        out.contains("Circle(r: got) | Ring(outer: got) { got }"),
        "{out}"
    );
    assert!(out.contains("Shape.Ring(outer: 5, inner: 1)"), "{out}");
    // A name both alternatives bind cannot take the name of another
    // binding of the arm.
    let message = refused(PATTERNS, "{c} {wide}", 0, 1, "wide");
    assert!(message.contains("cannot rename `c` to `wide`"), "{message}");
}

#[test]
fn names_bound_by_tuple_patterns_in_for_and_assignments() {
    let src = "\
main {
    people := [(\"ana\", 31), (\"bo\", 17)]
    for i, (name, age) in &people {
        echo(\"{i} {name} {age}\")
    }
    t := (1, (2, 3))
    (a, (b, _)) := t
    for (name, age) in people {
        if age > 18 {
            echo(name + \"{a + b}\")
        }
    }
}
";
    // Each loop binds its own `name`.
    let first = all_at(src, &[("name, age) in &", 0, 0), ("{name}", 0, 1)]);
    assert_eq!(refs(src, "{name}", 0, 1, true), first);
    let second = all_at(src, &[("name, age) in people", 0, 0), ("name +", 0, 0)]);
    assert_eq!(refs(src, "name +", 0, 0, true), second);
    let out = renamed(src, "{age}", 0, 1, "years");
    assert!(out.contains("for i, (name, years) in &people {"), "{out}");
    assert!(out.contains("echo(\"{i} {name} {years}\")"), "{out}");
    assert!(out.contains("for (name, age) in people {"), "{out}");
    assert!(out.contains("if age > 18 {"), "{out}");
    let out = renamed(src, "a + b", 0, 4, "second");
    assert!(out.contains("(a, (second, _)) := t"), "{out}");
    assert!(out.contains("\"{a + second}\""), "{out}");
    // `a` and `b` are bound by one pattern.
    let message = refused(src, "(a, (b", 0, 1, "b");
    assert!(message.contains("cannot rename `a` to `b`"), "{message}");
}

#[test]
fn a_field_alone_in_a_later_alternative_binds_the_first_alternatives_local() {
    let src = "\
enum Shape {
    Circle(r: int),
    Ring(r: int, inner: int),
    Empty
}

radius(s: &Shape) -> int {
    return match s {
        Circle(r) | Ring(r) { r }
        Empty { 0 }
    }
}

main {
    ring := Shape.Ring(r: 5, inner: 1)
    circle := Shape.Circle(r: 2)
    echo(radius(&ring) + radius(&circle))
}
";
    // `Ring(r)` names the field `r` of `Ring`, and binds the local that
    // `Circle(r)` declares: it is a reference of both.
    let local = all_at(
        src,
        &[("Circle(r)", 0, 7), ("Ring(r)", 0, 5), ("{ r }", 0, 2)],
    );
    assert_eq!(refs(src, "{ r }", 0, 2, true), local);
    let ring_field = all_at(
        src,
        &[
            ("Ring(r: int", 0, 5),
            ("Ring(r)", 0, 5),
            ("Ring(r: 5", 0, 5),
        ],
    );
    assert_eq!(refs(src, "Ring(r: int", 0, 5, true), ring_field);
    assert_eq!(refs(src, "Ring(r)", 0, 5, true), ring_field);
    // The local: every alternative keeps its field and binds the new name.
    let out = renamed(src, "{ r }", 0, 2, "size");
    assert!(
        out.contains("Circle(r: size) | Ring(r: size) { size }"),
        "{out}"
    );
    // A field: only its own alternative changes, and still binds `r`.
    let out = renamed(src, "Ring(r: int", 0, 5, "outer");
    assert!(out.contains("Circle(r) | Ring(outer: r) { r }"), "{out}");
    assert!(out.contains("Shape.Ring(outer: 5, inner: 1)"), "{out}");
    let out = renamed(src, "Circle(r: int", 0, 7, "radius");
    assert!(out.contains("Circle(radius: r) | Ring(r) { r }"), "{out}");
}

#[test]
fn renaming_a_field_renames_it_in_defaults_base_literals_and_accesses() {
    // `count` has a default, which a literal may leave out.
    let count = all_at(
        PATTERNS,
        &[
            ("count: int", 0, 0),
            ("count: 3", 0, 0),
            ("big.count", 0, 4),
            ("w.count", 0, 2),
        ],
    );
    assert_eq!(refs(PATTERNS, "w.count", 0, 2, true), count);
    let out = renamed(PATTERNS, "count: int", 0, 0, "hits");
    assert!(out.contains("    hits: int := UNIT\n"), "{out}");
    assert!(
        out.contains("Window(title: \"b\", hits: 3 + UNIT, ..clone(w))"),
        "{out}"
    );
    assert!(out.contains("match (big.hits, big.size) {"), "{out}");
    assert!(out.contains("pair := (tags, w.hits)"), "{out}");
    // `size` is a field with a default, and a function: two symbols.
    let out = renamed(PATTERNS, "size: (int", 0, 0, "dims");
    assert!(
        out.contains("    dims: (int, int) := (800, 600),\n"),
        "{out}"
    );
    assert!(out.contains("match (big.count, big.dims) {"), "{out}");
    assert!(out.contains("size(s: &Shape) -> int {"), "{out}");
    assert!(out.contains("echo(\"{size(&s)} {radius(&s)}\")"), "{out}");
    let out = renamed(PATTERNS, "size(&s)", 0, 0, "area");
    assert!(out.contains("area(s: &Shape) -> int {"), "{out}");
    assert!(
        out.contains("    size: (int, int) := (800, 600),\n"),
        "{out}"
    );
    assert!(out.contains("big.size"), "{out}");
    // A field named in a `..base` literal.
    let out = renamed(PATTERNS, "title: \"b\"", 0, 0, "name");
    assert!(out.contains("    name: string,\n"), "{out}");
    assert!(out.contains("w := Window(name: \"a\")"), "{out}");
    assert!(out.contains("Window(name: \"b\", count: 3 + UNIT"), "{out}");
    // Two fields of one name.
    let message = refused(PATTERNS, "count: int", 0, 0, "title");
    assert!(message.contains("already"), "{message}");
}

#[test]
fn renaming_a_constant_used_in_a_struct_default() {
    let unit = all_at(
        PATTERNS,
        &[
            ("UNIT := 1", 0, 0),
            ("UNIT\n}", 0, 0),
            ("UNIT, ..clone", 0, 0),
        ],
    );
    assert_eq!(refs(PATTERNS, "UNIT\n}", 0, 0, true), unit);
    let out = renamed(PATTERNS, "UNIT\n}", 0, 0, "ONE");
    assert!(out.contains("const ONE := 1"), "{out}");
    assert!(out.contains("    count: int := ONE\n"), "{out}");
    assert!(out.contains("count: 3 + ONE, ..clone(w)"), "{out}");
    assert!(!out.contains("UNIT"), "{out}");
    // In `main`, `3 + w` would read the local `w`.
    let message = refused(PATTERNS, "UNIT := 1", 0, 0, "w");
    assert!(
        message.contains("would mean another `w` that is in scope there"),
        "{message}"
    );
}

#[test]
fn renaming_a_set_typed_local() {
    let tags = all_at(
        PATTERNS,
        &[
            ("tags := {", 0, 0),
            ("tags.has", 0, 0),
            ("tags.len()", 0, 0),
            ("&tags", 0, 1),
            ("(tags, w", 0, 1),
        ],
    );
    assert_eq!(refs(PATTERNS, "tags.len()", 0, 0, true), tags);
    let out = renamed(PATTERNS, "tags.has", 0, 0, "labels");
    assert!(out.contains("labels := {\"red\", \"blue\"}"), "{out}");
    assert!(out.contains("if labels.has(\"red\") {"), "{out}");
    assert!(out.contains("echo(labels.len())"), "{out}");
    assert!(out.contains("for t in &labels {"), "{out}");
    assert!(out.contains("pair := (labels, w.count)"), "{out}");
    // `has` and `len` are a set's built-in methods.
    let message = refused(PATTERNS, "tags.has", 0, 5, "contains");
    assert!(message.contains("built-in"), "{message}");
    // `main` already has a `w`.
    let message = refused(PATTERNS, "tags := {", 0, 0, "w");
    assert!(
        message.contains("`w` is already defined in this scope"),
        "{message}"
    );
}

// ---------------------------------------------------------------- v0.45

const CLOSURES: &str = "\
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
    tags := {\"a\", \"bb\"}
    all := tags.values()
    sizes := map(&all, fn(t) { len(t) + tags.len() })
    echo(\"{len(cheap)} {total} {sizes}\")
}
";

#[test]
fn renaming_a_parameter_a_closure_leaves_untyped() {
    // The two closures' `item`s are different parameters.
    let first = all_at(
        CLOSURES,
        &[("item) { item", 0, 0), ("item.price < 4", 0, 0)],
    );
    assert_eq!(refs(CLOSURES, "item.price < 4", 0, 0, true), first);
    let second = all_at(CLOSURES, &[("item) {\n", 0, 0), ("item.price\n", 0, 0)]);
    assert_eq!(refs(CLOSURES, "item.price\n", 0, 0, true), second);
    let out = renamed(CLOSURES, "item.price < 4", 0, 0, "it");
    assert!(
        out.contains("filter(&items, fn(it) { it.price < 4 })"),
        "{out}"
    );
    assert!(
        out.contains("fn(sum, item) {\n        sum + item.price"),
        "{out}"
    );
    // No type is written in: the parameter stays inferred.
    let out = renamed(CLOSURES, "sum + item", 0, 0, "acc");
    assert!(
        out.contains("fold(&items, 0, fn(acc, item) {\n        acc + item.price"),
        "{out}"
    );
    // A field read through an inferred parameter is renamed with the field.
    let out = renamed(CLOSURES, "price: int", 0, 0, "cost");
    assert!(out.contains("fn(item) { item.cost < 4 }"), "{out}");
    assert!(out.contains("sum + item.cost"), "{out}");
    // Two parameters of one closure cannot share a name.
    let message = refused(CLOSURES, "sum + item", 0, 0, "item");
    assert!(
        message.contains("cannot rename `sum` to `item`"),
        "{message}"
    );
    // A use of the outer `tags` would be captured.
    let message = refused(CLOSURES, "len(t)", 0, 4, "tags");
    assert!(message.contains("would mean the renamed `t`"), "{message}");
    assert!(message.contains("cannot rename `t` to `tags`"), "{message}");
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
    echo(total.label())
    for part in &parts {
        echo(part.label())
    }
}
";

#[test]
fn a_trait_method_of_money_is_found_and_renamed_at_its_calls() {
    // On a value of type `money`: the method of `impl Label for money`.
    let all = all_at(
        MONEY,
        &[
            ("label(self: &money)", 0, 0),
            ("label())", 0, 0),
            ("label())", 1, 0),
        ],
    );
    assert_eq!(refs(MONEY, "total.label()", 0, 6, true), all);
    // Renaming it renames the trait's method too, so the impl still matches.
    let out = renamed(MONEY, "part.label()", 0, 5, "tag");
    assert!(out.contains("echo(total.tag())"), "{out}");
    assert!(out.contains("echo(part.tag())"), "{out}");
    assert!(out.contains("tag(self: &money) -> string"), "{out}");
    assert!(out.contains("tag(self: &Self) -> string"), "{out}");
    // `total` itself is a local like any other.
    let out = renamed(MONEY, "total := money", 0, 0, "sum");
    assert!(
        out.contains("parts := split(sum, 3, Leftover.Spread)"),
        "{out}"
    );
}

// ---------------------------------------------------------------- consistency

fn names(tokens: &[Token], out: &mut Vec<(u32, u32)>) {
    for token in tokens {
        match &token.kind {
            TokenKind::Ident(_) => out.push((token.span.start.line, token.span.start.column)),
            TokenKind::String(pieces) | TokenKind::Lines(pieces) => {
                for piece in pieces {
                    if let StringPiece::Expr(inner) = piece {
                        names(inner, out);
                    }
                }
            }
            _ => {}
        }
    }
}

#[test]
fn references_are_exactly_the_places_whose_definition_is_the_declaration() {
    for src in [SHAPES, SHADOW, TRAITS, CONSTANTS, PATTERNS, CLOSURES, MONEY] {
        let mut tokens = Vec::new();
        names(&lex("main.sfr", src).tokens, &mut tokens);
        let mut by_decl: HashMap<(u32, u32), BTreeSet<(u32, u32)>> = HashMap::new();
        for &(line, column) in &tokens {
            if let Some(loc) = definition_at("main.sfr", src, line, column) {
                by_decl
                    .entry((loc.span.start.line, loc.span.start.column))
                    .or_default()
                    .insert((line, column));
            }
        }
        assert!(by_decl.len() >= 5, "{by_decl:?}");
        for (decl, uses) in by_decl {
            let &(line, column) = uses.iter().next().unwrap();
            let found = references_at("main.sfr", src, line, column, true, &[]);
            let found: BTreeSet<(u32, u32)> = starts(&found).into_iter().collect();
            let mut want = uses.clone();
            want.insert(decl);
            assert_eq!(found, want, "the declaration at {decl:?}");
        }
    }
}

#[test]
fn definition_at_a_declaration_is_that_declaration() {
    let src = "label(n: int) -> string {\n    return \"{n}\"\n}\n\nstruct P {\n    v: int\n}\n\nimpl P {\n    label(self: &P) -> string {\n        return \"p\"\n    }\n}\n\nenum E {\n    A,\n    B(w: int)\n}\n\nmain {\n    p := P(v: 1)\n    echo(p.label() + label(p.v))\n}\n";
    for (needle, offset) in [
        ("label(self", 0),
        ("v: int", 0),
        ("A,", 0),
        ("B(w", 0),
        ("w: int", 0),
    ] {
        let (line, column) = pos_of(src, needle, 0, offset);
        let loc = definition_at("main.sfr", src, line, column).expect(needle);
        assert_eq!((loc.span.start.line, loc.span.start.column), (line, column));
    }
}

// ---------------------------------------------------------------- files

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-refs-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// (file name, line, column) of each location, sorted.
fn places(locations: &[Location]) -> Vec<(String, u32, u32)> {
    let mut out: Vec<(String, u32, u32)> = locations
        .iter()
        .map(|loc| {
            let name = std::path::Path::new(&loc.file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            (name, loc.span.start.line, loc.span.start.column)
        })
        .collect();
    out.sort();
    out
}

#[test]
fn references_reach_imported_files_and_open_files_that_import_this_one() {
    let dir = temp_dir("import");
    let geo_src =
        "struct Disk {\n    r: int\n}\n\narea_of(d: &Disk) -> int {\n    return 3 * d.r * d.r\n}\n";
    let main_src =
        "import \"geo.sfr\"\n\nmain {\n    d := Disk(r: 2)\n    echo(area_of(&d) + d.r)\n}\n";
    let geo = dir.join("geo.sfr");
    let main = dir.join("main.sfr");
    fs::write(&geo, geo_src).unwrap();
    fs::write(&main, main_src).unwrap();
    let (geo, main) = (geo.to_str().unwrap(), main.to_str().unwrap());
    let want = |list: &[(&str, u32, u32)]| -> Vec<(String, u32, u32)> {
        list.iter()
            .map(|(f, l, c)| (f.to_string(), *l, *c))
            .collect()
    };
    // From the importing file: into the imported one.
    let (line, column) = pos_of(main_src, "Disk(r", 0, 0);
    let found = references_at(main, main_src, line, column, true, &[]);
    assert_eq!(
        places(&found),
        want(&[("geo.sfr", 1, 8), ("geo.sfr", 5, 13), ("main.sfr", 4, 10)])
    );
    assert!(found.iter().any(|loc| loc.file == main), "{found:?}");
    // From the imported file: only itself, unless an importer is open.
    let (line, column) = pos_of(geo_src, "struct Disk", 0, 7);
    let found = references_at(geo, geo_src, line, column, true, &[]);
    assert_eq!(
        places(&found),
        want(&[("geo.sfr", 1, 8), ("geo.sfr", 5, 13)])
    );
    let open = [(main.to_string(), main_src.to_string())];
    let found = references_at(geo, geo_src, line, column, true, &open);
    assert_eq!(
        places(&found),
        want(&[("geo.sfr", 1, 8), ("geo.sfr", 5, 13), ("main.sfr", 4, 10)])
    );
    assert!(found.iter().any(|loc| loc.file == main), "{found:?}");
    // An open file's unsaved text is what is searched.
    let unsaved = [(main.to_string(), format!("// unsaved\n{main_src}"))];
    let found = references_at(geo, geo_src, line, column, false, &unsaved);
    assert_eq!(
        places(&found),
        want(&[("geo.sfr", 5, 13), ("main.sfr", 5, 10)])
    );
    // Renaming the field from the imported file changes both files.
    let (line, column) = pos_of(geo_src, "r: int", 0, 0);
    let edits = rename_at(geo, geo_src, line, column, "radius", &open).unwrap();
    let in_file = |name: &str| -> Vec<&TextEdit> {
        edits.iter().filter(|e| e.file.ends_with(name)).collect()
    };
    assert_eq!(in_file("geo.sfr").len(), 3, "{edits:?}");
    assert_eq!(in_file("main.sfr").len(), 2, "{edits:?}");
    let new_geo = apply(geo_src, &in_file("geo.sfr"));
    let new_main = apply(main_src, &in_file("main.sfr"));
    assert!(new_geo.contains("    radius: int\n"), "{new_geo}");
    assert!(new_geo.contains("3 * d.radius * d.radius"), "{new_geo}");
    assert!(new_main.contains("Disk(radius: 2)"), "{new_main}");
    assert!(new_main.contains("area_of(&d) + d.radius"), "{new_main}");
    let before = run_source(main, main_src);
    fs::write(dir.join("geo.sfr"), &new_geo).unwrap();
    let after = run_source(main, &new_main);
    assert!(after.ok, "{:?}", after.diagnostics);
    assert_eq!(before.stdout, after.stdout);
    let _ = fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------- constants

const CONSTANTS: &str = "\
const APP := \"shop\"
const VERSION := 3
const BANNER := \"{APP} v{VERSION}\"

label(n: int) -> string {
    return \"{APP}-{n + VERSION}\"
}

main {
    echo(BANNER)
    echo(label(VERSION))
    {
        VERSION := 10
        echo(VERSION)
        echo(APP)
    }
    // VERSION in a comment
    echo(\"APP is {APP}\")
}
";

#[test]
fn references_of_a_constant_are_its_uses_in_code_and_other_constants() {
    let version = all_at(
        CONSTANTS,
        &[
            ("VERSION := 3", 0, 0),
            ("{VERSION}", 0, 1),
            ("n + VERSION", 0, 4),
            ("label(VERSION)", 0, 6),
        ],
    );
    assert_eq!(refs(CONSTANTS, "label(VERSION)", 0, 6, true), version);
    assert_eq!(refs(CONSTANTS, "const VERSION", 0, 6, true), version);
    // A local that shadows the constant is another symbol.
    assert_eq!(
        refs(CONSTANTS, "echo(VERSION)", 0, 5, true),
        all_at(
            CONSTANTS,
            &[("VERSION := 10", 0, 0), ("echo(VERSION)", 0, 5)]
        )
    );
}

#[test]
fn renaming_a_constant_renames_its_uses_and_only_them() {
    let out = renamed(CONSTANTS, "label(VERSION)", 0, 6, "RELEASE");
    for want in [
        "const RELEASE := 3\n",
        "\"{APP} v{RELEASE}\"",
        "{n + RELEASE}",
        "echo(label(RELEASE))",
        "        VERSION := 10\n        echo(VERSION)\n",
        "// VERSION in a comment",
    ] {
        assert!(out.contains(want), "{want} in:\n{out}");
    }
    let out = renamed(CONSTANTS, "{APP}-", 0, 1, "STORE");
    assert!(out.contains("const STORE := \"shop\""), "{out}");
    assert!(out.contains("echo(\"APP is {STORE}\")"), "{out}");
    assert!(out.contains("echo(STORE)"), "{out}");
}

#[test]
fn rename_refuses_collisions_with_constants() {
    // Constants share the namespace of functions and types.
    for taken in ["BANNER", "label"] {
        let message = refused(CONSTANTS, "const APP", 0, 6, taken);
        assert!(message.contains("already defined"), "{taken}: {message}");
    }
    let message = refused(CONSTANTS, "label(n", 0, 0, "APP");
    assert!(message.contains("already defined"), "{message}");
    // The parameter `n` would capture the constant's use beside it.
    let message = refused(CONSTANTS, "const VERSION", 0, 6, "n");
    assert!(message.contains("line 6"), "{message}");
    // The block's local would hide the constant `APP` it uses.
    let message = refused(CONSTANTS, "VERSION := 10", 0, 0, "APP");
    assert!(message.contains("line 15"), "{message}");
    // A constant named like a built-in takes over its calls.
    let src = "const LIMIT := 2\n\nmain {\n    echo(len([LIMIT]))\n}\n";
    let message = refused(src, "LIMIT := 2", 0, 0, "len");
    assert!(message.contains("line 4"), "{message}");
}

#[test]
fn a_constant_in_an_imported_file_is_renamed_there_too() {
    let dir = temp_dir("const");
    let config_src = "// settings\nconst PORT: int := 8080\n";
    let main_src = "import \"config.sfr\"\n\nmain {\n    echo(\"port {PORT}\")\n}\n";
    fs::write(dir.join("config.sfr"), config_src).unwrap();
    let main = dir.join("main.sfr");
    fs::write(&main, main_src).unwrap();
    let main = main.to_str().unwrap();
    let (line, column) = pos_of(main_src, "{PORT}", 0, 1);
    let found = references_at(main, main_src, line, column, true, &[]);
    assert_eq!(
        places(&found),
        [
            ("config.sfr".to_string(), 2, 7),
            ("main.sfr".to_string(), 4, 17)
        ]
    );
    let edits = rename_at(main, main_src, line, column, "LISTEN", &[]).unwrap();
    let config: Vec<&TextEdit> = edits
        .iter()
        .filter(|e| e.file.ends_with("config.sfr"))
        .collect();
    let in_main: Vec<&TextEdit> = edits.iter().filter(|e| e.file == main).collect();
    assert_eq!(
        apply(config_src, &config),
        "// settings\nconst LISTEN: int := 8080\n"
    );
    assert_eq!(
        apply(main_src, &in_main),
        "import \"config.sfr\"\n\nmain {\n    echo(\"port {LISTEN}\")\n}\n"
    );
    let _ = fs::remove_dir_all(dir);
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
    p := Point(x: 3, y: 4)
    echo(p.norm())
    points := [Point.origin(), clone(p)]
    echo(map(&points, Point.norm))
    measure := Point.norm
    echo(measure(&p))
    make := Point.origin
    echo(make())
    nums := [1, 2]
    echo(map(&nums, int.label))
    echo(int.label(&nums[0]))
}
";

#[test]
fn references_of_a_method_include_its_uses_as_a_value() {
    let src = METHOD_VALUES;
    let norm = all_at(
        src,
        &[
            ("norm(self", 0, 0),
            ("p.norm()", 0, 2),
            ("Point.norm))", 0, 6),
            ("Point.norm\n", 0, 6),
        ],
    );
    // From the declaration, a call, and a use as a value alike.
    assert_eq!(refs(src, "norm(self", 0, 0, true), norm);
    assert_eq!(refs(src, "p.norm()", 0, 2, true), norm);
    assert_eq!(refs(src, "Point.norm))", 0, 6, true), norm);
    assert_eq!(
        refs(src, "make := Point.origin", 0, 14, false),
        all_at(src, &[("Point.origin()", 0, 6), ("Point.origin\n", 0, 6)])
    );
    // A trait method of `int` named through the type.
    assert_eq!(
        refs(src, "int.label))", 0, 4, true),
        all_at(
            src,
            &[
                ("label(self: &int)", 0, 0),
                ("int.label))", 0, 4),
                ("int.label(&", 0, 4),
            ]
        )
    );
}

#[test]
fn renaming_a_method_renames_its_uses_as_a_value() {
    let out = renamed(METHOD_VALUES, "norm(self", 0, 0, "length");
    assert!(out.contains("length(self: &Point) -> int"), "{out}");
    assert!(out.contains("echo(p.length())"), "{out}");
    assert!(out.contains("echo(map(&points, Point.length))"), "{out}");
    assert!(out.contains("measure := Point.length\n"), "{out}");
    let out = renamed(METHOD_VALUES, "make := Point.origin", 0, 14, "zero");
    assert!(out.contains("    zero() -> Point {"), "{out}");
    assert!(out.contains("make := Point.zero\n"), "{out}");
    assert!(out.contains("[Point.zero(), clone(p)]"), "{out}");
    // A trait method renames in the trait, the impl, and every use.
    let out = renamed(METHOD_VALUES, "int.label))", 0, 4, "tag");
    assert!(out.contains("    tag(self: &Self) -> string\n"), "{out}");
    assert!(out.contains("    tag(self: &int) -> string {"), "{out}");
    assert!(out.contains("echo(map(&nums, int.tag))"), "{out}");
    assert!(out.contains("echo(int.tag(&nums[0]))"), "{out}");
}
