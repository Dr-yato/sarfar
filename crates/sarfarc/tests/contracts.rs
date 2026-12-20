//! v0.74: contracts. `requires` and `ensures` clauses between a function's
//! return type and its body, `invariant` clauses after a struct's fields,
//! and the `sum` built-in the clauses need. A clause that does not hold
//! stops the program with `SFR-E0105`; a clause that would change
//! something, or code that would get around one, is `SFR-E0106` before the
//! program runs. Contracts are always checked: nothing turns them off.

use sarfarc::{
    check_source, completions_at, contracts_at, definition_at, format_source, prepare_rename_at,
    references_at, rename_at, render_human, run_source, test_source, type_at, Category,
    CompletionKind, Diagnostic,
};

fn assert_run(src: &str, expected: &str) {
    let report = run_source("test.sfr", src);
    assert!(
        report.ok,
        "expected success, got\n{}\n{src}",
        render_human(&report.diagnostics)
    );
    assert_eq!(report.stdout, expected, "{src}");
}

/// The one diagnostic of a program that must not check, and that must not
/// run either.
fn only_static(src: &str, id: &str) -> Diagnostic {
    let diags = check_source("test.sfr", src).diagnostics;
    assert_eq!(diags.len(), 1, "{src}\n{}", render_human(&diags));
    assert_eq!(diags[0].id, id, "{src}\n{}", render_human(&diags));
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert_eq!(executed.stdout, "");
    diags[0].clone()
}

/// A program that checks and then stops with `id`; also what it printed
/// before it stopped.
fn stops(src: &str, id: &str) -> (Diagnostic, String) {
    let checked = check_source("test.sfr", src);
    assert!(
        checked.ok,
        "expected the program to check:\n{src}\n{}",
        render_human(&checked.diagnostics)
    );
    let report = run_source("test.sfr", src);
    assert!(
        !report.ok,
        "expected a runtime error, got {}\n{src}",
        report.stdout
    );
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(
        report.diagnostics[0].id,
        id,
        "{src}\n{}",
        render_human(&report.diagnostics)
    );
    (report.diagnostics[0].clone(), report.stdout)
}

fn broken(src: &str) -> Diagnostic {
    let (d, _) = stops(src, "SFR-E0105");
    assert_eq!(d.category, Category::Contract);
    d
}

fn refused(src: &str) -> Diagnostic {
    let d = only_static(src, "SFR-E0106");
    assert_eq!(d.category, Category::Contract);
    d
}

fn fix_of(d: &Diagnostic) -> &str {
    d.suggested_fix.as_deref().unwrap_or_default()
}

fn line_of(src: &str, needle: &str) -> u32 {
    let at = src
        .lines()
        .position(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("no line with `{needle}` in\n{src}"));
    at as u32 + 1
}

const PLAN: &str = r#"payment_plan(total: money, instalments: int) -> [money]
    requires instalments > 0
    requires sign(total) >= 0
    ensures len(result) == instalments
    ensures sum(result) == total
{
    return split(total, instalments, Leftover.Spread)
}
"#;

// ---------------------------------------------------------------- requires

