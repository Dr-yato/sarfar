//! v0.25: function values. `fn(params) -> type { ... }` closures, function
//! types `fn(int) -> int`, named functions passed as values, and the
//! prelude's `map`, `filter`, `fold`, `any`, and `all`.

use sarfarc::{check_source, format_source, render_human, run_source, type_at};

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

// ---------------------------------------------------------------- closures

#[test]
fn a_closure_can_be_bound_and_called() {
    assert_run(
        "\
main {
    double := fn(n: int) -> int { n * 2 }
    echo(double(4))
    echo(double(double(1)))
}
",
        "8\n4\n",
    );
}

#[test]
fn a_closure_body_may_run_statements_and_return_early() {
    assert_run(
        "\
main {
    sign := fn(n: int) -> string {
        if n < 0 {
            return \"negative\"
        }
        word := if n == 0 { \"zero\" } else { \"positive\" }
        word
    }
    echo(sign(-3))
    echo(sign(0))
    echo(sign(9))
}
",
        "negative\nzero\npositive\n",
    );
}

#[test]
fn a_closure_body_may_end_in_an_if_or_a_match() {
    assert_run(
        "\
main {
    abs := fn(n: int) -> int {
        if n < 0 { -n } else { n }
    }
    size := fn(o: Option[int]) -> int {
        match o {
            Some(value) { value }
            None { 0 }
        }
    }
    echo(abs(-4))
    echo(size(Option.Some(value: 3)))
    echo(size(Option.None))
}
",
        "4\n3\n0\n",
    );
}

#[test]
fn a_closure_can_be_called_right_away() {
    assert_run(
        "main {\n    echo(fn(a: int, b: int) -> int { a * b }(6, 7))\n}\n",
        "42\n",
    );
}

#[test]
fn question_mark_inside_a_closure_returns_from_the_closure() {
    assert_run(
        "\
main {
    twice := fn(text: string) -> Result[int, string] {
        n := parse_int(text)?
        Result.Ok(value: n * 2)
    }
    echo(twice(\"21\"))
    echo(twice(\"x\").is_err())
    echo(\"still running\")
}
",
        "Result.Ok(value: 42)\ntrue\nstill running\n",
    );
}

// ---------------------------------------------------------------- captures

#[test]
fn a_closure_captures_the_values_it_uses() {
    assert_run(
        "\
main {
    k := 10
    greeting := \"hi\"
    add_k := fn(n: int) -> int { n + k }
    greet := fn(name: string) -> string { greeting + \", \" + name }
    echo(add_k(5))
    echo(greet(\"ada\"))
    echo(k)
}
",
        "15\nhi, ada\n10\n",
    );
}

#[test]
fn a_capture_is_a_copy_taken_when_the_closure_is_made() {
    assert_run(
        "\
main {
    mut count := 1
    show := fn() -> int { count }
    count = 5
    echo(show())
    echo(count)
}
",
        "1\n5\n",
    );
}

#[test]
fn each_call_gets_its_own_copy_of_the_captures() {
    // The body moves its captured string out; the next call has it again.
    assert_run(
        "\
take(s: string) -> string {
    return s + \"!\"
}

main {
    word := \"hey\"
    shout := fn() -> string { take(word) }
    echo(shout())
    echo(shout())
}
",
        "hey!\nhey!\n",
    );
}

#[test]
fn capturing_a_value_that_is_not_copied_moves_it() {
    assert_static(
        "\
main {
    names := [\"ada\"]
    f := fn() -> [string] { names }
    echo(names)
    echo(f())
}
",
        "SFR-E0028",
    );
    assert_run(
        "\
main {
    names := [\"ada\"]
    copy := clone(names)
    f := fn() -> [string] { copy }
    echo(names)
    echo(f())
}
",
        "[\"ada\"]\n[\"ada\"]\n",
    );
}

#[test]
fn a_closure_made_in_a_loop_captures_that_iterations_value() {
    assert_run(
        "\
main {
    mut fs: [fn() -> string] := []
    for w in [\"a\", \"b\", \"c\"] {
        push(&mut fs, fn() -> string { w + w })
    }
    for f in fs {
        echo(f())
    }
}
",
        "aa\nbb\ncc\n",
    );
}

#[test]
fn capturing_an_outer_value_inside_a_loop_is_sfr_e0030() {
    assert_static(
        "\
main {
    s := [\"x\"]
    repeat 2 {
        f := fn() -> [string] { s }
        echo(f())
    }
}
",
        "SFR-E0030",
    );
}

#[test]
fn nested_closures_capture_through_each_level() {
    assert_run(
        "\
main {
    base := 100
    adder := fn(a: int) -> fn(int) -> int {
        fn(b: int) -> int { base + a + b }
    }
    add5 := adder(5)
    echo(add5(1))
    echo(adder(0)(0))
}
",
        "106\n100\n",
    );
}

#[test]
fn assigning_a_captured_variable_is_sfr_e0012_or_e0088() {
    // Not `mut`: the closure cannot change it.
    assert_static(
        "\
main {
    total := 0
    add := fn(n: int) -> int {
        total = total + n
        total
    }
    echo(add(1))
}
",
        "SFR-E0012",
    );
    // `mut`, but the closure is kept, so it cannot hold the loan (v0.62).
    assert_static(
        "\
main {
    mut total := 0
    add := fn(n: int) -> int {
        total = total + n
        total
    }
    echo(add(1))
}
",
        "SFR-E0088",
    );
}

