//! v0.23: traits. `trait Name { method(self: &Self, ...) -> T }`,
//! `impl Trait for Type { ... }`, and bounds on generics (`show[T: Name]`).
//! Dispatch is static: every call is resolved by the type checker, and a call
//! through a bound is specialised per type before the program runs.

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

fn ids(src: &str) -> Vec<String> {
    check_source("test.sfr", src)
        .diagnostics
        .into_iter()
        .map(|d| d.id)
        .collect()
}

const SHAPES: &str = "\
trait Describe {
    describe(self: &Self) -> string
    sides(self: &Self) -> int
}

struct Square {
    side: int
}

enum Shape {
    Circle(r: int),
    Dot
}

impl Describe for Square {
    describe(self: &Square) -> string {
        return \"square {self.side}\"
    }

    sides(self: &Square) -> int {
        return 4
    }
}

impl Describe for Shape {
    describe(self: &Shape) -> string {
        return match self {
            Circle(r) { \"circle {r}\" }
            Dot { \"dot\" }
        }
    }

    sides(self: &Shape) -> int {
        return 0
    }
}
";

fn with_shapes(rest: &str) -> String {
    format!("{SHAPES}\n{rest}")
}

// ---------------------------------------------------------------- running

#[test]
fn an_impl_gives_a_type_the_traits_methods() {
    assert_run(
        &with_shapes(
            "\
main {
    s := Square(side: 3)
    c := Shape.Circle(r: 2)
    echo(s.describe())
    echo(c.describe())
    echo(s.sides() + c.sides())
}
",
        ),
        "square 3\ncircle 2\n4\n",
    );
}

#[test]
fn a_bound_lets_generic_code_call_the_trait_methods() {
    assert_run(
        &with_shapes(
            "\
announce[T: Describe](x: &T) -> string {
    return \"<\" + x.describe() + \">\"
}

main {
    s := Square(side: 5)
    d := Shape.Dot
    echo(announce(&s))
    echo(announce(&d))
}
",
        ),
        "<square 5>\n<dot>\n",
    );
}

#[test]
fn one_generic_function_runs_the_impl_of_each_type_it_is_given() {
    assert_run(
        &with_shapes(
            "\
total_sides[T: Describe](items: &[T]) -> int {
    mut n := 0
    for item in &items {
        n = n + item.sides()
    }
    return n
}

main {
    squares := [Square(side: 1), Square(side: 2)]
    shapes := [Shape.Dot, Shape.Circle(r: 1), Shape.Dot]
    echo(total_sides(&squares))
    echo(total_sides(&shapes))
}
",
        ),
        "8\n0\n",
    );
}

#[test]
fn a_type_may_implement_several_traits_and_a_bound_may_ask_for_several() {
    assert_run(
        "\
trait Name {
    name(self: &Self) -> string
}

trait Score {
    score(self: &Self) -> int
}

struct Player {
    id: string,
    points: int
}

impl Name for Player {
    name(self: &Player) -> string {
        return clone(self.id)
    }
}

impl Score for Player {
    score(self: &Player) -> int {
        return self.points
    }
}

line[T: Name + Score](x: &T) -> string {
    return x.name() + \"=\" + to_string(x.score())
}

main {
    p := Player(id: \"ada\", points: 7)
    echo(line(&p))
}
",
        "ada=7\n",
    );
}

#[test]
fn a_bound_can_be_passed_on_to_another_generic_function() {
    assert_run(
        &with_shapes(
            "\
inner[T: Describe](x: &T) -> string {
    return x.describe()
}

outer[U: Describe](x: &U) -> string {
    return \"[\" + inner(&x) + \"]\"
}

main {
    echo(outer(&Square(side: 9)))
}
",
        )
        .replace(
            "echo(outer(&Square(side: 9)))",
            "s := Square(side: 9)\n    echo(outer(&s))",
        ),
        "[square 9]\n",
    );
}

#[test]
fn trait_methods_can_take_arguments_and_change_the_receiver() {
    assert_run(
        "\
trait Counter {
    bump(self: &mut Self, by: int) -> int
    value(self: &Self) -> int
}

struct Tally {
    n: int
}

impl Counter for Tally {
    bump(self: &mut Tally, by: int) -> int {
        self.n = self.n + by
        return self.n
    }

    value(self: &Tally) -> int {
        return self.n
    }
}

twice[T: Counter](c: &mut T, by: int) -> int {
    c.bump(by)
    c.bump(by)
    return c.value()
}

main {
    mut t := Tally(n: 1)
    echo(twice(&mut t, 5))
    echo(t.value())
}
",
        "11\n11\n",
    );
}

