//! v0.83: variables live at fixed places, and the common runs of ops are
//! done in one go. Neither may be seen from outside. Each case here is a
//! program that such a change gets wrong easily, with what v0.82 printed and
//! counted for it: the steps, with and without a step limit (only under one
//! do copies cost steps), the largest memory count, the least memory limit
//! under which it ends, and where, and at how many bytes, it stops one byte
//! below that. The numbers were read off the v0.82 binary, not worked out: a
//! change that moves one changes where programs stop under the limits they
//! are run with, and must say so. `scripts/fuzz_runs.py` looks for more.
//!
//! v0.84 moved some of the counts of memory, and no steps: what v0.83 saw
//! only at its next count (room of the interpreter's own lists, the node of a
//! small map) counts at once, so the least limit of two programs is higher,
//! by 134 and 23 bytes. And a log's peak is now within an eighth of the
//! largest count, or 1 KiB, whatever the program does: tested for each.

use sarfarc::{
    render_human, run_source_with, AuditOptions, AuditTo, Report, RunOptions, DEFAULT_AUDIT_BYTES,
    DEFAULT_AUDIT_RECORDS,
};

fn run(src: &str, max_steps: Option<u64>, max_memory: Option<u64>) -> Report {
    let options = RunOptions {
        max_steps,
        max_memory,
        audit: Some(AuditOptions {
            to: AuditTo::Report,
            max_records: DEFAULT_AUDIT_RECORDS,
            max_bytes: DEFAULT_AUDIT_BYTES,
        }),
        ..RunOptions::default()
    };
    run_source_with("p.sfr", src, &options)
}

/// The same without an audit log.
fn run_unaudited(src: &str, max_memory: u64) -> Report {
    let options = RunOptions {
        max_memory: Some(max_memory),
        ..RunOptions::default()
    };
    run_source_with("p.sfr", src, &options)
}

/// The steps, the memory peak, and the number of records of the audit log.
fn totals(report: &Report) -> [u64; 3] {
    let end = serde_json::to_value(report.audit.last().unwrap()).unwrap();
    assert_eq!(end["record"], "end", "{end}");
    ["steps", "memory_peak", "records"].map(|name| end[name].as_u64().unwrap())
}

/// The id, line, column, and message of the diagnostic that stopped a run.
fn stop(report: &Report) -> (&str, u32, u32, &str) {
    assert_eq!(report.diagnostics.len(), 1, "{report:?}");
    let diag = &report.diagnostics[0];
    let at = diag.span.start;
    (&diag.id, at.line, at.column, &diag.message)
}

/// More steps than any case takes.
const ROOMY: Option<u64> = Some(10_000_000);

struct Counts {
    /// Steps, memory peak, and audit records, without a limit.
    totals: [u64; 3],
    /// Steps under a step limit, and the place of a stop one step below.
    limited: (u64, u32, u32),
    /// The least memory limit it ends under; one byte below, the place of
    /// the stop and the bytes its message names.
    memory: (u64, u32, u32, u64),
}

/// `src` ends, prints `stdout`, and counts what it did before.
#[track_caller]
fn ends(src: &str, stdout: &str, counts: &Counts) {
    let plain = run_source_with("p.sfr", src, &RunOptions::default());
    assert!(plain.ok, "{}", render_human(&plain.diagnostics));
    assert_eq!(plain.stdout, stdout);
    let audited = run(src, None, None);
    assert_eq!(audited.stdout, stdout);
    assert_eq!(totals(&audited), counts.totals, "totals");

    let (steps, line, column) = counts.limited;
    assert_eq!(totals(&run(src, ROOMY, None))[0], steps, "limited steps");
    let enough = run(src, Some(steps), None);
    assert!(enough.ok, "{}", render_human(&enough.diagnostics));
    assert_eq!(enough.stdout, stdout);
    let short = run(src, Some(steps - 1), None);
    let (id, at_line, at_column, _) = stop(&short);
    assert_eq!((id, at_line, at_column), ("SFR-E0064", line, column));

    let (need, line, column, bytes) = counts.memory;
    let enough = run(src, None, Some(need));
    assert!(enough.ok, "{}", render_human(&enough.diagnostics));
    assert_eq!(enough.stdout, stdout);
    let short = run(src, None, Some(need - 1));
    let (id, at_line, at_column, message) = stop(&short);
    assert_eq!((id, at_line, at_column), ("SFR-E0109", line, column));
    assert!(
        message.contains(&format!("take {bytes} bytes")),
        "{message}"
    );

    // The least limit is the largest count (v0.84): an audit log tells no
    // more than that, and at the most an eighth or 1 KiB less.
    let peak = counts.totals[1];
    assert!(peak <= need, "a peak of {peak} above {need}");
    assert!(need < peak + (peak / 8).max(1024), "{peak} for {need}");
    // Whether a log is written changes nothing about the limit.
    assert!(run_unaudited(src, need).ok);
    assert_eq!(run_unaudited(src, need - 1).diagnostics, short.diagnostics);
}

/// `src` prints `stdout` and stops with `diagnostic`, having counted the
/// same as before; a step limit does not change that.
#[track_caller]
fn stops(
    src: &str,
    stdout: &str,
    diagnostic: (&str, u32, u32, &str),
    counted: [u64; 3],
    limited: u64,
) {
    let plain = run_source_with("p.sfr", src, &RunOptions::default());
    assert_eq!(stop(&plain), diagnostic);
    assert_eq!(plain.stdout, stdout);
    let audited = run(src, None, None);
    assert_eq!(stop(&audited), diagnostic);
    assert_eq!(audited.stdout, stdout);
    assert_eq!(totals(&audited), counted, "totals");
    let roomy = run(src, ROOMY, None);
    assert_eq!(stop(&roomy), diagnostic);
    assert_eq!(totals(&roomy)[0], limited, "limited steps");
}

/// The body is a block inside the parameters': `n` is two variables.
#[test]
fn a_parameter_shadowed_in_the_body() {
    let src = r#"f(n: int, s: string) -> string {
    n := n * 10
    {
        s := n + 1
        n := "{s}"
        return n + "!"
    }
}

main {
    echo(f(4, "s"))
}
"#;
    ends(
        src,
        "41!\n",
        &Counts {
            totals: [30, 2773, 2],
            limited: (30, 11, 10),
            memory: (2815, 6, 20, 2815),
        },
    );
}

/// Each block's `x` has a type of its own, and the outer one is back when the
/// block ends.
#[test]
fn a_name_bound_again_in_inner_blocks() {
    let src = r#"main {
    mut x := 1
    {
        x := "in {x}"
        {
            mut x := [x, x]
            push(&mut x, "end")
            echo(x)
        }
        echo(x)
    }
    x = x + 1
    if x == 2 {
        x := to_decimal(x) * 1.5d
        echo(x)
    } else {
        x := false
        echo(x)
    }
    echo(x)
}
"#;
    ends(
        src,
        "[\"in 1\", \"in 1\", \"end\"]\nin 1\n3.0\n2\n",
        &Counts {
            totals: [49, 2227, 2],
            limited: (52, 20, 10),
            memory: (2646, 8, 18, 2646),
        },
    );
}