#[test]
fn mutably_borrowing_a_captured_variable_is_sfr_e0033_or_e0088() {
    assert_static(
        "\
main {
    xs := [1]
    grow := fn(n: int) -> int { push(&mut xs, n) }
    echo(grow(2))
}
",
        "SFR-E0033",
    );
    assert_static(
        "\
main {
    mut xs := [1]
    grow := fn(n: int) -> int { push(&mut xs, n) }
    echo(grow(2))
}
",
        "SFR-E0088",
    );
}

#[test]
fn a_closure_cannot_capture_a_borrow() {
    assert_static(
        "\
count_above(xs: &[int], limit: int) -> fn(int) -> bool {
    return fn(n: int) -> bool { len(xs) > n }
}

main {
    echo(1)
}
",
        "SFR-E0060",
    );
    assert_static(
        "\
main {
    xs := [1, 2]
    r := &xs
    f := fn() -> int { len(r) }
    echo(f())
}
",
        "SFR-E0060",
    );
    assert_static(
        "\
main {
    mut xs := [1, 2]
    for x in &mut xs {
        f := fn() -> int { x }
        echo(f())
    }
}
",
        "SFR-E0060",
    );
}

#[test]
fn self_in_a_method_cannot_be_captured_but_a_copy_of_a_field_can() {
    assert_static(
        "\
struct Scale {
    by: int
}

impl Scale {
    apply(self: &Scale) -> fn(int) -> int {
        return fn(n: int) -> int { n * self.by }
    }
}

main {
    echo(1)
}
",
        "SFR-E0060",
    );
    assert_run(
        "\
struct Scale {
    by: int
}

impl Scale {
    apply(self: &Scale) -> fn(int) -> int {
        by := self.by
        return fn(n: int) -> int { n * by }
    }
}

main {
    s := Scale(by: 3)
    triple := s.apply()
    echo(triple(5))
}
",
        "15\n",
    );
}

#[test]
fn a_capture_and_a_borrow_of_the_same_value_in_one_call_conflict() {
    assert_static(
        "\
apply(xs: &[int], f: fn() -> int) -> int {
    return f()
}

main {
    xs := [1, 2]
    echo(apply(&xs, fn() -> int { len(xs) }))
}
",
        "SFR-E0035",
    );
}

#[test]
fn break_cannot_leave_a_closure() {
    assert_static(
        "\
main {
    while true {
        f := fn() -> int {
            break
            1
        }
        echo(f())
    }
}
",
        "SFR-E0038",
    );
}

// ---------------------------------------------------------------- function types

#[test]
fn a_named_function_is_a_value() {
    assert_run(
        "\
inc(n: int) -> int {
    return n + 1
}

apply(f: fn(int) -> int, x: int) -> int {
    return f(x)
}

twice(f: fn(int) -> int) -> fn(int) -> int {
    return fn(x: int) -> int { f(f(x)) }
}

main {
    echo(apply(inc, 1))
    add2 := twice(inc)
    echo(add2(10))
    echo(twice(twice(inc))(0))
}
",
        "2\n12\n4\n",
    );
}