#[test]
fn a_trait_method_may_take_self_by_value() {
    assert_run(
        "\
trait Finish {
    finish(self: Self) -> string
}

struct Note {
    text: string
}

impl Finish for Note {
    finish(self: Note) -> string {
        return self.text + \"!\"
    }
}

end[T: Finish](x: T) -> string {
    return x.finish()
}

main {
    echo(end(Note(text: \"done\")))
}
",
        "done!\n",
    );
}

#[test]
fn self_names_the_implementing_type() {
    assert_run(
        "\
trait Twin {
    twin(self: &Self) -> Self
}

struct Box1 {
    v: int
}

impl Twin for Box1 {
    twin(self: &Self) -> Self {
        return Box1(v: self.v)
    }
}

main {
    b := Box1(v: 4)
    echo(b.twin())
}
",
        "Box1(v: 4)\n",
    );
}

#[test]
fn a_trait_return_type_that_mentions_self_is_resolved_per_call() {
    assert_run(
        "\
trait Twin {
    twin(self: &Self) -> Self
}

struct Box1 {
    v: int
}

impl Twin for Box1 {
    twin(self: &Box1) -> Box1 {
        return Box1(v: self.v + 1)
    }
}

two[T: Twin](x: &T) -> T {
    return x.twin()
}

main {
    b := Box1(v: 4)
    echo(two(&b))
}
",
        "Box1(v: 5)\n",
    );
}

#[test]
fn a_generic_type_can_implement_a_trait() {
    assert_run(
        "\
trait Size {
    size(self: &Self) -> int
}

struct Bag[T] {
    items: [T]
}

impl Size for Bag {
    size(self: &Bag[T]) -> int {
        return len(self.items)
    }
}

size_of[T: Size](x: &T) -> int {
    return x.size()
}

main {
    a := Bag(items: [1, 2, 3])
    b := Bag(items: [\"x\"])
    echo(size_of(&a))
    echo(size_of(&b))
    echo(a.size())
}
",
        "3\n1\n3\n",
    );
}

#[test]
fn trait_methods_and_inherent_methods_live_side_by_side() {
    assert_run(
        &with_shapes(
            "\
impl Square {
    area(self: &Square) -> int {
        return self.side * self.side
    }
}

main {
    s := Square(side: 4)
    echo(s.area())
    echo(s.describe())
}
",
        ),
        "16\nsquare 4\n",
    );
}

#[test]
fn a_method_with_its_own_bounded_parameter() {
    assert_run(
        &with_shapes(
            "\
struct Report {
    title: string
}

impl Report {
    render[T: Describe](self: &Report, x: &T) -> string {
        return self.title + \": \" + x.describe()
    }
}

main {
    r := Report(title: \"r1\")
    s := Square(side: 2)
    echo(r.render(&s))
}
",
        ),
        "r1: square 2\n",
    );
}

#[test]
fn a_bounded_function_that_calls_itself_runs() {
    assert_run(
        &with_shapes(
            "\
countdown[T: Describe](x: &T, n: int) -> string {
    if n == 0 {
        return x.describe()
    }
    return countdown(&x, n - 1)
}

main {
    s := Square(side: 1)
    echo(countdown(&s, 3))
}
",
        ),
        "square 1\n",
    );
}

#[test]
fn a_bound_works_with_unbounded_parameters_next_to_it() {
    assert_run(
        &with_shapes(
            "\
tag[T: Describe, U](x: &T, extra: U) -> string {
    return x.describe() + \" \" + to_string(extra)
}

main {
    s := Square(side: 2)
    echo(tag(&s, 7))
    echo(tag(&s, true))
}
",
        ),
        "square 2 7\nsquare 2 true\n",
    );
}

#[test]
fn a_trait_method_may_return_a_borrow() {
    assert_run(
        "\
trait Named {
    name(self: &Self) -> &string
}

struct Pet {
    label: string
}

impl Named for Pet {
    name(self: &Pet) -> &string {
        return &self.label
    }
}

shout[T: Named](x: &T) -> string {
    return upper(x.name())
}

main {
    p := Pet(label: \"rex\")
    echo(shout(&p))
    echo(p.name())
}
",
        "REX\nrex\n",
    );
}

#[test]
fn traits_work_across_imports() {
    let dir = std::env::temp_dir().join(format!("sarfar-traits-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create dir");
    std::fs::write(
        dir.join("lib.sfr"),
        "trait Hello {\n    hello(self: &Self) -> string\n}\n\nstruct Dog {\n    n: int\n}\n\nimpl Hello for Dog {\n    hello(self: &Dog) -> string {\n        return \"woof {self.n}\"\n    }\n}\n",
    )
    .expect("write lib");
    let main = dir.join("main.sfr");
    let src = "import \"lib.sfr\"\n\ngreet[T: Hello](x: &T) -> string {\n    return x.hello()\n}\n\nmain {\n    d := Dog(n: 2)\n    echo(greet(&d))\n}\n";
    std::fs::write(&main, src).expect("write main");
    let report = run_source(main.to_str().expect("utf8 path"), src);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "woof 2\n");
}

