//! v0.62: closures that change what they capture. A closure written
//! straight as an argument of a call may assign a `mut` local of the code
//! around it, or lend it as `&mut`, when the function called only calls
//! that parameter. The closure then holds a `&mut` loan of the local for
//! that call. Keeping such a closure is `SFR-E0088`, and two of them
//! changing one local in one call is `SFR-E0089`.

use sarfarc::{
    check_source, format_source, references_at, rename_at, render_human, run_source,
    run_source_with, Category, RunOptions,
};

fn assert_run(src: &str, expected: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        report.ok,
        "expected success, got\n{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected);
}

/// The ids `check` reports, and that `run` stops before the program starts.
fn ids(src: &str) -> Vec<String> {
    let report = check_source("test.sfr", src);
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok, "expected a static error");
    assert_eq!(executed.stdout, "");
    report.diagnostics.iter().map(|d| d.id.clone()).collect()
}

fn only(src: &str, id: &str) -> sarfarc::Diagnostic {
    let report = check_source("test.sfr", src);
    assert_eq!(
        report.diagnostics.len(),
        1,
        "expected one {id}, got\n{}",
        render_human(&report.diagnostics)
    );
    let d = report.diagnostics[0].clone();
    assert_eq!(d.id, id, "{}", render_human(&report.diagnostics));
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert_eq!(executed.stdout, "");
    d
}

// ---------------------------------------------------------------- accepted

#[test]
fn a_closure_passed_to_count_adds_to_a_local() {
    assert_run(
        "\
main {
    xs := [1, 2, 3, 4]
    mut total := 0
    big := count(&xs, fn(x) {
        total = total + x
        x > 2
    })
    echo(big)
    echo(total)
}
",
        "2\n10\n",
    );
}

#[test]
fn sort_by_counts_its_comparisons() {
    assert_run(
        "\
main {
    mut xs := [3, 1, 2]
    mut compared := 0
    sort_by(&mut xs, fn(a, b) {
        compared = compared + 1
        a < b
    })
    echo(xs)
    echo(compared > 0)
}
",
        "[1, 2, 3]\ntrue\n",
    );
}

#[test]
fn every_prelude_function_over_arrays_takes_a_changing_closure() {
    assert_run(
        "\
main {
    xs := [1, 2, 3]
    mut calls := 0
    doubled := map(&xs, fn(x) {
        calls = calls + 1
        x * 2
    })
    odd := filter(&xs, fn(x) {
        calls = calls + 1
        x % 2 == 1
    })
    sum := fold(&xs, 0, fn(acc, x) {
        calls = calls + 1
        acc + x
    })
    some := any(&xs, fn(x) {
        calls = calls + 1
        x == 2
    })
    every := all(&xs, fn(x) {
        calls = calls + 1
        x > 0
    })
    at := position(&xs, fn(x) {
        calls = calls + 1
        x == 3
    })
    echo(doubled)
    echo(odd)
    echo(sum)
    echo(some)
    echo(every)
    echo(at)
    echo(calls)
}
",
        "[2, 4, 6]\n[1, 3]\n6\ntrue\ntrue\nOption.Some(value: 2)\n17\n",
    );
}

#[test]
fn a_changing_closure_can_push_to_an_outer_array_and_assign_its_parts() {
    assert_run(
        "\
struct Tally {
    seen: int,
    last: int
}

main {
    words := [\"a\", \"bb\", \"ccc\"]
    mut lengths: [int] := []
    mut tally := Tally(seen: 0, last: 0)
    mut slots := [0, 0]
    n := count(&words, fn(w) {
        push(&mut lengths, len(w))
        tally.seen = tally.seen + 1
        tally.last = len(w)
        slots[len(w) % 2] = slots[len(w) % 2] + 1
        len(w) > 1
    })
    echo(n)
    echo(lengths)
    echo(tally)
    echo(slots)
}
",
        "2\n[1, 2, 3]\nTally(seen: 3, last: 3)\n[1, 2]\n",
    );
}

#[test]
fn a_method_of_an_option_takes_a_changing_closure() {
    assert_run(
        "\
main {
    mut seen := 0
    o := Option.Some(value: 41)
    p := o.map(fn(n) {
        seen = seen + n
        n + 1
    })
    echo(p)
    echo(seen)
}
",
        "Option.Some(value: 42)\n41\n",
    );
}

#[test]
fn a_function_that_only_calls_or_passes_on_its_parameter_takes_one() {
    // `walk` calls `f` and passes it to itself: recursion keeps the loan
    // inside the call, and every write lands in `total`.
    assert_run(
        "\
walk(f: fn(int) -> int, n: int) -> int {
    if n == 0 {
        return 0
    }
    return f(n) + walk(f, n - 1)
}

twice(f: fn(int) -> int) -> int {
    return walk(f, 2)
}

main {
    mut total := 0
    mut calls := 0
    r := walk(fn(n) {
        total = total + n
        calls = calls + 1
        n
    }, 100)
    echo(r)
    echo(total)
    echo(calls)
    echo(twice(fn(n) {
        total = total - n
        0
    }))
    echo(total)
}
",
        "5050\n5050\n100\n0\n5047\n",
    );
}

#[test]
fn a_changing_closure_in_a_loop_gets_a_new_loan_each_time() {
    assert_run(
        "\
main {
    xs := [1, 2]
    mut total := 0
    for i in 1..=3 {
        n := count(&xs, fn(x) {
            total = total + x * i
            true
        })
        echo(\"{i}: {n} {total}\")
    }
    mut rounds := 0
    while rounds < 2 {
        n := count(&xs, fn(x) {
            rounds = rounds + 1
            false
        })
    }
    echo(rounds)
}
",
        "1: 2 3\n2: 2 9\n3: 2 18\n2\n",
    );
}