/// The second block's variables live where the first one's did.
#[test]
fn blocks_side_by_side_share_places() {
    let src = r#"main {
    mut out: [string] := []
    for i in 0..3 {
        if i % 2 == 0 {
            a := "a{i}"
            b := [a]
            push(&mut out, b[0])
        }
        c := i
        d := (c, "d")
        push(&mut out, d.1)
    }
    echo(out)
}
"#;
    ends(
        src,
        "[\"a0\", \"d\", \"d\", \"a2\", \"d\"]\n",
        &Counts {
            totals: [111, 2913, 2],
            limited: (116, 13, 10),
            memory: (3290, 7, 28, 3290),
        },
    );
}

/// `b` is bound before `a` in the second alternative.
#[test]
fn alternatives_that_bind_in_another_order() {
    let src = r#"enum E {
    A(x: int, y: string),
    B(p: string, q: int)
}

show(e: &E) -> string {
    return match e {
        A(x: a, y: b) | B(p: b, q: a) if a > 1 {
            c := a * 2
            "{b}{c}"
        }
        else { "none" }
    }
}

main {
    for e in [E.A(x: 2, y: "l"), E.B(p: "r", q: 3), E.B(p: "r", q: 1)] {
        echo(show(&e))
    }
}
"#;
    ends(
        src,
        "l4\nr6\nnone\n",
        &Counts {
            totals: [142, 4917, 2],
            limited: (176, 17, 5),
            memory: (5265, 10, 18, 5265),
        },
    );
}

/// The first alternative binds `a`, then fails; the second binds `b` first.
#[test]
fn an_alternative_that_fails_part_way() {
    let src = r#"f(t: (int, int, int)) -> int {
    return match t {
        (a, b @ 1..=3, 0) | (b, 7, a) | (b @ ..0, a, _) {
            d := a * 10 + b
            d
        }
        (a, _, _) if a > 100 { a }
        else { -1 }
    }
}

main {
    echo([f((5, 2, 0)), f((5, 2, 1)), f((5, 7, 1)), f((-5, 2, 9)), f((101, 9, 9))])
}
"#;
    ends(
        src,
        "[52, -1, 15, 15, 101]\n",
        &Counts {
            totals: [282, 3753, 2],
            limited: (420, 13, 68),
            memory: (3753, 2, 12, 3753),
        },
    );
}

/// Arms that bind the outer names, and guards that fail after they did.
#[test]
fn a_guard_that_fails_leaves_nothing_bound() {
    let src = r#"pick(o: Option[(int, string)], n: int) -> string {
    s := "outer"
    return match o {
        Some(value: (n, s)) if n > 10 { "{s} {n}" }
        Some(value: (k, "key")) if k == n { "same {s} {n}" }
        whole @ Some(value: (_, n)) if len(n) == 1 { "{whole} {s}" }
        else { "{s} {n}" }
    }
}

main {
    options := [Option.Some(value: (11, "a")), Option.Some(value: (2, "key")), Option.Some(value: (3, "b")), Option.Some(value: (4, "key"))]
    for o in options {
        echo(pick(o, 2))
    }
    echo(pick(Option.None, 5))
}
"#;
    ends(
        src,
        "a 11\nsame outer 2\nOption.Some(value: (3, \"b\")) outer\nouter 2\nouter 5\n",
        &Counts {
            totals: [351, 7184, 2],
            limited: (459, 16, 10),
            memory: (7381, 6, 56, 7381),
        },
    );
}

/// What `1 + 2 +` left on the operand stack goes with the frame.
#[test]
fn a_return_with_half_an_expression_done() {
    let src = r#"f(n: int) -> int {
    x := 1 + (2 + (if n > 1 {
        if n > 2 {
            k := n
            return k * 100
        }
        n
    } else {
        0
    }))
    return x
}

main {
    echo("{f(1)} {f(2)} {f(3)}")
    echo(10 + (20 + f(4)))
}
"#;
    ends(
        src,
        "3 5 300\n430\n",
        &Counts {
            totals: [104, 1664, 2],
            limited: (104, 16, 10),
            memory: (2586, 4, 18, 2586),
        },
    );
}

/// The function value below the arguments is off the stack, and nothing is
/// left of the call.
#[test]
fn a_closure_that_returns_with_half_an_expression_done() {
    let src = r#"main {
    by := 3
    f := fn(n: int, m: int) -> int {
        n + (m + (if n > by {
            if m > by {
                return -by
            }
            1
        } else {
            by
        }))
    }
    echo([f(1, 2), f(4, 2), f(4, 5), 100 + f(5, 5)])
}
"#;
    ends(
        src,
        "[6, 7, -3, 97]\n",
        &Counts {
            totals: [92, 2567, 2],
            limited: (92, 13, 38),
            memory: (3079, 5, 13, 3079),
        },
    );
}

/// `break` and `continue` drop the scopes between them and the loop.
#[test]
fn jumps_out_of_nested_blocks() {
    let src = r#"main {
    mut log := ""
    for i, x in [3, 0, 5, 9, 1] {
        a := i * 10
        {
            b := a + x
            if x == 0 {
                c := b
                log = log + "c{c} "
                continue
            }
            {
                d := b * 2
                match x {
                    9 {
                        e := d
                        log = log + "e{e}"
                        break
                    }
                    else {
                        log = log + "d{d} "
                    }
                }
            }
        }
    }
    mut n := 0
    while true {
        n = n + 1
        repeat 3 {
            if n > 2 {
                m := n
                n = m + 5
                break
            }
            n = n + 1
        }
        if n > 9 {
            break
        }
    }
    echo("{log} {n}")
}
"#;
    ends(
        src,
        "d6 c10 d50 e78 14\n",
        &Counts {
            totals: [283, 5135, 2],
            limited: (283, 42, 10),
            memory: (5268, 17, 40, 5268),
        },
    );
}

/// `?` returns out of two loops and three blocks.
#[test]
fn a_question_mark_out_of_loops() {
    let src = r#"total(rows: &[string]) -> Result[int, string] {
    mut sum := 0
    for row in &rows {
        for part in split(row, ",") {
            {
                n := 1 + (2 * parse_int(part)?)
                sum = sum + n
            }
        }
    }
    return Result.Ok(value: sum)
}

main {
    good := ["1,2", "3"]
    bad := ["1,2", "3,x,4", "5"]
    echo(total(&good))
    echo(total(&bad))
}
"#;
    ends(
        src,
        "Result.Ok(value: 15)\nResult.Err(error: \"`x` is not an integer\")\n",
        &Counts {
            totals: [196, 5946, 2],
            limited: (216, 18, 10),
            memory: (5946, 6, 22, 5946),
        },
    );
}