// ---------------------------------------------------------- impl checking

#[test]
fn an_impl_for_an_unknown_trait_is_sfr_e0053() {
    assert_static(
        "\
struct A {
    x: int
}

impl Nope for A {
    f(self: &A) -> int {
        return 1
    }
}

main {
    echo(1)
}
",
        "SFR-E0053",
    );
}

#[test]
fn a_bound_naming_an_unknown_trait_is_sfr_e0053() {
    assert_static(
        "\
show[T: Nope](x: &T) -> int {
    return 1
}

main {
    echo(1)
}
",
        "SFR-E0053",
    );
}

#[test]
fn a_bound_naming_a_struct_is_sfr_e0053() {
    assert_static(
        "\
struct A {
    x: int
}

show[T: A](x: &T) -> int {
    return 1
}

main {
    echo(1)
}
",
        "SFR-E0053",
    );
}

#[test]
fn a_missing_method_is_sfr_e0054() {
    let src = with_shapes(
        "\
struct Tri {
    s: int
}

impl Describe for Tri {
    describe(self: &Tri) -> string {
        return \"tri\"
    }
}

main {
    echo(1)
}
",
    );
    assert_static(&src, "SFR-E0054");
    let report = check_source("test.sfr", &src);
    let d = report
        .diagnostics
        .iter()
        .find(|d| d.id == "SFR-E0054")
        .expect("E0054");
    assert!(d.message.contains("sides"), "{}", d.message);
}

#[test]
fn an_extra_method_is_sfr_e0055() {
    assert_static(
        "\
trait One {
    one(self: &Self) -> int
}

struct A {
    x: int
}

impl One for A {
    one(self: &A) -> int {
        return 1
    }

    two(self: &A) -> int {
        return 2
    }
}

main {
    echo(1)
}
",
        "SFR-E0055",
    );
}

#[test]
fn a_wrong_parameter_type_is_sfr_e0056() {
    assert_static(
        "\
trait Add1 {
    add(self: &Self, n: int) -> int
}

struct A {
    x: int
}

impl Add1 for A {
    add(self: &A, n: string) -> int {
        return 1
    }
}

main {
    echo(1)
}
",
        "SFR-E0056",
    );
}

#[test]
fn a_wrong_return_type_is_sfr_e0056() {
    assert_static(
        "\
trait One {
    one(self: &Self) -> int
}

struct A {
    x: int
}

impl One for A {
    one(self: &A) -> string {
        return \"x\"
    }
}

main {
    echo(1)
}
",
        "SFR-E0056",
    );
}

#[test]
fn a_wrong_parameter_count_is_sfr_e0056() {
    assert_static(
        "\
trait One {
    one(self: &Self) -> int
}

struct A {
    x: int
}

impl One for A {
    one(self: &A, extra: int) -> int {
        return extra
    }
}

main {
    echo(1)
}
",
        "SFR-E0056",
    );
}

#[test]
fn a_different_way_of_taking_self_is_sfr_e0056() {
    assert_static(
        "\
trait Bump {
    bump(self: &mut Self) -> int
}

struct A {
    x: int
}

impl Bump for A {
    bump(self: &A) -> int {
        return self.x
    }
}

main {
    echo(1)
}
",
        "SFR-E0056",
    );
}

#[test]
fn an_impl_method_cannot_add_type_parameters() {
    assert_static(
        "\
trait One {
    one(self: &Self) -> int
}

struct A {
    x: int
}

impl One for A {
    one[T](self: &A) -> int {
        return 1
    }
}

main {
    echo(1)
}
",
        "SFR-E0056",
    );
}

#[test]
fn implementing_a_trait_twice_for_one_type_is_sfr_e0007() {
    assert_static(
        "\
trait One {
    one(self: &Self) -> int
}

struct A {
    x: int
}

impl One for A {
    one(self: &A) -> int {
        return 1
    }
}

impl One for A {
    one(self: &A) -> int {
        return 2
    }
}

main {
    echo(1)
}
",
        "SFR-E0007",
    );
}

#[test]
fn a_trait_method_cannot_clash_with_an_inherent_method() {
    assert_static(
        "\
trait One {
    one(self: &Self) -> int
}

struct A {
    x: int
}

impl A {
    one(self: &A) -> int {
        return 0
    }
}

impl One for A {
    one(self: &A) -> int {
        return 1
    }
}

main {
    echo(1)
}
",
        "SFR-E0007",
    );
}