#[test]
fn nested_closures_change_the_same_local() {
    assert_run(
        "\
main {
    rows := [[1, 2], [3]]
    mut total := 0
    mut cells := 0
    n := count(&rows, fn(row) {
        sum := fold(&row, 0, fn(acc, x) {
            cells = cells + 1
            total = total + x
            acc + x
        })
        sum > 2
    })
    echo(n)
    echo(total)
    echo(cells)
}
",
        "2\n6\n3\n",
    );
}

#[test]
fn a_stored_closure_may_change_its_own_locals_with_an_inner_one() {
    // `total` belongs to `sum_of`, not to the code around it, so `sum_of`
    // changes nothing it captured and may be stored.
    assert_run(
        "\
main {
    sum_of := fn(xs: [int]) -> int {
        mut total := 0
        n := count(&xs, fn(x) {
            total = total + x
            true
        })
        total
    }
    echo(sum_of([1, 2, 3]))
    echo(sum_of([10]))
}
",
        "6\n10\n",
    );
}

#[test]
fn a_changing_closure_reads_its_other_captures_as_copies() {
    assert_run(
        "\
main {
    label := \"n\"
    factor := 2
    mut log: [string] := []
    ones := [1, 2]
    n := count(&ones, fn(x) {
        push(&mut log, \"{label}{x * factor}\")
        true
    })
    echo(log)
}
",
        "[\"n2\", \"n4\"]\n",
    );
}

#[test]
fn a_changing_closure_can_loop_over_its_capture_in_place() {
    assert_run(
        "\
main {
    mut xs := [1, 2, 3]
    ks := [10, 20]
    n := count(&ks, fn(k) {
        for v in &mut xs {
            v = v + k
        }
        true
    })
    echo(xs)
}
",
        "[31, 32, 33]\n",
    );
}

#[test]
fn a_changing_closure_runs_under_the_step_limit() {
    let src = "\
main {
    xs := [1, 2, 3]
    mut total := 0
    while true {
        n := count(&xs, fn(x) {
            total = total + x
            true
        })
    }
}
";
    let options = RunOptions {
        max_steps: Some(5000),
        ..RunOptions::default()
    };
    let report = run_source_with("spin.sfr", src, &options);
    assert!(!report.ok);
    assert_eq!(report.diagnostics[0].id, "SFR-E0064", "{report:?}");
    assert_eq!(report.diagnostics[0].category, Category::Runtime);
}

#[test]
fn the_formatter_keeps_changing_closures_as_written() {
    let src = "\
main {
    xs := [1, 2, 3]
    mut total := 0
    n := count(&xs, fn(x) {
        total = total + x
        x > 1
    })
    echo(total)
}
";
    assert_eq!(format_source("test.sfr", src).unwrap(), src);
}

#[test]
fn references_and_rename_include_writes_inside_the_closure() {
    let src = "\
main {
    xs := [1, 2, 3]
    mut total := 0
    n := count(&xs, fn(x) {
        total = total + x
        x > 1
    })
    echo(total)
}
";
    // From the declaration: itself, the write and the read inside the
    // closure, and the use after it.
    let found = references_at("main.sfr", src, 3, 9, true, &[]);
    let mut at: Vec<(u32, u32)> = found
        .iter()
        .map(|l| (l.span.start.line, l.span.start.column))
        .collect();
    at.sort_unstable();
    assert_eq!(at, vec![(3, 9), (5, 9), (5, 17), (8, 10)]);
    // From the write inside the closure: the same places.
    let from_write = references_at("main.sfr", src, 5, 9, true, &[]);
    assert_eq!(from_write.len(), 4);
    let edits = rename_at("main.sfr", src, 5, 9, "sum", &[]).unwrap();
    assert_eq!(edits.len(), 4);
    let mut renamed = src.to_string();
    let mut sorted: Vec<_> = edits.iter().collect();
    sorted.sort_by_key(|e| std::cmp::Reverse((e.span.start.line, e.span.start.column)));
    for edit in sorted {
        let line_start: usize = renamed
            .split_inclusive('\n')
            .take(edit.span.start.line as usize - 1)
            .map(str::len)
            .sum();
        let from = line_start + edit.span.start.column as usize - 1;
        let to = line_start + edit.span.end.column as usize - 1;
        renamed.replace_range(from..to, &edit.new_text);
    }
    assert_eq!(renamed, src.replace("total", "sum"));
    assert_run(&renamed, "6\n");
}

// ---------------------------------------------------------------- SFR-E0088