/// The loops of the frame go with it.
#[test]
fn a_return_out_of_loops_of_each_kind() {
    let src = r#"seek(m: Map[string, [int]], wanted: int) -> string {
    repeat 2 {
        for key, values in &m {
            for i in 0..len(values) {
                v := values[i]
                if v == wanted {
                    found := "{key}{i}"
                    return found
                }
            }
        }
    }
    return "-"
}

main {
    m := {"a": [1, 2], "b": [3], "c": [4, 5, 6]}
    echo(seek(clone(m), 3) + seek(clone(m), 6) + seek(m, 7))
}
"#;
    ends(
        src,
        "b0c2-\n",
        &Counts {
            totals: [399, 9494, 2],
            limited: (495, 18, 10),
            memory: (9512, 8, 28, 9512),
        },
    );
}

/// A scope counts as a table with room for 3, 7, 14, or 28 variables: its
/// growth is where the peak is.
#[test]
fn scopes_of_one_to_sixteen_variables() {
    let src = r#"main {
    a1 := 1
    a2 := a1 + 1
    a3 := a2 + 1
    {
        b1 := a3
        b2 := b1
        b3 := b2
        b4 := b3
        b5 := b4
        b6 := b5
        b7 := b6
        b8 := b7
        b9 := b8
        b10 := b9
        b11 := b10
        b12 := b11
        b13 := b12
        b14 := b13
        b15 := b14
        b16 := b15
        echo(b16 + b1)
    }
    a4 := a3 + 1
    echo(a4)
}
"#;
    ends(
        src,
        "6\n4\n",
        &Counts {
            totals: [56, 6202, 2],
            limited: (56, 25, 10),
            memory: (6398, 22, 14, 6398),
        },
    );
}

/// Its first scope is made with all of them at once.
#[test]
fn a_function_of_nine_parameters() {
    let src = r#"nine(a: int, b: int, c: int, d: int, e: int, f: int, g: int, h: int, i: string) -> string {
    j := a + b + c + d + e + f + g + h
    return i + "{j}"
}

main {
    mut s := "."
    for n in 0..3 {
        s = nine(n, 1, 2, 3, 4, 5, 6, 7, s)
    }
    echo(s)
}
"#;
    ends(
        src,
        ".282930\n",
        &Counts {
            totals: [131, 6101, 2],
            limited: (131, 11, 10),
            memory: (6657, 3, 18, 6657),
        },
    );
}

/// Each call gets a copy, which steps and memory count.
#[test]
fn a_closure_copies_the_text_it_captured() {
    let src = r#"main {
    word := repeated("ab", 700)
    mut n := 1
    f := fn(k: int) -> int { len(word) + k + n }
    n = 100
    echo(f(1) + f(2))
    echo(len(word) + n)
}
"#;
    ends(
        src,
        "2805\n1500\n",
        &Counts {
            totals: [47, 8412, 2],
            limited: (69, 7, 10),
            memory: (8412, 4, 34, 8412),
        },
    );
}

/// A list moves into the closure, and each call works on a copy.
#[test]
fn a_closure_copies_the_list_it_took() {
    let src = r#"main {
    xs := [3, 1, 2]
    f := fn(k: int) -> [int] {
        mut mine := clone(xs)
        push(&mut mine, k)
        mine
    }
    echo("{f(4)} {f(5)} {len(f(6))}")
}
"#;
    ends(
        src,
        "[3, 1, 2, 4] [3, 1, 2, 5] 4\n",
        &Counts {
            totals: [62, 3506, 2],
            limited: (80, 8, 10),
            memory: (3722, 5, 9, 3722),
        },
    );
}

/// A number, a text, a list, and an element of one, through loans.
#[test]
fn a_closure_changes_what_is_outside() {
    let src = r#"main {
    mut sum := 0
    mut seen := ""
    mut squares: [int] := []
    mut slots := [0, 0]
    xs := [1, 2, 3, 4]
    echo(map(&xs, fn(x) {
        sum = sum + x
        seen = seen + "{x}"
        push(&mut squares, x * x)
        slots[x % 2] = slots[x % 2] + sum
        sum := x * 2
        sum
    }))
    echo("{sum} {seen} {squares} {slots}")
}
"#;
    ends(
        src,
        "[2, 4, 6, 8]\n10 1234 [1, 4, 9, 16] [13, 7]\n",
        &Counts {
            totals: [234, 8935, 2],
            limited: (244, 15, 10),
            memory: (8935, 12, 16, 8935),
        },
    );
}

/// The inner one lends on what the outer one was lent.
#[test]
fn a_closure_in_a_closure_changes_what_is_outside_both() {
    let src = r#"main {
    rows := [[1, 2], [3], [4, 5]]
    mut cells := 0
    echo(map(&rows, fn(row) {
        mut here := 0
        fold(&row, 0, fn(acc, x) {
            cells = cells + 1
            here = here + x
            acc * 10 + here
        }) + here
    }))
    echo(cells)
}
"#;
    ends(
        src,
        "[16, 6, 58]\n5\n",
        &Counts {
            totals: [247, 12514, 2],
            limited: (270, 12, 10),
            memory: (12514, 6, 9, 12514),
        },
    );
}

/// What it captured outlives the function that made it.
#[test]
fn a_closure_that_is_returned_and_kept() {
    let src = r#"adder(by: int) -> fn(int) -> int {
    base := by * 10
    return fn(n: int) -> int { n + base + by }
}

twice(f: fn(int) -> int, n: int) -> int {
    return f(f(n))
}

main {
    fs := [adder(1), adder(2), fn(n: int) -> int { n * n }]
    for f in &fs {
        echo(twice(f, 3))
    }
}
"#;
    ends(
        src,
        "25\n47\n81\n",
        &Counts {
            totals: [123, 5181, 2],
            limited: (126, 12, 5),
            memory: (5181, 7, 14, 5181),
        },
    );
}

/// The method is found by the value, an `int` or a struct, also behind a
/// loan.
#[test]
fn dyn_calls_and_defaults_that_call_back() {
    let src = r#"trait Sized {
    size(self: &Self, by: int) -> int

    twice(self: &Self) -> int {
        n := self.size(2)
        return n * 2
    }
}

struct Box {
    w: int,
    inside: [dyn Sized]
}

impl Sized for int {
    size(self: &int, by: int) -> int {
        return self * by
    }
}

impl Sized for Box {
    size(self: &Box, by: int) -> int {
        mut n := self.w
        for s in &self.inside {
            n = n + s.twice()
        }
        return n * by
    }
}

main {
    things: [dyn Sized] := [5, Box(w: 1, inside: [2, Box(w: 3, inside: [])])]
    for t in &things {
        echo(t.twice() + t.size(1))
    }
}
"#;
    ends(
        src,
        "25\n105\n",
        &Counts {
            totals: [226, 11053, 2],
            limited: (252, 33, 5),
            memory: (11502, 23, 18, 11502),
        },
    );
}