#[test]
fn trait_names_share_the_namespace_of_types_and_functions() {
    assert_static(
        "\
trait A {
    f(self: &Self) -> int
}

struct A {
    x: int
}

main {
    echo(1)
}
",
        "SFR-E0007",
    );
    assert_static(
        "\
trait T {
    f(self: &Self) -> int
}

trait T {
    g(self: &Self) -> int
}

main {
    echo(1)
}
",
        "SFR-E0007",
    );
    assert_static(
        "\
trait f {
    g(self: &Self) -> int
}

f() -> int {
    return 1
}

main {
    echo(1)
}
",
        "SFR-E0007",
    );
}

#[test]
fn a_trait_cannot_declare_a_method_twice() {
    assert_static(
        "\
trait T {
    f(self: &Self) -> int
    f(self: &Self) -> string
}

main {
    echo(1)
}
",
        "SFR-E0007",
    );
}

#[test]
fn every_trait_method_needs_self_first() {
    assert_static(
        "\
trait T {
    make() -> int
}

main {
    echo(1)
}
",
        "SFR-E0045",
    );
    assert_static(
        "\
trait T {
    f(n: int, self: &Self) -> int
}

main {
    echo(1)
}
",
        "SFR-E0045",
    );
    assert_static(
        "\
trait T {
    f(self: int) -> int
}

main {
    echo(1)
}
",
        "SFR-E0045",
    );
}

#[test]
fn an_impl_for_an_unknown_type_is_sfr_e0039() {
    assert_static(
        "\
trait One {
    one(self: &Self) -> int
}

impl One for Ghost {
    one(self: &Ghost) -> int {
        return 1
    }
}

main {
    echo(1)
}
",
        "SFR-E0039",
    );
}

#[test]
fn a_borrow_cannot_be_the_implementing_type() {
    let report = check_source(
        "test.sfr",
        "\
trait One {
    one(self: &Self) -> int
}

struct A {
    x: int
}

impl One for &A {
    one(self: &A) -> int {
        return 1
    }
}

main {
    echo(1)
}
",
    );
    assert!(report.diagnostics.iter().any(|d| d.id == "SFR-E0005"));
}

#[test]
fn a_trait_method_with_a_body_is_a_default() {
    // Since v0.29 a body is a default method, not a syntax error.
    let report = check_source(
        "test.sfr",
        "\
trait One {
    one(self: &Self) -> int {
        return 1
    }
}

main {
    echo(1)
}
",
    );
    assert!(report.ok, "{}", render_human(&report.diagnostics));
}

#[test]
fn a_trait_method_cannot_have_type_parameters() {
    let report = check_source(
        "test.sfr",
        "\
trait One {
    one[T](self: &Self, x: T) -> int
}

main {
    echo(1)
}
",
    );
    assert!(report.diagnostics.iter().any(|d| d.id == "SFR-E0005"));
}

#[test]
fn bounds_are_only_for_functions() {
    let report = check_source(
        "test.sfr",
        "\
trait One {
    one(self: &Self) -> int
}

struct Bag[T: One] {
    items: [T]
}

main {
    echo(1)
}
",
    );
    assert!(report.diagnostics.iter().any(|d| d.id == "SFR-E0005"));
}

#[test]
fn trait_is_a_reserved_word() {
    let report = check_source("test.sfr", "main {\n    trait := 1\n    echo(trait)\n}\n");
    assert!(!report.ok);
}

// ------------------------------------------------------------- bound use

#[test]
fn a_type_that_does_not_implement_the_trait_is_sfr_e0057() {
    let src = with_shapes(
        "\
struct Rock {
    w: int
}

announce[T: Describe](x: &T) -> string {
    return x.describe()
}

main {
    r := Rock(w: 1)
    echo(announce(&r))
}
",
    );
    assert_static(&src, "SFR-E0057");
    let report = check_source("test.sfr", &src);
    let d = report
        .diagnostics
        .iter()
        .find(|d| d.id == "SFR-E0057")
        .expect("E0057");
    assert!(d.message.contains("Rock") && d.message.contains("Describe"));
}

#[test]
fn a_built_in_type_does_not_implement_a_user_trait() {
    assert_static(
        &with_shapes(
            "\
announce[T: Describe](x: &T) -> string {
    return x.describe()
}

main {
    n := 3
    echo(announce(&n))
}
",
        ),
        "SFR-E0057",
    );
    assert_static(
        &with_shapes(
            "\
announce[T: Describe](x: &T) -> string {
    return x.describe()
}

main {
    xs := [1, 2]
    echo(announce(&xs))
}
",
        ),
        "SFR-E0057",
    );
}