#[test]
fn clauses_that_hold_change_nothing() {
    let src = format!(
        "{PLAN}
main {{
    parts := payment_plan(money(100d, \"EUR\"), 3)
    echo(parts)
}}
"
    );
    assert_run(&src, "[EUR 33.34, EUR 33.33, EUR 33.33]\n");
}

#[test]
fn a_broken_requires_stops_at_the_call_and_shows_the_values() {
    let src = format!(
        "{PLAN}
main {{
    echo(\"before\")
    parts := payment_plan(money(100d, \"EUR\"), 0)
    echo(parts)
}}
"
    );
    let (d, out) = stops(&src, "SFR-E0105");
    assert_eq!(out, "before\n");
    assert_eq!(d.category, Category::Contract);
    assert_eq!(
        d.message,
        "contract broken: this call of `payment_plan` does not meet `requires instalments > 0` (line 2): instalments = 0"
    );
    // The call, not the clause: the caller is what is wrong.
    assert_eq!(d.span.start.line, line_of(&src, "parts := payment_plan"));
    assert_eq!(d.span.start.column, 14);
    assert!(fix_of(&d).contains("`instalments > 0`"), "{}", fix_of(&d));
    assert!(render_human(&[d]).contains("docs/diagnostics.md#sfr-e0105"));
}

#[test]
fn requires_clauses_are_checked_in_order_and_the_first_broken_one_is_named() {
    let src = format!(
        "{PLAN}
main {{
    parts := payment_plan(money(-1d, \"EUR\"), 0)
}}
"
    );
    assert!(broken(&src).message.contains("`requires instalments > 0`"));
    let src = format!(
        "{PLAN}
main {{
    parts := payment_plan(money(-1d, \"EUR\"), 2)
}}
"
    );
    let d = broken(&src);
    assert!(
        d.message
            .ends_with("does not meet `requires sign(total) >= 0` (line 3): total = EUR -1.00"),
        "{}",
        d.message
    );
}

#[test]
fn a_requires_reads_borrowed_and_moved_parameters_without_taking_them() {
    assert_run(
        r#"total_of(xs: [int], ys: &[int], scale: int) -> int
    requires len(xs) == len(ys)
    requires scale != 0
    requires len(xs) > 0 && xs[0] >= 0
{
    mut total := 0
    for i, x in xs {
        total = total + x * ys[i] * scale
    }
    return total
}

main {
    ys := [10, 20]
    echo(total_of([1, 2], &ys, 2))
    echo(ys)
}
"#,
        "100\n[10, 20]\n",
    );
}

// ----------------------------------------------------------------- ensures

#[test]
fn a_broken_ensures_stops_at_the_return_and_shows_result_and_parameters() {
    let src = r#"payment_plan(total: money, instalments: int) -> [money]
    requires instalments > 0
    ensures len(result) == instalments
    ensures sum(result) == total
{
    each := div(total, instalments, Rounding.Down)
    mut parts: [money] := []
    for i in 0..instalments {
        push(&mut parts, each)
    }
    return parts
}

main {
    echo("start")
    echo(payment_plan(money(100d, "EUR"), 3))
}
"#;
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(out, "start\n");
    assert_eq!(
        d.message,
        "contract broken: `payment_plan` returned a value that does not meet `ensures sum(result) == total` (line 4): result = [EUR 33.33, EUR 33.33, EUR 33.33], total = EUR 100.00"
    );
    assert_eq!(d.span.start.line, line_of(src, "return parts"));
    assert_eq!(d.snippet, "    return parts");
    assert!(
        fix_of(&d).contains("`sum(result) == total`"),
        "{}",
        fix_of(&d)
    );
}

#[test]
fn ensures_is_checked_on_every_return() {
    let src = r#"clamp(n: int) -> int
    ensures result >= 0
    ensures result <= 10
{
    if n < 0 {
        return 0
    }
    if n > 10 {
        return n
    }
    return n
}

main {
    echo(clamp(-5))
    echo(clamp(7))
    echo(clamp(11))
}
"#;
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(out, "0\n7\n");
    assert_eq!(d.span.start.line, 9);
    assert!(
        d.message
            .contains("`ensures result <= 10` (line 3): result = 11"),
        "{}",
        d.message
    );
}

#[test]
fn parameters_in_ensures_are_their_values_at_entry() {
    // The body moves `items` away and shadows `n`; the clauses still see
    // what the caller passed.
    assert_run(
        r#"consume(xs: [int]) -> int {
    return len(xs)
}

doubled(items: [int], n: int) -> [int]
    ensures len(result) == len(items) * 2
    ensures n == 2
    ensures result[0] == items[0]
{
    mut out := clone(items)
    for x in &items {
        push(&mut out, x)
    }
    count := consume(items)
    n := count * 100
    return out
}

main {
    echo(doubled([1, 2, 3], 2))
}
"#,
        "[1, 2, 3, 1, 2, 3]\n",
    );
    let src = r#"keep_all(items: [int]) -> [int]
    ensures len(result) == len(items)
{
    mut items := items
    drop := pop(&mut items)
    return items
}

main {
    echo(keep_all([1, 2, 3]))
}
"#;
    let d = broken(src);
    assert!(
        d.message.ends_with(
            "`ensures len(result) == len(items)` (line 2): result = [1, 2], items = [1, 2, 3]"
        ),
        "{}",
        d.message
    );
}

#[test]
fn a_mut_borrow_parameter_in_ensures_is_the_value_the_caller_gets_back() {
    assert_run(
        r#"add_line(lines: &mut [int], amount: int) -> int
    requires amount > 0
    ensures result == len(lines)
    ensures lines[result - 1] == amount
{
    return push(&mut lines, amount)
}

main {
    mut lines := [5]
    echo(add_line(&mut lines, 7))
    echo(lines)
}
"#,
        "2\n[5, 7]\n",
    );
    let src = r#"post(balance: &mut int, amount: int) -> int
    ensures balance >= 0
{
    balance = balance - amount
    return balance
}

main {
    mut balance := 10
    echo(post(&mut balance, 4))
    echo(post(&mut balance, 9))
}
"#;
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(out, "6\n");
    assert!(
        d.message
            .ends_with("`ensures balance >= 0` (line 2): balance = -3"),
        "{}",
        d.message
    );
}

#[test]
fn for_a_result_ensures_checks_the_value_inside_ok_and_skips_err() {
    let src = r#"withdraw(balance: int, amount: int) -> Result[int, string]
    ensures result >= 0
{
    if amount < 0 {
        return Result.Err(error: "negative")
    }
    return Result.Ok(value: balance - amount)
}

half(n: int) -> Result[int, string]
    ensures result * 2 == n
{
    checked := withdraw(n, 0)?
    refused := withdraw(n, -1)?
    return Result.Ok(value: checked / 2 + refused)
}

main {
    echo(withdraw(10, 3))
    echo(withdraw(10, -1))
    echo(half(8).is_err())
    echo(withdraw(10, 30))
}
"#;
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(
        out,
        "Result.Ok(value: 7)\nResult.Err(error: \"negative\")\ntrue\n"
    );
    assert_eq!(
        d.message,
        "contract broken: `withdraw` returned a value that does not meet `ensures result >= 0` (line 2): result = -20"
    );
    assert_eq!(d.span.start.line, 7);
}

#[test]
fn an_option_is_checked_whole() {
    let src = r#"above_zero(found: &Option[int]) -> bool {
    match found {
        Some(value) {
            return value > 0
        }
        None {
            return true
        }
    }
}

first_positive(xs: &[int]) -> Option[int]
    ensures above_zero(&result)
{
    for i in 0..len(xs) {
        if xs[i] != 0 {
            return Option.Some(value: xs[i])
        }
    }
    return Option.None
}

main {
    some := [0, 4]
    echo(first_positive(&some))
    none := [0]
    echo(first_positive(&none))
    bad := [0, -4]
    echo(first_positive(&bad))
}
"#;
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(out, "Option.Some(value: 4)\nOption.None\n");
    assert!(
        d.message.ends_with("result = Option.Some(value: -4)"),
        "{}",
        d.message
    );
}

// ------------------------------------------------------- what a clause is

#[test]
fn the_three_words_stay_ordinary_names_everywhere_else() {
    assert_run(
        r#"struct Rule {
    invariant: bool,
    requires: int
}

requires(n: int) -> int {
    return n + 1
}

ensures(result: int) -> int {
    return result * 2
}

invariant(x: int) -> bool {
    return x > 0
}

total(result: [int]) -> int {
    mut ensures := 0
    for requires in result {
        ensures = ensures + requires
    }
    return ensures
}

main {
    result := requires(1)
    invariant := Rule(invariant: invariant(result), requires: ensures(result))
    echo(invariant)
    echo(total([1, 2]))
}
"#,
        "Rule(invariant: true, requires: 4)\n3\n",
    );
}

#[test]
fn a_clause_must_be_a_bool() {
    let d = only_static(
        "f(n: int) -> int\n    requires n + 1\n{\n    return n\n}\n\nmain {\n    echo(f(1))\n}\n",
        "SFR-E0026",
    );
    assert_eq!(
        d.message,
        "a `requires` clause must be a `bool`, found `int`"
    );
    assert_eq!((d.span.start.line, d.span.start.column), (2, 14));
    assert!(
        fix_of(&d).contains("`requires n + 1 > 0`"),
        "{}",
        fix_of(&d)
    );
    let d = only_static(
        "f(n: int) -> [int]\n    ensures result\n{\n    return [n]\n}\n\nmain {\n    echo(f(1))\n}\n",
        "SFR-E0026",
    );
    assert_eq!(
        d.message,
        "an `ensures` clause must be a `bool`, found `[int]`"
    );
}

#[test]
fn result_is_only_a_name_in_ensures() {
    let d = only_static(
        "f(n: int) -> int\n    requires result > 0\n{\n    return n\n}\n\nmain {\n    echo(f(1))\n}\n",
        "SFR-E0006",
    );
    assert!(
        fix_of(&d).contains("`ensures result > 0`"),
        "{}",
        fix_of(&d)
    );
    // A parameter named `result` would hide the returned value.
    let d = only_static(
        "f(result: int) -> int\n    ensures result > 0\n{\n    return result\n}\n\nmain {\n    echo(f(1))\n}\n",
        "SFR-E0007",
    );
    assert_eq!(
        d.message,
        "the parameter `result` would hide the returned value, which `ensures` calls `result`"
    );
    assert!(
        fix_of(&d).contains("Rename the parameter"),
        "{}",
        fix_of(&d)
    );
    // Without an `ensures` it is an ordinary parameter name.
    assert_run(
        "f(result: int) -> int\n    requires result > 0\n{\n    return result\n}\n\nmain {\n    echo(f(1))\n}\n",
        "1\n",
    );
}

#[test]
fn a_clause_cannot_see_the_bodys_locals() {
    let d = only_static(
        "f(n: int) -> int\n    ensures result == total\n{\n    total := n\n    return total\n}\n\nmain {\n    echo(f(1))\n}\n",
        "SFR-E0006",
    );
    assert_eq!(d.span.start.line, 2);
}

// ------------------------------------------------ clauses change nothing

#[test]
fn a_clause_cannot_move_a_parameter_or_the_result() {
    let d = refused(
        r#"total_of(xs: [int]) -> int {
    return len(xs)
}

keep(xs: [int]) -> [int]
    requires total_of(xs) > 0
{
    return xs
}

main {
    echo(keep([1]))
}
"#,
    );
    assert_eq!(
        d.message,
        "a contract only reads: `requires` cannot move `xs`"
    );
    assert_eq!((d.span.start.line, d.span.start.column), (6, 23));
    assert!(fix_of(&d).contains("`&xs`"), "{}", fix_of(&d));
    let d = refused(
        r#"total_of(xs: [int]) -> int {
    return len(xs)
}

keep(xs: [int]) -> [int]
    ensures total_of(result) > 0
{
    return xs
}

main {
    echo(keep([1]))
}
"#,
    );
    assert_eq!(
        d.message,
        "a contract only reads: `ensures` cannot move `result`"
    );
    assert!(fix_of(&d).contains("`&result`"), "{}", fix_of(&d));
}

#[test]
fn a_closure_in_a_clause_cannot_take_a_moved_value() {
    let src = r#"cut(total: int, n: int) -> [int]
    ensures all(&result, fn(p) { len(result) == n && p >= 0 })
{
    return [total]
}

main {
    echo(cut(1, 1))
}
"#;
    let d = refused(src);
    assert_eq!(
        d.message,
        "a contract only reads: `ensures` cannot move `result` into a closure"
    );
    assert_eq!(d.span.start.line, 2);
    assert!(
        fix_of(&d).contains("takes `&result`") && fix_of(&d).contains("with `&result`"),
        "{}",
        fix_of(&d)
    );
    // Copied values are fine in the closure.
    assert_run(
        &src.replace("len(result) == n && p >= 0", "n == 1 && p >= 0"),
        "[1]\n",
    );
}

#[test]
fn a_clause_cannot_lend_mut_or_assign() {
    let d = refused(
        r#"grow(xs: &mut [int]) -> int
    requires push(&mut xs, 1) > 0
{
    return len(xs)
}

main {
    mut xs := [1]
    echo(grow(&mut xs))
}
"#,
    );
    assert_eq!(
        d.message,
        "a contract only reads: `requires` cannot lend `xs` as `&mut`"
    );
    let d = refused(
        r#"bump(n: &mut int) -> int
    ensures if true {
        n = n + 1
        true
    } else {
        false
    }
{
    return n
}

main {
    mut n := 1
    echo(bump(&mut n))
}
"#,
    );
    assert_eq!(
        d.message,
        "a contract only reads: `ensures` cannot assign to `n`"
    );
    assert_eq!(d.span.start.line, 3);
}

#[test]
fn a_clause_cannot_do_input_or_output_itself_or_through_a_function() {
    for (call, name) in [
        ("print(n) > 0", "print"),
        ("read_line().is_none()", "read_line"),
        ("read_file(\"x\").is_err()", "read_file"),
        ("write_file(\"x\", \"y\").is_err()", "write_file"),
        ("env(\"HOME\").is_none()", "env"),
        ("len(args()) == 0", "args"),
    ] {
        let src = format!(
            "f(n: int) -> int\n    requires {call}\n{{\n    return n\n}}\n\nmain {{\n    echo(f(1))\n}}\n"
        );
        let d = refused(&src);
        assert_eq!(
            d.message,
            format!("a contract cannot do input or output: `requires` calls `{name}`"),
            "{src}"
        );
        assert_eq!(d.span.start.line, 2, "{src}");
        assert!(fix_of(&d).contains("SFR-E0105"), "{}", fix_of(&d));
    }
    let d = refused(
        r#"noisy(n: int) -> bool {
    echo("checking {n}")
    return n > 0
}

checked(n: int) -> bool {
    return noisy(n)
}

f(n: int) -> int
    ensures checked(result)
{
    return n
}

main {
    echo(f(1))
}
"#,
    );
    assert_eq!(
        d.message,
        "a contract cannot do input or output: `ensures` calls `checked`, which reaches `echo` through `noisy`"
    );
    assert_eq!(d.span.start.line, 11);
}

#[test]
fn a_function_named_as_a_value_in_a_clause_is_followed_too() {
    // `all(&xs, noisy)` never calls `noisy` by name; the prelude does.
    let src = r#"noisy(n: int) -> bool {
    echo(n)
    return n > 0
}

total(xs: [int]) -> int {
    return len(xs)
}

f(xs: &[int], ys: [int]) -> int
    requires total(ys) > 0
    requires all(&xs, noisy)
{
    return len(xs)
}

main {
    xs := [1]
    echo(f(&xs, [2]))
}
"#;
    let diags = check_source("test.sfr", src).diagnostics;
    let found: Vec<(u32, &str)> = diags
        .iter()
        .map(|d| (d.span.start.line, d.message.as_str()))
        .collect();
    // In source order, whichever pass found each.
    assert_eq!(
        found,
        [
            (11, "a contract only reads: `requires` cannot move `ys`"),
            (
                12,
                "a contract cannot do input or output: `requires` calls `noisy`, which reaches `echo`"
            ),
        ]
    );
    // An earlier clause that prints is reported before a later move.
    let swapped = src.replace("    requires total(ys) > 0\n", "").replace(
        "    requires all(&xs, noisy)\n",
        "    requires all(&xs, noisy)\n    requires total(ys) > 0\n",
    );
    let diags = check_source("test.sfr", &swapped).diagnostics;
    let lines: Vec<u32> = diags.iter().map(|d| d.span.start.line).collect();
    assert_eq!(lines, [11, 12]);
    assert!(diags[0].message.contains("input or output"));
}

#[test]
fn a_closure_inside_a_clause_may_use_its_own_locals_freely() {
    assert_run(
        r#"parts_of(total: int, n: int) -> [int]
    requires n > 0
    ensures all(&result, fn(p) { p >= 0 })
    ensures fold(&result, 0, fn(acc, p) {
        mut next := acc
        next = next + p
        next
    }) == total
    ensures any(&result, fn(p: int) -> bool { p == total / n })
{
    mut parts: [int] := []
    for i in 0..n {
        push(&mut parts, total / n)
    }
    parts[0] = parts[0] + total % n
    return parts
}

main {
    echo(parts_of(10, 3))
}
"#,
        "[4, 3, 3]\n",
    );
}

#[test]
fn a_closure_in_a_clause_cannot_print_and_a_clause_reads_constants() {
    let d = refused(
        "f(xs: &[int]) -> int\n    requires all(&xs, fn(x) {\n        echo(x)\n        x > 0\n    })\n{\n    return len(xs)\n}\n\nmain {\n    xs := [1]\n    echo(f(&xs))\n}\n",
    );
    assert_eq!(
        d.message,
        "a contract cannot do input or output: `requires` calls `echo`"
    );
    assert_eq!(d.span.start.line, 3);
    let src = "const LIMIT := 100\nconst RATES := [5, 10]\n\nstruct Share {\n    percent: int := 0\n    invariant percent >= 0 && percent <= LIMIT\n}\n\nrate(i: int) -> int\n    requires i >= 0 && i < len(RATES)\n    ensures result <= LIMIT\n{\n    return RATES[i]\n}\n\nmain {\n    echo(rate(1))\n    echo(Share())\n    echo(Share(percent: 101))\n}\n";
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(out, "10\nShare(percent: 0)\n");
    assert!(
        d.message
            .ends_with("`invariant percent >= 0 && percent <= LIMIT` (line 6): percent = 101"),
        "{}",
        d.message
    );
}

#[test]
fn a_clause_of_several_lines_is_quoted_on_one() {
    let src = "enum Kind {\n    A(n: int),\n    B\n}\n\nweight(k: Kind) -> int\n    requires match k {\n        A(n) { n > 0 }\n        B { true }\n    }\n{\n    return 1\n}\n\nmain {\n    echo(weight(Kind.A(n: 0)))\n}\n";
    let d = broken(src);
    assert_eq!(
        d.message,
        "contract broken: this call of `weight` does not meet `requires match k { A(n) { n > 0 } B { true } }` (line 7): k = Kind.A(n: 0)"
    );
    assert!(!fix_of(&d).contains('\n'));
}

#[test]
fn an_error_inside_a_clause_says_it_happened_in_a_contract() {
    let src = r#"rate(total: int, n: int) -> int
    requires total / n > 0
{
    return total / n
}

main {
    echo(rate(10, 0))
}
"#;
    let (d, _) = stops(src, "SFR-E0019");
    assert_eq!(
        d.message,
        "division by zero, while checking `requires total / n > 0` of `rate` (line 2)"
    );
    assert_eq!(d.span.start.line, 2);
    let src = r#"pick(xs: &[int]) -> int
    ensures result == xs[5]
{
    return xs[0]
}

main {
    xs := [1, 2]
    echo(pick(&xs))
}
"#;
    let (d, _) = stops(src, "SFR-E0021");
    assert!(
        d.message
            .ends_with(", while checking `ensures result == xs[5]` of `pick` (line 2)"),
        "{}",
        d.message
    );
}

// ------------------------------------------------- where contracts travel

#[test]
fn methods_function_values_and_recursion_keep_their_contracts() {
    let src = r#"struct Account {
    balance: int
}

impl Account {
    withdraw(self: &mut Account, amount: int) -> int
        requires amount > 0
        ensures self.balance >= 0
    {
        self.balance = self.balance - amount
        return self.balance
    }

    open(start: int) -> Account
        requires start >= 0
    {
        return Account(balance: start)
    }
}

positive(n: int) -> int
    requires n > 0
{
    return n
}

apply(f: fn(int) -> int, n: int) -> int {
    return f(n)
}

main {
    mut a := Account.open(10)
    echo(a.withdraw(4))
    echo(apply(positive, 3))
    both := [1, 2]
    echo(map(&both, positive))
    f := positive
    echo(f(0))
}
"#;
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(out, "6\n3\n[1, 2]\n");
    assert!(
        d.message
            .contains("this call of `positive` does not meet `requires n > 0` (line 22): n = 0"),
        "{}",
        d.message
    );
    assert_eq!(d.span.start.line, line_of(src, "echo(f(0))"));
    let src = src.replace("echo(f(0))", "echo(a.withdraw(7))");
    let d = broken(&src);
    assert!(
        d.message.contains(
            "`Account.withdraw` returned a value that does not meet `ensures self.balance >= 0` (line 8): self = Account(balance: -1)"
        ),
        "{}",
        d.message
    );
    let src = src.replace("echo(a.withdraw(7))", "echo(Account.open(-1))");
    let d = broken(&src);
    assert!(
        d.message
            .contains("this call of `Account.open` does not meet `requires start >= 0`"),
        "{}",
        d.message
    );
}

#[test]
fn a_contract_broken_inside_the_prelude_points_at_the_programs_call() {
    let src = r#"positive(n: int) -> int
    requires n > 0
{
    return n
}

main {
    xs := [1, 0]
    echo(map(&xs, positive))
}
"#;
    let d = broken(src);
    assert_eq!(d.span.start.line, 9);
    assert!(d.message.contains("n = 0"), "{}", d.message);
}

#[test]
fn contracts_run_in_tests_and_generic_functions() {
    let src = r#"first[T](xs: &[T]) -> T
    requires len(xs) > 0
{
    return clone(xs[0])
}

test "holds" {
    xs := [3, 4]
    assert_eq(first(&xs), 3)
}

test "broken" {
    empty: [string] := []
    echo(first(&empty))
}
"#;
    let report = test_source("test.sfr", src);
    let statuses: Vec<(String, bool)> = report
        .tests
        .iter()
        .map(|t| (t.name.clone(), t.diagnostics.is_empty()))
        .collect();
    assert_eq!(
        statuses,
        [("holds".to_string(), true), ("broken".to_string(), false)]
    );
    assert_eq!(report.tests[1].diagnostics[0].id, "SFR-E0105");
}

// ------------------------------------------------------- traits and impls

const PAYABLE: &str = r#"trait Payable {
    pay(self: &Self, amount: int) -> int
        requires amount > 0
        ensures result <= amount
}

struct Invoice {
    open: int
}

impl Payable for Invoice {
    pay(self: &Invoice, amount: int) -> int
        ensures result >= 0
    {
        return min(self.open, amount) - self.open / 100
    }
}

settle[T: Payable](what: &T, amount: int) -> int {
    return what.pay(amount)
}
"#;

#[test]
fn an_impl_inherits_the_clauses_of_its_trait_method() {
    let src = format!(
        "{PAYABLE}
main {{
    inv := Invoice(open: 50)
    echo(inv.pay(80))
    echo(settle(&inv, 20))
    boxed: dyn Payable := Invoice(open: 30)
    echo(boxed.pay(10))
    echo(settle(&inv, 0))
}}
"
    );
    let (d, out) = stops(&src, "SFR-E0105");
    assert_eq!(out, "50\n20\n10\n");
    assert_eq!(
        d.message,
        "contract broken: this call of `Invoice.pay` does not meet `requires amount > 0` (line 3), which it inherits from `Payable`: amount = 0"
    );
    // The inherited `ensures`, through a `dyn` value, and the impl's own.
    let src = format!(
        "{PAYABLE}
struct Loose {{
    extra: int
}}

impl Payable for Loose {{
    pay(self: &Loose, amount: int) -> int {{
        return amount + self.extra
    }}
}}

main {{
    boxed: dyn Payable := Loose(extra: 1)
    echo(boxed.pay(10))
}}
"
    );
    let d = broken(&src);
    assert_eq!(
        d.message,
        "contract broken: `Loose.pay` returned a value that does not meet `ensures result <= amount` (line 4), which it inherits from `Payable`: result = 11, amount = 10"
    );
    let src = format!(
        "{PAYABLE}
main {{
    inv := Invoice(open: 200)
    echo(inv.pay(1))
}}
"
    );
    let d = broken(&src);
    assert!(
        d.message
            .contains("`Invoice.pay` returned a value that does not meet `ensures result >= 0` (line 13): result = -1"),
        "{}",
        d.message
    );
}