/// `ensures` reads the arguments, whatever the body did with their names.
#[test]
fn clauses_see_the_values_the_function_was_given() {
    let src = r#"f(n: int, xs: [int]) -> int
    requires n > 0 && len(xs) > 0
    ensures result == n * 10 + len(xs)
{
    result := xs
    n := n * 10
    {
        xs := len(result)
        return n + xs
    }
}

main {
    echo(f(4, [1, 2, 3]))
}
"#;
    ends(
        src,
        "43\n",
        &Counts {
            totals: [50, 3206, 4],
            limited: (62, 14, 10),
            memory: (3769, 8, 15, 3769),
        },
    );
}

/// The clause reads the caller's list as it is when the function ends.
#[test]
fn ensures_on_what_a_mut_parameter_lends() {
    let src = r#"add(xs: &mut [int], n: int) -> int
    ensures result == len(xs)
    ensures xs[len(xs) - 1] == n
{
    push(&mut xs, n)
    n := 0
    return len(xs) + n
}

main {
    mut xs := [1]
    echo(add(&mut xs, 7) + add(&mut xs, 8))
    echo(xs)
}
"#;
    ends(
        src,
        "5\n[1, 7, 8]\n",
        &Counts {
            totals: [79, 3639, 4],
            limited: (102, 13, 10),
            memory: (3847, 7, 16, 3847),
        },
    );
}

/// `Err` is returned as it is; `Ok` is checked and built again.
#[test]
fn a_result_that_ensures_does_not_look_into() {
    let src = r#"half(n: int) -> Result[int, string]
    ensures result * 2 == n
{
    if n % 2 == 1 {
        return Result.Err(error: "odd {n}")
    }
    return Result.Ok(value: n / 2)
}

main {
    for n in 3..=6 {
        echo(half(n))
    }
}
"#;
    ends(
        src,
        "Result.Err(error: \"odd 3\")\nResult.Ok(value: 2)\nResult.Err(error: \"odd 5\")\nResult.Ok(value: 3)\n",
        &Counts {
            totals: [113, 2707, 3],
            limited: (113, 11, 5),
            memory: (3186, 5, 40, 3186),
        },
    );
}

/// Of the struct assigned to, and of the one it is in, the inner first.
#[test]
fn invariants_after_assignments_through_a_loan() {
    let src = r#"struct Range {
    low: int,
    high: int
    invariant low <= high
}

struct Pair {
    first: Range,
    all: [Range]
    invariant first.low >= 0
}

widen(p: &mut Pair, by: int) -> int {
    p.first.high = p.first.high + by
    for i in 0..len(p.all) {
        p.all[i].low = p.all[i].low - by
    }
    p.first = Range(low: 1, ..clone(p.first))
    return p.first.high
}

main {
    mut p := Pair(first: Range(low: 0, high: 2), all: [Range(low: 3, high: 3), Range(high: 9, low: 4)])
    echo(widen(&mut p, 2))
    echo(p)
}
"#;
    ends(
        src,
        "4\nPair(first: Range(low: 1, high: 4), all: [Range(low: 1, high: 3), Range(low: 2, high: 9)])\n",
        &Counts {
            totals: [128, 5824, 4],
            limited: (146, 25, 10),
            memory: (5824, 16, 9, 5824),
        },
    );
}

/// Defaults are computed between two halves of the decode, and each struct
/// read is checked where it lies.
#[test]
fn json_defaults_and_invariants() {
    let src = r#"const FIRST := 2

struct Line {
    name: string,
    count: int := FIRST + 1,
    tags: [string] := ["{FIRST}"]
    invariant count > 0
    invariant len(name) > 0
}

struct Order {
    id: int,
    lines: [Line]
    invariant len(lines) < 4
}

main {
    count := 5
    text := replace("\{'id': 1, 'lines': [\{'name': 'a'\}, \{'name': 'b', 'count': 7\}]\}", "'", "\"")
    order: Result[Order, string] := from_json(text)
    echo(order)
    echo(count)
}
"#;
    ends(
        src,
        "Result.Ok(value: Order(id: 1, lines: [Line(name: \"a\", count: 3, tags: [\"2\"]), Line(name: \"b\", count: 7, tags: [\"2\"])]))\n5\n",
        &Counts {
            totals: [66, 4549, 5],
            limited: (102, 22, 10),
            memory: (5119, 14, 19, 5119),
        },
    );
}

/// Room the frames leave behind counts; the rest is given back.
#[test]
fn a_deep_recursion_and_what_it_leaves() {
    let src = r#"down(n: int, s: string) -> int {
    a := n
    b := s
    if a == 0 {
        return len(b)
    }
    return down(a - 1, b) + 1
}

main {
    echo(down(300, "abc"))
    mut xs: [int] := []
    for i in 0..400 {
        push(&mut xs, i)
    }
    echo(len(xs) + down(20, "d"))
}
"#;
    ends(
        src,
        "303\n421\n",
        &Counts {
            totals: [9010, 463649, 2],
            limited: (9410, 16, 10),
            memory: (497498, 5, 20, 497498),
        },
    );
}

/// Each callee's `n` is another variable; the loan is the first one's.
#[test]
fn a_loan_lent_on_through_three_calls() {
    let src = r#"c(n: &mut int, by: int) -> int {
    before := n
    n = n + by
    return before
}

b(m: &mut int, n: int) -> int {
    x := c(&mut m, n)
    m = m * 2
    return x
}

a(x: &mut int) -> int {
    n := 3
    return b(&mut x, n) + x
}

main {
    mut n := 5
    echo(a(&mut n))
    echo(a(&mut n))
    echo(n)
}
"#;
    ends(
        src,
        "21\n54\n38\n",
        &Counts {
            totals: [76, 4433, 2],
            limited: (76, 22, 10),
            memory: (4433, 2, 15, 4433),
        },
    );
}

/// Elements of rows of a list, and fields, lent, kept in names, and written.
#[test]
fn loans_of_parts_of_parts() {
    let src = r#"struct Row {
    cells: [int],
    sum: int
}

add(cells: &mut [int], i: int, sum: &mut int) -> int {
    cells[i] = cells[i] + 10
    sum = sum + cells[i]
    push(&mut cells, i)
    return cells[i]
}

main {
    mut grid := [Row(cells: [1, 2], sum: 0), Row(cells: [3], sum: 0)]
    mut all := 0
    echo(add(&mut grid[0].cells, 1, &mut all))
    echo(add(&mut grid[1].cells, 0, &mut all))
    {
        row := &mut grid[1]
        row.sum = 7
        cell := &mut row.cells[1]
        cell = cell - 5
    }
    for i, row in &mut grid {
        for c in &mut row.cells {
            c = c * 2
            row_sum := c + i
            all = all + row_sum
        }
    }
    echo(grid)
    echo(all)
}
"#;
    ends(
        src,
        "12\n13\n[Row(cells: [2, 24, 2], sum: 0), Row(cells: [26, -10], sum: 7)]\n71\n",
        &Counts {
            totals: [179, 4824, 2],
            limited: (190, 32, 10),
            memory: (4824, 27, 24, 4824),
        },
    );
}

