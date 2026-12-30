//! v0.69: a `return` ends its path. The move checker no longer counts a
//! move on a path that leaves the function (by `return`, or by a call of
//! `panic`) against the code after it, or as a move that reaches the next
//! iteration of a loop. Every accepted program here is also run, so the
//! interpreter's own check for a moved slot sees each of them; every
//! rejected one sits next to an accepted shape it resembles.

use sarfarc::{check_source, render_human, run_source};

fn assert_run(src: &str, expected: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        report.ok,
        "expected success, got\n{}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected);
}

/// The ids `sarfar check` reports, in order. A rejected program never runs.
fn ids(src: &str) -> Vec<String> {
    let report = check_source("test.sfr", src);
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok || report.diagnostics.is_empty());
    if !report.diagnostics.is_empty() {
        assert_eq!(executed.stdout, "");
    }
    report.diagnostics.iter().map(|d| d.id.clone()).collect()
}

/// The lines (1-based) of the diagnostics with `id`.
fn lines(src: &str, id: &str) -> Vec<u32> {
    check_source("test.sfr", src)
        .diagnostics
        .iter()
        .filter(|d| d.id == id)
        .map(|d| d.span.start.line)
        .collect()
}

#[test]
fn a_value_returned_inside_an_if_is_still_live_after_it() {
    // The benchmark's shape: SFR-E0028 on the second `return` before v0.69.
    assert_run(
        "\
f(flag: bool) -> [int] {
    out: [int] := [1]
    if flag {
        return out
    }
    return out
}

main {
    echo(f(true))
    echo(f(false))
}
",
        "[1]\n[1]\n",
    );
}

#[test]
fn a_move_in_a_branch_that_does_not_return_is_still_a_move() {
    let src = "\
consume(xs: [int]) -> int {
    return len([xs][0])
}

f(flag: bool) -> [int] {
    out: [int] := [1]
    if flag {
        consume(out)
    }
    return out
}

main {
    echo(f(true))
}
";
    assert_eq!(ids(src), ["SFR-E0028"]);
    assert_eq!(lines(src, "SFR-E0028"), [10]);
}

#[test]
fn a_return_in_only_one_arm_of_a_nested_if_does_not_end_the_outer_branch() {
    let src = "\
f(a: bool, b: bool) -> [int] {
    out: [int] := [1]
    if a {
        if b {
            return out
        }
        echo(len(out))
        kept := out
    }
    return out
}

main {
    echo(f(true, false))
}
";
    assert_eq!(ids(src), ["SFR-E0028"]);
    assert_eq!(lines(src, "SFR-E0028"), [10]);
    // With both arms of the inner `if` returning, the outer branch returns.
    assert_run(
        "\
f(a: bool, b: bool) -> [int] {
    mut out: [int] := [1]
    if a {
        if b {
            return out
        } else {
            push(&mut out, 9)
            return out
        }
    }
    push(&mut out, 2)
    return out
}

main {
    echo(f(true, true))
    echo(f(true, false))
    echo(f(false, false))
}
",
        "[1]\n[1, 9]\n[1, 2]\n",
    );
}

#[test]
fn else_if_chains_and_nested_blocks_that_return() {
    assert_run(
        "\
pick(n: int) -> [int] {
    out: [int] := [n]
    if n == 0 {
        return out
    } else if n == 1 {
        {
            return out
        }
    } else if n == 2 {
        kept := out
        return kept
    }
    return [len(out), n]
}

main {
    echo(pick(0))
    echo(pick(1))
    echo(pick(2))
    echo(pick(3))
}
",
        "[0]\n[1]\n[2]\n[1, 3]\n",
    );
    // An `else if` that moves without returning still counts.
    let src = "\
pick(n: int) -> [int] {
    out: [int] := [n]
    if n == 0 {
        return out
    } else if n == 1 {
        kept := out
    }
    return out
}

main {
    echo(pick(1))
}
";
    assert_eq!(ids(src), ["SFR-E0028"]);
}

#[test]
fn match_arms_that_return_contribute_nothing_after_the_match() {
    assert_run(
        "\
first_of(xs: &[int]) -> Option[int] {
    if len(xs) == 0 {
        return Option.None
    }
    return Option.Some(value: xs[0])
}

first_or(xs: [int], fallback: [int]) -> [int] {
    mut out := fallback
    match first_of(&xs) {
        Some(value: n) {
            if n < 0 {
                return out
            }
        }
        None {
            return out
        }
    }
    push(&mut out, 7)
    return out
}

main {
    echo(first_or([], [1]))
    echo(first_or([-1], [2]))
    echo(first_or([5], [3]))
}
",
        "[1]\n[2]\n[3, 7]\n",
    );
    // An arm that moves and goes on is still a move.
    let src = "\
first_of(xs: &[int]) -> Option[int] {
    if len(xs) == 0 {
        return Option.None
    }
    return Option.Some(value: xs[0])
}