#[test]
fn keeping_a_changing_closure_in_a_local_is_sfr_e0088() {
    let d = only(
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
    assert_eq!(d.category, Category::Ownership);
    assert_eq!(d.span.start.line, 3);
    assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0088");
    assert!(d.message.contains("`total`"), "{}", d.message);
    let fix = d.suggested_fix.unwrap();
    assert!(fix.contains("for"), "{fix}");
    assert!(fix.contains("&mut total"), "{fix}");
}

#[test]
fn lending_a_capture_as_mut_in_a_kept_closure_is_sfr_e0088() {
    only(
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
fn returning_or_storing_a_changing_closure_is_sfr_e0088() {
    // Returned from the function that owns the local.
    only(
        "\
counter() -> fn() -> int {
    mut n := 0
    return fn() {
        n = n + 1
        n
    }
}

main {
    echo(counter()())
}
",
        "SFR-E0088",
    );
    // In a struct field, an array, a map, and a tuple.
    for keep in [
        "b := Button(on_press: fn(x) {\n        hits = hits + x\n        hits\n    })",
        "fs: [fn(int) -> int] := [fn(x) {\n        hits = hits + x\n        hits\n    }]",
        "m: Map[string, fn(int) -> int] := {\"a\": fn(x) {\n        hits = hits + x\n        hits\n    }}",
    ] {
        let src = format!(
            "struct Button {{\n    on_press: fn(int) -> int\n}}\n\nmain {{\n    mut hits := 0\n    {keep}\n    echo(hits)\n}}\n"
        );
        only(&src, "SFR-E0088");
    }
}

#[test]
fn calling_a_changing_closure_where_it_is_written_is_sfr_e0088() {
    // Only an argument of a call may change a capture.
    only(
        "\
main {
    mut n := 0
    echo(fn() {
        n = n + 1
        n
    }())
}
",
        "SFR-E0088",
    );
}

#[test]
fn a_function_that_keeps_its_parameter_cannot_take_a_changing_closure() {
    // `keep` returns `f`, `store` puts it in a struct, `wrap` captures it
    // in a closure, `pass` hands it to a function value, `again` to itself
    // as an argument, `id` takes any `T`, and `relay` passes it on to `keep`.
    let header = "\
struct Holder {
    f: fn(int) -> int
}

keep(f: fn(int) -> int) -> fn(int) -> int {
    return f
}

store(f: fn(int) -> int) -> int {
    h := Holder(f: f)
    return 0
}

wrap(f: fn(int) -> int) -> int {
    g := fn(x: int) -> int { f(x) }
    return g(1)
}

pass(f: fn(int) -> int, g: fn(fn(int) -> int) -> int) -> int {
    return g(f)
}

again(f: fn(fn(int) -> int) -> int) -> int {
    return f(fn(x: int) -> int { x })
}

id[T](x: T) -> T {
    return x
}

relay(f: fn(int) -> int) -> int {
    k := keep(f)
    return k(1)
}

bound(f: fn(int) -> int) -> int {
    g := f
    return g(1)
}
";
    for (call, name) in [
        ("keep(fn(x) {\n        n = n + x\n        n\n    })", "keep"),
        (
            "store(fn(x) {\n        n = n + x\n        n\n    })",
            "store",
        ),
        ("wrap(fn(x) {\n        n = n + x\n        n\n    })", "wrap"),
        (
            "pass(fn(x) {\n        n = n + x\n        n\n    }, fn(h) { h(1) })",
            "pass",
        ),
        (
            "relay(fn(x) {\n        n = n + x\n        n\n    })",
            "relay",
        ),
        (
            "bound(fn(x) {\n        n = n + x\n        n\n    })",
            "bound",
        ),
    ] {
        let src = format!("{header}\nmain {{\n    mut n := 0\n    r := {call}\n    echo(n)\n}}\n");
        let d = only(&src, "SFR-E0088");
        assert!(
            d.message.contains(&format!("`{name}`")),
            "{name}: {}",
            d.message
        );
    }
    // A generic parameter is not a function type: `id` could keep it.
    let src = format!(
        "{header}\nmain {{\n    mut n := 0\n    g := id(fn(x: int) -> int {{\n        n = n + x\n        n\n    }})\n    echo(n)\n}}\n"
    );
    only(&src, "SFR-E0088");
}

#[test]
fn a_function_value_cannot_take_a_changing_closure() {
    only(
        "\
main {
    mut n := 0
    apply := fn(f: fn(int) -> int) -> int { f(1) }
    echo(apply(fn(x) {
        n = n + x
        n
    }))
}
",
        "SFR-E0088",
    );
}

#[test]
fn a_changing_closure_inside_a_changing_closure_that_is_kept_is_sfr_e0088() {
    let found = ids("\
main {
    mut n := 0
    xs := [1]
    f := fn() -> int {
        count(&xs, fn(x) {
            n = n + x
            true
        })
    }
    echo(f())
}
");
    assert_eq!(found, vec!["SFR-E0088".to_string()]);
}

// ---------------------------------------------------------------- SFR-E0089

#[test]
fn two_closures_changing_one_local_in_one_call_is_sfr_e0089() {
    let d = only(
        "\
both(f: fn(int) -> int, g: fn(int) -> int) -> int {
    return f(1) + g(2)
}

main {
    mut n := 0
    r := both(fn(x) {
        n = n + x
        n
    }, fn(x) {
        n = n * x
        n
    })
    echo(n)
}
",
        "SFR-E0089",
    );
    assert_eq!(d.category, Category::Ownership);
    assert_eq!(d.span.start.line, 10);
    assert_eq!(d.docs, "docs/diagnostics.md#sfr-e0089");
    assert!(d.message.contains("`n`"), "{}", d.message);
    assert!(d.suggested_fix.is_some());
    // Two different locals are fine.
    assert_run(
        "\
both(f: fn(int) -> int, g: fn(int) -> int) -> int {
    return f(1) + g(2)
}

main {
    mut a := 0
    mut b := 0
    r := both(fn(x) {
        a = a + x
        a
    }, fn(x) {
        b = b + x
        b
    })
    echo(\"{r} {a} {b}\")
}
",
        "3 1 2\n",
    );
}

// ---------------------------------------------------------------- other ids

#[test]
fn a_changed_capture_is_the_only_use_in_its_call() {
    // Lent, read, or copied into another closure by another argument.
    only(
        "\
pair(a: &[int], f: fn(int) -> bool) -> int {
    return 0
}

main {
    mut total: [int] := []
    r := pair(&total, fn(x) {
        push(&mut total, x)
        true
    })
    echo(total)
}
",
        "SFR-E0035",
    );
    only(
        "\
pair(a: int, f: fn(int) -> bool) -> int {
    return 0
}

