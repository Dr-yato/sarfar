//! v0.89: loops that turn often, and functions that are called often, run
//! with their numbers in registers (`src/interpreter/flat`). A program must
//! not show it. Each here turns or calls often enough to be compiled, and
//! runs four ways: counting nothing, under a step limit, under a memory
//! limit, and with an audit log. What it prints, where it stops, and its
//! steps are written down as v0.88 gave them. `at_each_step` stops a program
//! at every one of a range of steps: each may be in the middle of any
//! instruction. `scripts/fuzz_runs.py` looks for more.

use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

use sarfarc::{
    render_human, run_source_with, AuditOptions, AuditTo, Report, RunOptions, DEFAULT_AUDIT_BYTES,
    DEFAULT_AUDIT_RECORDS,
};

fn run(src: &str, max_steps: Option<u64>, max_memory: Option<u64>, audited: bool) -> Report {
    let options = RunOptions {
        max_steps,
        max_memory,
        audit: audited.then_some(AuditOptions {
            to: AuditTo::Report,
            max_records: DEFAULT_AUDIT_RECORDS,
            max_bytes: DEFAULT_AUDIT_BYTES,
        }),
        ..RunOptions::default()
    };
    run_source_with("p.sfr", src, &options)
}

/// The steps and the memory peak that the audit log ends with.
fn end(report: &Report) -> (u64, u64) {
    let end = serde_json::to_value(report.audit.last().unwrap()).unwrap();
    let number = |name: &str| end[name].as_u64().unwrap();
    (number("steps"), number("memory_peak"))
}

/// The run of `src`, which is the same whatever is counted. `steps`: those of
/// a run with an audit log alone, and those under limits, where what a value
/// holds costs steps too.
#[track_caller]
fn whatever_counts(src: &str, steps: (u64, u64)) -> Report {
    let free = run(src, None, None, false);
    for (max_steps, max_memory, audited) in [
        (Some(100_000_000), None, false),
        (None, Some(1 << 30), false),
        (None, None, true),
        (Some(100_000_000), Some(1 << 30), true),
    ] {
        let counted = run(src, max_steps, max_memory, audited);
        assert_eq!(free.stdout, counted.stdout);
        assert_eq!(
            render_human(&free.diagnostics),
            render_human(&counted.diagnostics)
        );
        if audited {
            let steps = if max_steps.is_some() {
                steps.1
            } else {
                steps.0
            };
            assert_eq!(end(&counted).0, steps, "steps");
        }
    }
    free
}

#[track_caller]
fn prints(src: &str, stdout: &str, steps: (u64, u64)) {
    let report = whatever_counts(src, steps);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, stdout);
}

fn place(report: &Report) -> (&str, u32, u32) {
    report.diagnostics.first().map_or(("", 0, 0), |diag| {
        let start = diag.span.start;
        (&diag.id, start.line, start.column)
    })
}

/// Prints `stdout`, then stops with that error, at that line and column.
#[track_caller]
fn stops(src: &str, stdout: &str, at: (&str, u32, u32), steps: (u64, u64)) {
    let report = whatever_counts(src, steps);
    assert_eq!(report.stdout, stdout);
    assert_eq!(report.diagnostics.len(), 1, "{report:?}");
    assert_eq!(place(&report), at);
}

/// Stopped at each of these steps, the program is where v0.88 was: `expected`
/// is a hash of the error, its line and column, and how much was printed.
#[track_caller]
fn at_each_step(src: &str, steps: RangeInclusive<u64>, expected: u64) {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut add = |number: u64| hash = (hash ^ number).wrapping_mul(0x100_0000_01b3);
    for limit in steps {
        let report = run(src, Some(limit), None, false);
        let (id, line, column) = place(&report);
        add(id.trim_start_matches("SFR-E").parse().unwrap_or(0));
        add(u64::from(line));
        add(u64::from(column));
        add(report.stdout.len() as u64);
    }
    assert_eq!(hash, expected, "{hash:#x}");
}

/// The peak of `src`, and after how many steps it stops under each limit: as
/// v0.88 did, or, where the estimate is above the count, a little before.
#[track_caller]
fn under_memory_limits(src: &str, peak: u64, limits: &[(u64, u64)]) {
    let largest = end(&run(src, None, None, true)).1;
    assert!(largest <= peak && largest >= peak - (peak / 8).max(1024));
    for &(limit, steps) in limits {
        let report = run(src, None, Some(limit), true);
        assert_eq!(place(&report).0, "SFR-E0109", "limit {limit}");
        let stopped = end(&report).0;
        assert!(
            stopped <= steps && steps - stopped < 20,
            "limit {limit}: after {stopped} steps, not {steps}"
        );
    }
}