first_or(xs: [int], fallback: [int]) -> [int] {
    match first_of(&xs) {
        Some(value: n) {
            kept := fallback
        }
        None {
            return fallback
        }
    }
    return fallback
}

main {
    echo(first_or([], [1]))
}
";
    assert_eq!(ids(src), ["SFR-E0028"]);
    assert_eq!(lines(src, "SFR-E0028"), [17]);
}

#[test]
fn branches_of_if_and_match_used_as_values_may_return() {
    assert_run(
        "\
total(given: [int], flag: bool) -> [int] {
    mut xs := given
    n := if flag {
        return xs
    } else {
        len(xs)
    }
    m := match n {
        0 {
            return xs
        }
        else {
            n * 10
        }
    }
    push(&mut xs, m)
    return xs
}

main {
    echo(total([1, 2], true))
    echo(total([], false))
    echo(total([4], false))
}
",
        "[1, 2]\n[]\n[4, 10]\n",
    );
    let src = "\
total(xs: [int], flag: bool) -> [int] {
    n := if flag {
        kept := xs
        1
    } else {
        len(xs)
    }
    return xs
}

main {
    echo(total([1, 2], true))
}
";
    assert_eq!(ids(src), ["SFR-E0028"]);
}

#[test]
fn a_return_inside_a_loop_is_not_a_move_into_the_next_iteration() {
    // The benchmark's loop shape: SFR-E0030 and two SFR-E0028 before v0.69.
    assert_run(
        "\
g(xs: [int], flag: bool) -> [int] {
    mut out: [int] := []
    for x in &xs {
        if flag {
            return out
        }
        push(&mut out, x)
    }
    return out
}

main {
    echo(g([1, 2], false))
    echo(g([1, 2], true))
}
",
        "[1, 2]\n[]\n",
    );
}

#[test]
fn return_of_a_call_and_a_consuming_call_before_return_in_a_loop() {
    assert_run(
        "\
total(xs: [int]) -> int {
    mut sum := 0
    for x in &xs {
        sum = sum + x
    }
    return sum
}

first_big(rows: [[int]], limit: int) -> int {
    mut seen: [int] := []
    for row in &rows {
        if len(row) > limit {
            return total(seen)
        }
        if len(row) == 0 {
            n := total(seen)
            return n * 100
        }
        push(&mut seen, len(row))
    }
    return total(seen) * -1
}

main {
    echo(first_big([[1], [1, 2], [1, 2, 3]], 2))
    echo(first_big([[1], [], [1, 2, 3]], 2))
    echo(first_big([[1], [1, 2]], 5))
}
",
        "3\n100\n-3\n",
    );
}

#[test]
fn a_move_in_a_loop_that_can_reach_the_next_iteration_is_still_e0030() {
    // A move followed by a `return` in only one inner arm.
    let src = "\
total(xs: [int]) -> int {
    return len([xs][0])
}

f(rows: [int], a: bool) -> int {
    mut seen: [int] := []
    for row in &rows {
        n := total(seen)
        if a {
            return n
        }
    }
    return 0
}

main {
    echo(f([1], true))
}
";
    assert_eq!(ids(src), ["SFR-E0030"]);
    assert_eq!(lines(src, "SFR-E0030"), [8]);
    // A move, then `continue`.
    let src = "\
total(xs: [int]) -> int {
    return len([xs][0])
}

f(rows: [int]) -> int {
    mut seen: [int] := []
    for row in &rows {
        if row == 1 {
            n := total(seen)
            continue
        }
        return 0
    }
    return 0
}

main {
    echo(f([1]))
}
";
    assert_eq!(ids(src), ["SFR-E0030"]);
    assert_eq!(lines(src, "SFR-E0030"), [9]);
    // A move at the end of the body.
    let src = "\
total(xs: [int]) -> int {
    return len([xs][0])
}

f(rows: [int]) -> int {
    mut seen: [int] := []
    for row in &rows {
        if row == 1 {
            return 1
        }
        n := total(seen)
    }
    return 0
}