#[test]
fn a_bound_is_not_passed_on_without_being_declared() {
    assert_static(
        &with_shapes(
            "\
inner[T: Describe](x: &T) -> string {
    return x.describe()
}

outer[U](x: &U) -> string {
    return inner(&x)
}

main {
    s := Square(side: 1)
    echo(outer(&s))
}
",
        ),
        "SFR-E0057",
    );
}

#[test]
fn a_bound_of_another_trait_does_not_satisfy_the_requirement() {
    assert_static(
        "\
trait A {
    a(self: &Self) -> int
}

trait B {
    b(self: &Self) -> int
}

needs_b[T: B](x: &T) -> int {
    return x.b()
}

needs_a[T: A](x: &T) -> int {
    return needs_b(&x)
}

main {
    echo(1)
}
",
        "SFR-E0057",
    );
}

#[test]
fn a_method_the_bounds_do_not_provide_is_sfr_e0040() {
    assert_static(
        &with_shapes(
            "\
announce[T: Describe](x: &T) -> int {
    return x.area()
}

main {
    echo(1)
}
",
        ),
        "SFR-E0040",
    );
}

#[test]
fn an_unbounded_parameter_has_no_methods() {
    assert_static(
        &with_shapes(
            "\
announce[T](x: &T) -> string {
    return x.describe()
}

main {
    echo(1)
}
",
        ),
        "SFR-E0040",
    );
}

#[test]
fn a_method_name_two_bounds_both_provide_is_ambiguous() {
    assert_static(
        "\
trait A {
    go(self: &Self) -> int
}

trait B {
    go(self: &Self) -> int
}

run[T: A + B](x: &T) -> int {
    return x.go()
}

main {
    echo(1)
}
",
        "SFR-E0040",
    );
}

#[test]
fn a_call_checks_argument_types_against_the_trait_signature() {
    assert_static(
        "\
trait Add1 {
    add(self: &Self, n: int) -> int
}

run[T: Add1](x: &T) -> int {
    return x.add(\"no\")
}

main {
    echo(1)
}
",
        "SFR-E0008",
    );
    assert_static(
        "\
trait Add1 {
    add(self: &Self, n: int) -> int
}

run[T: Add1](x: &T) -> int {
    return x.add(1, 2)
}

main {
    echo(1)
}
",
        "SFR-E0009",
    );
}

// ------------------------------------------------- ownership and borrows

#[test]
fn a_mutating_trait_method_needs_a_mutable_borrow() {
    assert_static(
        "\
trait Counter {
    bump(self: &mut Self) -> int
}

run[T: Counter](x: &T) -> int {
    return x.bump()
}

main {
    echo(1)
}
",
        "SFR-E0033",
    );
}

#[test]
fn a_mutating_trait_method_needs_a_mut_binding() {
    assert_static(
        "\
trait Counter {
    bump(self: &mut Self) -> int
}

struct C {
    n: int
}

impl Counter for C {
    bump(self: &mut C) -> int {
        self.n = self.n + 1
        return self.n
    }
}

main {
    c := C(n: 0)
    echo(c.bump())
}
",
        "SFR-E0033",
    );
}

#[test]
fn a_method_taking_self_by_value_moves_the_value() {
    assert_static(
        "\
trait Finish {
    finish(self: Self) -> string
}

struct Note {
    text: string
}

impl Finish for Note {
    finish(self: Note) -> string {
        return self.text
    }
}

main {
    n := Note(text: \"a\")
    echo(n.finish())
    echo(n.finish())
}
",
        "SFR-E0028",
    );
}

#[test]
fn a_value_moved_into_a_bounded_function_is_gone() {
    assert_static(
        "\
trait Finish {
    finish(self: Self) -> string
}

struct Note {
    text: string
}

impl Finish for Note {
    finish(self: Note) -> string {
        return self.text
    }
}

end[T: Finish](x: T) -> string {
    return x.finish()
}

main {
    n := Note(text: \"a\")
    echo(end(n))
    echo(n.text)
}
",
        "SFR-E0028",
    );
}

#[test]
fn a_bounded_function_cannot_use_a_value_after_a_by_value_method() {
    assert_static(
        "\
trait Finish {
    finish(self: Self) -> string
}

twice[T: Finish](x: T) -> string {
    a := x.finish()
    b := x.finish()
    return a + b
}

main {
    echo(1)
}
",
        "SFR-E0028",
    );
}