main {
    mut n := 0
    r := pair(n, fn(x) {
        n = n + x
        true
    })
    echo(n)
}
",
        "SFR-E0035",
    );
    only(
        "\
pair(f: fn(int) -> bool, g: fn(int) -> bool) -> int {
    return 0
}

main {
    mut n := 0
    r := pair(fn(x) {
        n = n + x
        true
    }, fn(x) { x > n })
    echo(n)
}
",
        "SFR-E0035",
    );
}

#[test]
fn a_changing_closure_respects_loans_held_outside_the_call() {
    // A borrow local still in use.
    only(
        "\
main {
    mut xs := [1]
    r := &xs
    ones := [1]
    n := count(&ones, fn(x) {
        push(&mut xs, x)
        true
    })
    echo(r)
}
",
        "SFR-E0035",
    );
    // A loop over the local.
    only(
        "\
main {
    mut xs := [1, 2]
    for v in &xs {
        ones := [1]
        n := count(&ones, fn(x) {
            push(&mut xs, x)
            true
        })
    }
    echo(xs)
}
",
        "SFR-E0035",
    );
}

#[test]
fn a_changed_capture_cannot_be_moved_out_of_the_closure() {
    only(
        "\
take(s: [string]) -> int {
    return len([s][0])
}

main {
    mut s := [\"ab\"]
    ones := [1]
    n := count(&ones, fn(x) {
        push(&mut s, \"c\")
        take(s) > 0
    })
    echo(s)
}
",
        "SFR-E0034",
    );
}

#[test]
fn changing_an_immutable_capture_is_still_sfr_e0012() {
    let d = only(
        "\
main {
    total := 0
    ones := [1]
    n := count(&ones, fn(x) {
        total = total + x
        true
    })
    echo(total)
}
",
        "SFR-E0012",
    );
    let fix = d.suggested_fix.unwrap();
    assert!(fix.contains("mut total"), "{fix}");
    only(
        "\
main {
    xs := [1]
    ones := [1]
    n := count(&ones, fn(x) {
        push(&mut xs, x)
        true
    })
    echo(xs)
}
",
        "SFR-E0033",
    );
}

#[test]
fn a_borrow_still_cannot_be_captured_even_to_change_it() {
    only(
        "\
add_all(total: &mut int, xs: &[int]) -> int {
    n := count(&xs, fn(x) {
        total = total + x
        true
    })
    return total
}

main {
    mut t := 0
    xs := [1, 2]
    echo(add_all(&mut t, &xs))
}
",
        "SFR-E0060",
    );
}

#[test]
fn a_changed_capture_moved_into_a_closure_elsewhere_is_still_a_move() {
    // `log` is moved into `keep_log` first; the changing closure after it
    // is a use after move.
    only(
        "\
main {
    mut log: [int] := []
    keep_log := fn() -> int { len(log) }
    ones := [1]
    n := count(&ones, fn(x) {
        push(&mut log, x)
        true
    })
    echo(keep_log())
}
",
        "SFR-E0028",
    );
}

#[test]
fn a_trait_method_cannot_take_a_changing_closure() {
    // Through a bound and on a `dyn`, the implementation that runs is not
    // known here, and this one keeps the function.
    let src = "\
trait Runner {
    run(self: &Self, f: fn(int) -> int) -> fn(int) -> int
}

struct Keep {
    n: int
}

impl Runner for Keep {
    run(self: &Keep, f: fn(int) -> int) -> fn(int) -> int {
        return f
    }
}

go[T: Runner](r: &T) -> int {
    mut total := 0
    g := r.run(fn(x) {
        total = total + x
        total
    })
    return g(1)
}

main {
    k := Keep(n: 1)
    echo(go(&k))
    d: dyn Runner := Keep(n: 2)
    mut t := 0
    h := d.run(fn(x) {
        t = t + x
        t
    })
    echo(h(1))
}
";
    let report = check_source("test.sfr", src);
    let found: Vec<(&str, u32)> = report
        .diagnostics
        .iter()
        .map(|d| (d.id.as_str(), d.span.start.line))
        .collect();
    assert_eq!(found, vec![("SFR-E0088", 17), ("SFR-E0088", 29)]);
    assert!(report.diagnostics[0].message.contains("trait"));
    // A method of a type, called on a value of that type, is a declared
    // function like any other.
    assert_run(
        "\
struct Bag {
    items: [int]
}

impl Bag {
    visit(self: &Bag, f: fn(int) -> bool) -> int {
        return count(&self.items, f)
    }
}

main {
    bag := Bag(items: [4, 5, 6])
    mut sum := 0
    n := bag.visit(fn(x) {
        sum = sum + x
        x > 4
    })
    echo(\"{n} {sum}\")
}
",
        "2 15\n",
    );
}

#[test]
fn a_closure_cannot_change_the_array_its_call_walks() {
    // The classic way to break an iterator: `count` walks `xs` while the
    // closure would push to it.
    only(
        "\
main {
    mut xs := [1, 2]
    n := count(&xs, fn(x) {
        push(&mut xs, x)
        true
    })
    echo(xs)
}
",
        "SFR-E0035",
    );
    // And `sort_by` sorts `xs` in place while the closure would read it
    // (capturing `xs` moves it, so the later `echo` is a use after move).
    let found = ids("\
main {
    mut xs := [2, 1]
    mut seen := 0
    sort_by(&mut xs, fn(a, b) {
        seen = seen + len(xs)
        a < b
    })
    echo(xs)
}
");
    assert_eq!(found[0], "SFR-E0035");
}

// ------------------------------------------------- attacks at integration
//
// Added at integration: programs written to break rules 18 to 20, each
// refused with the first id shown. The full list, with the ones the
// builder's tests already cover, is in docs/v0.62-verification.md.