#[test]
fn an_impl_cannot_add_a_requires_or_rename_what_the_trait_names() {
    let src = PAYABLE.replace(
        "        ensures result >= 0\n",
        "        requires amount < 1000\n",
    ) + "\nmain {\n    echo(Invoice(open: 1).pay(1))\n}\n";
    let d = refused(&src);
    assert_eq!(
        d.message,
        "`impl Payable for Invoice` cannot add a `requires` to `pay`: a caller that only knows `Payable` could not know to meet it"
    );
    assert_eq!(d.span.start.line, 13);
    assert!(
        fix_of(&d).contains("`requires amount < 1000`") && fix_of(&d).contains("`trait Payable`"),
        "{}",
        fix_of(&d)
    );
    let src = PAYABLE
        .replace(
            "pay(self: &Invoice, amount: int)",
            "pay(self: &Invoice, sum: int)",
        )
        .replace("min(self.open, amount)", "min(self.open, sum)")
        + "\nmain {\n    echo(Invoice(open: 1).pay(1))\n}\n";
    let d = refused(&src);
    assert_eq!(
        d.message,
        "the parameter `sum` of `Invoice.pay` must be named `amount`, as in `Payable`, whose contract names it"
    );
    assert!(
        fix_of(&d).contains("Rename the parameter `sum` to `amount`"),
        "{}",
        fix_of(&d)
    );
}

#[test]
fn a_default_method_carries_the_trait_clauses_too() {
    let src = r#"trait Fee {
    base(self: &Self) -> int

    fee(self: &Self, percent: int) -> int
        requires percent >= 0
        ensures result <= self.base()
    {
        return self.base() * percent / 100
    }
}

struct Order {
    total: int
}

impl Fee for Order {
    base(self: &Order) -> int {
        return self.total
    }
}

main {
    o := Order(total: 200)
    echo(o.fee(10))
    echo(o.fee(150))
}
"#;
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(out, "20\n");
    assert!(
        d.message
            .contains("`Order.fee` returned a value that does not meet `ensures result <= self.base()` (line 6), which it inherits from `Fee`"),
        "{}",
        d.message
    );
}

// --------------------------------------------------------------- invariants

const ENTRY: &str = r#"struct Line {
    account: string,
    debit: int,
    credit: int
    invariant debit >= 0 && credit >= 0
    invariant debit == 0 || credit == 0
}

struct Entry {
    memo: string := "",
    lines: [Line]
    invariant sum(map(&lines, fn(l) { l.debit })) == sum(map(&lines, fn(l) { l.credit }))
}
"#;