#[test]
fn a_local_function_value_shadows_a_function_of_the_same_name() {
    assert_run(
        "\
double(n: int) -> int {
    return n * 2
}

main {
    echo(double(5))
    {
        double := fn(n: int) -> int { n * 100 }
        echo(double(5))
    }
    len := fn(s: string) -> int { 0 }
    echo(len(\"abc\"))
}
",
        "10\n500\n0\n",
    );
}

#[test]
fn function_values_live_in_arrays_maps_structs_and_enums() {
    assert_run(
        "\
struct Button {
    label: string,
    on_press: fn(int) -> string
}

enum Handler {
    Run(action: fn(int) -> int),
    Skip
}

main {
    ops: Map[string, fn(int, int) -> int] := {
        \"add\": fn(a: int, b: int) -> int { a + b },
        \"mul\": fn(a: int, b: int) -> int { a * b }
    }
    for name in ops.keys() {
        op := ops.get(clone(name)).unwrap_or(fn(a: int, b: int) -> int { 0 })
        echo(\"{name}: {op(3, 4)}\")
    }
    b := Button(label: \"ok\", on_press: fn(times: int) -> string { \"pressed {times}\" })
    echo(b.on_press(2))
    echo(b.label)
    steps := [fn(n: int) -> int { n + 1 }, fn(n: int) -> int { n * 10 }]
    mut x := 1
    for step in &steps {
        x = step(x)
    }
    echo(x)
    echo(steps[1](7))
    h := Handler.Run(action: fn(n: int) -> int { -n })
    match h {
        Run(action) {
            echo(action(5))
        }
        Skip {
            echo(\"skip\")
        }
    }
}
",
        "add: 7\nmul: 12\npressed 2\nok\n20\n70\n-5\n",
    );
}

#[test]
fn function_values_are_copied_not_moved() {
    assert_run(
        "\
main {
    f := fn(n: int) -> int { n + 1 }
    g := f
    fs := [f, g]
    echo(f(1))
    echo(g(2))
    echo(len(fs))
}
",
        "2\n3\n2\n",
    );
}

#[test]
fn function_values_take_borrows_like_functions_do() {
    assert_run(
        "\
main {
    total := fn(xs: &[int]) -> int {
        mut sum := 0
        for x in &xs {
            sum = sum + x
        }
        sum
    }
    add_one := fn(xs: &mut [int]) -> int { push(&mut xs, 1) }
    mut nums := [1, 2, 3]
    echo(total(&nums))
    add_one(&mut nums)
    echo(nums)
}
",
        "6\n[1, 2, 3, 1]\n",
    );
}

#[test]
fn generic_functions_take_function_values() {
    assert_run(
        "\
apply_twice[T](f: fn(T) -> T, x: T) -> T {
    return f(f(x))
}

compose[A, B, C](f: fn(A) -> B, g: fn(B) -> C) -> fn(A) -> C {
    return fn(a: A) -> C { g(f(a)) }
}

main {
    echo(apply_twice(fn(s: string) -> string { s + s }, \"ab\"))
    echo(apply_twice(fn(n: int) -> int { n * 3 }, 1))
    describe := compose(fn(n: int) -> int { n * n }, fn(n: int) -> string { \"square is {n}\" })
    echo(describe(9))
}
",
        "abababab\n9\nsquare is 81\n",
    );
}

#[test]
fn echo_prints_a_function_value_as_fn() {
    assert_run(
        "\
inc(n: int) -> int {
    return n + 1
}

main {
    f := fn(n: int) -> int { n }
    echo(f)
    echo(inc)
    echo(to_string([f]))
}
",
        "<fn>\n<fn inc>\n[<fn>]\n",
    );
}

#[test]
fn hover_knows_the_type_of_a_function_value() {
    let src = "main {\n    double := fn(n: int) -> int { n * 2 }\n    echo(double(2))\n}\n";
    let (_, ty) = type_at("test.sfr", src, 2, 15).expect("a type at the closure");
    assert_eq!(ty, "fn(int) -> int");
}

// ---------------------------------------------------------------- the prelude

#[test]
fn map_filter_and_fold_work_on_borrowed_arrays() {
    assert_run(
        "\
main {
    nums := [1, 2, 3, 4, 5]
    echo(map(&nums, fn(n: int) -> int { n * n }))
    echo(filter(&nums, fn(n: int) -> bool { n % 2 == 1 }))
    echo(fold(&nums, 0, fn(sum: int, n: int) -> int { sum + n }))
    echo(any(&nums, fn(n: int) -> bool { n > 4 }))
    echo(all(&nums, fn(n: int) -> bool { n > 1 }))
    words := map(&nums, fn(n: int) -> string { \"#{n}\" })
    echo(fold(&words, \"\", fn(acc: string, w: string) -> string { acc + w }))
    echo(nums)
}
",
        "[1, 4, 9, 16, 25]\n[1, 3, 5]\n15\ntrue\nfalse\n#1#2#3#4#5\n[1, 2, 3, 4, 5]\n",
    );
}

#[test]
fn the_prelude_functions_take_named_functions_too() {
    assert_run(
        "\
is_even(n: int) -> bool {
    return n % 2 == 0
}

main {
    nums := [1, 2, 3, 4]
    echo(filter(&nums, is_even))
    names := [\"ada\", \"linus\"]
    echo(map(&names, upper_first))
}

upper_first(s: string) -> string {
    letters := chars(s)
    return upper(letters[0]) + join(slice(letters, 1, len(letters)), \"\")
}
",
        "[2, 4]\n[\"Ada\", \"Linus\"]\n",
    );
}

#[test]
fn a_program_cannot_declare_its_own_map_and_filter() {
    // Until v0.73 a program's `map` replaced the prelude's. Since v0.74 the
    // names of the prelude's functions are reserved (SFR-E0007): a contract
    // clause that calls `map` or `all` means the prelude's.
    for (source, names) in [
        (
            "map(n: int) -> int {\n    return n + 1\n}\n\nfilter(n: int) -> int {\n    return n - 1\n}\n\nmain {\n    echo(map(1))\n    echo(filter(1))\n}\n",
            &[("map", "a function of the prelude"), ("filter", "a function of the prelude")][..],
        ),
    ] {
        let diags = sarfarc::check_source("test.sfr", source).diagnostics;
        let found: Vec<(&str, String)> = diags
            .iter()
            .map(|d| (d.id.as_str(), d.message.clone()))
            .collect();
        let wanted: Vec<(&str, String)> = names
            .iter()
            .map(|(name, what)| {
                (
                    "SFR-E0007",
                    format!("`{name}` is {what}, and a program cannot declare a function of that name"),
                )
            })
            .collect();
        assert_eq!(found, wanted, "{source}");
        for (d, (name, _)) in diags.iter().zip(names) {
            let fix = d.suggested_fix.as_deref().unwrap_or_default();
            assert!(fix.contains(&format!("`{name}_of`")), "{fix}");
        }
        let ran = sarfarc::run_source("test.sfr", source);
        assert!(!ran.ok);
        assert_eq!(ran.stdout, "");
    }
}

// ---------------------------------------------------------------- static errors

#[test]
fn calling_something_that_is_not_a_function_is_sfr_e0010() {
    assert_static("main {\n    x := 1\n    echo(x(2))\n}\n", "SFR-E0010");
    assert_static(
        "main {\n    xs := [1]\n    echo(xs[0](2))\n}\n",
        "SFR-E0010",
    );
}

#[test]
fn a_function_value_takes_exactly_its_arguments() {
    assert_static(
        "main {\n    f := fn(a: int) -> int { a }\n    echo(f(1, 2))\n}\n",
        "SFR-E0009",
    );
    assert_static(
        "main {\n    f := fn(a: int) -> int { a }\n    echo(f(\"one\"))\n}\n",
        "SFR-E0008",
    );
}

#[test]
fn a_closure_value_must_match_its_return_type() {
    assert_static(
        "main {\n    f := fn(a: int) -> string { a }\n    echo(f(1))\n}\n",
        "SFR-E0008",
    );
    assert_static(
        "\
main {
    f: fn(int) -> int := fn(a: int) -> bool { a > 0 }
    echo(f(1))
}
",
        "SFR-E0008",
    );
}

#[test]
fn a_closure_without_a_value_is_sfr_e0015() {
    assert_static(
        "\
main {
    f := fn(a: int) -> int {
        echo(a)
    }
    echo(f(1))
}
",
        "SFR-E0015",
    );
}

#[test]
fn a_closure_parameter_cannot_be_assigned() {
    assert_static(
        "main {\n    f := fn(a: int) -> int {\n        a = 2\n        a\n    }\n    echo(f(1))\n}\n",
        "SFR-E0012",
    );
}

#[test]
fn a_generic_function_cannot_be_used_as_a_value() {
    assert_static(
        "\
same[T](x: T) -> T {
    return x
}

main {
    f := same
    echo(1)
}
",
        "SFR-E0010",
    );
}

#[test]
fn a_built_in_cannot_be_used_as_a_value() {
    assert_static("main {\n    f := len\n    echo(1)\n}\n", "SFR-E0010");
}

#[test]
fn a_function_type_cannot_return_a_borrow() {
    assert_static(
        "\
first(xs: &[int]) -> &int {
    return &xs[0]
}

main {
    f := first
    echo(1)
}
",
        "SFR-E0031",
    );
    assert_static(
        "\
apply(f: fn(&[int]) -> &int) -> int {
    return 1
}

main {
    echo(1)
}
",
        "SFR-E0031",
    );
}

#[test]
fn function_values_cannot_be_compared() {
    assert_static(
        "main {\n    f := fn(a: int) -> int { a }\n    echo(f == f)\n}\n",
        "SFR-E0008",
    );
    assert_static(
        "main {\n    f := fn(a: int) -> int { a }\n    assert_eq(f, f)\n}\n",
        "SFR-E0008",
    );
}

#[test]
fn fn_is_a_reserved_word() {
    assert_static("main {\n    fn := 1\n    echo(fn)\n}\n", "SFR-E0005");
}

// ---------------------------------------------------------------- formatter

#[test]
fn the_formatter_prints_closures_and_function_types() {
    let src = "\
apply(f:fn(int)->int,x:int)->int {
    return f(x)
}

main {
    short := fn(n:int)->int{n*2}
    long := fn(n: int) -> string {
        if n < 0 {
            return \"neg\"
        }
        \"pos\"
    }
    fs: [fn( int ) -> int] := [short]
    echo(apply(fn(a: int) -> int { a }, 1))
}
";
    let formatted = format_source("test.sfr", src).unwrap();
    assert_eq!(
        formatted,
        "\
apply(f: fn(int) -> int, x: int) -> int {
    return f(x)
}

main {
    short := fn(n: int) -> int { n * 2 }
    long := fn(n: int) -> string {
        if n < 0 {
            return \"neg\"
        }
        \"pos\"
    }
    fs: [fn(int) -> int] := [short]
    echo(apply(fn(a: int) -> int { a }, 1))
}
"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert!(run_source("test.sfr", &formatted).ok);
}

#[test]
fn a_program_cannot_redefine_a_built_in_the_prelude_calls() {
    // `map` uses `push`. Until v0.73 a program's own `push` took the name in
    // the program and the prelude kept the built-in; since v0.74 the program
    // cannot declare one at all (SFR-E0007).
    for (source, names) in [
        (
            "push(a: int, b: int) -> int {\n    return a + b\n}\n\nmain {\n    xs := [1, 2]\n    echo(map(&xs, fn(x: int) -> int { x * 2 }))\n    echo(push(1, 2))\n}\n",
            &[("push", "a built-in function")][..],
        ),
    ] {
        let diags = sarfarc::check_source("test.sfr", source).diagnostics;
        let found: Vec<(&str, String)> = diags
            .iter()
            .map(|d| (d.id.as_str(), d.message.clone()))
            .collect();
        let wanted: Vec<(&str, String)> = names
            .iter()
            .map(|(name, what)| {
                (
                    "SFR-E0007",
                    format!("`{name}` is {what}, and a program cannot declare a function of that name"),
                )
            })
            .collect();
        assert_eq!(found, wanted, "{source}");
        for (d, (name, _)) in diags.iter().zip(names) {
            let fix = d.suggested_fix.as_deref().unwrap_or_default();
            assert!(fix.contains(&format!("`{name}_of`")), "{fix}");
        }
        let ran = sarfarc::run_source("test.sfr", source);
        assert!(!ran.ok);
        assert_eq!(ran.stdout, "");
    }
}

#[test]
fn closures_inside_bounded_generic_functions_are_specialised_too() {
    assert_run(
        "\
trait Area {
    area(self: &Self) -> int
}

struct Square {
    side: int
}

struct Rect {
    w: int,
    h: int
}

impl Area for Square {
    area(self: &Square) -> int {
        return self.side * self.side
    }
}

impl Area for Rect {
    area(self: &Rect) -> int {
        return self.w * self.h
    }
}

total[T: Area](shapes: &[T]) -> int {
    return fold(&shapes, 0, fn(sum: int, s: T) -> int { sum + s.area() })
}

main {
    squares := [Square(side: 2), Square(side: 3)]
    rects := [Rect(w: 1, h: 5)]
    echo(total(&squares))
    echo(total(&rects))
}
",
        "13\n5\n",
    );
}

#[test]
fn a_closure_can_call_itself_through_a_named_function() {
    assert_run(
        "\
fib(n: int) -> int {
    return if n < 2 { n } else { fib(n - 1) + fib(n - 2) }
}

main {
    nums := [1, 5, 10]
    echo(map(&nums, fib))
    memo := fn(n: int) -> int { fib(n) * 2 }
    echo(memo(10))
}
",
        "[1, 5, 55]\n110\n",
    );
}

#[test]
fn hover_inside_a_closure_body_sees_its_parameters() {
    let src = "main {\n    f := fn(word: string) -> int { len(word) }\n    echo(f(\"ab\"))\n}\n";
    let (_, ty) = type_at("test.sfr", src, 2, 41).expect("a type at `word`");
    assert_eq!(ty, "string");
}