#[test]
fn a_loan_through_a_trait_method_conflicts_like_any_other() {
    assert_static(
        "\
trait Counter {
    bump(self: &mut Self, by: int) -> int
    value(self: &Self) -> int
    absorb(self: &mut Self, other: &Self) -> int
}

struct C {
    n: int
}

impl Counter for C {
    bump(self: &mut C, by: int) -> int {
        self.n = self.n + by
        return self.n
    }

    value(self: &C) -> int {
        return self.n
    }

    absorb(self: &mut C, other: &C) -> int {
        self.n = self.n + other.n
        return self.n
    }
}

run[T: Counter](x: &mut T) -> int {
    return x.absorb(&x)
}

main {
    echo(1)
}
",
        "SFR-E0035",
    );
    // Reading the receiver for an argument is fine since v0.72: the
    // argument is a value of its own before `bump` runs.
    assert_run(
        "\
trait Counter {
    bump(self: &mut Self, by: int) -> int
    value(self: &Self) -> int
}

struct C {
    n: int
}

impl Counter for C {
    bump(self: &mut C, by: int) -> int {
        self.n = self.n + by
        return self.n
    }

    value(self: &C) -> int {
        return self.n
    }
}

run[T: Counter](x: &mut T) -> int {
    return x.bump(x.value())
}

main {
    mut c := C(n: 3)
    echo(run(&mut c))
    echo(c)
}
",
        "6\nC(n: 6)\n",
    );
}

#[test]
fn a_type_parameter_still_cannot_stand_for_a_borrow() {
    assert_static(
        &with_shapes(
            "\
take[T: Describe](x: T) -> string {
    return x.describe()
}

main {
    s := Square(side: 1)
    echo(take(&s))
}
",
        ),
        "SFR-E0031",
    );
}

#[test]
fn a_trait_signature_cannot_hide_a_borrow_inside_a_type() {
    assert_static(
        "\
trait Bad {
    items(self: &Self) -> [&int]
}

main {
    echo(1)
}
",
        "SFR-E0031",
    );
}

#[test]
fn a_trait_method_returning_a_borrow_must_root_it_in_a_parameter() {
    assert_static(
        "\
trait Named {
    name(self: &Self) -> &string
}

struct Pet {
    label: string
}

impl Named for Pet {
    name(self: &Pet) -> &string {
        s := \"x\"
        return &s
    }
}

main {
    echo(1)
}
",
        "SFR-E0036",
    );
}

#[test]
fn a_returned_trait_borrow_freezes_its_owner_like_any_returned_borrow() {
    assert_static(
        "\
trait Named {
    name(self: &Self) -> &string
}

struct Pet {
    label: string
}

impl Named for Pet {
    name(self: &Pet) -> &string {
        return &self.label
    }
}

main {
    mut p := Pet(label: \"rex\")
    r := p.name()
    p = Pet(label: \"max\")
    echo(r)
}
",
        "SFR-E0035",
    );
}

#[test]
fn errors_inside_an_uninstantiated_bounded_function_are_still_found() {
    assert_static(
        "\
trait Finish {
    finish(self: Self) -> string
}

never_called[T: Finish](x: T) -> string {
    a := x.finish()
    return x.finish() + a
}

main {
    echo(1)
}
",
        "SFR-E0028",
    );
}

#[test]
fn an_error_in_a_bounded_body_is_reported_once_however_often_it_is_used() {
    let src = with_shapes(
        "\
bad[T: Describe](x: T) -> string {
    y := x
    z := x
    return \"no\"
}

main {
    a := Square(side: 1)
    b := Shape.Dot
    echo(bad(a))
    echo(bad(b))
}
",
    );
    let found = ids(&src);
    assert_eq!(
        found.iter().filter(|id| id.as_str() == "SFR-E0028").count(),
        1,
        "{found:?}"
    );
}

#[test]
fn endless_specialisation_is_an_error_not_a_hang() {
    let src = "\
trait Wrap {
    wrap(self: &Self) -> int
}

struct Nest[T] {
    inner: [T]
}

impl Wrap for Nest {
    wrap(self: &Nest[T]) -> int {
        return 1
    }
}

grow[T: Wrap](x: &T, n: int) -> int {
    if n == 0 {
        return x.wrap()
    }
    b := Nest(inner: [clone(x)])
    return grow(&b, n - 1)
}

main {
    a := Nest(inner: [1])
    echo(grow(&a, 3))
}
";
    assert_static(src, "SFR-E0058");
}

// ------------------------------------------------------------- formatter

#[test]
fn the_formatter_prints_traits_impls_and_bounds_canonically() {
    let messy = "\
trait   Describe{
    describe(self:&Self)->string
      sides( self: &Self )  ->int
}

struct S{
    x:int
}

impl Describe  for S{
    describe(self:&S)->string{
        return \"s\"
    }