#[test]
fn attacks_on_the_call_only_rule_are_refused() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "a8_chain_result",
            "SFR-E0088",
            "// The chain keeps it by returning what a call-only-looking helper returns.\nid(f: fn(int) -> int) -> fn(int) -> int {\n    return f\n}\n\npass(f: fn(int) -> int) -> fn(int) -> int {\n    return id(f)\n}\n\nmain {\n    mut total := 0\n    g := pass(fn(x) {\n        total = total + x\n        total\n    })\n    echo(g(1))\n}\n",
        ),
        (
            "a9_if_value",
            "SFR-E0088",
            "keep(f: fn(int) -> int, g: fn(int) -> int) -> fn(int) -> int {\n    return if true { f } else { g }\n}\n\nmain {\n    mut total := 0\n    h := keep(fn(x) {\n        total = total + x\n        total\n    }, fn(x) { x })\n    echo(h(1))\n}\n",
        ),
        (
            "a11_push",
            "SFR-E0088",
            "keep(f: fn(int) -> int, out: &mut [fn(int) -> int]) -> int {\n    push(&mut out, f)\n    return 0\n}\n\nmain {\n    mut total := 0\n    mut fs: [fn(int) -> int] := []\n    keep(fn(x) {\n        total = total + x\n        total\n    }, &mut fs)\n    echo(fs[0](1))\n}\n",
        ),
        (
            "a12_assign_out",
            "SFR-E0088",
            "struct Holder {\n    f: fn(int) -> int\n}\n\nkeep(f: fn(int) -> int, h: &mut Holder) -> int {\n    h.f = f\n    return 0\n}\n\nmain {\n    mut total := 0\n    mut h := Holder(f: fn(x) { x })\n    keep(fn(x) {\n        total = total + x\n        total\n    }, &mut h)\n    echo((h.f)(1))\n}\n",
        ),
        (
            "a13_struct_update",
            "SFR-E0088",
            "struct Holder {\n    f: fn(int) -> int,\n    n: int\n}\n\nkeep(f: fn(int) -> int, base: Holder) -> Holder {\n    return Holder(f: f, ..base)\n}\n\nmain {\n    mut total := 0\n    h := keep(fn(x) {\n        total = total + x\n        total\n    }, Holder(f: fn(x) { x }, n: 1))\n    echo(h.n)\n}\n",
        ),
        (
            "b1_generic",
            "SFR-E0088",
            "keep[T](x: T) -> T {\n    return x\n}\n\npass(f: fn(int) -> int) -> fn(int) -> int {\n    return keep(f)\n}\n\nmain {\n    mut total := 0\n    g := pass(fn(x) {\n        total = total + x\n        total\n    })\n    echo(g(1))\n}\n",
        ),
        (
            "b6_dyn_inside",
            "SFR-E0088",
            "// The callee passes its parameter on to a dyn method.\ntrait Runner {\n    run(self: &Self, f: fn(int) -> int) -> int\n}\n\nstruct R {\n    n: int\n}\n\nimpl Runner for R {\n    run(self: &R, f: fn(int) -> int) -> int {\n        return f(self.n)\n    }\n}\n\npass(r: &dyn Runner, f: fn(int) -> int) -> int {\n    return r.run(f)\n}\n\nmain {\n    mut total := 0\n    r: dyn Runner := R(n: 1)\n    echo(pass(&r, fn(x) {\n        total = total + x\n        total\n    }))\n}\n",
        ),
        (
            "b8_method_value_keeps",
            "SFR-E0088",
            "// A method passes its parameter on through a method value.\nstruct K {\n    n: int\n}\n\nimpl K {\n    take(self: &K, f: fn(int) -> int) -> int {\n        return f(self.n)\n    }\n}\n\npass(k: &K, f: fn(int) -> int) -> int {\n    m := K.take\n    return m(&k, f)\n}\n\nmain {\n    mut total := 0\n    k := K(n: 1)\n    echo(pass(&k, fn(x) {\n        total = total + x\n        total\n    }))\n}\n",
        ),
        (
            "b9_trait_default",
            "SFR-E0088",
            "// A trait's default method that only calls `f`, overridden by an impl that keeps it.\nstruct Box {\n    f: fn(int) -> int\n}\n\ntrait Runner {\n    run(self: &Self, f: fn(int) -> int) -> int {\n        return f(1)\n    }\n}\n\nstruct R {\n    n: int\n}\n\nimpl Runner for R {\n    run(self: &R, f: fn(int) -> int) -> int {\n        b := Box(f: f)\n        return (b.f)(self.n)\n    }\n}\n\ngo[T: Runner](r: &T) -> int {\n    mut total := 0\n    return r.run(fn(x) {\n        total = total + x\n        total\n    })\n}\n\nmain {\n    r := R(n: 1)\n    echo(go(&r))\n}\n",
        ),
        (
            "b10_trait_default_dyn",
            "SFR-E0088",
            "trait Runner {\n    run(self: &Self, f: fn(int) -> int) -> int {\n        return f(1)\n    }\n}\n\nstruct R {\n    n: int\n}\n\nimpl Runner for R {\n}\n\nmain {\n    mut total := 0\n    r: dyn Runner := R(n: 1)\n    echo(r.run(fn(x) {\n        total = total + x\n        total\n    }))\n}\n",
        ),
        (
            "b12_static_override_keeps",
            "SFR-E0088",
            "struct Box {\n    f: fn(int) -> int\n}\n\ntrait Runner {\n    run(self: &Self, f: fn(int) -> int) -> int {\n        return f(1)\n    }\n}\n\nstruct R {\n    n: int\n}\n\nimpl Runner for R {\n    run(self: &R, f: fn(int) -> int) -> int {\n        b := Box(f: f)\n        return (b.f)(self.n)\n    }\n}\n\nmain {\n    mut total := 0\n    r := R(n: 1)\n    echo(r.run(fn(x) {\n        total = total + x\n        total\n    }))\n}\n",
        ),
        (
            "c2_capture_nested",
            "SFR-E0088",
            "wrap(f: fn(int) -> int) -> fn(int) -> fn(int) -> int {\n    return fn(a) { fn(b) { f(a + b) } }\n}\n\nmain {\n    mut total := 0\n    g := wrap(fn(x) {\n        total = total + x\n        total\n    })\n    echo(g(1)(2))\n}\n",
        ),
        (
            "c4_capture_passed",
            "SFR-E0088",
            "// Captured in a closure passed to a call-only helper: still a capture.\nrun(k: fn(int) -> int) -> int {\n    return k(1)\n}\n\npass(f: fn(int) -> int) -> int {\n    return run(fn(x) { f(x) })\n}\n\nmain {\n    mut total := 0\n    echo(pass(fn(x) {\n        total = total + x\n        total\n    }))\n    echo(total)\n}\n",
        ),
        (
            "c5_inner_local_kept",
            "SFR-E0088",
            "// A closure changes a local of the closure around it and is returned.\nmain {\n    make := fn() -> fn() -> int {\n        mut n := 0\n        inc := fn() -> int {\n            n = n + 1\n            n\n        }\n        inc\n    }\n    f := make()\n    echo(f())\n}\n",
        ),
        (
            "c7_nested_changing_kept",
            "SFR-E0088",
            "// Inner closure re-lends the outer closure's loan and is kept inside a call.\nkeep(f: fn(int) -> int) -> fn(int) -> int {\n    return f\n}\n\nrun(f: fn(int) -> int) -> int {\n    return f(1)\n}\n\nmain {\n    mut total := 0\n    echo(run(fn(x) {\n        g := keep(fn(y) {\n            total = total + y\n            total\n        })\n        g(x)\n    }))\n}\n",
        ),
        (
            "d1_mutual",
            "SFR-E0088",
            "ping(n: int, f: fn(int) -> int) -> fn(int) -> int {\n    if n == 0 {\n        return f\n    }\n    return pong(n - 1, f)\n}\n\npong(n: int, f: fn(int) -> int) -> fn(int) -> int {\n    return ping(n, f)\n}\n\nmain {\n    mut total := 0\n    g := ping(3, fn(x) {\n        total = total + x\n        total\n    })\n    echo(g(1))\n}\n",
        ),
        (
            "d2_mutual_keep_one",
            "SFR-E0088",
            "struct Box {\n    f: fn(int) -> int\n}\n\nping(n: int, f: fn(int) -> int) -> int {\n    if n == 0 {\n        return f(n)\n    }\n    return pong(n - 1, f)\n}\n\npong(n: int, f: fn(int) -> int) -> int {\n    b := Box(f: f)\n    return ping(n, b.f)\n}\n\nmain {\n    mut total := 0\n    echo(ping(3, fn(x) {\n        total = total + x\n        total\n    }))\n}\n",
        ),
        (
            "d6_closure_arg_calls_f",
            "SFR-E0088",
            "// The callee gives f a closure that calls f: re-entrancy through a capture.\napply(f: fn(int) -> int, g: fn(fn() -> int) -> int) -> int {\n    return g(fn() { f(1) })\n}\n\nmain {\n    mut total := 0\n    echo(apply(fn(x) {\n        total = total + x\n        total\n    }, fn(h) { h() }))\n}\n",
        ),
        (
            "e2_rebind",
            "SFR-E0088",
            "keep(f: fn(int) -> int) -> fn(int) -> int {\n    f := f\n    return f\n}\n\nmain {\n    mut total := 0\n    h := keep(fn(x) {\n        total = total + x\n        total\n    })\n    echo(h(1))\n}\n",
        ),
        (
            "e3_local_fn_shadows_declared",
            "SFR-E0088",
            "// A local function value named like a call-only declared function.\nrun(f: fn(int) -> int) -> int {\n    return f(1)\n}\n\npass(f: fn(int) -> int) -> fn(int) -> int {\n    run := fn(g: fn(int) -> int) -> fn(int) -> int { g }\n    return run(f)\n}\n\nmain {\n    mut total := 0\n    h := pass(fn(x) {\n        total = total + x\n        total\n    })\n    echo(h(1))\n}\n",
        ),
        (
            "e4_caller_local_shadows",
            "SFR-E0088",
            "// At the call site, a local function value named like a call-only function.\nrun(f: fn(int) -> int) -> int {\n    return f(1)\n}\n\nmain {\n    mut total := 0\n    run := fn(g: fn(int) -> int) -> int { g(1) }\n    echo(run(fn(x) {\n        total = total + x\n        total\n    }))\n}\n",
        ),
        (
            "e6_param_named_like_fn",
            "SFR-E0088",
            "// The parameter is named like a declared call-only function.\nrun(f: fn(int) -> int) -> int {\n    return f(1)\n}\n\nkeep(run: fn(int) -> int) -> fn(int) -> int {\n    x := run(1)\n    return run\n}\n\nmain {\n    mut total := 0\n    h := keep(fn(x) {\n        total = total + x\n        total\n    })\n    echo(h(1))\n}\n",
        ),
        (
            "f3_field",
            "SFR-E0035",
            "struct P {\n    x: int,\n    y: int\n}\n\nboth(r: &int, f: fn(int) -> int) -> int {\n    return f(1)\n}\n\nmain {\n    mut p := P(x: 1, y: 2)\n    echo(both(&p.x, fn(n) {\n        p.y = p.y + n\n        p.y\n    }))\n}\n",
        ),
        (
            "f4_whole_vs_field",
            "SFR-E0035",
            "struct P {\n    x: int,\n    y: int\n}\n\nboth(r: &P, f: fn(int) -> int) -> int {\n    return f(1)\n}\n\nmain {\n    mut p := P(x: 1, y: 2)\n    echo(both(&p, fn(n) {\n        p.x = n\n        n\n    }))\n}\n",
        ),
        (
            "f10_nested_call_arg",
            "SFR-E0035",
            "// The local is mentioned in a nested call inside another argument.\nrun(n: int, f: fn(int) -> int) -> int {\n    return f(n)\n}\n\nmain {\n    mut total := 5\n    echo(run(len([total]), fn(x) {\n        total = total + x\n        total\n    }))\n}\n",
        ),
        (
            // A function named like one of the prelude's that only calls
            // its closure: since v0.74 the name itself is refused, before
            // the move checker would refuse the closure (SFR-E0088).
            "h1_count_keeps",
            "SFR-E0007",
            "struct Holder {\n    f: fn(int) -> bool\n}\n\ncount(xs: &[int], f: fn(int) -> bool) -> Holder {\n    return Holder(f: f)\n}\n\nmain {\n    xs := [1, 2]\n    mut total := 0\n    h := count(&xs, fn(x) {\n        total = total + x\n        true\n    })\n    echo(1)\n}\n",
        ),
        (
            // A function named like one of the prelude's that only calls
            // its closure: since v0.74 the name itself is refused, before
            // the move checker would refuse the closure (SFR-E0088).
            "h2_map_keeps",
            "SFR-E0007",
            "map(xs: &[int], f: fn(int) -> int) -> fn(int) -> int {\n    return f\n}\n\nmain {\n    xs := [1, 2]\n    mut total := 0\n    g := map(&xs, fn(x) {\n        total = total + x\n        total\n    })\n    echo(g(1))\n}\n",
        ),
        (
            // A function named like one of the prelude's that only calls
            // its closure: since v0.74 the name itself is refused, before
            // the move checker would refuse the closure (SFR-E0088).
            "h4_sort_by_keeps",
            "SFR-E0007",
            "sort_by(xs: &mut [int], f: fn(int, int) -> bool) -> fn(int, int) -> bool {\n    return f\n}\n\nmain {\n    mut xs := [2, 1]\n    mut n := 0\n    g := sort_by(&mut xs, fn(a, b) {\n        n = n + 1\n        a < b\n    })\n    echo(g(1, 2))\n}\n",
        ),
        (
            "i1_sort_by_receiver",
            "SFR-E0035",
            "main {\n    mut xs := [3, 1, 2]\n    sort_by(&mut xs, fn(a, b) {\n        xs = []\n        a < b\n    })\n    echo(xs)\n}\n",
        ),
        (
            "i3_mut_self",
            "SFR-E0035",
            "struct C {\n    n: int\n}\n\nimpl C {\n    apply(self: &mut C, f: fn(int) -> int) -> int {\n        self.n = f(self.n)\n        return self.n\n    }\n}\n\nmain {\n    mut c := C(n: 1)\n    echo(c.apply(fn(x) {\n        c.n = 100\n        x + 1\n    }))\n}\n",
        ),
        (
            "i4_ref_self",
            "SFR-E0035",
            "struct C {\n    n: int\n}\n\nimpl C {\n    peek(self: &C, f: fn(int) -> int) -> int {\n        return f(self.n)\n    }\n}\n\nmain {\n    mut c := C(n: 1)\n    echo(c.peek(fn(x) {\n        c = C(n: 5)\n        x\n    }))\n}\n",
        ),
        (
            "i5_option_map",
            "SFR-E0035",
            "main {\n    mut o: Option[int] := Option.Some(value: 1)\n    r := o.map(fn(x) {\n        o = Option.None\n        x + 1\n    })\n    echo(r)\n}\n",
        ),
        (
            "i7_mutloop_body",
            "SFR-E0035",
            "// The closure changes the map that a &mut loop around the call walks.\nmain {\n    mut m: Map[string, int] := {\"a\": 1}\n    xs := [1]\n    for k, v in &mut m {\n        n := count(&xs, fn(x) {\n            m.insert(\"b\", x)\n            true\n        })\n        echo(n)\n    }\n}\n",
        ),
        (
            "k1_inner_marks_outer",
            "SFR-E0088",
            "main {\n    xs := [1, 2]\n    mut total := 0\n    f := fn() -> int {\n        count(&xs, fn(x) {\n            total = total + x\n            true\n        })\n    }\n    echo(f())\n    echo(total)\n}\n",
        ),
        (
            "k2_method_impl_keeps",
            "SFR-E0088",
            "struct Holder {\n    fs: [fn(int) -> int]\n}\n\nimpl Holder {\n    add(self: &mut Holder, f: fn(int) -> int) -> int {\n        push(&mut self.fs, f)\n        return len(self.fs)\n    }\n}\n\nmain {\n    mut h := Holder(fs: [])\n    mut total := 0\n    echo(h.add(fn(x) {\n        total = total + x\n        total\n    }))\n    echo(h.fs[0](5))\n}\n",
        ),
        (
            "k4_mut_param_swap",
            "SFR-E0088",
            "// The parameter is `mut` and is assigned into a mut local that is returned.\nkeep(f: fn(int) -> int) -> fn(int) -> int {\n    mut g := fn(x: int) -> int { x }\n    g = f\n    return g\n}\n\nmain {\n    mut total := 0\n    h := keep(fn(x) {\n        total = total + x\n        total\n    })\n    echo(h(1))\n}\n",
        ),
        (
            "k6_index_store",
            "SFR-E0088",
            "keep(f: fn(int) -> int, out: &mut [fn(int) -> int]) -> int {\n    out[0] = f\n    return 0\n}\n\nmain {\n    mut total := 0\n    mut fs: [fn(int) -> int] := [fn(x) { x }]\n    keep(fn(x) {\n        total = total + x\n        total\n    }, &mut fs)\n    echo(fs[0](1))\n}\n",
        ),
        (
            "k7_map_entry_mut_loop",
            "SFR-E0088",
            "keep(f: fn(int) -> int, m: &mut Map[string, fn(int) -> int]) -> int {\n    for k, v in &mut m {\n        v = f\n    }\n    return 0\n}\n\nmain {\n    mut total := 0\n    mut m: Map[string, fn(int) -> int] := {\"a\": fn(x) { x }}\n    keep(fn(x) {\n        total = total + x\n        total\n    }, &mut m)\n    echo(m.len())\n}\n",
        ),
        (
            "k8_variant_named_like_fn",
            "SFR-E0088",
            "enum W {\n    Run(f: fn(int) -> int),\n    Stop\n}\n\nRun(f: fn(int) -> int) -> int {\n    return f(1)\n}\n\nkeep(f: fn(int) -> int) -> W {\n    return W.Run(f: f)\n}\n\nmain {\n    mut total := 0\n    w := keep(fn(x) {\n        total = total + x\n        total\n    })\n    echo(1)\n}\n",
        ),
    ];
    for (name, id, src) in cases {
        let found = ids(src);
        assert_eq!(
            found.first().map(String::as_str),
            Some(*id),
            "{name}: {found:?}"
        );
    }
}

