//! v0.16: generic functions, structs, enums, and methods.

use sarfarc::{check_source, format_source, render_human, run_source};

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
    assert!(!run_source("test.sfr", src).ok);
}

#[test]
fn generic_functions_infer_their_type_arguments() {
    assert_run(
        "\
first[T](xs: &[T]) -> &T {
    return &xs[0]
}

swap[A, B](a: A, b: B) -> [string] {
    return [to_string(b), to_string(a)]
}

count[T](xs: &[T], v: &T) -> int {
    mut n := 0
    for x in &xs {
        if x == v {
            n = n + 1
        }
    }
    return n
}

main {
    nums := [3, 1, 3]
    words := [\"a\", \"b\"]
    echo(first(&nums) + 1)
    echo(first(&words) + \"!\")
    echo(swap(1, true))
    three := 3
    echo(count(&nums, &three))
}
",
        "4\na!\n[\"true\", \"1\"]\n2\n",
    );
}

#[test]
fn generic_structs_and_enums() {
    assert_run(
        "\
struct Pair[A, B] {
    first: A,
    second: B
}

enum Option[T] {
    Some(value: T),
    None
}

find_index(xs: &[string], want: string) -> Option[int] {
    mut i := 0
    for x in &xs {
        if x == want {
            return Option.Some(value: i)
        }
        i = i + 1
    }
    return Option.None
}

main {
    p := Pair(first: 1, second: \"one\")
    echo(p)
    echo(p.second + \"!\")
    names := [\"x\", \"y\"]
    found := find_index(&names, \"y\")
    match found {
        Some(value) {
            echo(value + 100)
        }
        None {
            echo(\"none\")
        }
    }
    nothing: Option[string] := Option.None
    echo(nothing)
    pairs: [Pair[int, bool]] := [Pair(first: 2, second: false)]
    echo(pairs[0].second)
}
",
        "Pair(first: 1, second: \"one\")\none!\n101\nOption.None\nfalse\n",
    );
}

#[test]
fn methods_on_generic_types() {
    assert_run(
        "\
enum Option[T] {
    Some(value: T),
    None
}

impl Option {
    is_some(self: &Option[T]) -> bool {
        match self {
            Some(value) {
                return true
            }
            None {
                return false
            }
        }
    }

    unwrap_or(self: Option[T], fallback: T) -> T {
        match self {
            Some(value) {
                return value
            }
            None {
                return fallback
            }
        }
    }
}

struct Stack[T] {
    items: [T]
}

impl Stack {
    empty() -> Stack[T] {
        return Stack(items: [])
    }

    put(self: &mut Stack[T], v: T) -> int {
        return push(&mut self.items, v)
    }

    take(self: &mut Stack[T]) -> T {
        return pop(&mut self.items)
    }
}

main {
    a := Option.Some(value: \"x\")
    echo(a.is_some())
    echo(a.unwrap_or(\"fallback\"))
    b: Option[int] := Option.None
    echo(b.unwrap_or(7))
    mut s: Stack[string] := Stack.empty()
    s.put(\"one\")
    s.put(\"two\")
    echo(s.take())
    echo(s)
}
",
        "true\nx\n7\ntwo\nStack(items: [\"one\"])\n",
    );
}

#[test]
fn a_type_parameter_is_opaque_inside_its_function() {
    // Nothing is known about T, so it cannot be added, compared with `<`,
    // or used after a move.
    assert_static(
        "add[T](a: T, b: T) -> T {\n    return a + b\n}\nmain {\n}\n",
        "SFR-E0008",
    );
    assert_static(
        "less[T](a: T, b: T) -> bool {\n    return a < b\n}\nmain {\n}\n",
        "SFR-E0008",
    );
    assert_static(
        "twice[T](a: T) -> [T] {\n    return [a, a]\n}\nmain {\n}\n",
        "SFR-E0028",
    );
}

#[test]
fn type_arguments_must_agree() {
    assert_static(
        "same[T](a: T, b: T) -> T {\n    return a\n}\nmain {\n    echo(same(1, \"x\"))\n}\n",
        "SFR-E0008",
    );
    assert_static(
        "struct Pair[A, B] {\n    first: A,\n    second: B\n}\nmain {\n    p: Pair[int, int] := Pair(first: 1, second: \"x\")\n}\n",
        "SFR-E0008",
    );
}

#[test]
fn uninferable_and_misapplied_type_arguments() {
    assert_static(
        "enum Option[T] {\n    Some(value: T),\n    None\n}\nmain {\n    x := Option.None\n}\n",
        "SFR-E0048",
    );
    assert_static(
        "empty[T]() -> [T] {\n    return []\n}\nmain {\n    xs := empty()\n}\n",
        "SFR-E0048",
    );
    assert_run(
        "empty[T]() -> [T] {\n    return []\n}\nmain {\n    xs: [int] := empty()\n    echo(len(xs))\n}\n",
        "0\n",
    );
    assert_static(
        "struct Box[T] {\n    v: T\n}\nmain {\n    b: Box := Box(v: 1)\n}\n",
        "SFR-E0048",
    );
    assert_static(
        "struct Box[T] {\n    v: T\n}\nmain {\n    b: Box[int, int] := Box(v: 1)\n}\n",
        "SFR-E0048",
    );
    assert_static(
        "f[T, T](a: T) -> T {\n    return a\n}\nmain {\n}\n",
        "SFR-E0007",
    );
}

#[test]
fn generic_recursive_types() {
    assert_run(
        "\
enum List[T] {
    Cons(head: T, tail: List[T]),
    Nil
}

length[T](l: &List[T]) -> int {
    match l {
        Cons(head, tail) {
            return 1 + length(&tail)
        }
        Nil {
            return 0
        }
    }
}

main {
    l := List.Cons(head: \"a\", tail: List.Cons(head: \"b\", tail: List.Nil))
    echo(length(&l))
}
",
        "2\n",
    );
}

#[test]
fn formatter_prints_type_parameters() {
    let src = "\
struct Pair[A,B] {
    first: A,
    second: B
}

pick[T]( a: T ) -> Pair[T,T] {
    return Pair(first: clone(a), second: a)
}

main {
    p: Pair[int,int] := pick(1)
    echo(p)
}
";
    let formatted = format_source("test.sfr", src).expect("formats");
    assert_eq!(
        formatted,
        "\
struct Pair[A, B] {
    first: A,
    second: B
}

pick[T](a: T) -> Pair[T, T] {
    return Pair(first: clone(a), second: a)
}

main {
    p: Pair[int, int] := pick(1)
    echo(p)
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert_run(&formatted, "Pair(first: 1, second: 1)\n");
}

#[test]
fn a_type_parameter_never_stands_for_a_borrow() {
    // Found in a self-check: `wrap(&y)` made `T = &int`, so a borrow was
    // stored in an array and `y` could change under it.
    assert_static(
        "wrap[T](a: T) -> [T] {\n    return [a]\n}\nmain {\n    mut y := 2\n    held := wrap(&y)\n    y = 7\n    echo(held)\n}\n",
        "SFR-E0031",
    );
    assert_static(
        "id[T](a: T) -> T {\n    return a\n}\nmain {\n    mut x := 1\n    r := id(&mut x)\n}\n",
        "SFR-E0031",
    );
    // The same through an annotation that would make `T` a borrow.
    assert_static(
        "id[T](a: T) -> T {\n    return a\n}\nmain {\n    mut x := 1\n    r: &int := id(&x)\n    x = 2\n}\n",
        "SFR-E0031",
    );
    // Taking `&T` is fine: then `T` is the owned type.
    assert_run(
        "peek[T](a: &T) -> string {\n    return to_string(a)\n}\nmain {\n    x := 4\n    echo(peek(&x))\n}\n",
        "4\n",
    );
}

#[test]
fn a_method_type_parameter_cannot_reuse_the_type_s_name() {
    // Found in review: the two `T`s were silently merged.
    assert_static(
        "struct Stack[T] {\n    items: [T]\n}\nimpl Stack {\n    dup[T](self: &Stack[T], x: T) -> int {\n        return 0\n    }\n}\nmain {\n}\n",
        "SFR-E0007",
    );
}