/// The error is that of the ordinary op, at its place, and what the turns
/// before it did is there.
#[test]
fn an_overflow_after_some_turns() {
    let src = r#"main {
    mut near := 9223372036854775807 - 285
    for i in 0..100 {
        near = near + 5
        if i % 19 == 0 { echo(near) }
    }
}"#;
    stops(
        src,
        "9223372036854775527\n9223372036854775622\n9223372036854775717\n",
        ("SFR-E0020", 4, 16),
        (825, 825),
    );
}

/// The code of small functions is put in their caller's: the frames of all
/// of them are made for the message.
#[test]
fn an_overflow_in_a_call_inside_a_call() {
    let src = r#"square(n: int) -> int { return n * n }
twice(n: int) -> int { return square(n) + square(n) }
main {
    mut n := 3
    mut sum := 0
    for i in 0..100 {
        sum = twice(n) % 1000
        if i == 70 { n = 3037000499 }
        if i % 30 == 0 { echo("{i} {sum}") }
    }
}"#;
    stops(
        src,
        "0 18\n30 18\n60 18\n",
        ("SFR-E0020", 2, 31),
        (2842, 2842),
    );
}

#[test]
fn a_division_by_zero_in_a_call() {
    let src = r#"share(total: int, parts: int) -> int { return total / parts + total % parts }
main {
    mut sum := 0
    for i in 0..100 {
        sum = sum + share(i * 7, 60 - i)
        if i % 20 == 0 { echo(sum) }
    }
}"#;
    stops(src, "0\n471\n820\n", ("SFR-E0019", 1, 47), (1834, 1834));
}

#[test]
fn the_least_number_by_minus_one() {
    let src = r#"main {
    mut n := -9223372036854775807
    mut by := 2
    for i in 0..100 {
        half := n / by
        if i == 0 { echo(half) }
        if i == 80 {
            n = n - 1
            by = -1
        }
    }
}"#;
    stops(
        src,
        "-4611686018427387903\n",
        ("SFR-E0020", 5, 17),
        (1324, 1324),
    );
}

#[test]
fn an_index_out_of_bounds_after_some_turns() {
    let src = r#"main {
    xs := [4, 8, 15, 16, 23, 42]
    mut sum := 0
    for i in 0..100 {
        sum = sum + xs[i / 12]
        if i % 24 == 0 { echo(sum) }
    }
}"#;
    stops(src, "4\n159\n539\n", ("SFR-E0021", 5, 21), (1259, 1259));
}

#[test]
fn a_write_below_the_first_element() {
    let src = r#"fill(xs: &mut [int], from: int) -> int {
    mut i := from
    while i >= -1 {
        xs[i] = i * i
        i = i - 1
    }
    return i
}
main {
    mut xs := [0, 0, 0, 0, 0]
    for round in 0..50 { xs[round % 5] = xs[round % 5] + round }
    echo(xs)
    echo(fill(&mut xs, 4))
}"#;
    stops(
        src,
        "[225, 235, 245, 255, 265]\n",
        ("SFR-E0021", 4, 9),
        (814, 819),
    );
}

#[test]
fn functions_that_call_themselves_and_each_other() {
    let src = r#"fib(n: int) -> int {
    if n < 2 { return n }
    return fib(n - 1) + fib(n - 2)
}
even(n: int) -> bool { return n == 0 || odd(n - 1) }
odd(n: int) -> bool { return n != 0 && even(n - 1) }
ackermann(m: int, n: int) -> int {
    if m == 0 { return n + 1 }
    if n == 0 { return ackermann(m - 1, 1) }
    return ackermann(m - 1, ackermann(m, n - 1))
}
main {
    echo(fib(17))
    echo("{even(300)} {odd(300)} {even(77)}")
    echo(ackermann(2, 9))
}"#;
    prints(src, "1597\ntrue false false\n21\n", (77013, 77013));
}

/// The cap is met at the same call, after calls that came back.
#[test]
fn recursion_that_does_not_end() {
    let src = r#"down(n: int, step: int) -> int {
    if n == -1 { return 0 }
    return down(n - step, step) + 1
}
main {
    for i in 0..60 { down(i, 1) }
    echo(down(500, 1))
    echo(down(500, 0))
}"#;
    stops(src, "501\n", ("SFR-E0023", 3, 12), (1136065, 1136065));
}