main {
    echo(f([1]))
}
";
    assert_eq!(ids(src), ["SFR-E0030"]);
}

#[test]
fn while_and_repeat_loops_follow_the_same_rule() {
    assert_run(
        "\
f(limit: int) -> [int] {
    mut out: [int] := []
    mut i := 0
    while i < 10 {
        if i == limit {
            return out
        }
        push(&mut out, i)
        i = i + 1
    }
    return [99]
}

g(limit: int) -> [int] {
    mut out: [int] := []
    repeat 5 {
        n := len(out)
        if n == limit {
            return out
        }
        push(&mut out, n)
    }
    return [99]
}

main {
    echo(f(3))
    echo(f(20))
    echo(g(2))
    echo(g(9))
}
",
        "[0, 1, 2]\n[99]\n[0, 1]\n[99]\n",
    );
    let src = "\
g(limit: int) -> [int] {
    mut out: [int] := []
    repeat 5 {
        kept := out
    }
    return [99]
}

main {
    echo(g(2))
}
";
    assert_eq!(ids(src), ["SFR-E0030"]);
    // The condition of a `while` runs again on every iteration, so a move
    // there is SFR-E0030 even when the body returns.
    let src = "\
total(xs: [int]) -> int {
    return len([xs][0])
}

f() -> int {
    out: [int] := [1]
    while total(out) > 0 {
        return 1
    }
    return 0
}

main {
    echo(f())
}
";
    assert_eq!(ids(src), ["SFR-E0030"]);
}

#[test]
fn nested_loops_returning_from_the_inner_one() {
    assert_run(
        "\
seek(grid: [[int]], target: int) -> [int] {
    mut path: [int] := []
    for row in &grid {
        for cell in &row {
            if cell == target {
                return path
            }
            push(&mut path, cell)
        }
    }
    return []
}

main {
    echo(seek([[1, 2], [3, 4]], 3))
    echo(seek([[1, 2], [3, 4]], 9))
}
",
        "[1, 2]\n[]\n",
    );
}

#[test]
fn break_after_a_move_leaves_the_value_moved_after_the_loop() {
    // `break` leaves the loop, so the move does not reach the next iteration.
    assert_run(
        "\
f(xs: [int]) -> [int] {
    mut out: [int] := [0]
    mut kept: [int] := []
    for x in &xs {
        if x == 2 {
            kept = out
            break
        }
    }
    return kept
}

main {
    echo(f([1, 2, 3]))
    echo(f([1]))
}
",
        "[0]\n[]\n",
    );
    // After the loop it may be moved: SFR-E0028.
    let src = "\
f(xs: [int]) -> [int] {
    mut out: [int] := [0]
    mut kept: [int] := []
    for x in &xs {
        if x == 2 {
            kept = out
            break
        }
    }
    return out
}

main {
    echo(f([1, 2, 3]))
}
";
    assert_eq!(ids(src), ["SFR-E0028"]);
    assert_eq!(lines(src, "SFR-E0028"), [10]);
    // Breaking out of the inner loop still reaches the outer loop's next
    // iteration with a value declared outside both.
    let src = "\
f(grid: [[int]]) -> [int] {
    mut out: [int] := [0]
    mut kept: [int] := []
    for row in &grid {
        for x in &row {
            kept = out
            break
        }
    }
    return kept
}

main {
    echo(f([[1], [2]]))
}
";
    assert_eq!(ids(src), ["SFR-E0030"]);
    // A value declared in the outer loop's body, moved before `break` out
    // of the inner loop, is moved once per outer iteration: fine, and
    // moved after the inner loop.
    assert_run(
        "\
f(grid: [[int]]) -> [int] {
    mut kept: [int] := []
    for row in &grid {
        mut mine: [int] := [len(row)]
        for x in &row {
            kept = mine
            break
        }
    }
    return kept
}

main {
    echo(f([[1], [2, 3]]))
}
",
        "[2]\n",
    );
    let src = "\
f(grid: [[int]]) -> [int] {
    mut kept: [int] := []
    for row in &grid {
        mut mine: [int] := [len(row)]
        for x in &row {
            kept = mine
            break
        }
        echo(mine)
    }
    return kept
}

main {
    echo(f([[1], [2, 3]]))
}
";
    assert_eq!(ids(src), ["SFR-E0028"]);
}