/// Reads and writes of `xs[i]`, of the variable's own list and of one it
/// lends.
#[test]
fn a_list_changed_by_position() {
    let src = r#"settle(xs: &mut [int]) -> int {
    mut swaps := 0
    for i in 0..len(xs) {
        mut j := i
        while j > 0 && xs[j - 1] > xs[j] {
            t := xs[j]
            xs[j] = xs[j - 1]
            xs[j - 1] = t
            j = j - 1
            swaps = swaps + 1
        }
    }
    return swaps
}

main {
    mut xs := [5, 3, 9, 1]
    xs[0] = xs[1] + xs[2]
    echo(settle(&mut xs))
    echo(xs)
    mut names := ["b", "a"]
    names[0] = names[1] + names[0]
    echo(names)
}
"#;
    ends(
        src,
        "5\n[1, 3, 9, 12]\n[\"ab\", \"a\"]\n",
        &Counts {
            totals: [298, 3917, 2],
            limited: (308, 23, 10),
            memory: (4735, 6, 18, 4735),
        },
    );
}

/// Following a loan costs a step for each 16 parts of its path, under a step
/// limit.
#[test]
fn a_loan_with_a_path_of_twenty_parts() {
    let src = r#"struct Node {
    n: int,
    kids: [Node]
}

chain(d: int) -> Node {
    mut held := [Node(n: 0, kids: [])]
    for i in 1..=d {
        one := pop(&mut held)
        push(&mut held, Node(n: i, kids: [one]))
    }
    return pop(&mut held)
}

follow(node: &mut Node) -> int {
    node.n = node.n * 2
    if len(node.kids) == 0 {
        return node.n
    }
    mut sum := node.n
    {
        again := &mut node.kids[0]
        sum = sum + follow(&mut again)
    }
    return sum
}

main {
    mut root := chain(20)
    echo(follow(&mut root))
    echo(follow(&mut root))
}
"#;
    ends(
        src,
        "420\n840\n",
        &Counts {
            totals: [1332, 59499, 2],
            limited: (2804, 31, 10),
            memory: (64332, 23, 21, 64332),
        },
    );
}

/// `for key, value in &mut m` lends each value by its key.
#[test]
fn a_map_whose_values_are_lent() {
    let src = r#"bump(n: &mut int, by: int) -> int {
    n = n + by
    return n
}

main {
    mut m := {"a": 1, "b": 2}
    mut lists := {1: [1], 2: []}
    for key, n in &mut m {
        bump(&mut n, len(key))
        n = n * 10
    }
    for id, list in &mut lists {
        push(&mut list, id)
        for x in &mut list {
            x = x + id
        }
    }
    for key, n in &m {
        echo("{key}={n}")
    }
    echo(lists)
}
"#;
    ends(
        src,
        "a=20\nb=30\n{1: [2, 2], 2: [4]}\n",
        &Counts {
            totals: [141, 6698, 2],
            limited: (152, 22, 10),
            memory: (6698, 15, 9, 6698),
        },
    );
}

/// Each use of the loan costs a step for each 1,024 bytes of the key, under a
/// step limit.
#[test]
fn a_map_loan_with_a_long_key() {
    let src = r#"main {
    mut m: Map[string, int] := {}
    m.insert(repeated("k", 3000), 1)
    for key, n in &mut m {
        n = n + 1
        n = n + n
        echo(n + len(key))
    }
}
"#;
    ends(
        src,
        "3004\n",
        &Counts {
            totals: [32, 15691, 2],
            limited: (64, 4, 5),
            memory: (15691, 7, 22, 15691),
        },
    );
}

/// A constant is found from every frame, and a variable may have its name.
#[test]
fn constants_at_any_depth() {
    let src = r#"const LIMIT := 3
const TABLE := [10, 20, LIMIT * 10]
const PAIR := (LIMIT, "p{LIMIT}")

deep(n: int) -> int {
    if n > LIMIT {
        LIMIT := n * 100
        return LIMIT + TABLE[2] + PAIR.0
    }
    return deep(n + 1) + TABLE[n - 1]
}

main {
    echo(deep(1))
    for x in TABLE {
        LIMIT := x + 1
        echo("{LIMIT} {PAIR.1}")
    }
    echo(LIMIT)
}
"#;
    ends(
        src,
        "493\n11 p3\n21 p3\n31 p3\n3\n",
        &Counts {
            totals: [129, 5439, 2],
            limited: (132, 19, 10),
            memory: (5892, 7, 18, 5892),
        },
    );
}

/// A constant's invariants are checked by a frame of their own, while the
/// constants are computed.
#[test]
fn constants_whose_structs_are_checked() {
    let src = r#"struct Range {
    low: int := LOW,
    high: int
    invariant low <= high && low >= LOW
}

const BOTH := [Range(high: TOP), Range(low: 2, high: 2)]
const TOP := LOW * 9
const LOW := 1

main {
    LOW := BOTH[0]
    echo(LOW)
    mut n := 0
    for r in BOTH {
        n = n + r.high * TOP
    }
    echo(n)
}
"#;
    ends(
        src,
        "Range(low: 1, high: 9)\n99\n",
        &Counts {
            totals: [33, 4181, 3],
            limited: (47, 18, 10),
            memory: (4181, 15, 5, 4181),
        },
    );
}

/// v0.83 counted a step for each 1,024 bytes of a literal in the audit log's
/// total, which only a run with a step limit does.
#[test]
fn a_long_literal_counts_one_step_without_a_step_limit() {
    let src = r#"main {
    ballast := to_array(0..4000)
    mut n := 0
    for i in 0..3 {
        a := "LONG"
        b := "{i}SHORT"
        n = n + len(a) + len(b)
    }
    echo(n + len(ballast))
}
"#;
    let src = src
        .replace("LONG", &"0123456789".repeat(210))
        .replace("SHORT", &"0123456789".repeat(105));
    let src = src.as_str();
    ends(
        src,
        "13453\n",
        &Counts {
            totals: [86, 513912, 2],
            limited: (8140, 9, 10),
            memory: (513912, 9, 18, 513912),
        },
    );
}

/// A list's room doubles as `push` fills it, and `pop` gives half back: both
/// count.
#[test]
fn lists_that_grow_and_shrink() {
    let src = r#"main {
    mut keep: [[int]] := []
    mut xs: [int] := []
    for i in 0..100 {
        push(&mut xs, i)
        if i == 40 {
            push(&mut keep, clone(xs))
        }
    }
    while len(xs) > 10 {
        x := pop(&mut xs)
        if x % 40 == 0 {
            push(&mut keep, [x])
        }
    }
    push(&mut keep, xs)
    echo(len(keep))
    mut s: Set[int] := {1}
    s.insert(2)
    echo(s)
}
"#;
    ends(
        src,
        "4\n{1, 2}\n",
        &Counts {
            totals: [2783, 19414, 2],
            limited: (7888, 20, 10),
            memory: (19414, 10, 15, 19414),
        },
    );
}