/// Of another kind, too.
#[test]
fn names_that_shadow_others() {
    let src = r#"main {
    n := 1
    mut sum := 0
    for i in 0..100 {
        n := n + i
        if n % 2 == 0 {
            n := n * 10
            sum = sum + n
        } else {
            i := n > 50
            if i { sum = sum - 1 }
        }
        sum = sum + n
    }
    echo("{n} {sum}")
}"#;
    prints(src, "1 30525\n", (2944, 2944));
}

#[test]
fn a_return_out_of_two_loops() {
    let src = r#"first_pair(xs: &[int], want: int) -> int {
    for i, x in &xs {
        mut j := i + 1
        while j < len(xs) {
            if x + xs[j] == want { return i * 100 + j }
            if xs[j] > want { break }
            j = j + 1
        }
        if x > want { continue }
        repeat 3 { if x == 7 { return -7 } }
    }
    return -1
}
main {
    xs := [1, 3, 4, 7, 9, 12, 20]
    mut sum := 0
    for round in 0..80 { sum = sum + first_pair(&xs, round % 24) }
    echo(sum)
    echo("{first_pair(&xs, 16)} {first_pair(&xs, 8)} {first_pair(&xs, 21)} {first_pair(&xs, 2)}")
}"#;
    prints(src, "3412\n205 3 6 -1\n", (26258, 32614));
}

#[test]
fn loans_of_elements_and_arrays_in_a_loop() {
    let src = r#"main {
    mut xs := [5, 1, 9, 3, 7]
    mut total := 0
    for round in 0..60 {
        last := &mut xs[round % 5]
        last = last + round
        for x in &mut xs { x = x - 1 }
        whole := &mut xs
        whole[0] = whole[1] + 1
        again := &whole
        total = total + again[2] + len(again)
    }
    echo("{xs} {total}")
}"#;
    prints(src, "[284, 283, 303, 309, 325] 6232\n", (4404, 4709));
}

/// Numbers, a `float`, a `bool`, and a text; and one that changes what is
/// outside.
#[test]
fn closures_that_capture() {
    let src = r#"main {
    mut total := 0
    mut name := "a"
    for round in 1..50 {
        scale := round * 2
        half := to_float(round) * 0.5
        on := round % 3 == 0
        add := fn(x: int) -> int { if on { x + scale } else { x - scale } }
        much := fn(x: float) -> bool { x > half }
        named := fn(x: int) -> string { "{name}{x}{scale}" }
        total = total + add(round) + add(1)
        if much(12.0) { total = total + 1000 }
        if round % 16 == 0 {
            echo(named(round))
            name = name + "b"
        }
    }
    echo(total)
    mut seen := 0
    xs := to_array(0..70)
    ys := map(&xs, fn(x) {
        seen = seen + x
        seen
    })
    echo(ys[69])
    echo(seen)
}"#;
    prints(
        src,
        "a1632\nab3264\nabb4896\n22638\n2415\n2415\n",
        (5293, 5433),
    );
}

/// A call goes to the function that the variable holds now, and not to the one
/// it held when the loop was compiled.
#[test]
fn a_variable_that_gets_another_function() {
    let src = r#"adder(by: int) -> fn(int) -> int { return fn(x: int) -> int { x + by } }
main {
    steps := [adder(1), adder(5), fn(x: int) -> int { x * 2 }]
    mut now := steps[0]
    mut total := 0
    for i in 0..120 {
        total = (total * 3 + now(i)) % 100003
        now = steps[i % 3]
        total = total + now(1)
    }
    echo(total)
    first := adder(7)
    second := adder(70)
    for i in 0..120 {
        total = (total * 3 + now(i)) % 100003
        now = if i % 2 == 0 { first } else { second }
    }
    echo(total)
}"#;
    prints(src, "43334\n74001\n", (8150, 8150));
    let src = r#"adder(by: int) -> fn(int) -> int { return fn(x: int) -> int { x + by } }
main {
    steps := [adder(1), adder(5)]
    mut next := adder(1)
    mut total := 0
    for i in 0..120 {
        total = (total * 3 + next(i)) % 100003
        if i % 10 == 5 {
            other := &mut next
            other = steps[i % 4 / 2]
        }
        total = total + next(1)
    }
    echo(total)
}"#;
    prints(src, "93250\n", (4737, 4737));
}

