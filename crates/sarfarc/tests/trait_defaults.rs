//! v0.29: default methods in traits, and traits implemented for the
//! built-in types `int`, `float`, `string`, and `bool`.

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
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert_eq!(executed.stdout, "");
}

const GREET: &str = "\
trait Greet {
    name(self: &Self) -> string

    greeting(self: &Self) -> string {
        return \"hello, \" + self.name()
    }

    shout(self: &Self) -> string {
        return upper(self.greeting()) + \"!\"
    }
}

struct Person {
    first: string
}

struct Robot {
    id: int
}

impl Greet for Person {
    name(self: &Person) -> string {
        return clone(self.first)
    }
}

impl Greet for Robot {
    name(self: &Robot) -> string {
        return \"unit {self.id}\"
    }

    greeting(self: &Robot) -> string {
        return \"BEEP \" + self.name()
    }
}
";

// ---------------------------------------------------------------- default methods

#[test]
fn an_impl_may_leave_out_a_method_that_has_a_default() {
    let src = format!(
        "{GREET}
main {{
    p := Person(first: \"ada\")
    r := Robot(id: 7)
    echo(p.greeting())
    echo(r.greeting())
    echo(p.shout())
    echo(r.shout())
}}
"
    );
    assert_run(&src, "hello, ada\nBEEP unit 7\nHELLO, ADA!\nBEEP UNIT 7!\n");
}

#[test]
fn defaults_work_through_a_bound() {
    let src = format!(
        "{GREET}
welcome[T: Greet](x: &T) -> string {{
    return x.shout()
}}

main {{
    p := Person(first: \"lin\")
    r := Robot(id: 1)
    echo(welcome(&p))
    echo(welcome(&r))
}}
"
    );
    assert_run(&src, "HELLO, LIN!\nBEEP UNIT 1!\n");
}

#[test]
fn a_default_may_take_arguments_change_the_receiver_or_take_it() {
    assert_run(
        "\
trait Counter {
    get(self: &Self) -> int
    set(self: &mut Self, n: int) -> int

    add(self: &mut Self, by: int) -> int {
        n := self.get() + by
        return self.set(n)
    }

    finish(self: Self) -> int {
        return self.get() * 100
    }
}

struct Tally {
    n: int
}

impl Counter for Tally {
    get(self: &Tally) -> int {
        return self.n
    }

    set(self: &mut Tally, n: int) -> int {
        self.n = n
        return n
    }
}

main {
    mut t := Tally(n: 1)
    t.add(4)
    echo(t.add(2))
    echo(t.finish())
}
",
        "7\n700\n",
    );
}

#[test]
fn a_default_may_return_self_and_use_generic_types() {
    assert_run(
        "\
trait Pick {
    score(self: &Self) -> int

    better(self: Self, other: Self) -> Self {
        if other.score() > self.score() {
            return other
        }
        return self
    }

    all_scores(self: &Self, others: &[Self]) -> [int] {
        mut out := [self.score()]
        for o in &others {
            push(&mut out, o.score())
        }
        return out
    }
}

struct Card {
    rank: int
}

impl Pick for Card {
    score(self: &Card) -> int {
        return self.rank
    }
}

main {
    best := Card(rank: 3).better(Card(rank: 9))
    echo(best)
    hand := [Card(rank: 1), Card(rank: 2)]
    echo(best.all_scores(&hand))
}
",
        "Card(rank: 9)\n[9, 1, 2]\n",
    );
}

#[test]
fn a_default_body_is_checked_once_even_if_unused() {
    assert_static(
        "\
trait Broken {
    size(self: &Self) -> int {
        return \"not a number\"
    }
}

main {
    echo(1)
}
",
        "SFR-E0008",
    );
    let report = check_source(
        "test.sfr",
        "\
trait Broken {
    size(self: &Self) -> int {
        return \"no\"
    }
}

struct A {
    x: int
}

struct B {
    x: int
}

impl Broken for A {
}

impl Broken for B {
}

main {
    echo(1)
}
",
    );
    assert_eq!(
        report.diagnostics.len(),
        1,
        "{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.diagnostics[0].span.start.line, 3);
}

#[test]
fn a_default_can_only_call_what_the_trait_declares() {
    assert_static(
        "\
trait Named {
    name(self: &Self) -> string

    loud(self: &Self) -> string {
        return self.nickname()
    }
}

main {
    echo(1)
}
",
        "SFR-E0040",
    );
}