/// The memory is measured when the count has grown by an eighth, and the list
/// is gone at the end: the peak is that of the last measure, and one byte off
/// in a scope, a variable, or an element would move it.
#[test]
fn a_list_that_grows_while_a_loop_binds_two_names() {
    let src = r#"main {
    words := ["a", "bc", "def"]
    mut out := [""]
    for round in 0..200 {
        for i, n in [round, 2, 5] {
            last := "{i}"
            if n == 5 {
                push(&mut out, last)
            }
        }
    }
    echo(len(out))
    for round in 0..200 {
        for i, w in &words {
            push(&mut out, "{i}{w}")
        }
        for k, v in {1: 2, 3: round} {
            push(&mut out, "{k}{v}")
        }
    }
    echo(out[1201])
    out = []
}
"#;
    ends(
        src,
        "202\n3199\n",
        &Counts {
            totals: [27437, 161103, 2],
            limited: (28239, 22, 5),
            memory: (162243, 17, 31, 162243),
        },
    );
}

/// The operand stack has room for four: `x + 1` needs a fifth, and the room
/// it grows to counts.
#[test]
fn an_assignment_with_half_an_expression_done() {
    let src = r#"main {
    ballast := to_array(0..1000)
    go := true
    mut x := 5
    y := 1 + (2 + (3 + (if go {
        x = x + 1
        x
    } else {
        0
    })))
    more := to_array(0..1000)
    echo(y + len(more) + len(ballast))
}
"#;
    ends(
        src,
        "2012\n",
        &Counts {
            totals: [41, 194335, 2],
            limited: (4041, 12, 10),
            memory: (194335, 12, 18, 194335),
        },
    );
}

/// A list copied with the value around it holds no more room than it needs;
/// one copied by itself may.
#[test]
fn a_list_taken_out_of_a_value_by_a_pattern() {
    let src = r#"enum E {
    A,
    B(n: int, xs: [int])
}

main {
    ballast := to_array(0..1000)
    e := E.B(n: 1, xs: [1, 2, 3, 4, 5])
    match e {
        B(n, xs) {
            more := to_array(0..1000)
            echo(n + len(more) + len(ballast))
            echo(xs)
        }
        A { echo("a") }
    }
}
"#;
    ends(
        src,
        "2001\n[1, 2, 3, 4, 5]\n",
        &Counts {
            totals: [47, 195973, 2],
            limited: (4080, 9, 5),
            memory: (195973, 12, 26, 195973),
        },
    );
}

/// A text's room counts, used or not, after every part that is added.
#[test]
fn texts_built_part_by_part() {
    let src = r#"main {
    mut text := ""
    mut lines: [string] := []
    for i in 0..30 {
        text = "{text}{i},"
        line := "n = {i}, {to_decimal(i) * 1.5d}, {i % 2 == 0}, {money(2.50d, "EUR") * i}, {text}"
        push(&mut lines, line)
    }
    echo(len(text))
    echo(lines[29])
}
"#;
    ends(
        src,
        "80\nn = 29, 43.5, false, EUR 72.50, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,\n",
        &Counts {
            totals: [1785, 6891, 2],
            limited: (1785, 10, 10),
            memory: (7406, 7, 26, 7406),
        },
    );
}

/// The log has one record for each `int / int` that was not exact, and none
/// for `%`.
#[test]
fn divisions_that_drop_a_remainder_are_recorded() {
    let src = r#"main {
    mut sum := 0
    for i in 1..=6 {
        sum = sum + 12 / i + i / 4
        half := i / 2
        sum = sum - half % 2
    }
    x := -7
    two := 2
    echo("{sum} {x / two} {x % two} {x / -7}")
}
"#;
    ends(
        src,
        "29 -3 -1 1\n",
        &Counts {
            totals: [183, 1780, 12],
            limited: (183, 10, 10),
            memory: (2345, 5, 17, 2345),
        },
    );
}

/// The place stays while it is empty, and a loan of it finds the new value.
#[test]
fn a_variable_moved_out_of_and_filled_again() {
    let src = r#"struct Box {
    items: [int],
    name: string
}

main {
    mut a := [1, 2]
    b := a
    a = [3]
    push(&mut a, 4)
    mut box := Box(items: b, name: "b")
    old := box
    box = Box(items: a, ..old)
    echo(box)
    a = []
    echo(len(a))
}
"#;
    ends(
        src,
        "Box(items: [3, 4], name: \"b\")\n0\n",
        &Counts {
            totals: [34, 2368, 2],
            limited: (38, 16, 10),
            memory: (2465, 14, 10, 2465),
        },
    );
}

/// In `:=`, in `for`, and in a nested block with the same names.
#[test]
fn patterns_that_take_apart() {
    let src = r#"struct Pair {
    left: int,
    right: (string, [int])
}

main {
    (a, (b, c)) := (1, ("x", [2, 3]))
    {
        mut (c, a) := (a, len(c))
        a = a + c
        echo("{a} {b} {c}")
    }
    Pair(right: (d, _), left: e) := Pair(left: 5, right: ("d", [6]))
    echo("{a}{b}{c}{d}{e}")
    for i, (a, b) in [(1, "p"), (2, "q")] {
        echo("{i}{a}{b}")
    }
    for (b, _) in [(true, 1)] {
        echo(b)
    }
}
"#;
    ends(
        src,
        "3 x 1\n1x[2, 3]d5\n01p\n12q\ntrue\n",
        &Counts {
            totals: [139, 4082, 2],
            limited: (149, 18, 5),
            memory: (4653, 16, 19, 4653),
        },
    );
}

/// `&&` and `||` run their right side only when it matters, as a value and as
/// a condition.
#[test]
fn conditions_that_stop_early() {
    let src = r#"seen(log: &mut [int], n: int, answer: bool) -> bool {
    push(&mut log, n)
    return answer
}

main {
    mut log: [int] := []
    a := seen(&mut log, 1, false) && seen(&mut log, 2, true)
    b := seen(&mut log, 3, true) || seen(&mut log, 4, true)
    if a || (b && !seen(&mut log, 5, false)) {
        push(&mut log, 6)
    }
    mut i := 0
    while i < 3 && log[i] < 5 || i == 3 {
        i = i + 1
    }
    echo("{log} {a} {b} {i}")
}
"#;
    ends(
        src,
        "[1, 3, 5, 6] false true 2\n",
        &Counts {
            totals: [142, 2726, 2],
            limited: (146, 17, 10),
            memory: (2934, 17, 12, 2934),
        },
    );
}