/// A variable that a loop calls and gives another function: from then on the
/// other one is called, also when the loop was compiled for the first.
#[test]
fn a_function_value_that_changes_in_the_loop() {
    let src = r#"one(n: int) -> int { return n + 1 }
two(n: int) -> int { return n * 2 }
swap(f: &mut fn(int) -> int, other: fn(int) -> int) -> int {
    f = other
    return 1
}
main {
    mut f := one
    other := two
    mut sum := 0
    for i in 0..100 {
        sum = (sum + f(i)) % 1000
        if i == 70 { f = other }
    }
    echo(sum)
    k := 5
    mut g := fn(n: int) -> int { n + k }
    mut h := fn(n: int) -> int { n * k }
    for i in 0..100 {
        sum = (sum + g(i) - h(i)) % 1000
        if i % 25 == 24 {
            held := g
            g = h
            h = held
        }
    }
    echo(sum)
    mut c := one
    for i in 0..100 {
        if i == 60 { sum = sum + swap(&mut c, other) }
        sum = (sum + c(i)) % 1000
    }
    echo(sum)
}"#;
    prints(src, "486\n486\n677\n", (7689, 7689));
}

#[test]
fn the_loops_of_the_prelude() {
    let src = r#"main {
    xs := to_array(0..60)
    for by in 1..5 {
        scaled := map(&xs, fn(x) { x * by + 1 })
        some := filter(&scaled, fn(x) { x % 3 == 1 })
        halves := map(&some, fn(x) { to_float(x) * 0.5 })
        words := map(&some, fn(x) { "w{x}" })
        folded := fold(&some, by, fn(a, x) { (a * 7 + x) % 10007 })
        echo("{len(some)} {folded} {halves[2]} {words[1]}")
        echo(any(&scaled, fn(x) { x == 121 }))
        echo(all(&scaled, fn(x) { x > by }))
        echo(count(&words, fn(w) { len(w) > 3 }))
    }
    mut order := [31, 4, 15, 92, 65, 35, 89, 79, 32, 38, 46, 26, 43, 33]
    sort_by(&mut order, fn(a, b) { a % 10 < b % 10 })
    echo(order)
    mut names := ["pear", "fig", "apple", "date", "kiwi", "plum", "lime"]
    sort_by(&mut names, fn(a, b) { len(a) < len(b) })
    echo(names)
}"#;
    prints(src, "20 685 3.5 w4\nfalse\nfalse\n0\n20 3946 6.5 w7\nfalse\nfalse\n3\n60 3702 3.5 w4\ntrue\nfalse\n27\n20 461 12.5 w13\ntrue\nfalse\n11\n[31, 92, 32, 43, 33, 4, 15, 65, 35, 46, 26, 38, 89, 79]\n[\"fig\", \"pear\", \"date\", \"kiwi\", \"plum\", \"lime\", \"apple\"]\n", (25407, 27090));
}

#[test]
fn an_error_in_a_closure_of_map() {
    let src = r#"main {
    xs := to_array(0..90)
    limit := 77
    shares := map(&xs, fn(x) { 1000 / (100 - x) })
    echo(sum(&shares))
    echo(map(&xs, fn(x) { 5040 / (limit - x) })[3])
}"#;
    stops(src, "2215\n", ("SFR-E0019", 6, 27), (3050, 3410));
}

#[test]
fn maps_and_sets_in_a_loop() {
    let src = r#"main {
    mut counts: Map[int, int] := {}
    mut words: Map[string, int] := {}
    mut names: Map[int, string] := {}
    mut odd: Set[int] := {}
    keys := ["ab", "c", "ab", "d", "e"]
    mut n := 0
    for i in 0..90 {
        k := i * i % 11
        counts.insert(k, counts.get(k).unwrap_or(0) + i)
        if counts.has(k + 1) { n = n + 1 }
        word := clone(keys[i % 5])
        words.insert(word, words.get(word).unwrap_or(100) + 1)
        names.insert(i % 3, "n{i}")
        odd.insert(k % 7)
        if i % 40 == 39 { counts.remove(k) }
        n = n + counts.get(i % 13).unwrap_or(n % 5)
    }
    echo("{counts} {n}")
    echo("{words} {names} {odd}")
}"#;
    prints(src, "{0: 396, 1: 793, 3: 528, 4: 86, 5: 704, 9: 704} 7742\n{\"ab\": 136, \"c\": 118, \"d\": 118, \"e\": 118} {0: \"n87\", 1: \"n88\", 2: \"n89\"} {0, 1, 2, 3, 4, 5}\n", (11346, 12193));
}