#[test]
fn a_loop_that_runs_zero_times_does_not_bring_a_moved_value_back() {
    // Before v0.69 the state after a loop was the state at the end of its
    // body, so an assignment in a body that never ran made `x` live, and the
    // interpreter stopped with SFR-E0025.
    for head in ["for i in 0..n", "while n > 5", "repeat n"] {
        let src = format!(
            "\
f(n: int) -> [int] {{
    mut x := [1]
    y := x
    {head} {{
        x = [3]
    }}
    return x
}}

main {{
    echo(f(0))
}}
"
        );
        assert_eq!(ids(&src), ["SFR-E0028"], "{head}");
    }
    // A loop that always runs is still joined with the state before it:
    // refused, never wrong.
    let src = "\
main {
    mut x := [1]
    y := x
    while true {
        x = [3]
        break
    }
    echo(x)
}
";
    assert_eq!(ids(src), ["SFR-E0028"]);
    // Assigned before the loop and in it: live after it.
    assert_run(
        "\
f(n: int) -> [int] {
    mut x := [1]
    y := x
    x = [2]
    for i in 0..n {
        x = [3]
    }
    return x
}

main {
    echo(f(0))
    echo(f(2))
}
",
        "[2]\n[3]\n",
    );
}

#[test]
fn panic_ends_its_path_like_return() {
    assert_run(
        "\
check(xs: [int]) -> [int] {
    mut seen: [int] := []
    for x in &xs {
        if x < 0 {
            kept := seen
            panic(\"negative after {len(kept)}\")
        }
        push(&mut seen, x)
    }
    return seen
}

main {
    echo(check([1, 2]))
}
",
        "[1, 2]\n",
    );
    let report = run_source(
        "test.sfr",
        "\
check(xs: [int]) -> [int] {
    mut seen: [int] := []
    for x in &xs {
        if x < 0 {
            kept := seen
            panic(\"negative after {len(kept)}\")
        }
        push(&mut seen, x)
    }
    return seen
}

main {
    echo(check([1, -2]))
}
",
    );
    assert!(!report.ok);
    assert_eq!(report.diagnostics[0].id, "SFR-E0061");
    assert!(report.diagnostics[0].message.contains("negative after 1"));
    // `panic` used as a branch's value ends that branch too.
    assert_run(
        "\
f(given: [int], ok: bool) -> [int] {
    mut xs := given
    n := if ok {
        len(xs)
    } else {
        kept := xs
        panic(\"refused {len(kept)}\")
    }
    push(&mut xs, n)
    return xs
}

main {
    echo(f([5], true))
}
",
        "[5, 1]\n",
    );
    // Until v0.73 a user function named `panic` was an ordinary call,
    // after which the path went on. Since v0.74 a program cannot declare
    // one (SFR-E0007), so `panic(...)` always ends its path.
    let src = "\
panic(xs: [int]) -> int {
    return len(xs)
}

f(flag: bool) -> [int] {
    out: [int] := [1]
    if flag {
        panic(out)
    }
    return out
}

main {
    echo(f(true))
}
";
    assert_eq!(ids(src), ["SFR-E0007"]);
}

#[test]
fn try_returns_early_and_the_value_stays_moved() {
    assert_run(
        "\
size(xs: [int]) -> Result[int, string] {
    if len(xs) == 0 {
        return Result.Err(error: \"empty\")
    }
    return Result.Ok(value: len(xs))
}

f(rows: [[int]]) -> Result[int, string] {
    mut seen: [int] := []
    for row in &rows {
        if len(row) > 2 {
            n := size(seen)?
            return Result.Ok(value: n * 10)
        }
        push(&mut seen, len(row))
    }
    return Result.Ok(value: 0)
}

main {
    echo(f([[1], [1, 2, 3]]))
    echo(f([[1, 2, 3]]))
    echo(f([[1]]))
}
",
        "Result.Ok(value: 10)\nResult.Err(error: \"empty\")\nResult.Ok(value: 0)\n",
    );
    // `?` does not end the path when it succeeds.
    let src = "\
size(xs: [int]) -> Result[int, string] {
    return Result.Ok(value: len([xs][0]))
}

f(xs: [int]) -> Result[int, string] {
    n := size(xs)?
    m := size(xs)?
    return Result.Ok(value: n + m)
}

main {
    echo(f([1]))
}
";
    assert_eq!(ids(src), ["SFR-E0028"]);
    let src = "\
size(xs: [int]) -> Result[int, string] {
    return Result.Ok(value: len([xs][0]))
}