    sides(self:&S)->int{
        return 1
    }
}

show[ T : Describe+Describe , U ](x:&T,y:U)->string{
    return x.describe()
}

main{
    echo(1)
}
";
    let expected = "\
trait Describe {
    describe(self: &Self) -> string
    sides(self: &Self) -> int
}

struct S {
    x: int
}

impl Describe for S {
    describe(self: &S) -> string {
        return \"s\"
    }

    sides(self: &S) -> int {
        return 1
    }
}

show[T: Describe + Describe, U](x: &T, y: U) -> string {
    return x.describe()
}

main {
    echo(1)
}
";
    let once = format_source("t.sfr", messy).expect("formats");
    assert_eq!(once, expected);
    let twice = format_source("t.sfr", &once).expect("formats again");
    assert_eq!(twice, once);
}

#[test]
fn the_formatter_keeps_comments_in_traits() {
    let src = "\
// A trait.
trait T {
    // first
    a(self: &Self) -> int // trailing a

    b(self: &Self) -> int
}

main {
    echo(1)
}
";
    let once = format_source("t.sfr", src).expect("formats");
    assert_eq!(once, src);
}

#[test]
fn a_formatted_trait_program_still_runs_the_same() {
    let src = with_shapes(
        "\
announce[T: Describe](x: &T) -> string {
    return x.describe()
}

main {
    echo(announce(&Square(side: 1)))
}
",
    )
    .replace(
        "echo(announce(&Square(side: 1)))",
        "s := Square(side: 1)\n    echo(announce(&s))",
    );
    let formatted = format_source("t.sfr", &src).expect("formats");
    assert_eq!(
        run_source("t.sfr", &formatted).stdout,
        run_source("t.sfr", &src).stdout
    );
}

// --------------------------------------------------------------- hover

#[test]
fn types_are_known_for_calls_through_a_bound_and_on_concrete_receivers() {
    let src = with_shapes(
        "\
announce[T: Describe](x: &T) -> int {
    return x.sides()
}

main {
    s := Square(side: 1)
    echo(announce(&s))
    echo(s.describe())
}
",
    );
    // The type of the whole call, found at its opening parenthesis.
    let type_of_call = |line_text: &str, method: &str| {
        let (index, line) = src
            .lines()
            .enumerate()
            .find(|(_, l)| l.contains(line_text))
            .expect("line");
        let column = line.find(&format!("{method}(")).expect("call") + method.len() + 1;
        let (_, ty) =
            sarfarc::type_at("t.sfr", &src, index as u32 + 1, column as u32).expect("a type");
        ty
    };
    assert_eq!(type_of_call("return x.sides()", "sides"), "int");
    assert_eq!(type_of_call("echo(s.describe())", "describe"), "string");
}

// ------------------------------------------------------------ more cases

#[test]
fn a_trait_is_not_a_type() {
    assert_static(
        &with_shapes(
            "\
show(x: &Describe) -> string {
    return \"no\"
}

main {
    echo(1)
}
",
        ),
        "SFR-E0039",
    );
}

#[test]
fn built_in_types_implement_traits_but_maps_cannot() {
    // Since v0.29 `int` may implement a trait; maps and arrays still cannot.
    let report = check_source(
        "test.sfr",
        "\
trait Describe {
    describe(self: &Self) -> string
}

impl Describe for int {
    describe(self: &int) -> string {
        return \"int\"
    }
}

main {
    echo(1)
}
",
    );
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_static(
        "\
trait Describe {
    describe(self: &Self) -> string
}

impl Describe for Map {
    describe(self: &Map[K, V]) -> string {
        return \"map\"
    }
}

main {
    echo(1)
}
",
        "SFR-E0039",
    );
}

#[test]
fn a_method_can_be_called_on_a_returned_borrow() {
    assert_run(
        &with_shapes(
            "\
first[T](xs: &[T]) -> &T {
    return &xs[0]
}

lead[T: Describe](xs: &[T]) -> string {
    return first(&xs).describe()
}

main {
    squares := [Square(side: 6), Square(side: 7)]
    echo(lead(&squares))
    echo(first(&squares).describe())
}
",
        ),
        "square 6\nsquare 6\n",
    );
}

#[test]
fn a_returned_borrow_keeps_the_callers_type_parameter_not_the_callees() {
    assert_run(
        "\
trait Twin {
    twin(self: &Self) -> Self
}

struct Cell1 {
    v: int
}

impl Twin for Cell1 {
    twin(self: &Cell1) -> Cell1 {
        return Cell1(v: self.v * 2)
    }
}

first[T](xs: &[T]) -> &T {
    return &xs[0]
}

lead[U: Twin](xs: &[U]) -> U {
    return first(&xs).twin()
}

main {
    cells := [Cell1(v: 4)]
    echo(lead(&cells))
}
",
        "Cell1(v: 8)\n",
    );
}