/// A literal beside a value just made: each has a register of its own.
#[test]
fn keys_and_values_of_every_shape() {
    let src = r#"wrap(i: int, n: int) -> int {
    r := i % n
    return r
}
main {
    mut seen: Map[int, int] := {1: 2, 5: 7}
    mut same: Map[int, bool] := {}
    m := 1000
    mut t := 1
    for i in 0..95 {
        seen.insert(3, t * 2 + i)
        seen.insert(i % 4 + 4, 9)
        seen.insert(wrap(seen.get(m % -3).unwrap_or(0), 30), 4)
        same.insert(5, i % 2 == 0)
        t = (t + seen.get(3).unwrap_or(1) + seen.get(i % 5 + 2).unwrap_or(i)) % 1009
        t = t + seen.get(t % 7).unwrap_or(5)
    }
    echo("{seen} {same} {t}")
}"#;
    prints(
        src,
        "{1: 2, 2: 4, 3: 1650, 4: 9, 5: 9, 6: 9, 7: 9} {5: true} 428\n",
        (13271, 14731),
    );
}

#[test]
fn texts_made_of_plain_values() {
    let src = r#"main {
    mut log := ""
    mut lines := [""]
    for i in 0..70 {
        half := to_float(i) / 4.0
        line := "{i}:{i % 2 == 0},{half} {0.10d + 0.05d}-"
        if i % 23 == 0 { log = log + line }
        if len(line) > 18 { push(&mut lines, line) }
        low := -9223372036854775807 + i
        if i == 69 { log = log + "{low - 1 - i}{-i}" }
    }
    echo(log)
    echo("{len(lines)} {lines[5]}")
}"#;
    prints(src, "0:true,0.0 0.15-23:false,5.75 0.15-46:true,11.5 0.15-69:false,17.25 0.15--9223372036854775808-69\n31 19:false,4.75 0.15-\n", (4270, 5816));
}

#[test]
fn floats_with_a_sign_and_without_order() {
    let src = r#"mean(a: float, b: float) -> float { return (a + b) / 2.0 }
main {
    mut x := 1.0
    mut low := 0.0
    mut high := 2.0
    for i in 0..60 {
        middle := mean(low, high)
        if middle * middle > 2.0 { high = middle } else { low = middle }
        x = -x * 0.5
    }
    echo("{low} {x}")
    zero := 0.0
    mut kinds := [0, 0, 0, 0]
    for i in 0..60 {
        odd := if i % 2 == 0 { -zero } else { to_float(i) - 30.0 }
        if odd == zero { kinds[0] = kinds[0] + 1 }
        if odd != odd { kinds[1] = kinds[1] + 1 }
        if odd >= zero && !(odd > 10.5) { kinds[2] = kinds[2] + 1 }
        if -odd < zero { kinds[3] = kinds[3] + i }
    }
    echo(kinds)
}"#;
    prints(
        src,
        "1.414213562373095 8.673617379884035e-19\n[30, 0, 5, 675]\n",
        (4572, 4576),
    );
}

#[test]
fn and_and_or_call_what_they_must() {
    let src = r#"told(n: int) -> bool {
    if n % 25 == 0 { echo("asked {n}") }
    return n % 2 == 0
}
main {
    mut hits := 0
    for i in 0..60 {
        if i > 30 && told(i) || i % 7 == 0 && !told(i + 5) { hits = hits + 1 }
        both := i < 9 && told(i) && i != 4
        if both { hits = hits + 100 }
    }
    echo(hits)
}"#;
    prints(src, "asked 0\nasked 50\n417\n", (2670, 2670));
}

#[test]
fn a_broken_requires_after_some_turns() {
    let src = r#"safe(n: int) -> int
    requires n < 64
{
    return n * 2
}
main {
    mut sum := 0
    for i in 0..100 {
        sum = sum + safe(i)
        if i % 30 == 0 { echo(sum) }
    }
}"#;
    stops(src, "0\n930\n3660\n", ("SFR-E0105", 9, 21), (1694, 1694));
}

#[test]
fn a_broken_ensures_points_at_the_return_that_ran() {
    let src = r#"clamp(n: int, top: int) -> int
    ensures result <= 40
{
    if n < 0 { return 0 }
    if n % 9 == 8 { return n }
    return min(n, top)
}
inside(n: int) -> int { return clamp(n - 3, 40) }
main {
    mut sum := 0
    for i in 0..100 { sum = sum + inside(i) }
    echo(sum)
}"#;
    stops(src, "", ("SFR-E0105", 5, 21), (1843, 1843));
}