/// Texts, amounts, decimals, and floats compare in one go, and lists and
/// structs one by one.
#[test]
fn comparisons_of_every_kind() {
    let src = r#"main {
    price := money(2.50d, "EUR")
    mut n := 0
    if price * 2 >= money(5d, "EUR") && price != money(0d, "EUR") {
        n = n + 1
    }
    if 1.50d == 1.5d && 0.1 + 0.2 > 0.3 && "ab" < "b" && "é" != "e" {
        n = n + 10
    }
    if [1, 2] == [1, 2] && (1, "a") != (1, "b") && Option.Some(value: 2) == Option.Some(value: 2) {
        n = n + 100
    }
    echo(n)
}
"#;
    ends(
        src,
        "111\n",
        &Counts {
            totals: [120, 1238, 2],
            limited: (120, 13, 10),
            memory: (1574, 10, 44, 1574),
        },
    );
}

/// Closures called by the prelude, whose loops and variables are the
/// interpreter's as any other.
#[test]
fn the_prelude_s_functions_over_a_list() {
    let src = r#"main {
    mut words := ["pear", "fig", "apple", "kiwi"]
    sort_by(&mut words, fn(a, b) { len(a) < len(b) })
    echo(words)
    n := 4
    echo(filter(&words, fn(w) { len(w) == n }))
    echo(fold(&words, "", fn(acc, w) { acc + slice(w, 0, 1) }))
    echo(position(&words, fn(w) { w == "apple" }))
    echo(any(&words, fn(w) { len(w) > 9 }) || all(&words, fn(w) { contains(w, "i") }))
}
"#;
    ends(
        src,
        "[\"fig\", \"pear\", \"kiwi\", \"apple\"]\n[\"pear\", \"kiwi\"]\nfpka\nOption.Some(value: 3)\nfalse\n",
        &Counts {
            totals: [891, 6633, 2],
            limited: (923, 9, 47),
            memory: (6967, 3, 49, 6967),
        },
    );
}

/// The last number of a range is never passed.
#[test]
fn ranges_to_the_ends_of_int() {
    let src = r#"main {
    top := 9223372036854775807
    mut n := 0
    for i in top - 2..=top {
        n = n + 1
    }
    for i in step(-top..=-top - 1, -1) {
        n = n + 10
    }
    for i in step(1..100, 33) {
        n = n + i
    }
    for i in 5..5 {
        n = 0
    }
    echo(n)
    echo(-top - 1)
}
"#;
    ends(
        src,
        "125\n-9223372036854775808\n",
        &Counts {
            totals: [102, 2342, 2],
            limited: (102, 17, 10),
            memory: (2342, 4, 5, 2342),
        },
    );
}

#[test]
fn overflow_in_an_assignment() {
    let src = r#"main {
    mut x := 9223372036854775806
    x = x + 1
    echo(x)
    x = x + 1
}
"#;
    stops(
        src,
        "9223372036854775807\n",
        ("SFR-E0020", 5, 9, "integer overflow evaluating `+`"),
        [11, 1121, 2],
        11,
    );
}

#[test]
fn the_smallest_int_divided_by_minus_one() {
    let src = r#"main {
    low := -9223372036854775807 - 1
    by := -1
    echo(low % 7)
    echo(low / by)
}
"#;
    stops(
        src,
        "-1\n",
        ("SFR-E0020", 5, 10, "integer overflow evaluating `/`"),
        [15, 1237, 2],
        15,
    );
}

#[test]
fn the_remainder_of_the_smallest_int_by_minus_one() {
    let src = r#"main {
    low := -9223372036854775807 - 1
    by := -1
    if low % by == 0 {
        echo("zero")
    }
}
"#;
    stops(
        src,
        "",
        ("SFR-E0020", 4, 8, "integer overflow evaluating `%`"),
        [11, 1237, 2],
        11,
    );
}

#[test]
fn a_division_by_zero_in_a_condition() {
    let src = r#"main {
    for d in [2, 1, 0] {
        if 10 / d > 5 {
            echo(d)
        }
    }
}
"#;
    stops(
        src,
        "1\n",
        ("SFR-E0019", 3, 12, "division by zero"),
        [35, 1970, 2],
        35,
    );
}

#[test]
fn an_index_below_zero_through_a_loan() {
    let src = r#"at(xs: &[int], i: int) -> int {
    return xs[i - 1]
}

main {
    xs := [7]
    echo(at(&xs, 1))
    echo(at(&xs, 0))
}
"#;
    stops(
        src,
        "7\n",
        (
            "SFR-E0021",
            2,
            12,
            "index -1 is out of bounds for an array of length 1",
        ),
        [22, 2279, 2],
        22,
    );
}

#[test]
fn a_write_past_the_end() {
    let src = r#"main {
    mut xs := [1, 2]
    for i in 0..3 {
        xs[i] = xs[0] + i
        echo(xs)
    }
}
"#;
    stops(
        src,
        "[1, 2]\n[1, 2]\n",
        (
            "SFR-E0021",
            4,
            9,
            "index 2 is out of bounds for an array of length 2",
        ),
        [39, 2372, 2],
        43,
    );
}

/// The message shows the parameters by their names.
#[test]
fn a_requires_that_does_not_hold() {
    let src = r#"f(n: int, xs: &[int]) -> int
    requires n < len(xs)
{
    return xs[n]
}

main {
    xs := [1, 2]
    n := 1
    echo(f(n, &xs))
    echo(f(n + 1, &xs))
}
"#;
    stops(
        src,
        "2\n",
        ("SFR-E0105", 11, 10, "contract broken: this call of `f` does not meet `requires n < len(xs)` (line 2): n = 2, xs = [1, 2]"),
        [32, 2456, 4],
        38,
    );
}

/// It shows the argument, not the body's variable of its name.
#[test]
fn an_ensures_that_does_not_hold() {
    let src = r#"f(n: int) -> int
    ensures result > n
{
    n := n * 2
    if n > 10 {
        return n - 20
    }
    return n
}

main {
    echo(f(3))
    echo(f(6))
}
"#;
    stops(
        src,
        "6\n",
        ("SFR-E0105", 6, 9, "contract broken: `f` returned a value that does not meet `ensures result > n` (line 2): result = -8, n = 6"),
        [44, 1719, 4],
        44,
    );
}

/// The `return` it points at is the default's, not the one the compiler wrote
/// for the `impl`.
#[test]
fn an_ensures_of_a_trait_checked_on_a_default() {
    let src = r#"trait Sized {
    size(self: &Self) -> int

    twice(self: &Self) -> int
        ensures result < 10
    {
        n := self.size()
        return n * 2
    }
}

impl Sized for int {
    size(self: &int) -> int {
        return self + 0
    }
}

main {
    small := 4
    big := 5
    echo(small.twice())
    echo(big.twice())
}
"#;
    stops(
        src,
        "8\n",
        ("SFR-E0105", 8, 9, "contract broken: `int.twice` returned a value that does not meet `ensures result < 10` (line 5), which it inherits from `Sized`: result = 10"),
        [59, 2698, 4],
        59,
    );
}

#[test]
fn an_invariant_broken_through_a_loan() {
    let src = r#"struct Range {
    low: int,
    high: int
    invariant low <= high
}