#[test]
fn a_method_without_a_default_is_still_required() {
    let src = "\
trait Greet {
    name(self: &Self) -> string

    hi(self: &Self) -> string {
        return \"hi\"
    }
}

struct P {
    x: int
}

impl Greet for P {
    hi(self: &P) -> string {
        return \"yo\"
    }
}

main {
    echo(1)
}
";
    assert_static(src, "SFR-E0054");
}

#[test]
fn an_override_must_match_the_default_signature() {
    assert_static(
        "\
trait Greet {
    hi(self: &Self) -> string {
        return \"hi\"
    }
}

struct P {
    x: int
}

impl Greet for P {
    hi(self: &P) -> int {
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
fn moves_in_a_default_body_are_checked() {
    assert_static(
        "\
trait Keep {
    keep(self: Self) -> Self {
        a := self
        b := self
        return b
    }
}

main {
    echo(1)
}
",
        "SFR-E0028",
    );
}

// ---------------------------------------------------------------- built-in types

#[test]
fn a_trait_can_be_implemented_for_built_in_types() {
    assert_run(
        "\
trait Describe {
    describe(self: &Self) -> string
}

impl Describe for int {
    describe(self: &int) -> string {
        return if self < 0 { \"negative {self}\" } else { \"number {self}\" }
    }
}

impl Describe for string {
    describe(self: &string) -> string {
        return \"text of {len(self)} letters\"
    }
}

impl Describe for bool {
    describe(self: &bool) -> string {
        return if self { \"yes\" } else { \"no\" }
    }
}

impl Describe for float {
    describe(self: &float) -> string {
        return \"about \" + to_fixed(self, 1)
    }
}

show[T: Describe](x: &T) -> string {
    return x.describe()
}

main {
    n := -4
    echo(n.describe())
    echo(5.describe())
    echo(\"hey\".describe())
    word := \"sarfar\"
    echo(show(&word))
    flag := true
    echo(show(&flag))
    pi := 3.14159
    echo(show(&pi))
    echo(show(&n))
}
",
        "negative -4\nnumber 5\ntext of 3 letters\ntext of 6 letters\nyes\nabout 3.1\nnegative -4\n",
    );
}

#[test]
fn built_in_impls_get_default_methods_too() {
    assert_run(
        "\
trait Twice {
    once(self: &Self) -> string

    twice(self: &Self) -> string {
        return self.once() + self.once()
    }
}

impl Twice for int {
    once(self: &int) -> string {
        return to_string(self)
    }
}

impl Twice for string {
    once(self: &string) -> string {
        return clone(self)
    }
}

main {
    echo(12.twice())
    echo(\"ab\".twice())
}
",
        "1212\nabab\n",
    );
}

#[test]
fn a_bound_on_a_built_in_type_needs_an_impl() {
    assert_static(
        "\
trait Describe {
    describe(self: &Self) -> string
}

show[T: Describe](x: &T) -> string {
    return x.describe()
}

main {
    n := 1
    echo(show(&n))
}
",
        "SFR-E0057",
    );
    assert_static(
        "\
trait Describe {
    describe(self: &Self) -> string
}

main {
    echo(1.describe())
}
",
        "SFR-E0040",
    );
}

#[test]
fn built_in_types_have_no_inherent_impl_blocks() {
    assert_static(
        "impl int {\n    double(self: &int) -> int {\n        return self * 2\n    }\n}\n\nmain {\n    echo(1)\n}\n",
        "SFR-E0039",
    );
}

#[test]
fn arrays_and_maps_still_cannot_implement_a_trait() {
    assert_static(
        "\
trait T {
    t(self: &Self) -> int
}

impl T for Map {
    t(self: &Map) -> int {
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
fn the_self_parameter_of_a_built_in_impl_has_that_type() {
    assert_static(
        "\
trait T {
    t(self: &Self) -> int
}

impl T for int {
    t(self: &string) -> int {
        return 1
    }
}

main {
    echo(1)
}
",
        "SFR-E0045",
    );
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_prints_defaults_and_built_in_impls() {
    let src = "\
trait Greet {
    name(self: &Self) -> string
    hi(self: &Self) -> string {
        return \"hi \" + self.name()
    }
}

impl Greet for int {
    name(self: &int) -> string {
        return to_string(self)
    }
}

main {
    echo(7.hi())
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(formatted, src);
    assert_run(src, "hi 7\n");
}