/// The same code meets numbers, texts, `float`s, and `bool`s in turn.
#[test]
fn a_generic_function_for_several_types() {
    let src = r#"pick[T](a: T, b: T, first: bool) -> T {
    if first { return a }
    return b
}
last[T](xs: &[T]) -> T {
    mut at := 0
    for i, x in &xs { at = i }
    return clone(xs[at])
}
main {
    mut n := 0
    mut text := ""
    mut x := 0.5
    for i in 0..80 {
        n = pick(n + i, n - 1, i % 3 == 0)
        text = pick("a{i}", text, i % 9 == 0)
        x = pick(x + 0.5, x * 0.5, i % 2 == 0)
        if pick(i > 70, false, i % 5 == 0) { echo("{n} {text}") }
        numbers := [n, i]
        texts := ["x", clone(text)]
        halves := [0.5, x]
        flags := [true, i > 30]
        if i % 26 == 0 { echo("{last(&numbers)} {last(&texts)} {last(&halves)} {last(&flags)}") }
    }
}"#;
    prints(
        src,
        "0 a0 1.0 false\n26 a18 1.0 false\n52 a45 1.0 true\n925 a72\n78 a72 1.0 true\n",
        (8960, 8992),
    );
}

#[test]
fn amounts_between_numbers() {
    let src = r#"parts_of(total: money, parts: int) -> int {
    mut weights: [int] := []
    repeat parts { push(&mut weights, 1) }
    shares := allocate(total, weights)
    return len(shares)
}
main {
    mut total := money(0d, "EUR")
    mut other := money(1d, "USD")
    for i in 0..60 {
        if parts_of(total, i % 4 + 1) > 3 { total = total + money(1d, "EUR") }
        total = total + money(0.10d, "EUR") * i
        if i > 55 { echo(total) }
        if i == 58 { other = other + total }
    }
}"#;
    stops(
        src,
        "EUR 173.60\nEUR 179.30\nEUR 185.10\n",
        ("SFR-E0070", 14, 30),
        (3995, 4433),
    );
}

#[test]
fn secrets_between_numbers() {
    let src = r#"@allow(reveal)
main {
    key := secret(41)
    mut same := 0
    for i in 0..60 {
        if i % 20 == 0 { echo("{i} {reveal(key) == 41}") }
        same = same + i % 3
    }
    echo(same)
}"#;
    prints(src, "0 true\n20 true\n40 true\n60\n", (1020, 1020));
}

#[test]
fn patterns_in_a_loop() {
    let src = r#"enum Shape { Dot, Box(w: int, h: int), Line(length: int) }
area(shape: &Shape) -> int {
    return match shape {
        Box(w, h) if w == h { w * w }
        Box(w, h) { w * h + 1 }
        Line(length: 0..=9) { 0 }
        Line(length: n) { n }
        Dot { -1 }
    }
}
main {
    mut sum := 0
    for i in 0..90 {
        shape := if i % 3 == 0 { Shape.Box(w: i % 5, h: i % 4) } else if i % 7 == 1 { Shape.Dot } else { Shape.Line(length: i) }
        sum = sum * 3 % 1009 + area(&shape)
        match i { 5 | 50..60 { sum = sum + 1 } x @ 70.. if x % 2 == 0 { sum = sum - x } else {} }
    }
    echo(sum)
}"#;
    prints(src, "802\n", (8745, 9523));
}

#[test]
fn every_step_of_calls() {
    let src = r#"square(n: int) -> int { return n * n }
near(n: int, to: int) -> bool {
    mut off := n - to
    if off < 0 { off = -off }
    return off < 3 && square(off) != 1
}
fact(n: int) -> int {
    if n < 2 { return 1 }
    return n * fact(n - 1)
}
main {
    mut sum := 0
    for i in 0..56 {
        if near(i, 45) { sum = sum + square(i) }
        if i > 50 { sum = sum + fact(i - 48) }
    }
    echo(sum)
}"#;
    at_each_step(src, 1700..=1960, 0xdf39e713da9a6840);
}

#[test]
fn every_step_of_reads_and_writes() {
    let src = r#"main {
    mut xs := [3, 1, 4]
    mut found := 0
    mut i := 0
    while i < 60 {
        x := xs[i % 3] + i
        i = i + 1
        if x % 5 == 0 { continue }
        xs[x % 3] = x % 7
        if i > 45 { push(&mut xs, x) }
        if found > 9 || len(xs) > 12 && x > 60 { break }
        found = found + xs[0] % 2
    }
    echo("{xs} {found}")
}"#;
    at_each_step(src, 500..=779, 0x40b14da77ffb58a5);
}