#[test]
fn a_loan_taken_through_a_bound_blocks_a_mutating_call_through_it() {
    assert_static(
        "\
trait Holder {
    get(self: &Self) -> &string
    set(self: &mut Self, s: string) -> int
}

use_it[T: Holder](h: &mut T) -> string {
    r := h.get()
    h.set(\"x\")
    return clone(r)
}

main {
    echo(1)
}
",
        "SFR-E0035",
    );
}

#[test]
fn result_can_implement_a_trait_too() {
    assert_run(
        "\
trait Describe {
    describe(self: &Self) -> string
}

impl Describe for Result {
    describe(self: &Result[T, E]) -> string {
        return match self {
            Ok(value) { \"ok\" }
            Err(error) { \"err\" }
        }
    }
}

announce[T: Describe](x: &T) -> string {
    return x.describe()
}

main {
    a: Result[int, string] := Result.Ok(value: 1)
    b: Result[int, string] := Result.Err(error: \"no\")
    echo(announce(&a))
    echo(announce(&b))
}
",
        "ok\nerr\n",
    );
}

#[test]
fn a_trait_method_can_be_called_as_a_function_of_the_type() {
    assert_run(
        &with_shapes(
            "\
main {
    s := Square(side: 3)
    echo(Square.describe(&s))
}
",
        ),
        "square 3\n",
    );
}

#[test]
fn two_traits_with_one_method_name_cannot_both_be_implemented_for_a_type() {
    assert_static(
        "\
trait A {
    go(self: &Self) -> int
}

trait B {
    go(self: &Self) -> int
}

struct S {
    v: int
}

impl A for S {
    go(self: &S) -> int {
        return 1
    }
}

impl B for S {
    go(self: &S) -> int {
        return 2
    }
}

main {
    echo(1)
}
",
        "SFR-E0007",
    );
}

#[test]
fn a_type_that_doubles_each_round_is_an_error_not_a_hang() {
    assert_static(
        "\
trait W {
    w(self: &Self) -> int
}

struct Two[A, B] {
    a: A,
    b: B
}

impl W for Two {
    w(self: &Two[A, B]) -> int {
        return 1
    }
}

g[T: W](x: &T) -> int {
    p := Two(a: clone(x), b: clone(x))
    return g(&p)
}

main {
    s := Two(a: 1, b: 2)
    echo(g(&s))
}
",
        "SFR-E0058",
    );
}

#[test]
fn a_by_value_method_cannot_be_called_through_a_borrow() {
    assert_static(
        "\
trait Eat {
    eat(self: Self) -> int
}

f[T: Eat](x: &T) -> int {
    return x.eat()
}

main {
    echo(1)
}
",
        "SFR-E0034",
    );
    assert_static(
        "\
trait Eat {
    eat(self: Self) -> int
}

struct Box1[T] {
    item: T
}

f[T: Eat](b: &Box1[T]) -> int {
    return b.item.eat()
}

main {
    echo(1)
}
",
        "SFR-E0029",
    );
}

#[test]
fn a_prelude_type_can_implement_a_trait() {
    assert_run(
        "\
trait Describe {
    describe(self: &Self) -> string
}

impl Describe for Option {
    describe(self: &Option[T]) -> string {
        return match self {
            Some(value) { \"some\" }
            None { \"none\" }
        }
    }
}

announce[T: Describe](x: &T) -> string {
    return x.describe()
}

main {
    a: Option[int] := Option.Some(value: 1)
    b: Option[string] := Option.None
    echo(announce(&a))
    echo(announce(&b))
}
",
        "some\nnone\n",
    );
}

#[test]
fn a_bounded_function_can_use_another_type_that_implements_the_trait() {
    assert_run(
        &with_shapes(
            "\
struct Wrap[T] {
    inner: [T]
}

impl Describe for Wrap {
    describe(self: &Wrap[T]) -> string {
        return \"wrap\"
    }

    sides(self: &Wrap[T]) -> int {
        return len(self.inner)
    }
}

announce[T: Describe](x: &T) -> string {
    return x.describe()
}

boxed[T: Describe](x: &T) -> string {
    b := Wrap(inner: [clone(x)])
    return announce(&b) + \" of \" + x.describe()
}

main {
    s := Square(side: 2)
    d := Shape.Circle(r: 1)
    echo(boxed(&s))
    echo(boxed(&d))
}
",
        ),
        "wrap of square 2\nwrap of circle 1\n",
    );
}