move_up(rs: &mut [Range], by: int) -> int {
    for i in 0..len(rs) {
        rs[i].low = rs[i].low + by
    }
    return by
}

main {
    low := 100
    mut rs := [Range(low: 1, high: 5), Range(low: 1, high: 2)]
    echo(move_up(&mut rs, 1))
    echo(move_up(&mut rs, 1))
    echo(low)
}
"#;
    stops(
        src,
        "1\n",
        ("SFR-E0105", 9, 9, "contract broken: after this assignment the `Range` does not meet `invariant low <= high` (line 4): low = 3, high = 2"),
        [103, 4989, 4],
        115,
    );
}

#[test]
fn a_question_mark_that_stops_main() {
    let src = r#"main {
    for word in ["1", "x"] {
        n := 1 + parse_int(word)?
        echo(n)
    }
}
"#;
    stops(
        src,
        "2\n",
        ("SFR-E0050", 3, 18, "unhandled error: `x` is not an integer"),
        [26, 1977, 2],
        28,
    );
}

/// v0.82 left the names of the struct's fields bound after the decode was
/// refused: a variable of the program with one of those names was then lost,
/// and the interpreter panicked.
#[test]
fn a_broken_invariant_in_json_leaves_the_caller_s_names() {
    let src = r#"// compare_runs: v0.82 panics
struct Range {
    low: int,
    high: int
    invariant low <= high
}

read(text: string) -> int {
    low := 7
    r: Result[Range, string] := from_json(text)
    echo(r)
    return low
}

main {
    mut high := 1
    low := 5
    echo(read(replace("\{'low': 3, 'high': 2\}", "'", "\"")))
    r: Result[Range, string] := from_json(replace("\{'low': 4, 'high': 2\}", "'", "\""))
    echo(r)
    high = high + low
    echo(high)
}
"#;
    ends(
        src,
        "Result.Err(error: \"$: this `Range` does not meet `invariant low <= high`\")\n7\nResult.Err(error: \"$: this `Range` does not meet `invariant low <= high`\")\n6\n",
        &Counts {
            totals: [61, 4401, 2],
            limited: (67, 22, 10),
            memory: (4401, 10, 33, 4401),
        },
    );
}

/// A bit of everything, for the two tests of every limit below.
const MIXED: &str = r#"struct P {
    n: int,
    s: string
}

grow(xs: &mut [int], p: &P, by: int) -> int {
    push(&mut xs, p.n + by)
    if by > 1 {
        s := p.s + "{by}"
        return len(s)
    }
    return xs[0]
}

main {
    mut xs := [1]
    p := P(n: 3, s: "abc")
    add := fn(n: int) -> int { n + xs_len(2) }
    mut sum := 0
    for i, x in [2, 0, 1] {
        sum = sum + grow(&mut xs, &p, x) + add(i)
        match x {
            0 { continue }
            k if k > 1 { sum = sum - k }
            else { break }
        }
    }
    while sum > 20 && xs[0] == 1 {
        sum = sum / 2
    }
    echo("{sum} {xs}")
}

xs_len(n: int) -> int {
    return n * 2
}
"#;

/// Under every step limit from 1 up to the last step but one, the program
/// stops, and at the same place: how many limits in a row stop at a line and
/// column.
#[test]
fn every_step_limit_stops_where_it_did() {
    let expected: &[(u64, u32, u32)] = &[
        (8, 17, 21),
        (10, 17, 10),
        (7, 20, 5),
        (22, 21, 21),
        (5, 20, 5),
        (4, 21, 44),
        (5, 18, 36),
        (4, 21, 44),
        (34, 20, 5),
        (14, 21, 21),
        (5, 20, 5),
        (4, 21, 44),
        (5, 18, 36),
        (4, 21, 44),
        (22, 20, 5),
        (14, 21, 21),
        (5, 20, 5),
        (4, 21, 44),
        (5, 18, 36),
        (4, 21, 44),
        (26, 20, 5),
        (6, 28, 11),
        (1, 29, 9),
        (2, 31, 12),
        (3, 31, 10),
        (6, 31, 18),
        (2, 31, 10),
    ];
    let mut limit = 0;
    for &(count, line, column) in expected {
        for _ in 0..count {
            limit += 1;
            let report = run(MIXED, Some(limit), None);
            let (id, at_line, at_column, _) = stop(&report);
            assert_eq!(
                (id, at_line, at_column),
                ("SFR-E0064", line, column),
                "limit {limit}"
            );
        }
    }
    let report = run(MIXED, Some(limit + 1), None);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "19 [1, 5, 3, 4]\n");
}

/// Memory limits 101 bytes apart: the bytes that were too many, and where.
#[test]
fn every_memory_limit_stops_where_it_did() {
    let expected: &[(u64, u32, u32)] = &[
        (416, 1, 1),
        (416, 1, 1),
        (416, 1, 1),
        (416, 1, 1),
        (672, 1, 1),
        (672, 1, 1),
        (752, 1, 1),
        (1202, 1, 1),
        (1202, 1, 1),
        (1202, 1, 1),
        (1202, 1, 1),
        (1221, 1, 1),
        (1370, 17, 10),
        (1483, 17, 10),
        (1579, 17, 10),
        (1694, 17, 10),
        (2257, 17, 10),
        (2257, 17, 10),
        (2257, 17, 10),
        (2257, 17, 10),
        (2257, 17, 10),
        (2257, 17, 10),
        (2465, 17, 10),
        (2465, 17, 10),
        (3123, 20, 5),
        (3123, 20, 5),
        (3123, 20, 5),
        (3123, 20, 5),
        (3123, 20, 5),
        (3123, 20, 5),
        (3685, 20, 5),
        (3685, 20, 5),
        (3685, 20, 5),
        (3685, 20, 5),
        (3685, 20, 5),
        (3685, 20, 5),
        (3752, 21, 35),
        (4909, 21, 21),
        (4909, 21, 21),
        (4909, 21, 21),
        (4909, 21, 21),
        (4909, 21, 21),
        (4909, 21, 21),
        (4909, 21, 21),
        (4909, 21, 21),
        (4909, 21, 21),
        (4909, 21, 21),
        (4909, 21, 21),
        (5101, 7, 5),
        (5101, 7, 5),
        (5357, 8, 5),
        (5357, 8, 5),
        (5357, 8, 5),
        (5457, 9, 22),
        (5830, 9, 14),
        (5830, 9, 14),
        (5830, 9, 14),
    ];
    let mut limit = 0;
    for &(bytes, line, column) in expected {
        limit += 101;
        let report = run(MIXED, None, Some(limit));
        let (id, at_line, at_column, message) = stop(&report);
        assert_eq!(
            (id, at_line, at_column),
            ("SFR-E0109", line, column),
            "limit {limit}"
        );
        assert!(
            message.contains(&format!("take {bytes} bytes")),
            "limit {limit}: {message}"
        );
    }
    let report = run(MIXED, None, Some(limit + 101));
    assert!(report.ok, "{}", render_human(&report.diagnostics));
}