#[test]
fn every_step_of_closures() {
    let src = r#"main {
    xs := to_array(0..52)
    by := 3
    ys := map(&xs, fn(x) { if x % 2 == 0 { x * by } else { x } })
    zs := filter(&ys, fn(y) { y > by })
    echo(fold(&zs, 0, fn(a, z) { a + z }))
}"#;
    at_each_step(src, 1400..=1660, 0x94d301ff8eb56c2d);
}

#[test]
fn every_step_of_loops_in_loops() {
    let src = r#"main {
    mut sum := 0
    for i in 0..48 {
        repeat i / 40 {
            for j in i..=i + 2 { sum = sum + j * i }
            sum = sum % 1000
        }
        assert(sum >= 0)
    }
    echo(sum)
}"#;
    at_each_step(src, 640..=969, 0x2bde805cb67f7519);
}

#[test]
fn every_step_of_returns_in_a_row() {
    let src = r#"down(n: int, by: int) -> int {
    if n <= 0 { return by }
    return down(n - 1, by) + n % 3
}
main {
    echo(down(130, 1))
    echo(down(20, 5))
}"#;
    at_each_step(src, 2150..=2428, 0xa4cea3c65697f463);
}

#[test]
fn memory_limits_of_arrays_that_grow() {
    let src = r#"main {
    mut xs: [int] := []
    mut kept: [[int]] := []
    for i in 0..400 {
        mut row := [i, i * 2, i * 3]
        row[i % 3] = 7
        push(&mut xs, row[0] + row[2])
        if i % 8 == 0 { push(&mut kept, row) }
    }
    ys := map(&xs, fn(x) { x * 2 + 1 })
    mut order := filter(&ys, fn(y) { y % 3 != 0 })
    sort_by(&mut order, fn(a, b) { a % 100 < b % 100 })
    echo("{len(kept)} {order[0]}")
}"#;
    under_memory_limits(
        src,
        136225,
        &[
            (13622, 2160),
            (40867, 8446),
            (61301, 13164),
            (81735, 13756),
            (102168, 17788),
            (122602, 27467),
            (132138, 43288),
            (134862, 43288),
        ],
    );
}

#[test]
fn memory_limits_of_deep_calls() {
    let src = r#"deep(n: int, by: int) -> int {
    half := n / 2
    if n <= 0 { return by }
    more := deep(n - 1, by + half)
    return more % 1000
}
main {
    mut sum := 0
    for i in 0..60 { sum = sum + deep(i, 1) }
    echo(sum)
}"#;
    under_memory_limits(
        src,
        75618,
        &[
            (7561, 194),
            (22685, 2569),
            (34028, 5956),
            (45370, 10761),
            (56713, 14471),
            (68056, 25626),
            (73349, 31211),
            (74861, 32399),
        ],
    );
}

/// Those over numbers are in registers when the one inside them begins, and
/// take room all the same.
#[test]
fn memory_limits_of_loops_in_loops() {
    let src = r#"deep(n: int, xs: &[int]) -> int {
    mut sum := 0
    for a in 0..2 {
        for b in 0..2 {
            for c in 0..2 {
                for d in 0..2 {
                    for x in clone(xs) {
                        sum = sum + x
                        if n > 0 && a + b + c + d + x == 7 { return sum + deep(n - 1, xs) }
                    }
                }
            }
        }
    }
    return sum
}
main {
    xs := [1, 2, 3]
    mut sum := 0
    for i in 0..25 { sum = sum + deep(i, &xs) }
    echo(sum)
}"#;
    under_memory_limits(
        src,
        146681,
        &[
            (58672, 73120),
            (88008, 187006),
            (117344, 263527),
            (132012, 353053),
        ],
    );
}

/// Each loop is compiled on its own, and must not go through the whole
/// function for that: this took minutes.
#[test]
fn a_function_with_very_many_loops() {
    let loops: String = (0..12_000)
        .map(|by| format!("    for i in 0..45 {{ n = (n + i * {by}) % 1009 }}\n"))
        .collect();
    let src = format!("main {{\n    mut n := 0\n{loops}    echo(n)\n}}\n");
    let begun = Instant::now();
    let report = run(&src, None, None, false);
    assert_eq!(report.stdout, "165\n");
    let took = begun.elapsed();
    assert!(took < Duration::from_secs(60), "{took:?}");
}