f(rows: [[int]]) -> Result[int, string] {
    seen: [int] := []
    for row in &rows {
        n := size(seen)?
    }
    return Result.Ok(value: 0)
}

main {
    echo(f([[1]]))
}
";
    assert_eq!(ids(src), ["SFR-E0030"]);
}

#[test]
fn a_return_inside_a_closure_does_not_end_the_loop_around_it() {
    let src = "\
total(xs: [int]) -> int {
    return len([xs][0])
}

f(rows: [int]) -> int {
    seen: [int] := []
    for row in &rows {
        g := fn(n: int) -> int {
            return n
        }
        k := total(seen)
    }
    return 0
}

main {
    echo(f([1]))
}
";
    assert_eq!(ids(src), ["SFR-E0030"]);
    // A closure body's own `return` ends the closure's paths.
    assert_run(
        "\
main {
    pick := fn(flag: bool) -> [int] {
        mut out: [int] := [1]
        if flag {
            return out
        }
        push(&mut out, 2)
        return out
    }
    echo(pick(true))
    echo(pick(false))
}
",
        "[1]\n[1, 2]\n",
    );
}

#[test]
fn diagnostics_stay_in_source_order() {
    // A move in a loop is decided at the end of its path, but reported
    // where it was, before a later use of the moved value.
    let src = "\
total(xs: [int]) -> int {
    return len([xs][0])
}

f(rows: [int]) -> int {
    seen: [int] := []
    for row in &rows {
        n := total(seen)
        echo(seen)
    }
    return 0
}

main {
    echo(f([1]))
}
";
    assert_eq!(ids(src), ["SFR-E0030", "SFR-E0028"]);
}

#[test]
fn structs_returned_from_a_loop() {
    assert_run(
        "\
struct Ledger {
    lines: [int],
    total: int
}

post(entries: [int]) -> Ledger {
    mut ledger := Ledger(lines: [], total: 0)
    for e in &entries {
        if e == 0 {
            return ledger
        }
        ledger.total = ledger.total + e
        push(&mut ledger.lines, e)
    }
    return ledger
}

main {
    a := post([5, 7, 0, 9])
    echo(a.lines)
    echo(a.total)
    b := post([1, 2])
    echo(b.total)
}
",
        "[5, 7]\n12\n3\n",
    );
}

#[test]
fn paths_that_all_break_or_continue_end_the_code_after_them() {
    // The type checker does not call the statement after this `if`
    // unreachable, but no path reaches it, so its move adds nothing.
    assert_run(
        "\
consume(xs: [int]) -> int {
    return len(xs)
}

f(xs: [int]) -> [int] {
    out: [int] := [7]
    for x in &xs {
        if x == 1 {
            break
        } else {
            continue
        }
        n := consume(out)
    }
    return out
}

main {
    echo(f([1, 2]))
}
",
        "[7]\n",
    );
    // A `match` whose arms break, return, or go on.
    assert_run(
        "\
f(xs: [int]) -> [int] {
    mut out: [int] := []
    for x in &xs {
        match x {
            0 {
                break
            }
            9 {
                return out
            }
            else {
                push(&mut out, x)
            }
        }
    }
    push(&mut out, -1)
    return out
}

main {
    echo(f([1, 2, 0, 5]))
    echo(f([1, 9, 5]))
    echo(f([3]))
}
",
        "[1, 2, -1]\n[1]\n[3, -1]\n",
    );
    let src = "\
f(xs: [int]) -> [int] {
    mut out: [int] := []
    mut kept: [int] := []
    for x in &xs {
        match x {
            0 {
                kept = out
            }
            9 {
                return out
            }
            else {
                push(&mut out, x)
            }
        }
    }
    return kept
}

main {
    echo(f([1]))
}
";
    assert_eq!(ids(src), ["SFR-E0030"]);
}

#[test]
fn a_branch_value_that_returns_inside_a_loop() {
    assert_run(
        "\
f(xs: [int]) -> [int] {
    mut out: [int] := []
    for x in &xs {
        n := if x < 0 {
            return out
        } else {
            x * 2
        }
        push(&mut out, n)
    }
    return out
}

main {
    echo(f([1, 2]))
    echo(f([1, -2, 3]))
}
",
        "[2, 4]\n[2]\n",
    );
}