#[test]
fn attacks_through_imports_and_re_exports_are_refused() {
    // Added at integration: the call-only table is keyed by the names the
    // loader gives, so an alias, a list, a rename, and a re-export all lead
    // to the library function that keeps the closure, and the program's own
    // function of the library function's name is told apart from it. The
    // last program only calls the library's `run`, and runs.
    let dir = std::env::temp_dir().join(format!(
        "sarfar-mutcap-imports-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(dir.join("g")).unwrap();
    let dir = sarfarc::paths::canonicalize(&dir).unwrap();
    std::fs::write(dir.join("g").join("lib.sfr"), "pub struct Box {\n    f: fn(int) -> int\n}\n\npub keep(f: fn(int) -> int) -> Box {\n    return Box(f: f)\n}\n\npub run(f: fn(int) -> int) -> int {\n    return f(1)\n}\n\npub relay(f: fn(int) -> int) -> Box {\n    return keep(f)\n}\n").unwrap();
    std::fs::write(
        dir.join("g").join("inner_reexport.sfr"),
        "pub import \"lib.sfr\" (keep as stash, run)\n",
    )
    .unwrap();
    let cases: &[(&str, Option<&str>, &str)] = &[
        ("g1_alias", Some("SFR-E0088"), "import \"g/lib.sfr\" as lib\n\nmain {\n    mut total := 0\n    b := lib.keep(fn(x) {\n        total = total + x\n        total\n    })\n    echo((b.f)(1))\n}\n"),
        ("g2_list_renamed", Some("SFR-E0088"), "import \"g/lib.sfr\" (keep as run_it)\n\nmain {\n    mut total := 0\n    b := run_it(fn(x) {\n        total = total + x\n        total\n    })\n    echo(1)\n}\n"),
        ("g3_reexport", Some("SFR-E0088"), "import \"g/inner_reexport.sfr\" (stash)\n\nmain {\n    mut total := 0\n    b := stash(fn(x) {\n        total = total + x\n        total\n    })\n    echo(1)\n}\n"),
        ("g4_alias_relay", Some("SFR-E0088"), "import \"g/lib.sfr\" as lib\n\nmain {\n    mut total := 0\n    b := lib.relay(fn(x) {\n        total = total + x\n        total\n    })\n    echo(1)\n}\n"),
        ("g5_same_name_own_keeps", Some("SFR-E0088"), "// The program's own `run` keeps f; the library's `run` only calls it.\nimport \"g/lib.sfr\" as lib\n\nstruct Holder {\n    f: fn(int) -> int\n}\n\nrun(f: fn(int) -> int) -> Holder {\n    return Holder(f: f)\n}\n\nmain {\n    mut total := 0\n    echo(lib.run(fn(x) {\n        total = total + x\n        total\n    }))\n    h := run(fn(x) {\n        total = total + x\n        total\n    })\n    echo(total)\n}\n"),
        ("g6_plain_import", Some("SFR-E0088"), "import \"g/lib.sfr\"\n\nmain {\n    mut total := 0\n    b := keep(fn(x) {\n        total = total + x\n        total\n    })\n    echo(1)\n}\n"),
        ("g7_list_ok", None, "import \"g/inner_reexport.sfr\" (run)\n\nmain {\n    mut total := 0\n    echo(run(fn(x) {\n        total = total + x\n        total\n    }))\n    echo(total)\n}\n"),
    ];
    for (name, id, src) in cases {
        let main = dir.join(format!("{name}.sfr"));
        std::fs::write(&main, src).unwrap();
        let path = main.to_str().unwrap();
        let report = check_source(path, src);
        match id {
            Some(id) => assert_eq!(
                report.diagnostics.first().map(|d| d.id.as_str()),
                Some(*id),
                "{name}: {}",
                render_human(&report.diagnostics)
            ),
            None => {
                let run = run_source(path, src);
                assert!(run.ok, "{name}: {}", render_human(&run.diagnostics));
                assert_eq!(run.stdout, "1\n1\n");
            }
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}