/// A loop is compiled for itself and for each loop around it. What that may
/// take has an end, since no limit of the run counts it: this program of
/// 1 MB took 330 MB. It runs in a process of its own, which says how much
/// it needed.
#[cfg(target_os = "linux")]
#[test]
fn loops_in_very_many_loops() {
    const ALONE: &str = "SARFAR_TEST_LOOPS_ALONE";
    if std::env::var_os(ALONE).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "loops_in_very_many_loops", "--nocapture"])
            .env(ALONE, "1")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(output.status.success(), "{text}");
        let peak = text.split_once("VmHWM:").unwrap().1;
        let peak: u64 = peak.split_whitespace().next().unwrap().parse().unwrap();
        assert!(peak < 120_000, "{peak} kB");
        return;
    }
    // Each loop has a turn that the ops must run, so that the next one is
    // compiled on its own too.
    let (depth, mut src) = (150, "main {\n    mut n := 1\n".to_string());
    for i in 0..40 {
        src += &format!("    mut v{i} := {i}\n");
    }
    for i in 0..depth {
        src += &format!("mut c{i} := 0\nwhile c{i} < 45 {{\nc{i} = c{i} + 1\n");
        src += &format!("if c{i} < 45 {{\necho(c{i})\ncontinue\n}}\n");
    }
    src += &format!("mut text := \"{}\"\n", "long ".repeat(200_000));
    for by in 0..250 {
        src += &format!("n = (n * 3 + {by} * v{}) % 1009\n", by % 40);
    }
    src += &"}\n".repeat(depth);
    src += "echo(n)\n}\n";
    let report = run(&src, None, None, false);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert!(report.stdout.ends_with("\n44\n534\n"));
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    println!("{status}");
}

/// A function is compiled with the one it calls, and that with the next, but
/// not all of a long row: this program ended in a stack overflow.
#[test]
fn a_very_long_row_of_functions() {
    let count = 16_000;
    let mut src = String::new();
    for i in 0..count {
        let next = i + 1;
        src += &format!("f{i}(x: int) -> int {{\nif x > {i} {{ return x }}\n");
        src += &format!("return x * (x + (x - x * (f{next}(x + 1) + 1))) % 7\n}}\n");
    }
    src += &format!("f{count}(x: int) -> int {{ return x }}\n");
    src += "main {\nmut n := 0\nfor i in 0..60 { n = n + f0(i) }\necho(n)\n}\n";
    let report = run(&src, None, None, false);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "1770\n");
}

/// The rounding records of a division in a loop: one for each turn, in
/// order, with its exact result.
#[test]
fn divisions_that_an_audit_log_records() {
    let src =
        "main {\n    mut sum := 0\n    for i in 0..90 { sum = sum + i / 7 }\n    echo(sum)\n}";
    let report = run(src, None, None, true);
    assert_eq!(report.stdout, "534\n");
    let records: Vec<_> = report.audit[1..report.audit.len() - 1]
        .iter()
        .map(|record| serde_json::to_value(record).unwrap())
        .collect();
    let rounded: Vec<i64> = (0..90).filter(|i| i % 7 != 0).collect();
    assert_eq!(records.len(), rounded.len());
    for (record, i) in records.iter().zip(rounded) {
        assert_eq!(record["exact"], format!("{i}/7"));
        assert_eq!(record["result"], (i / 7).to_string());
        assert_eq!(record["line"], 3);
    }
}

/// Each operation that can overflow, in a loop of its own, where only the
/// last turn does.
#[test]
fn every_operation_that_overflows() {
    for (first, change, column) in [
        ("9223372036854775807 - 99", "n + 1", 13),
        ("-9223372036854775807 + 98", "n - 1", 13),
        ("9223372036854775807 - 99", "1 + n", 13),
        ("-9223372036854775807 + 99", "-(1 - n)", 15),
    ] {
        let src = format!(
            "main {{\n    mut n := {first}\n    for i in 0..100 {{\n        n = {change}\n    }}\n    echo(n)\n}}"
        );
        let report = run(&src, None, None, false);
        assert_eq!(place(&report), ("SFR-E0020", 4, column), "{src}");
        let almost = src.replace("0..100", "0..99");
        let report = run(&almost, None, None, false);
        assert!(report.ok, "{almost}\n{}", render_human(&report.diagnostics));
    }
}