#[test]
fn a_path_does_not_end_inside_the_right_side_of_and_or() {
    // `a || (...)` may skip its right side, so a `return` or `panic` there
    // ends nothing: the moves around it still count.
    let refused = [
        // In an `if` branch: `xs` is moved after it.
        "\
consume(xs: [int]) -> int {
    return len([xs][0])
}

f(xs: [int], a: bool) -> int {
    if a {
        n := consume(xs)
        ok := a || (if n > 5 { return 1 } else { panic(\"y\") })
    }
    return len(xs)
}

main {
    echo(f([1, 2, 3], true))
}
",
        // `&&`.
        "\
consume(xs: [int]) -> int {
    return len([xs][0])
}

f(xs: [int], a: bool) -> int {
    if a {
        n := consume(xs)
        ok := !a && (if n > 5 { return 1 } else { panic(\"y\") })
    }
    return len(xs)
}

main {
    echo(f([1, 2, 3], true))
}
",
        // A value `match` whose arms all panic.
        "\
consume(xs: [int]) -> int {
    return len([xs][0])
}

f(xs: [int], o: Option[int]) -> int {
    if len(xs) > 0 {
        n := consume(xs)
        ok := n > 0 || (match o { Some(value: v) { panic(\"a\") } None { panic(\"b\") } })
    }
    return len(xs)
}

main {
    echo(f([1, 2, 3], Option.None))
}
",
        // In a `match` guard.
        "\
consume(xs: [int]) -> int {
    return len([xs][0])
}

f(xs: [int], o: Option[int]) -> int {
    match o {
        Some(value: v) if v > 0 || (if v < -5 { panic(\"x\") } else { panic(\"y\") }) {
            n := consume(xs)
        }
        else {}
    }
    return len(xs)
}

main {
    echo(f([1, 2, 3], Option.Some(value: 1)))
}
",
    ];
    for src in refused {
        assert_eq!(ids(src), ["SFR-E0028"], "{src}");
    }
    // In a loop body: the move reaches the next iteration.
    let src = "\
consume(xs: [int]) -> int {
    return len([xs][0])
}

f(xs: [int], a: bool) -> int {
    mut total := 0
    for i in 0..3 {
        total = total + consume(xs)
        ok := a || (if i > 5 { return 1 } else { panic(\"y\") })
    }
    return total
}

main {
    echo(f([1, 2, 3], true))
}
";
    assert_eq!(ids(src), ["SFR-E0030"]);
    // In a `while` condition: the body and the code after the loop run.
    let src = "\
consume(xs: [int]) -> int {
    return len([xs][0])
}

f(xs: [int], a: bool) -> int {
    mut i := 0
    mut total := 0
    while a || (if i > 5 { panic(\"x\") } else { panic(\"y\") }) {
        total = total + consume(xs)
        i = i + 1
        if i > 2 {
            break
        }
    }
    return total
}

main {
    echo(f([1, 2, 3], true))
}
";
    assert_eq!(ids(src), ["SFR-E0030"]);
    // The accepted counterparts: no move around the operator, or a clone.
    assert_run(
        "\
consume(xs: [int]) -> int {
    return len([xs][0])
}

f(xs: [int], a: bool) -> int {
    mut total := 0
    for i in 0..3 {
        total = total + consume(clone(xs))
        ok := a || (if i > 5 { return 1 } else { panic(\"y\") })
    }
    if a {
        n := consume(clone(xs))
        ok := !a && (if n > 5 { return 1 } else { panic(\"y\") })
    }
    return total + len(xs)
}

main {
    echo(f([1, 2, 3], true))
}
",
        "12\n",
    );
    let report = run_source(
        "test.sfr",
        "\
f(a: bool) -> int {
    ok := a || (if 1 > 5 { return 1 } else { panic(\"right side ran\") })
    return 0
}

main {
    echo(f(true))
    echo(f(false))
}
",
    );
    assert!(!report.ok);
    assert_eq!(report.stdout, "0\n");
    assert_eq!(report.diagnostics[0].id, "SFR-E0061");
}

#[test]
fn a_move_in_a_loop_is_reported_once_whatever_paths_go_round() {
    let src = "\
consume(xs: [int]) -> int {
    return len([xs][0])
}

f(n: int) -> int {
    xs := [1]
    mut k := 0
    for i in 0..3 {
        k = k + consume(xs)
        if i == 0 {
            continue
        }
        if i == 1 {
            continue
        }
        if i == 2 {
            k = k + 1
        } else {
            continue
        }
    }
    return k
}

main {
    echo(f(1))
}
";
    assert_eq!(ids(src), ["SFR-E0030"]);
    assert_eq!(lines(src, "SFR-E0030"), [9]);
}