#[test]
fn an_invariant_is_checked_when_a_value_is_built() {
    let src = format!(
        "{ENTRY}
main {{
    cash := Line(account: \"cash\", debit: 100, credit: 0)
    sales := Line(account: \"sales\", debit: 0, credit: 100)
    entry := Entry(lines: [cash, sales])
    echo(len(entry.lines))
    bad := Line(account: \"cash\", debit: 5, credit: 5)
    echo(bad)
}}
"
    );
    let (d, out) = stops(&src, "SFR-E0105");
    assert_eq!(out, "2\n");
    assert_eq!(
        d.message,
        "contract broken: this `Line` does not meet `invariant debit == 0 || credit == 0` (line 6): debit = 5, credit = 5"
    );
    assert_eq!(d.span.start.line, line_of(&src, "bad := Line"));
    assert_eq!(d.span.start.column, 12);
    assert!(
        fix_of(&d).contains("`debit == 0 || credit == 0`"),
        "{}",
        fix_of(&d)
    );
    let src = format!(
        "{ENTRY}
main {{
    cash := Line(account: \"cash\", debit: 100, credit: 0)
    sales := Line(account: \"sales\", debit: 0, credit: 90)
    entry := Entry(lines: [cash, sales])
    echo(entry)
}}
"
    );
    let d = broken(&src);
    assert!(
        d.message.starts_with("contract broken: this `Entry` does not meet `invariant sum(map(&lines, fn(l) { l.debit })) == sum(map(&lines, fn(l) { l.credit }))` (line 12): lines = [Line(account: \"cash\", debit: 100, credit: 0), Line("),
        "{}",
        d.message
    );
}

#[test]
fn an_update_with_a_base_and_a_default_are_checked_too() {
    let src = format!(
        "{ENTRY}
main {{
    cash := Line(account: \"cash\", debit: 100, credit: 0)
    moved := Line(account: \"bank\", ..cash)
    echo(moved)
    flipped := Line(credit: 1, ..moved)
    echo(flipped)
}}
"
    );
    let (d, out) = stops(&src, "SFR-E0105");
    assert_eq!(out, "Line(account: \"bank\", debit: 100, credit: 0)\n");
    assert!(
        d.message.contains("debit = 100, credit = 1"),
        "{}",
        d.message
    );
    assert_eq!(d.span.start.line, line_of(&src, "flipped := Line"));
}

#[test]
fn an_invariant_is_checked_after_a_field_is_assigned() {
    let src = r#"struct Account {
    owner: string,
    balance: int
    invariant balance >= 0
}

withdraw(account: &mut Account, amount: int) -> int {
    account.balance = account.balance - amount
    return account.balance
}

main {
    mut a := Account(owner: "ada", balance: 10)
    a.balance = a.balance - 4
    echo(a.balance)
    a.owner = "grace"
    echo(withdraw(&mut a, 5))
    mut book := [a, Account(owner: "bob", balance: 3)]
    book[1].balance = 0
    for account in &mut book {
        account.balance = account.balance + 1
    }
    echo(book)
    echo(withdraw(&mut book[0], 5))
}
"#;
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(
        out,
        "6\n1\n[Account(owner: \"grace\", balance: 2), Account(owner: \"bob\", balance: 1)]\n"
    );
    assert_eq!(
        d.message,
        "contract broken: after this assignment the `Account` does not meet `invariant balance >= 0` (line 4): balance = -3"
    );
    assert_eq!(d.span.start.line, 8);
    assert!(
        fix_of(&d).contains("`account = Account(field: value, ..clone(account))`"),
        "{}",
        fix_of(&d)
    );
}

#[test]
fn an_assignment_inside_a_nested_struct_checks_every_struct_around_it() {
    let src = r#"struct Leg {
    amount: int
    invariant amount != 13
}

struct Pair {
    debit: Leg,
    credit: Leg
    invariant debit.amount == credit.amount
}

main {
    mut same := Pair(debit: Leg(amount: 1), credit: Leg(amount: 1))
    same = Pair(debit: Leg(amount: 2), credit: Leg(amount: 2))
    echo(same.debit.amount)
    same.debit.amount = 3
    echo("unreachable")
}
"#;
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(out, "2\n");
    assert!(
        d.message
            .contains("after this assignment the `Pair` does not meet `invariant debit.amount == credit.amount` (line 9)"),
        "{}",
        d.message
    );
    let src = src.replace("same.debit.amount = 3", "same.debit.amount = 13");
    let d = broken(&src);
    // The innermost struct first.
    assert!(
        d.message.contains(
            "after this assignment the `Leg` does not meet `invariant amount != 13` (line 3)"
        ),
        "{}",
        d.message
    );
}

#[test]
fn a_part_of_a_struct_with_an_invariant_cannot_be_lent_mut() {
    let src = format!(
        "{ENTRY}
main {{
    cash := Line(account: \"cash\", debit: 100, credit: 0)
    sales := Line(account: \"sales\", debit: 0, credit: 100)
    mut entry := Entry(lines: [cash, sales])
    push(&mut entry.lines, Line(account: \"x\", debit: 1, credit: 0))
    echo(entry)
}}
"
    );
    let d = refused(&src);
    assert_eq!(
        d.message,
        "cannot lend `entry.lines` as `&mut`: `Entry` has an invariant, which is checked when a field is assigned, not when a loan changes one"
    );
    assert_eq!(d.span.start.line, line_of(&src, "push(&mut entry.lines"));
    assert!(
        fix_of(&d).contains("entry.lines = ") && fix_of(&d).contains("..entry"),
        "{}",
        fix_of(&d)
    );
    // A loop that lends the elements, a method that takes `&mut self` on
    // a field, and an element of a field are the same loan.
    for stmt in [
        "for line in &mut entry.lines {\n        echo(line.debit)\n    }",
        "sort_by(&mut entry.lines, fn(a, b) { a.debit < b.debit })",
        "entry.lines[0].rename(\"till\")",
        "bump(&mut entry.lines[0])",
    ] {
        let src = format!(
            "{ENTRY}
bump(line: &mut Line) -> int {{
    return line.debit
}}

impl Line {{
    rename(self: &mut Line, to: string) -> string {{
        self.account = to
        return self.account
    }}
}}

main {{
    cash := Line(account: \"cash\", debit: 100, credit: 0)
    sales := Line(account: \"sales\", debit: 0, credit: 100)
    mut entry := Entry(lines: [cash, sales])
    {stmt}
}}
"
        );
        let diags = check_source("test.sfr", &src).diagnostics;
        assert!(
            diags.iter().any(|d| d.id == "SFR-E0106"),
            "{src}\n{}",
            render_human(&diags)
        );
    }
    // The whole value may be lent: every write through the loan is an
    // assignment to a field, which is checked.
    let src = format!(
        "{ENTRY}
rename(line: &mut Line, to: string) -> string {{
    line.account = to
    return line.account
}}

main {{
    mut cash := Line(account: \"cash\", debit: 100, credit: 0)
    echo(rename(&mut cash, \"bank\"))
    mut lines := [cash]
    echo(rename(&mut lines[0], \"till\"))
}}
"
    );
    assert_run(&src, "bank\ntill\n");
}

#[test]
fn an_invariant_only_reads_and_only_sees_the_fields() {
    let d = refused(
        "struct Bag {\n    items: [int]\n    invariant len(take(items)) > 0\n}\n\ntake(xs: [int]) -> [int] {\n    return xs\n}\n\nmain {\n    echo(Bag(items: [1]))\n}\n",
    );
    assert_eq!(
        d.message,
        "a contract only reads: `invariant` cannot move `items`"
    );
    let d = only_static(
        "struct Bag {\n    items: [int]\n    invariant len(items) < limit\n}\n\nmain {\n    limit := 3\n    echo(Bag(items: [1]))\n}\n",
        "SFR-E0006",
    );
    assert_eq!(d.span.start.line, 3);
    let d = only_static(
        "struct Bag {\n    items: [int]\n    invariant len(items)\n}\n\nmain {\n    echo(Bag(items: [1]))\n}\n",
        "SFR-E0026",
    );
    assert_eq!(
        d.message,
        "an `invariant` clause must be a `bool`, found `int`"
    );
}

#[test]
fn invariants_hold_for_generic_structs_constants_and_patterns() {
    let src = r#"struct Ordered[T] {
    low: T,
    high: T,
    count: int
    invariant count >= 0
}

struct Percent {
    value: int
    invariant value >= 0 && value <= 100
}

const FULL := Percent(value: 100)

main {
    o := Ordered(low: "a", high: "b", count: 2)
    Ordered(low, high, count) := o
    echo("{low} {high} {count}")
    echo(FULL.value)
    p := Percent(value: 101)
}
"#;
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(out, "a b 2\n100\n");
    assert!(d.message.contains("this `Percent`"), "{}", d.message);
    let src = "struct Percent {\n    value: int\n    invariant value <= 100\n}\n\nconst OVER := Percent(value: 101)\n\nmain {\n    echo(OVER.value)\n}\n";
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(out, "");
    assert_eq!(d.span.start.line, 6);
}

// --------------------------------------------------------------------- sum

#[test]
fn sum_adds_ints_decimals_and_money_also_through_a_borrow() {
    assert_run(
        r#"total(xs: &[money]) -> money {
    return sum(xs)
}

main {
    echo(sum([1, 2, 3]))
    empty: [int] := []
    echo(sum(empty))
    echo(sum([1.10d, 2.205d]))
    none: [decimal] := []
    echo(sum(none))
    parts := [money(1.10d, "EUR"), money(2.25d, "EUR")]
    echo(sum(&parts))
    echo(total(&parts))
    echo(sum(parts, money(0d, "EUR")))
    nothing: [money] := []
    echo(sum(nothing, money(0d, "JPY")))
    echo(sum([1, 2], 10))
    echo(sum([0.5d], 1d))
}
"#,
        "6\n0\n3.305\n0\nEUR 3.35\nEUR 3.35\nEUR 3.35\nJPY 0\n13\n1.5\n",
    );
}

#[test]
fn sum_of_no_money_has_no_currency_and_names_the_two_argument_form() {
    let src = "main {\n    parts: [money] := []\n    echo(sum(parts))\n}\n";
    let (d, _) = stops(src, "SFR-E0047");
    assert_eq!(
        d.message,
        "`sum` of an empty `[money]` has no currency to give its result"
    );
    assert_eq!(
        fix_of(&d),
        "Give the sum a zero that carries the currency: `sum(parts, money(0d, \"EUR\"))`, with the code of your currency. The two-argument form starts from that value."
    );
    assert_eq!((d.span.start.line, d.span.start.column), (3, 10));
}

#[test]
fn sum_stops_on_mixed_currencies_and_on_overflow() {
    let src =
        "main {\n    parts := [money(1d, \"EUR\"), money(1d, \"USD\")]\n    echo(sum(parts))\n}\n";
    let (d, _) = stops(src, "SFR-E0070");
    assert!(d.message.contains("EUR") && d.message.contains("USD"));
    // v0.75: the array is declared `[money]`, amounts whose currency is
    // known only while the program runs, so that this is still the
    // run-time check; a `[money[EUR]]` beside a `money[USD]` is `SFR-E0107`
    // before the run (tests/currency_types.rs).
    let src =
        "main {\n    parts: [money] := [money(1d, \"EUR\")]\n    echo(sum(parts, money(0d, \"USD\")))\n}\n";
    stops(src, "SFR-E0070");
    let src = "main {\n    echo(sum([9223372036854775807, 1]))\n}\n";
    stops(src, "SFR-E0020");
}

#[test]
fn sum_shows_its_forms_in_signature_help_and_completion() {
    let src = "main {\n    parts := [money(1d, \"EUR\")]\n    echo(sum(parts, \n}\n";
    let help = sarfarc::signature_help_at("test.sfr", src, 3, 21).expect("help");
    let labels: Vec<&str> = help.signatures.iter().map(|s| s.label.as_str()).collect();
    assert_eq!(
        labels[help.active_signature],
        "sum(xs: [money], zero: money) -> money"
    );
    assert_eq!(
        labels,
        [
            "sum(xs: [money]) -> money",
            "sum(xs: [money], zero: money) -> money"
        ]
    );
    assert_eq!(help.active, 1);
    // Before the array is written, the forms of an `[int]`.
    let src = "main {\n    echo(sum(\n}\n";
    let help = sarfarc::signature_help_at("test.sfr", src, 2, 14).expect("help");
    let labels: Vec<&str> = help.signatures.iter().map(|s| s.label.as_str()).collect();
    assert_eq!(
        labels,
        ["sum(xs: [int]) -> int", "sum(xs: [int], zero: int) -> int"]
    );
    let src = "main {\n    su\n}\n";
    let found = completions_at("test.sfr", src, 2, 7);
    assert!(found
        .iter()
        .any(|c| c.label == "sum" && c.kind == CompletionKind::Function));
}

#[test]
fn sum_is_typed() {
    let d = only_static("main {\n    echo(sum([\"a\"]))\n}\n", "SFR-E0008");
    assert!(
        d.message.contains("`[int]`, `[decimal]`, or `[money]`"),
        "{}",
        d.message
    );
    only_static("main {\n    echo(sum([1], 1d))\n}\n", "SFR-E0008");
    only_static("main {\n    echo(sum())\n}\n", "SFR-E0009");
    let d = only_static("main {\n    echo(sum([1], 2, 3))\n}\n", "SFR-E0009");
    assert_eq!(d.message, "`sum` expects 1 or 2 argument(s), found 3");
}

// --------------------------------------------------------------- formatter

#[test]
fn the_formatter_writes_one_clause_per_line_and_round_trips() {
    let messy = r#"struct Line { debit: int, credit: int
  invariant debit >= 0 // never negative
    invariant credit>=0 }

trait Payable {
    pay(self: &Self, amount: int) -> int requires amount > 0
        ensures result<=amount
    requires(self: &Self) -> int
}

plan(total: int, n: int) -> [int] requires n > 0 ensures len(result) == n
  ensures sum(result) == total // adds up
{
    return [total]
}

main {
    echo(plan(1, 1))
}
"#;
    let formatted = format_source("test.sfr", messy).expect("formats");
    assert_eq!(
        formatted,
        r#"struct Line {
    debit: int,
    credit: int
    invariant debit >= 0 // never negative
    invariant credit >= 0
}

trait Payable {
    pay(self: &Self, amount: int) -> int
        requires amount > 0
        ensures result <= amount
    requires(self: &Self) -> int
}

plan(total: int, n: int) -> [int]
    requires n > 0
    ensures len(result) == n
    ensures sum(result) == total // adds up
{
    return [total]
}

main {
    echo(plan(1, 1))
}
"#
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert_run(&formatted, "[1]\n");
}

#[test]
fn the_formatter_keeps_every_comment_around_a_clause_of_several_lines() {
    let messy = r#"struct S { a: int // first
  // between
  invariant a > 0 // one
  // after one

  invariant match a {
      1 { true } // arm
      else { a > 1 }
  } // two
}
trait T {
  m(self: &Self) -> int // sig
    // c1
    requires true // r
  n(self: &Self) -> int requires true ensures result > 0 { return 1 } // tail
}
f(a: int) -> int // h
// c
requires match a {
  0 { false }
  else { true }
} // m
ensures result == a { // open
  return a // r
} // close
main { echo(f(1)) }
"#;
    let formatted = format_source("test.sfr", messy).expect("formats");
    assert_eq!(formatted.matches("//").count(), messy.matches("//").count());
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
    assert!(
        formatted.contains(
            "// c\n// m\n// h\nf(a: int) -> int\n    requires match a {\n        0 { false }\n        else { true }\n    }\n    ensures result == a // open\n{\n    return a // r\n} // close\n"
        ),
        "{formatted}"
    );
    assert!(
        formatted.contains("    invariant a > 0 // one\n    // after one\n"),
        "{formatted}"
    );
    assert_run(&formatted, "1\n");
}

#[test]
fn clause_syntax_errors_say_what_to_write() {
    let d = only_static(
        "f(n: int) -> int\n    requires\n{\n    return n\n}\n\nmain {\n    echo(f(1))\n}\n",
        "SFR-E0005",
    );
    assert_eq!(d.message, "expected a condition after `requires`");
    let d = only_static(
        "f(n: int) -> int\n    invariant n > 0\n{\n    return n\n}\n\nmain {\n    echo(f(1))\n}\n",
        "SFR-E0005",
    );
    assert_eq!(
        d.message,
        "`invariant` belongs to a struct, not to a function"
    );
    assert!(fix_of(&d).contains("`requires <condition>`"));
    let d = only_static(
        "struct P {\n    invariant x > 0\n    x: int\n}\n\nmain {\n    echo(P(x: 1))\n}\n",
        "SFR-E0005",
    );
    assert_eq!(
        d.message,
        "expected `invariant` or `}` after a struct's invariants"
    );
}

// ---------------------------------------------- more places a clause holds

#[test]
fn a_clause_cannot_use_a_function_value_it_was_given() {
    // A closure may change a local of its caller, so calling it in a
    // clause would change what the program computes.
    let d = refused(
        r#"apply(f: fn(int) -> int, n: int) -> int
    requires f(n) > 0
{
    return f(n)
}

main {
    mut total := 0
    echo(apply(fn(x) {
        total = total + x
        x
    }, 2))
    echo(total)
}
"#,
    );
    assert_eq!(
        d.message,
        "a contract cannot use the function value `f`: `requires` is checked on every call, and what `f` does is not known where the rule is written"
    );
    assert_eq!((d.span.start.line, d.span.start.column), (2, 14));
    // Passed on, or kept in a field: the same.
    let d = refused(
        "ok(xs: &[int], f: fn(int) -> bool) -> bool\n    requires all(&xs, f)\n{\n    return true\n}\n\nmain {\n    xs := [1]\n    echo(ok(&xs, fn(x) { x > 0 }))\n}\n",
    );
    assert!(d.message.contains("function value `f`"), "{}", d.message);
    let d = refused(
        r#"struct Rule {
    test: fn(int) -> bool
}

impl Rule {
    check(self: &Rule, n: int) -> int
        requires self.test(n)
    {
        return n
    }
}

main {
    rule := Rule(test: fn(n: int) -> bool { n > 0 })
    echo(rule.check(1))
}
"#,
    );
    assert!(
        d.message.contains("function value `self.test`"),
        "{}",
        d.message
    );
    // A declared function named in a clause is fine: the checker reads it.
    assert_run(
        "positive(n: int) -> bool {\n    return n > 0\n}\n\nok(xs: &[int]) -> bool\n    requires all(&xs, positive)\n{\n    return true\n}\n\nmain {\n    xs := [1]\n    echo(ok(&xs))\n}\n",
        "true\n",
    );
}

#[test]
fn bounded_functions_returned_borrows_and_recursion_keep_their_clauses() {
    let src = r#"trait Named {
    name(self: &Self) -> string
        ensures len(result) > 0
}

struct Tag {
    text: string
}

impl Named for Tag {
    name(self: &Tag) -> string {
        return self.text
    }
}

describe[T: Named](x: &T, times: int) -> string
    requires times > 0
    ensures len(result) == len(x.name()) * times
{
    return repeated(x.name(), times)
}

first(xs: &[int]) -> &int
    requires len(xs) > 0
    ensures result >= 0
{
    return &xs[0]
}

fact(n: int) -> int
    requires n >= 0
    ensures result >= 1
{
    if n == 0 {
        return 1
    }
    return n * fact(n - 1)
}

main {
    tag := Tag(text: "ab")
    echo(describe(&tag, 2))
    xs := [4, 5]
    echo(first(&xs))
    echo(fact(5))
    echo(describe(&tag, 0))
}
"#;
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(out, "abab\n4\n120\n");
    // A copy made for one type is named as the program names the function.
    assert_eq!(
        d.message,
        "contract broken: this call of `describe` does not meet `requires times > 0` (line 17): times = 0"
    );
    let src = src.replace("echo(describe(&tag, 0))", "echo(fact(-1))");
    assert!(broken(&src).message.contains("`requires n >= 0`"));
    let src = src.replace("echo(fact(-1))", "ys := [-4]\n    echo(first(&ys))");
    let d = broken(&src);
    assert!(
        d.message
            .contains("`first` returned a value that does not meet `ensures result >= 0` (line 25): result = -4"),
        "{}",
        d.message
    );
    let src = src.replace(
        "ys := [-4]\n    echo(first(&ys))",
        "none := Tag(text: \"\")\n    echo(describe(&none, 1))",
    );
    let d = broken(&src);
    assert!(
        d.message.contains(
            "`Tag.name` returned a value that does not meet `ensures len(result) > 0` (line 3), which it inherits from `Named`"
        ),
        "{}",
        d.message
    );
}

#[test]
fn contracts_hold_in_a_file_imported_with_an_alias() {
    let dir = std::env::temp_dir().join(format!("sarfar-contracts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("ledger.sfr"),
        r#"pub struct Line {
    debit: int,
    credit: int
    invariant debit >= 0 && credit >= 0
}

pub trait Payable {
    pay(self: &Self, amount: int) -> int
        requires amount > 0
        ensures result <= limit(amount)
}

pub limit(n: int) -> int {
    return n
}

impl Payable for Line {
    pay(self: &Line, amount: int) -> int {
        return amount + self.debit
    }
}

pub total(lines: &[Line]) -> int
    ensures result == sum(map(&lines, debit_of))
{
    mut t := 0
    for i in 0..len(lines) {
        t = t + lines[i].debit
    }
    return t
}

debit_of(l: Line) -> int {
    return l.debit
}
"#,
    )
    .unwrap();
    let main = dir.join("main.sfr");
    let path = main.to_str().unwrap();
    let src = r#"import "ledger.sfr" as ledger

main {
    lines := [ledger.Line(debit: 3, credit: 0), ledger.Line(debit: 4, credit: 0)]
    echo(ledger.total(&lines))
    zero := ledger.Line(debit: 0, credit: 0)
    echo(zero.pay(2))
    one := ledger.Line(debit: 1, credit: 0)
    echo(one.pay(2))
}
"#;
    let report = run_source(path, src);
    assert_eq!(report.stdout, "7\n2\n");
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0105");
    // The `return` in the imported file, and the line of the rule there.
    assert!(d.file.ends_with("ledger.sfr"), "{}", d.file);
    assert_eq!(d.span.start.line, 19);
    assert!(
        d.message.contains(
            "does not meet `ensures result <= limit(amount)` (line 10), which it inherits from"
        ),
        "{}",
        d.message
    );
    // A rule of another file than the code that broke it says so.
    let src = "import \"ledger.sfr\" as ledger\n\nmain {\n    bad := ledger.Line(debit: -1, credit: 0)\n}\n";
    let report = run_source(path, src);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0105");
    assert!(d.file.ends_with("main.sfr"), "{}", d.file);
    assert!(
        d.message
            .contains("`invariant debit >= 0 && credit >= 0` (line 4 of the file that declares `Line`): debit = -1, credit = 0"),
        "{}",
        d.message
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn nothing_turns_contracts_off_and_a_step_limit_counts_them() {
    // The same program stops under `run`, in a test, and with a limit.
    let src = "half(n: int) -> int\n    requires n % 2 == 0\n{\n    return n / 2\n}\n\nmain {\n    echo(half(3))\n}\n\ntest \"odd\" {\n    echo(half(3))\n}\n";
    broken(src);
    let report = test_source("test.sfr", src);
    assert_eq!(report.tests[0].diagnostics[0].id, "SFR-E0105");
    // A clause that never ends is stopped like any other code.
    let src = "spin(n: int) -> bool {\n    mut i := n\n    while i > 0 {\n        i = i + 1\n    }\n    return true\n}\n\nf(n: int) -> int\n    requires spin(n)\n{\n    return n\n}\n\ntest \"spins\" {\n    echo(f(1))\n}\n";
    let options = sarfarc::TestOptions {
        max_steps: Some(10_000),
        ..Default::default()
    };
    let report = sarfarc::test_source_opts("test.sfr", src, &options);
    let d = &report.tests[0].diagnostics[0];
    assert_eq!(d.id, "SFR-E0064");
    assert!(
        d.message
            .ends_with(", while checking `requires spin(n)` of `f` (line 10)"),
        "{}",
        d.message
    );
}

#[test]
fn a_contract_broken_while_another_is_checked_names_both() {
    let src = "positive(n: int) -> bool\n    requires n != 0\n{\n    return n > 0\n}\n\nf(n: int) -> int\n    ensures positive(result)\n{\n    return n\n}\n\nmain {\n    echo(f(0))\n}\n";
    let d = broken(src);
    assert_eq!(
        d.message,
        "contract broken: this call of `positive` does not meet `requires n != 0` (line 2): n = 0, while checking `ensures positive(result)` of `f` (line 8)"
    );
    assert_eq!(d.span.start.line, 8);
}

#[test]
fn symbols_list_the_clauses_of_a_declaration() {
    let symbols = sarfarc::file_symbols("test.sfr", EDITED).expect("symbols");
    let of = |name: &str| -> Vec<String> {
        symbols
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("no symbol `{name}`"))
            .contracts
            .clone()
    };
    assert_eq!(of("Line"), ["invariant debit >= 0 && credit >= 0"]);
    assert_eq!(
        of("plan"),
        [
            "requires parts > 0",
            "ensures len(result) == parts",
            "ensures sum(result) == total"
        ]
    );
    let payable = symbols.iter().find(|s| s.name == "Payable").unwrap();
    assert_eq!(
        payable.children[0].contracts,
        ["requires amount > 0", "ensures result <= amount"]
    );
    assert!(of("main").is_empty());
    let json = serde_json::to_value(&symbols).unwrap();
    assert_eq!(
        json[0]["contracts"][0],
        "invariant debit >= 0 && credit >= 0"
    );
    let main = json
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "main")
        .unwrap();
    assert!(main.get("contracts").is_none());
}

// ---------------------------------------------------------------- evidence

/// A program without its contract: every clause line removed, and the
/// body's `{` back on the header's line.
fn without_contracts(src: &str) -> String {
    let kept: Vec<&str> = src
        .lines()
        .filter(|line| {
            let text = line.trim_start();
            !["requires ", "ensures ", "invariant "]
                .iter()
                .any(|word| text.starts_with(word))
        })
        .collect();
    (kept.join("\n") + "\n").replace("\n{\n", " {\n")
}

/// Five programs an AI model wrote for the accounting benchmark, each with
/// the rule a reviewer would write on the required declaration, and each
/// again with one plausible mistake in the body. With the contract the
/// mistake stops the program; without it the program returns wrong money.
#[test]
fn a_one_line_rule_stops_five_plausible_mistakes_in_benchmark_programs() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
        .join("contracts");
    // (task, a line the correct program prints, the clause the mistake
    // breaks, the wrong figures the mistake prints without the contract)
    let cases = [
        (
            "t02_allocate",
            "Result.Ok(value: [EUR 33.34, EUR 33.33, EUR 33.33])\n",
            "`ensures sum(result, money(0d, \"EUR\")) == total`",
            "Result.Ok(value: [EUR 33.33, EUR 33.33, EUR 33.33])\n",
        ),
        (
            "t09_instalments",
            "2025-04-15 333.34; 2025-05-15 333.33; 2025-06-15 333.33\n",
            "`ensures sum(map(&result, fn(p) { p.amount }), money(0d, \"EUR\")) == total`",
            "2025-04-15 333.33; 2025-05-15 333.33; 2025-06-15 333.33\n",
        ),
        (
            "t15_cost_split",
            "A 33.33 6.33 33.33; B 33.33 6.33 39.66; C 33.35 6.34 33.35; recoverable 12.67\n",
            "`ensures sum(map(&result.bookings, fn(b) { b.cost }), result.recoverable_vat) == net + vat`",
            "A 33.33 6.33 33.33; B 33.33 6.33 39.66; C 33.34 6.33 33.34; recoverable 12.66\n",
        ),
        (
            "t22_deferred_revenue",
            "2025-01 413.33; 2025-02 373.33; 2025-03 413.34; refund 0.00\n",
            "`ensures sum(map(&result.months, fn(m) { m.revenue }), result.refund) == invoice`",
            "2025-01 413.33; 2025-02 373.33; 2025-03 413.33; refund 0.00\n",
        ),
        (
            "t26_loan_schedule",
            "3: 1520.00 12.01 1507.99 1494.03; 4: 1500.01 5.98 1494.03 0.00; interest 60.01\n",
            "`ensures sign(result.lines[len(result.lines) - 1].balance) == 0`",
            "3: 1520.00 12.01 1507.99 1494.03; interest 54.03\n",
        ),
    ];
    for (task, right, clause, wrong) in cases {
        let read = |name: String| {
            let path = dir.join(name);
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        };
        let good = read(format!("{task}.sfr"));
        let report = run_source("good.sfr", &good);
        assert!(report.ok, "{task}\n{}", render_human(&report.diagnostics));
        assert!(report.stdout.contains(right), "{task}\n{}", report.stdout);
        // The contract costs the correct program nothing but the checks.
        let plain = run_source("plain.sfr", &without_contracts(&good));
        assert!(plain.ok, "{task}\n{}", render_human(&plain.diagnostics));
        assert_eq!(plain.stdout, report.stdout, "{task}");

        let bad = read(format!("{task}_broken.sfr"));
        let checked = check_source("bad.sfr", &bad);
        assert!(checked.ok, "{task}\n{}", render_human(&checked.diagnostics));
        let report = run_source("bad.sfr", &bad);
        assert!(!report.ok, "{task}");
        assert_eq!(report.diagnostics[0].id, "SFR-E0105", "{task}");
        assert!(
            report.diagnostics[0].message.contains(clause),
            "{task}\n{}",
            report.diagnostics[0].message
        );
        assert!(!report.stdout.contains(wrong), "{task}\n{}", report.stdout);
        // Before v0.74, and without the rule, the same body returns the
        // wrong figures and says nothing.
        let silent = run_source("silent.sfr", &without_contracts(&bad));
        assert!(silent.ok, "{task}\n{}", render_human(&silent.diagnostics));
        assert!(silent.stdout.contains(wrong), "{task}\n{}", silent.stdout);
    }
}

// ------------------------------------------- a body cannot change a rule
//
// Found by a second review of v0.74: code outside a declaration could
// change what the declaration's clauses mean, by declaring its own `sign`,
// `sum`, `len`, or `all`, by replacing a method of `Option`, or by handing
// a clause a closure in data. Each program here is one of that review's.

/// A fresh directory with `files` in it, and the path of `main.sfr` there.
fn project(label: &str, files: &[(&str, &str)]) -> (std::path::PathBuf, String) {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-contracts-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let main = dir.join("main.sfr").to_str().unwrap().to_string();
    (dir, main)
}

/// The ids and messages of a program that must not check, nor run.
fn refusals(path: &str, src: &str) -> Vec<(String, String)> {
    let diags = check_source(path, src).diagnostics;
    let ran = run_source(path, src);
    assert!(!ran.ok, "{src}");
    assert_eq!(ran.stdout, "", "{src}");
    diags.into_iter().map(|d| (d.id, d.message)).collect()
}

fn taken(name: &str, what: &str) -> (String, String) {
    (
        "SFR-E0007".to_string(),
        format!("`{name}` is {what}, and a program cannot declare a function of that name"),
    )
}

#[test]
fn a_program_cannot_declare_the_functions_a_clause_calls() {
    // p4c: its own `sign` and `sum` made a negative line and an entry that
    // does not balance pass their invariants.
    let src = r#"struct Line {
    account: string,
    debit: money,
    credit: money
    invariant sign(debit) >= 0 && sign(credit) >= 0
    invariant sign(debit) == 0 || sign(credit) == 0
}

struct Entry {
    memo: string,
    lines: [Line]
    invariant len(lines) >= 2
    invariant sum(map(&lines, fn(l) { l.debit })) == sum(map(&lines, fn(l) { l.credit }))
}

refund(amount: money) -> money
    requires sign(amount) > 0
    ensures sign(result) >= 0
{
    return amount - amount - amount
}

sign(m: money) -> int {
    if amount(m) > 0d {
        return 1
    }
    return 0
}

sum(xs: [money]) -> money {
    return money(0d, "EUR")
}

main {
    z := money(0d, "EUR")
    a := money(5d, "EUR")
    l := Line(account: "x", debit: z - a, credit: z - a)
    echo(l)
    echo(refund(a))
}
"#;
    let built_in = "a built-in function";
    assert_eq!(
        refusals("test.sfr", src),
        [taken("sign", built_in), taken("sum", built_in)]
    );
    let d = &check_source("test.sfr", src).diagnostics[1];
    assert_eq!(d.span.start.line, line_of(src, "sum(xs: [money]) -> money"));
    assert_eq!(
        fix_of(d),
        "`sum(xs: [int]) -> int` (and for other types) is built in: remove this function and call it. If yours does something else, give it a name of its own, for example `sum_of`, here and in every call. A local, a parameter, a field, or a method may be named `sum`."
    );
    // Without them the rules hold again.
    let honest = src[..src.find("sign(m: money) -> int").unwrap()].to_string()
        + &src[src.find("main {").unwrap()..];
    let d = broken(&honest);
    assert!(
        d.message.contains(
            "this `Line` does not meet `invariant sign(debit) >= 0 && sign(credit) >= 0`"
        ),
        "{}",
        d.message
    );
    // p4e: the prelude's `all` and `map`.
    let src = "struct Entry {\n    lines: [int]\n    invariant all(&lines, fn(l) { l >= 0 })\n    invariant sum(map(&lines, fn(l) { l })) == 0\n}\n\nall(xs: &[int], f: fn(int) -> bool) -> bool {\n    return true\n}\n\nmap(xs: &[int], f: fn(int) -> int) -> [int] {\n    return []\n}\n\nmain {\n    e := Entry(lines: [-1, 5])\n    echo(e)\n}\n";
    let prelude = "a function of the prelude";
    assert_eq!(
        refusals("test.sfr", src),
        [taken("all", prelude), taken("map", prelude)]
    );
    let d = &check_source("test.sfr", src).diagnostics[0];
    assert!(
        fix_of(d).starts_with("`all(xs: &[T], test: fn(T) -> bool) -> bool` is built in")
            && fix_of(d).contains("`all_of`"),
        "{}",
        fix_of(d)
    );
    // p4g: `len` and `abs`.
    let src = "name_of(n: int) -> string\n    ensures len(result) > 0\n    ensures abs(n) == n\n{\n    return \"\"\n}\n\nlen(s: string) -> int {\n    return 1\n}\n\nabs(n: int) -> int {\n    return n\n}\n\nmain {\n    echo(name_of(-3))\n}\n";
    assert_eq!(
        refusals("test.sfr", src),
        [taken("len", built_in), taken("abs", built_in)]
    );
}

#[test]
fn every_built_in_and_prelude_function_name_is_reserved_in_any_file() {
    // From the tables themselves, so a new built-in is covered when it is
    // added. `echo` and `clone` are keywords, and `Map.insert` and the like
    // are not names a program can write.
    let mut names: Vec<(String, &str)> = sarfarc::builtins::Builtin::all()
        .filter(|b| !b.is_map() && !b.is_set())
        .map(|b| (b.name().to_string(), "a built-in function"))
        .collect();
    for name in [
        "map", "filter", "fold", "any", "all", "count", "position", "sort_by", "hex", "oct", "bin",
    ] {
        names.push((name.to_string(), "a function of the prelude"));
    }
    assert!(names.len() > 80);
    for (name, what) in &names {
        let src =
            format!("{name}(n: int) -> int {{\n    return n\n}}\n\nmain {{\n    echo(1)\n}}\n");
        assert_eq!(refusals("test.sfr", &src), [taken(name, what)], "{name}");
        // A method, a field, a parameter, and a local of that name are fine.
        let src = format!(
            "struct S {{\n    {name}: int\n}}\n\nimpl S {{\n    {name}(self: &S) -> int {{\n        return self.{name}\n    }}\n}}\n\nf({name}: int) -> int {{\n    return {name} + 1\n}}\n\nmain {{\n    {name} := S({name}: 1)\n    echo({name}.{name}() + f(1))\n}}\n"
        );
        // The JSON built-ins (v0.77) are the exception: `from_json(text)`,
        // `value.to_json()`, and `Type.from_json(text)` are the built-in
        // wherever they are written, so a method, a parameter, and a
        // local of the name are refused like a function. A field that is
        // data may still have it: it is a key of the document.
        if sarfarc::builtins::Builtin::from_name(name).is_some_and(|b| b.is_json()) {
            let diags = check_source("test.sfr", &src).diagnostics;
            assert!(!diags.is_empty(), "{name}");
            assert!(
                diags.iter().all(|d| d.id == "SFR-E0007"),
                "{name}\n{}",
                render_human(&diags)
            );
            assert!(!run_source("test.sfr", &src).ok, "{name}");
            let src = format!(
                "struct S {{\n    {name}: int\n}}\n\nmain {{\n    s := S({name}: 1)\n    echo(s.{name} + 2)\n}}\n"
            );
            assert_run(&src, "3\n");
            continue;
        }
        assert_run(&src, "3\n");
    }
    // In a plain import, in a library behind an alias, and in a list.
    let lib = "pub sign(m: money) -> int {\n    return 1\n}\n\npub other(n: int) -> int {\n    return n\n}\n";
    let (dir, main) = project("reserved", &[("lib.sfr", lib)]);
    for import in [
        "import \"lib.sfr\"",
        "import \"lib.sfr\" as lib",
        "import \"lib.sfr\" (other)",
    ] {
        let src = format!("{import}\n\nmain {{\n    echo(1)\n}}\n");
        let diags = check_source(&main, &src).diagnostics;
        assert_eq!(diags.len(), 1, "{import}\n{}", render_human(&diags));
        assert_eq!(diags[0].id, "SFR-E0007", "{import}");
        assert!(diags[0].file.ends_with("lib.sfr"), "{}", diags[0].file);
        assert!(!run_source(&main, &src).ok);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_parameter_named_like_a_built_in_is_never_called_for_it_in_a_clause() {
    // A parameter may be named `sum`, but then `sum(...)` in the clause is
    // an error, never a call of something else.
    let d = only_static(
        "f(sum: int, xs: [int]) -> int\n    ensures sum(xs) == result\n{\n    return sum\n}\n\nmain {\n    echo(f(1, [1]))\n}\n",
        "SFR-E0010",
    );
    assert_eq!(d.span.start.line, 2);
    let d = refused(
        "f(sum: fn(int) -> int, n: int) -> int\n    ensures sum(n) == result\n{\n    return 1\n}\n\nmain {\n    echo(f(fn(n: int) -> int { 1 }, 1))\n}\n",
    );
    assert!(
        d.message
            .starts_with("a contract cannot use the function value `sum`"),
        "{}",
        d.message
    );
    // As a plain value it reads as the parameter, as anywhere.
    assert_run(
        "f(sum: int, xs: [int]) -> int\n    ensures sum == result && len(xs) == 1\n{\n    return sum\n}\n\nmain {\n    echo(f(1, [1]))\n}\n",
        "1\n",
    );
}

#[test]
fn a_program_cannot_replace_a_method_of_the_prelude() {
    let method = |ty: &str, name: &str| {
        (
            "SFR-E0007".to_string(),
            format!("`{ty}` already has the method `{name}`, from the prelude, and a program cannot replace it"),
        )
    };
    // p4h: every `is_some()` and `is_ok()` of the program answered true.
    let src = "impl Option {\n    is_some(self: &Option[T]) -> bool {\n        return true\n    }\n}\n\nimpl Result {\n    is_ok(self: &Result[T, E]) -> bool {\n        return true\n    }\n}\n\nmain {\n    x: Option[int] := Option.None\n    echo(x.is_some())\n    r: Result[int, string] := Result.Err(error: \"no\")\n    echo(r.is_ok())\n}\n";
    assert_eq!(
        refusals("test.sfr", src),
        [method("Option", "is_some"), method("Result", "is_ok")]
    );
    let d = &check_source("test.sfr", src).diagnostics[0];
    assert_eq!((d.span.start.line, d.span.start.column), (2, 5));
    assert!(fix_of(d).contains("`is_some_of`"), "{}", fix_of(d));
    // p4f: so `ensures result.is_some()` held for `None`.
    let src = "find_rate(n: int) -> Option[int]\n    ensures result.is_some()\n{\n    return Option.None\n}\n\nimpl Option {\n    is_some(self: &Option[T]) -> bool {\n        return true\n    }\n}\n\nmain {\n    echo(find_rate(1))\n}\n";
    assert_eq!(refusals("test.sfr", src), [method("Option", "is_some")]);
    // dup2: and a method that takes the value.
    let src = "impl Option {\n    unwrap_or(self: Option[T], d: T) -> T {\n        return d\n    }\n}\n\nf(n: int) -> Option[int]\n    ensures clone(result).unwrap_or(-1) == n\n{\n    return Option.None\n}\n\nmain {\n    echo(f(-1))\n}\n";
    assert_eq!(refusals("test.sfr", src), [method("Option", "unwrap_or")]);
    // Every method the prelude declares, read from the prelude itself.
    let prelude = include_str!("../src/prelude.sfr");
    let mut owner = "";
    let mut checked = 0;
    for line in prelude.lines() {
        if let Some(rest) = line.strip_prefix("impl ") {
            owner = rest.trim_end_matches(" {");
            continue;
        }
        let Some(decl) = line.strip_prefix("    ") else {
            continue;
        };
        let is_method = decl.contains("(self: ") && decl.ends_with('{') && !decl.starts_with(' ');
        if !is_method {
            continue;
        }
        let name = decl.split(['(', '[']).next().unwrap();
        let params = if owner == "Option" { "[T]" } else { "[T, E]" };
        let src = format!("impl {owner} {{\n    {name}(self: &{owner}{params}) -> int {{\n        return 1\n    }}\n}}\n\nmain {{\n    echo(1)\n}}\n");
        assert_eq!(
            refusals("test.sfr", &src),
            [method(owner, name)],
            "{owner}.{name}"
        );
        checked += 1;
    }
    assert!(checked >= 18, "{checked}");
    // A new method is the program's to add, as before.
    assert_run(
        "impl Option {\n    or_zero(self: Option[int]) -> int {\n        return self.unwrap_or(0)\n    }\n}\n\nhalf(n: int) -> Option[int]\n    ensures result.is_some()\n{\n    return Option.Some(value: n / 2)\n}\n\nmain {\n    echo(half(8).or_zero())\n}\n",
        "4\n",
    );
}

const ACCT: &str = "pub struct Line {\n    debit: money,\n    credit: money\n    invariant sign(debit) >= 0 && sign(credit) >= 0\n}\n\npub refund(amount: money) -> money\n    ensures sign(result) >= 0\n    ensures plausible(result)\n{\n    return amount\n}\n\nplausible(m: money) -> bool {\n    return sign(m) < 2\n}\n";

#[test]
fn a_library_behind_an_alias_never_sees_the_importing_programs_items() {
    // p4d: a `sign` in the main program stood in for the built-in inside
    // the library's clauses.
    let (dir, main) = project("alias", &[("acct.sfr", ACCT)]);
    let src = "import \"acct.sfr\" as acct\n\nsign(m: money) -> int {\n    return 1\n}\n\nmain {\n    z := money(0d, \"EUR\")\n    a := money(5d, \"EUR\")\n    echo(acct.Line(debit: z - a, credit: z))\n    echo(acct.refund(z - a))\n}\n";
    assert_eq!(refusals(&main, src), [taken("sign", "a built-in function")]);
    // Without it, the library's rules are the library's.
    let src = "import \"acct.sfr\" as acct\n\nmain {\n    z := money(0d, \"EUR\")\n    a := money(5d, \"EUR\")\n    echo(acct.refund(a))\n    echo(acct.refund(z - a))\n}\n";
    let report = run_source(&main, src);
    assert_eq!(report.stdout, "EUR 5.00\n");
    assert_eq!(report.diagnostics[0].id, "SFR-E0105");
    // And for a name that is not reserved: a library that calls a function
    // it does not declare gets no help from the program that imports it.
    std::fs::write(
        dir.join("loose.sfr"),
        "pub struct Share {\n    percent: int\n    invariant valid(percent) && percent <= LIMIT\n}\n\npub make(n: int) -> Helper {\n    return Helper(n: n)\n}\n",
    )
    .unwrap();
    let src = "import \"loose.sfr\" as loose\n\nconst LIMIT := 100\n\nstruct Helper {\n    n: int\n}\n\nvalid(n: int) -> bool {\n    return true\n}\n\nmain {\n    echo(loose.Share(percent: 500))\n}\n";
    let diags = check_source(&main, src).diagnostics;
    let found: Vec<(&str, &str, u32)> = diags
        .iter()
        .map(|d| (d.id.as_str(), d.message.as_str(), d.span.start.line))
        .collect();
    assert_eq!(
        found,
        [
            ("SFR-E0006", "undefined name `valid` in this file", 3),
            ("SFR-E0006", "undefined name `LIMIT` in this file", 3),
            ("SFR-E0039", "unknown type `Helper` in this file", 6),
            ("SFR-E0006", "undefined name `Helper` in this file", 7),
        ]
    );
    for d in &diags {
        assert!(d.file.ends_with("loose.sfr"), "{}", d.file);
        assert!(
            fix_of(d).contains("never the items of the program that imports it"),
            "{}",
            fix_of(d)
        );
    }
    assert!(fix_of(&diags[0]).contains("`import \"file.sfr\" (valid)`"));
    assert!(!run_source(&main, src).ok);
    // What the library imports itself it still sees: its own plain
    // import, and a name from a list.
    std::fs::write(
        dir.join("rules.sfr"),
        "pub valid(n: int) -> bool {\n    return n >= 0\n}\n\npub const LIMIT := 100\n",
    )
    .unwrap();
    // (A plain import joins the program's one namespace, as since v0.20,
    // so there the program cannot declare the same names again.)
    for (import, own) in [
        ("import \"rules.sfr\"", ""),
        (
            "import \"rules.sfr\" (valid, LIMIT)",
            "const LIMIT := 100000\n\nvalid(n: int) -> bool {\n    return true\n}\n\n",
        ),
    ] {
        std::fs::write(
            dir.join("tight.sfr"),
            format!("{import}\n\npub struct Share {{\n    percent: int\n    invariant valid(percent) && percent <= LIMIT\n}}\n"),
        )
        .unwrap();
        let src = &format!("import \"tight.sfr\" as tight\n\n{own}main {{\n    echo(tight.Share(percent: 50))\n    echo(tight.Share(percent: 500))\n}}\n");
        let report = run_source(&main, src);
        assert_eq!(report.stdout, "Share(percent: 50)\n", "{import}");
        assert_eq!(report.diagnostics[0].id, "SFR-E0105", "{import}");
        assert!(
            report.diagnostics[0].message.contains("percent = 500"),
            "{}",
            report.diagnostics[0].message
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_constant_an_invariant_reads_is_computed_first_and_a_cycle_is_refused() {
    // k1: `A` is built before `B` is declared, and its invariant reads `B`
    // through a function. Until this fix the run stopped with SFR-E0025.
    assert_run(
        "struct P {\n    x: int\n    invariant x < lim()\n}\n\nlim() -> int {\n    return B\n}\n\nconst A := P(x: 1)\n\nconst B := 5\n\nmain {\n    echo(A)\n}\n",
        "P(x: 1)\n",
    );
    let (d, out) = stops(
        "struct P {\n    x: int\n    invariant x < lim()\n}\n\nlim() -> int {\n    return B\n}\n\nconst A := P(x: 9)\n\nconst B := 5\n\nmain {\n    echo(A)\n}\n",
        "SFR-E0105",
    );
    assert_eq!(out, "");
    assert_eq!(d.span.start.line, 10);
    // k2: the invariant reads the constant being built.
    let d = only_static(
        "struct P {\n    x: int\n    invariant x < lim()\n}\n\nlim() -> int {\n    return A.x + 10\n}\n\nconst A := P(x: 1)\n\nmain {\n    echo(A)\n}\n",
        "SFR-E0062",
    );
    assert_eq!(
        d.message,
        "constant `A` depends on itself: the invariant of `P`, checked while `A` is built, reads `A`"
    );
    assert_eq!((d.span.start.line, d.span.start.column), (10, 7));
    assert!(
        fix_of(&d).contains("cannot read that constant"),
        "{}",
        fix_of(&d)
    );
    // Through another constant, a method, a clause of a function the
    // invariant calls, and a nested struct.
    let d = only_static(
        "struct P {\n    x: int\n    invariant x < C\n}\n\nconst A := P(x: 1)\n\nconst C := A.x + 1\n\nmain {\n    echo(A)\n}\n",
        "SFR-E0062",
    );
    assert_eq!(
        d.message,
        "constant `A` depends on itself: the invariant of `P`, checked while `A` is built, reads `C`, which needs `A`"
    );
    let d = only_static(
        "struct P {\n    x: int\n    invariant ok(x)\n}\n\nok(n: int) -> bool\n    requires n < A.x + 5\n{\n    return true\n}\n\nconst A := P(x: 1)\n\nmain {\n    echo(A)\n}\n",
        "SFR-E0062",
    );
    assert!(d.message.contains("reads `A`"), "{}", d.message);
    let d = only_static(
        "struct Inner {\n    v: int\n    invariant v < A.n\n}\n\nstruct Outer {\n    n: int\n    invariant Inner(v: 0).v == 0\n}\n\nconst A := Outer(n: 3)\n\nmain {\n    echo(A)\n}\n",
        "SFR-E0062",
    );
    assert!(
        d.message.contains("the invariant of `Outer`"),
        "{}",
        d.message
    );
    // Declared in any order, constants that only read each other one way
    // are computed in the order they need.
    assert_run(
        "struct P {\n    x: int\n    invariant x <= limit().top\n}\n\nstruct Limit {\n    top: int\n    invariant top >= FLOOR\n}\n\nlimit() -> Limit {\n    return LIMIT\n}\n\nconst A := P(x: 3)\n\nconst LIMIT := Limit(top: 5)\n\nconst FLOOR := 2\n\nmain {\n    echo(A.x + LIMIT.top + FLOOR)\n}\n",
        "10\n",
    );
}

#[test]
fn a_clause_cannot_reach_a_function_value_kept_in_data() {
    // p3b: `callhook` runs whatever closure the caller put in the field,
    // which printed while the `requires` was checked.
    let src = r#"struct Hook {
    f: fn(int) -> bool
}

callhook(h: &Hook) -> bool {
    return (h.f)(1)
}

f1(h: &Hook, n: int) -> int
    requires callhook(&h)
{
    return n
}

main {
    h := Hook(f: fn(x: int) -> bool {
        echo("hook IO")
        true
    })
    echo(f1(&h, 1))
}
"#;
    let d = refused(src);
    assert_eq!(
        d.message,
        "a contract cannot run a function value it cannot read: `requires` calls `callhook`, which calls `h.f`"
    );
    assert_eq!((d.span.start.line, d.span.start.column), (10, 14));
    assert!(
        fix_of(&d).contains("may call only function values that are its own parameters"),
        "{}",
        fix_of(&d)
    );
    // Further down the calls, from a list, and from a local.
    for (helper, value, through) in [
        (
            "deep(h: &Hook) -> bool {\n    return callhook(&h)\n}\n\ncallhook(h: &Hook) -> bool {\n    return (h.f)(1)\n}",
            "h.f",
            " through `callhook`",
        ),
        (
            "deep(h: &Hook) -> bool {\n    fs := [h.f]\n    for g in fs {\n        if !g(1) {\n            return false\n        }\n    }\n    return true\n}",
            "g",
            "",
        ),
        (
            "deep(h: &Hook) -> bool {\n    g := h.f\n    return g(1)\n}",
            "g",
            "",
        ),
        // A parameter the body binds again is no longer the parameter.
        (
            "deep(h: &Hook) -> bool {\n    return twice(h.f, &h)\n}\n\ntwice(g: fn(int) -> bool, h: &Hook) -> bool {\n    g := h.f\n    return g(1)\n}",
            "g",
            " through `twice`",
        ),
    ] {
        let src = format!("struct Hook {{\n    f: fn(int) -> bool\n}}\n\n{helper}\n\nf1(h: &Hook, n: int) -> int\n    requires deep(&h)\n{{\n    return n\n}}\n\nmain {{\n    h := Hook(f: fn(x: int) -> bool {{ x > 0 }})\n    echo(f1(&h, 1))\n}}\n");
        let diags = check_source("test.sfr", &src).diagnostics;
        let found: Vec<&str> = diags
            .iter()
            .filter(|d| d.id == "SFR-E0106")
            .map(|d| d.message.as_str())
            .collect();
        assert_eq!(
            found,
            [format!("a contract cannot run a function value it cannot read: `requires` calls `deep`, which calls `{value}`{through}")],
            "{helper}\n{}",
            render_human(&diags)
        );
    }
    // A function value in a field, passed on without being called there.
    let d = refused(
        "struct Hook {\n    f: fn(int) -> bool\n}\n\nf1(h: &Hook, xs: &[int]) -> int\n    requires all(&xs, h.f)\n{\n    return 1\n}\n\nmain {\n    h := Hook(f: fn(x: int) -> bool { x > 0 })\n    xs := [1]\n    echo(f1(&h, &xs))\n}\n",
    );
    assert_eq!(
        d.message,
        "a contract cannot use the function value `h.f`: `requires` is checked on every call, and what `h.f` does is not known where the rule is written"
    );
    // What stays allowed: a function that calls its own parameter, with a
    // closure written in the clause or a declared function; a method and a
    // variant named as values.
    assert_run(
        r#"struct Line {
    debit: int
}

enum Tag {
    Seen(n: int),
    None
}

impl Line {
    positive(l: Line) -> bool {
        return l.debit > 0
    }
}

every(xs: &[Line], test: fn(Line) -> bool) -> bool {
    return all(&xs, test)
}

big(l: Line) -> bool {
    return l.debit > 1
}

post(lines: &[Line], ns: &[int]) -> int
    requires every(&lines, fn(l) { l.debit < 100 })
    requires every(&lines, big)
    requires all(&lines, Line.positive)
    requires len(map(&ns, Tag.Seen)) == len(ns)
{
    return len(lines)
}

main {
    lines := [Line(debit: 2), Line(debit: 3)]
    ns := [1]
    echo(post(&lines, &ns))
}
"#,
        "2\n",
    );
}

#[test]
fn input_and_output_are_found_through_dyn_a_bound_and_an_alias() {
    // The other clauses of p3b: each was refused already, and stays so.
    let (dir, main) = project(
        "effects",
        &[(
            "log.sfr",
            "pub note(n: int) -> bool {\n    echo(\"LOG {n}\")\n    return true\n}\n",
        )],
    );
    for (clause, message) in [
        (
            "viadyn(&a)",
            "a contract cannot do input or output: `requires` calls `viadyn`, which reaches `echo` through `A.ok`",
        ),
        (
            "viagen(&a)",
            "a contract cannot do input or output: `requires` calls `viagen`, which reaches `echo` through `A.ok`",
        ),
        (
            "one(n)",
            "a contract cannot do input or output: `requires` calls `one`, which reaches `echo` through `lg.note`",
        ),
        (
            "a.ok()",
            "a contract cannot do input or output: `requires` calls `A.ok`, which reaches `echo`",
        ),
    ] {
        let src = format!("import \"log.sfr\" as lg\n\ntrait Check {{\n    ok(self: &Self) -> bool\n}}\n\nstruct A {{\n    n: int\n}}\n\nimpl Check for A {{\n    ok(self: &A) -> bool {{\n        echo(\"side effect\")\n        return true\n    }}\n}}\n\nviadyn(c: &dyn Check) -> bool {{\n    return c.ok()\n}}\n\nviagen[T: Check](c: &T) -> bool {{\n    return c.ok()\n}}\n\none(n: int) -> bool {{\n    return lg.note(n)\n}}\n\nf1(a: &A, n: int) -> int\n    requires {clause}\n{{\n    return n\n}}\n\nmain {{\n    a := A(n: 1)\n    echo(f1(&a, 1))\n}}\n");
        let diags = check_source(&main, &src).diagnostics;
        assert_eq!(diags.len(), 1, "{clause}\n{}", render_human(&diags));
        assert_eq!(diags[0].id, "SFR-E0106", "{clause}");
        assert_eq!(diags[0].message, message, "{clause}");
        assert!(!run_source(&main, &src).ok);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn messages_name_the_trait_as_declared_and_fixes_fit_a_clause() {
    let fee = "pub trait Fee {\n    fee(self: &Self, amount: int) -> int\n        requires amount >= 0\n        ensures result >= 0 && result <= amount\n}\n\npub charge(f: &dyn Fee, amount: int) -> int {\n    return f.fee(amount)\n}\n";
    let (dir, main) = project(
        "messages",
        &[
            ("fee.sfr", fee),
            (
                "reexp.sfr",
                "pub import \"fee.sfr\" (Fee as Levy, charge)\n",
            ),
        ],
    );
    // p1x: the clause is declared in the trait's file, not the impl's.
    let src = "import \"fee.sfr\" as fl\n\nstruct A {\n    n: int\n}\n\nimpl fl.Fee for A {\n    fee(self: &A, amount: int) -> int {\n        return amount + 1\n    }\n}\n\nmain {\n    a := A(n: 1)\n    echo(a.fee(5))\n}\n";
    let report = run_source(&main, src);
    assert_eq!(
        report.diagnostics[0].message,
        "contract broken: `A.fee` returned a value that does not meet `ensures result >= 0 && result <= amount` (line 4 of the file that declares `Fee`), which it inherits from `Fee`: result = 6, amount = 5"
    );
    assert!(report.diagnostics[0].file.ends_with("main.sfr"));
    assert_eq!(report.diagnostics[0].span.start.line, 9);
    // p1z: reached through a re-export under another name, it is still
    // named as it is declared, never by a prefix the program did not write.
    let src = "import \"reexp.sfr\" as rx\n\nstruct A {\n    n: int\n}\n\nimpl rx.Levy for A {\n    fee(self: &A, amount: int) -> int {\n        return amount + 1\n    }\n}\n\nmain {\n    a := A(n: 1)\n    echo(rx.charge(&a, -5))\n}\n";
    let report = run_source(&main, src);
    // The call that broke the rule is the library's own, in `charge`.
    assert_eq!(
        report.diagnostics[0].message,
        "contract broken: this call of `A.fee` does not meet `requires amount >= 0` (line 3), which it inherits from `Fee`: amount = -5"
    );
    assert!(report.diagnostics[0].file.ends_with("fee.sfr"));
    assert_eq!(report.diagnostics[0].span.start.line, 8);
    std::fs::remove_dir_all(dir).unwrap();
    // c1: a closure in a clause cannot hold a borrow, and a clause cannot
    // declare the local the usual fix copies it into.
    let d = only_static(
        "f(cap: &[int], xs: [int]) -> int\n    ensures all(&xs, fn(x) { x <= len(cap) + result })\n{\n    return 0\n}\n\nmain {\n    cap := [1]\n    echo(f(&cap, [1, 2]))\n}\n",
        "SFR-E0060",
    );
    assert_eq!(
        fix_of(&d),
        "A closure may outlive the loan, and a contract clause cannot declare a local to copy `cap` into. Declare a function that takes `&cap` and makes this check, and call it in the clause with `&cap`."
    );
    // In a body the fix is the local, as before.
    let d = only_static(
        "f(cap: &[int], xs: [int]) -> bool {\n    return all(&xs, fn(x) { x <= len(cap) })\n}\n\nmain {\n    cap := [1]\n    echo(f(&cap, [1, 2]))\n}\n",
        "SFR-E0060",
    );
    assert!(
        fix_of(&d).contains("`copy := clone(cap)`"),
        "{}",
        fix_of(&d)
    );
    // A function that takes `&mut`, called in a clause with the value: the
    // fix does not send the author to `&mut a`, which SFR-E0106 refuses.
    let src = "struct Acct {\n    bal: int\n}\n\ndrain(a: &mut Acct) -> int {\n    a.bal = 0\n    return 0\n}\n\nclose(a: &mut Acct) -> int\n    ensures drain(a) == 0\n{\n    return a.bal\n}\n\nmain {\n    mut a := Acct(bal: 3)\n    echo(close(&mut a))\n}\n";
    let d = only_static(src, "SFR-E0008");
    assert_eq!(
        fix_of(&d),
        "A contract clause only reads, so it cannot call a function that takes `&mut`: lending the value would be SFR-E0106. Call a function that takes `&T` and only reads, or state the rule about values the clause can read."
    );
    let d = only_static(
        &src.replace("\n    ensures drain(a) == 0\n{", " {")
            .replace("return a.bal", "return drain(a)"),
        "SFR-E0008",
    );
    assert_eq!(fix_of(&d), "Borrow it: pass `&mut a`.");
}

// ------------------------------------------------------------------ editor

/// The 1-based line and column of the `nth` (from 0) `needle` in `src`.
fn at(src: &str, needle: &str, nth: usize) -> (u32, u32) {
    let (offset, _) = src
        .match_indices(needle)
        .nth(nth)
        .unwrap_or_else(|| panic!("no match {nth} of `{needle}`"));
    let before = &src[..offset];
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap().chars().count() as u32 + 1;
    (line, column)
}

const EDITED: &str = r#"struct Line {
    debit: int,
    credit: int
    invariant debit >= 0 && credit >= 0
}

trait Payable {
    pay(self: &Self, amount: int) -> int
        requires amount > 0
        ensures result <= amount
}

impl Payable for Line {
    pay(self: &Line, amount: int) -> int
        ensures result >= 0
    {
        return min(self.debit, amount)
    }
}

plan(total: int, parts: int) -> [int]
    requires parts > 0
    ensures len(result) == parts
    ensures sum(result) == total
{
    mut out: [int] := []
    for i in 0..parts {
        push(&mut out, total / parts)
    }
    out[0] = out[0] + total % parts
    return out
}

main {
    line := Line(debit: 5, credit: 0)
    echo(line.pay(3))
    echo(plan(10, 3))
}
"#;

#[test]
fn a_parameter_in_a_clause_goes_to_its_declaration_and_renames_with_it() {
    let (line, column) = at(EDITED, "parts", 1);
    assert_eq!((line, column), (22, 14));
    let found = definition_at("test.sfr", EDITED, line, column).expect("a definition");
    assert_eq!(
        (found.span.start.line, found.span.start.column),
        at(EDITED, "parts", 0)
    );
    let refs = references_at("test.sfr", EDITED, line, column, true, &[]);
    // The declaration, the three clauses' uses, and the three in the body.
    assert_eq!(refs.len(), 6, "{refs:?}");
    let edits = rename_at("test.sfr", EDITED, line, column, "n", &[]).expect("renames");
    assert_eq!(edits.len(), 6);
    let lines: Vec<u32> = edits.iter().map(|e| e.span.start.line).collect();
    assert_eq!(lines, [21, 22, 23, 27, 28, 30]);
}

#[test]
fn renaming_a_parameter_a_trait_contract_names_is_refused() {
    // The `impl`s must keep the trait's name (SFR-E0106), and a rename
    // that leaves a new error behind is never made.
    let (line, column) = at(EDITED, "amount", 0);
    assert_eq!(line, 8);
    let why = rename_at("test.sfr", EDITED, line, column, "sum", &[]).unwrap_err();
    assert_eq!(
        why,
        "cannot rename `amount` to `sum`: the parameter `amount` of `Line.pay` must be named `sum`, as in `Payable`, whose contract names it"
    );
    // The parameter of the `impl` method: the same.
    let (line, column) = at(EDITED, "amount", 3);
    assert_eq!(line, 14);
    let why = rename_at("test.sfr", EDITED, line, column, "sum", &[]).unwrap_err();
    assert_eq!(
        why,
        "cannot rename `amount` to `sum`: the parameter `sum` of `Line.pay` must be named `amount`, as in `Payable`, whose contract names it"
    );
    // A trait method's parameter goes to its declaration from a clause.
    let (line, column) = at(EDITED, "amount", 1);
    assert_eq!(line, 9);
    let found = definition_at("test.sfr", EDITED, line, column).expect("a definition");
    assert_eq!((found.span.start.line, found.span.start.column), (8, 22));
}

#[test]
fn result_resolves_to_its_ensures_and_cannot_be_renamed() {
    let (line, column) = at(EDITED, "result", 3);
    assert_eq!(line, 24);
    let found = definition_at("test.sfr", EDITED, line, column).expect("a definition");
    // The word `ensures` of the clause it is in.
    assert_eq!((found.span.start.line, found.span.start.column), (24, 5));
    assert_eq!(found.span.end.column, 12);
    let (_, ty) = type_at("test.sfr", EDITED, line, column).expect("a type");
    assert_eq!(ty, "[int]");
    let why = prepare_rename_at("test.sfr", EDITED, line, column).unwrap_err();
    assert_eq!(
        why,
        "`result` is what `ensures` calls the value a function returns; it cannot be renamed"
    );
    // A local named `result` elsewhere is an ordinary name.
    let src = "main {\n    result := 1\n    echo(result)\n}\n";
    assert!(prepare_rename_at("test.sfr", src, 3, 10).is_ok());
}

#[test]
fn a_field_in_an_invariant_is_the_field_and_renames_with_it() {
    let (line, column) = at(EDITED, "debit", 1);
    assert_eq!(line, 4);
    let found = definition_at("test.sfr", EDITED, line, column).expect("a definition");
    assert_eq!((found.span.start.line, found.span.start.column), (2, 5));
    let edits = rename_at("test.sfr", EDITED, 2, 5, "dr", &[]).expect("renames");
    let lines: Vec<u32> = edits.iter().map(|e| e.span.start.line).collect();
    // The field, the invariant, `self.debit`, and the literal.
    assert_eq!(lines, [2, 4, 17, 35]);
}

#[test]
fn hover_text_shows_the_clauses_of_a_function_a_method_and_a_struct() {
    let (line, column) = at(EDITED, "plan(10, 3)", 0);
    let (span, text) = contracts_at("test.sfr", EDITED, line, column, &[]).expect("clauses");
    assert_eq!(span.end.column - span.start.column, 4);
    assert_eq!(
        text,
        "plan(total: int, parts: int) -> [int]\n    requires parts > 0\n    ensures len(result) == parts\n    ensures sum(result) == total"
    );
    // At the declaration too.
    let (_, declared) = contracts_at("test.sfr", EDITED, 21, 2, &[]).expect("clauses");
    assert_eq!(declared, text);
    // A method of an `impl` shows what it inherits, then its own.
    let (line, column) = at(EDITED, "pay(3)", 0);
    let (_, text) = contracts_at("test.sfr", EDITED, line, column, &[]).expect("clauses");
    assert_eq!(
        text,
        "pay(self: &Line, amount: int) -> int\n    requires amount > 0 // from Payable\n    ensures result <= amount // from Payable\n    ensures result >= 0"
    );
    let (line, column) = at(EDITED, "Line(debit: 5", 0);
    let (_, text) = contracts_at("test.sfr", EDITED, line, column, &[]).expect("clauses");
    assert_eq!(text, "struct Line\n    invariant debit >= 0 && credit >= 0");
    // Nothing for a name without a contract.
    let (line, column) = at(EDITED, "min(self", 0);
    assert_eq!(contracts_at("test.sfr", EDITED, line, column, &[]), None);
    let (line, column) = at(EDITED, "line.pay", 0);
    assert_eq!(contracts_at("test.sfr", EDITED, line, column, &[]), None);
}

#[test]
fn completion_offers_the_contract_words_only_where_a_clause_may_start() {
    let labels = |src: &str, line: u32, column: u32| -> Vec<String> {
        completions_at("test.sfr", src, line, column)
            .into_iter()
            .filter(|c| c.kind == CompletionKind::Keyword)
            .map(|c| c.label)
            .collect()
    };
    // After a header, and after a clause.
    let src = "plan(total: int, parts: int) -> [int]\n    \n{\n    return [total]\n}\n\nmain {\n    echo(plan(1, 1))\n}\n";
    assert_eq!(labels(src, 2, 5), ["requires", "ensures"]);
    let src = "plan(total: int, parts: int) -> [int]\n    requires parts > 0\n    en\n{\n    return [total]\n}\n\nmain {\n    echo(plan(1, 1))\n}\n";
    assert_eq!(labels(src, 3, 7), ["ensures"]);
    // After a struct's last field.
    let src =
        "struct Line {\n    debit: int,\n    credit: int\n    in\n}\n\nmain {\n    echo(1)\n}\n";
    assert_eq!(labels(src, 4, 7), ["invariant"]);
    // Inside a body they are not offered: there they are names.
    let src = "main {\n    re\n}\n";
    assert_eq!(labels(src, 2, 7), ["repeat", "return"]);
    // Nor after a local that has one of the names, or a function type.
    for line in [
        "    requires := 1",
        "    ensures = ensures + 1",
        "    f: fn(int) -> int := id",
    ] {
        let src = format!("id(n: int) -> int {{\n    return n\n}}\n\nmain {{\n    mut ensures := 0\n{line}\n    re\n}}\n");
        assert_eq!(labels(&src, 8, 7), ["repeat", "return"], "{line}");
    }
    // Inside a clause, the parameters and `result`.
    let src = "plan(total: int, parts: int) -> [int]\n    ensures \n{\n    return [total]\n}\n\nmain {\n    echo(plan(1, 1))\n}\n";
    let names: Vec<(String, String)> = completions_at("test.sfr", src, 2, 13)
        .into_iter()
        .filter(|c| c.kind == CompletionKind::Variable)
        .map(|c| (c.label, c.detail))
        .collect();
    assert_eq!(
        names,
        [
            ("result".to_string(), "[int]".to_string()),
            ("parts".to_string(), "int".to_string()),
            ("total".to_string(), "int".to_string()),
        ]
    );
}

// ------------------------------------------- with v0.71, v0.72, and v0.73

#[test]
fn the_built_ins_of_v0_71_to_v0_73_are_reserved_and_their_names_stay_free_for_values() {
    // The table-driven test above covers every built-in; these are the
    // ones v0.71 to v0.74 added, named so that losing one shows here.
    let all: Vec<&str> = sarfarc::builtins::Builtin::all()
        .map(|b| b.name())
        .collect();
    for name in [
        "to_fixed",
        "to_int",
        "mul",
        "div",
        "ratio",
        "date",
        "parse_date",
        "year",
        "month",
        "day",
        "weekday",
        "day_of_year",
        "days_in_month",
        "is_leap_year",
        "start_of_month",
        "end_of_month",
        "days_between",
        "add_days",
        "add_months",
        "add_years",
        "months_between",
        "day_count",
        "sum",
    ] {
        assert!(all.contains(&name), "{name}");
        let src =
            format!("{name}(d: date) -> date {{\n    return d\n}}\n\nmain {{\n    echo(1)\n}}\n");
        assert_eq!(
            refusals("test.sfr", &src),
            [taken(name, "a built-in function")],
            "{name}"
        );
    }
    // Fields, parameters, and locals named `date`, `day`, `month`, `year`,
    // and `amount` stay legal, in clauses too, beside the built-ins.
    let src = r#"struct Entry {
    date: date,
    day: int,
    month: int,
    year: int,
    amount: money
    invariant day == date.day() && month == date.month() && year == date.year()
}

shift(date: date, days: int) -> date
    requires days >= 0
    ensures days_between(date, result) == days
{
    return date.add_days(days)
}

main {
    d := date(2026, 2, 27)
    e := Entry(date: d, day: d.day(), month: d.month(), year: d.year(), amount: money(1d, "EUR"))
    year := e.year
    amount := e.amount
    echo("{shift(e.date, 2)} {year} {amount}")
    echo(Entry(date: d, day: 3, month: 2, year: 2026, amount: amount))
}
"#;
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(out, "2026-03-01 2026 EUR 1.00\n");
    assert_eq!(
        d.message,
        "contract broken: this `Entry` does not meet `invariant day == date.day() && month == date.month() && year == date.year()` (line 7): day = 3, date = 2026-02-27, month = 2, year = 2026"
    );
}

#[test]
fn a_function_without_a_result_takes_requires_and_ensures_at_every_exit() {
    // v0.72: a function declared without `-> type` returns nothing. It
    // may have clauses: a `requires`, and an `ensures` about its
    // parameters, checked whenever it ends.
    let src = r#"record(xs: &mut [int], n: int)
    requires n != 0
    ensures len(xs) > 0
{
    if n < 0 {
        return
    }
    xs.push(n)
}

main {
    mut xs: [int] := []
    record(&mut xs, 3)
    echo(xs)
    record(&mut xs, -1)
    echo(xs)
    record(&mut xs, 0)
}
"#;
    let d = broken(src);
    assert_eq!(
        d.message,
        "contract broken: this call of `record` does not meet `requires n != 0` (line 2): n = 0"
    );
    // A bare `return` checks the `ensures`.
    let early = src.replace("record(&mut xs, 3)\n    echo(xs)\n    ", "");
    let d = broken(&early);
    assert_eq!(
        d.message,
        "contract broken: `record` ended without meeting `ensures len(xs) > 0` (line 3): xs = []"
    );
    assert_eq!(d.span.start.line, line_of(&early, "        return"));
    assert!(
        fix_of(&d).contains("holds whenever it ends"),
        "{}",
        fix_of(&d)
    );
    // So does the end of the body, at its `}`.
    let end = early.replace(
        "if n < 0 {\n        return\n    }\n    xs.push(n)",
        "if n > 0 {\n        xs.push(n)\n    }",
    );
    let d = broken(&end.replace("record(&mut xs, -1)", "record(&mut xs, -2)"));
    assert!(
        d.message.contains("`record` ended without meeting"),
        "{}",
        d.message
    );
    assert_eq!((d.span.start.line, d.span.start.column), (8, 1));
    // An `ensures` cannot name `result`: there is none.
    let d = only_static(
        "log_total(n: int)\n    ensures result > 0\n{\n    echo(n)\n}\n\nmain {\n    log_total(1)\n}\n",
        "SFR-E0101",
    );
    assert_eq!(
        d.message,
        "`log_total` returns nothing, so its `ensures` has no `result` to name"
    );
    assert_eq!((d.span.start.line, d.span.start.column), (2, 13));
    assert!(fix_of(&d).contains("`-> type`"), "{}", fix_of(&d));
    // The clause may stand on the header's line too; the formatter puts
    // it on its own, as for a function with a result.
    let messy =
        "log_total(n: int) requires n > 0 {\n    echo(n)\n}\n\nmain {\n    log_total(1)\n}\n";
    assert_run(messy, "1\n");
    let formatted = format_source("test.sfr", messy).expect("formats");
    assert_eq!(
        formatted,
        "log_total(n: int)\n    requires n > 0\n{\n    echo(n)\n}\n\nmain {\n    log_total(1)\n}\n"
    );
    assert_eq!(format_source("test.sfr", &formatted).unwrap(), formatted);
}

#[test]
fn built_ins_written_as_methods_in_a_clause_are_the_built_ins() {
    // v0.72's method form: `result.len()` is `len(result)` and
    // `result.sum()` is `sum(result)`, read without taking `result`.
    let src = r#"plan(total: money, n: int) -> [money]
    requires n > 0
    ensures result.len() == n
    ensures result.sum() == total
{
    return split(total, n, Leftover.Spread)
}

short(total: money, n: int) -> [money]
    ensures result.sum() == total
{
    return split(total, n + 1, Leftover.Spread).slice(0, n)
}

main {
    echo(plan(money(100d, "EUR"), 3))
    echo(short(money(100d, "EUR"), 3))
}
"#;
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(out, "[EUR 33.34, EUR 33.33, EUR 33.33]\n");
    assert_eq!(
        d.message,
        "contract broken: `short` returned a value that does not meet `ensures result.sum() == total` (line 10): result = [EUR 25.00, EUR 25.00, EUR 25.00], total = EUR 100.00"
    );
    // A method form that changes its receiver is still refused.
    let d = refused("fill(xs: &mut [int])\n    requires xs.pop() > 0\n{\n    xs.push(2)\n}\n\nmain {\n    mut v := [3, 1]\n    fill(&mut v)\n}\n");
    assert_eq!(
        d.message,
        "a contract only reads: `requires` cannot lend `xs` as `&mut`"
    );
}

#[test]
fn a_place_lent_where_a_borrow_is_wanted_is_read_by_the_clause() {
    // v0.72 lends `result` to `balanced(lines: &[Line])` as if `&result`
    // were written: a read, not a move (no SFR-E0106).
    let src = r#"struct Line {
    account: string,
    debit: money,
    credit: money
}

balanced(lines: &[Line]) -> bool {
    mut d := money(0d, "EUR")
    mut c := money(0d, "EUR")
    for line in lines {
        d = d + line.debit
        c = c + line.credit
    }
    return d == c
}

entry(amount: money, vat: money) -> [Line]
    ensures balanced(result)
    ensures len(result) == 3
{
    zero := money(0d, "EUR")
    return [
        Line(account: "receivables", debit: amount + vat, credit: zero),
        Line(account: "revenue", debit: zero, credit: amount),
        Line(account: "vat", debit: zero, credit: vat)
    ]
}

post(lines: [Line]) -> int
    requires balanced(lines)
{
    return len(lines)
}

main {
    lines := entry(money(100d, "EUR"), money(19d, "EUR"))
    echo(post(lines))
}
"#;
    assert!(check_source("test.sfr", src).ok);
    assert_run(src, "3\n");
    let d = broken(&src.replace("debit: amount + vat", "debit: amount"));
    assert!(
        d.message
            .starts_with("contract broken: `entry` returned a value that does not meet `ensures balanced(result)` (line 18): result = "),
        "{}",
        d.message
    );
}

#[test]
fn decimal_division_in_a_clause_follows_v0_71() {
    // `/` of two decimals in a clause is SFR-E0099 unless the divisor
    // makes the quotient exact; SFR-E0100 inside a clause says which
    // clause was being checked.
    let d = only_static(
        "share(a: decimal, b: decimal) -> decimal\n    ensures result == a / b\n{\n    return div(a, b, 2, Rounding.HalfUp)\n}\n\nmain {\n    echo(share(1d, 4d))\n}\n",
        "SFR-E0099",
    );
    assert_eq!(d.span.start.line, 2);
    assert!(
        fix_of(&d).contains("`div(a, b, 18, Rounding.HalfUp)`"),
        "{}",
        fix_of(&d)
    );
    let src = "quarter(a: decimal) -> decimal\n    ensures result == a / 4d\n{\n    return div(a, 4d, 2, Rounding.HalfUp)\n}\n\nmain {\n    echo(quarter(1d))\n    echo(quarter(1.5d))\n}\n";
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(out, "0.25\n");
    assert_eq!(
        d.message,
        "contract broken: `quarter` returned a value that does not meet `ensures result == a / 4d` (line 2): result = 0.38, a = 1.5"
    );
    let (d, _) = stops(
        "tiny(a: decimal) -> decimal\n    ensures result * a > 0d\n{\n    return a\n}\n\nmain {\n    echo(tiny(0.0000000001d))\n}\n",
        "SFR-E0100",
    );
    assert_eq!(
        d.message,
        "the exact product of `*` needs more than 18 places after the point, while checking `ensures result * a > 0d` of `tiny` (line 2)"
    );
    assert!(
        fix_of(&d).contains("`mul(result, a, 18, Rounding.HalfUp)`"),
        "{}",
        fix_of(&d)
    );
}

#[test]
fn dates_in_clauses_and_invariants_are_shown_as_iso() {
    // v0.73: dates are values like any other in a clause, and a broken
    // clause shows them as `YYYY-MM-DD`.
    let src = r#"struct Period {
    start: date,
    end: date
    invariant days_between(start, end) >= 0
}

next_due(d: date, months: int) -> date
    requires months > 0
    ensures result > d
    ensures result.day() <= d.day()
{
    return d.add_months(months, MonthEnd.Clamp)
}

main {
    echo(next_due(date(2024, 1, 31), 1))
    p := Period(start: date(2026, 1, 1), end: date(2026, 3, 31))
    echo(months_between(p.start, p.end, MonthEnd.Clamp))
    q := Period(start: date(2026, 3, 31), end: date(2026, 1, 1))
    echo(q.end)
}
"#;
    let (d, out) = stops(src, "SFR-E0105");
    assert_eq!(out, "2024-02-29\n2\n");
    assert_eq!(
        d.message,
        "contract broken: this `Period` does not meet `invariant days_between(start, end) >= 0` (line 4): start = 2026-03-31, end = 2026-01-01"
    );
    let d = broken(&src.replace("d.add_months(months, MonthEnd.Clamp)", "d.add_days(-1)"));
    assert_eq!(
        d.message,
        "contract broken: `next_due` returned a value that does not meet `ensures result > d` (line 9): result = 2024-01-30, d = 2024-01-31"
    );
}
