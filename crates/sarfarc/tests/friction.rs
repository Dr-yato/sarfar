//! v0.72: less friction where it protects nothing. Eight shapes that the
//! accounting benchmark's first attempts kept writing and that no rule
//! needed to refuse. Every accepted program here is run and its output
//! compared, so the interpreter's own check for a moved slot (`SFR-E0025`)
//! sees each of them; next to each sits a twin that is really wrong and is
//! still refused.

use sarfarc::{
    check_source, completions_at, format_source, prepare_rename_at, render_human, run_source,
    signature_help_at, type_at, Diagnostic,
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

/// The ids `sarfar check` reports, in order. A refused program never runs.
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

/// The only diagnostic of `src`, which must have `id`.
fn only(src: &str, id: &str) -> Diagnostic {
    let mut diagnostics = check_source("test.sfr", src).diagnostics;
    assert_eq!(
        diagnostics
            .iter()
            .map(|d| d.id.as_str())
            .collect::<Vec<_>>(),
        [id],
        "{}",
        render_human(&diagnostics)
    );
    diagnostics.remove(0)
}

fn fix(d: &Diagnostic) -> &str {
    d.suggested_fix.as_deref().unwrap_or("")
}

/// The formatter keeps `src` exactly as it is written.
fn assert_formatted(src: &str) {
    assert_eq!(format_source("test.sfr", src).expect("formats"), src);
}

// ---------------------------------------------------------------------
// 1. `for x in xs` over a borrow loops over the borrow.
// ---------------------------------------------------------------------

#[test]
fn a_for_loop_over_a_borrowed_parameter_borrows_it() {
    assert_run(
        "\
total(xs: &[int]) -> int {
    mut sum := 0
    for x in xs {
        sum = sum + x
    }
    for i, x in xs {
        sum = sum + i * x
    }
    return sum
}

main {
    nums := [1, 2, 3]
    echo(total(&nums))
    echo(nums)
}
",
        "14\n[1, 2, 3]\n",
    );
}

#[test]
fn a_for_loop_over_borrowed_structs_gives_borrowed_elements() {
    // The loop variable is a `&Payment`, exactly as under `for p in &ps`.
    assert_run(
        "\
struct Payment {
    payee: string,
    cents: int
}

big(p: &Payment) -> bool {
    return p.cents > 100
}

names(ps: &[Payment]) -> [string] {
    out: [string] := []
    mut all := out
    for p in ps {
        if big(&p) {
            push(&mut all, p.payee)
        }
    }
    return all
}

main {
    ps := [Payment(payee: \"ada\", cents: 500), Payment(payee: \"bob\", cents: 5)]
    echo(names(&ps))
    echo(len(ps))
}
",
        "[\"ada\"]\n2\n",
    );
}

#[test]
fn a_for_loop_over_a_borrow_local_a_loop_variable_and_a_borrowed_field() {
    assert_run(
        "\
struct Invoice {
    lines: [int]
}

sum_lines(inv: &Invoice) -> int {
    mut sum := 0
    for line in inv.lines {
        sum = sum + line
    }
    return sum
}

main {
    grid := [[1, 2], [3]]
    mut sum := 0
    for row in &grid {
        for cell in row {
            sum = sum + cell
        }
    }
    echo(sum)
    nums := [4, 5]
    {
        r := &nums
        for x in r {
            sum = sum + x
        }
    }
    echo(sum)
    echo(nums)
    inv := Invoice(lines: [10, 20])
    echo(sum_lines(&inv))
}
",
        "6\n15\n[4, 5]\n30\n",
    );
}

#[test]
fn a_for_loop_over_a_borrowed_map_or_set_borrows_it() {
    assert_run(
        "\
show(stock: &Map[string, [int]], seen: &Set[int]) -> int {
    mut n := 0
    for name, sold in stock {
        n = n + len(name) + len(sold)
    }
    for name in stock {
        n = n + len(name)
    }
    for value in seen {
        n = n + value
    }
    for i, value in seen {
        n = n + i * value
    }
    return n
}

main {
    stock := {\"pears\": [1, 2], \"figs\": [3]}
    seen := {10, 20}
    echo(show(&stock, &seen))
    echo(stock)
    echo(seen)
}
",
        "71\n{\"figs\": [3], \"pears\": [1, 2]}\n{10, 20}\n",
    );
}

#[test]
fn a_for_loop_over_a_mut_borrow_reads_it_and_the_borrow_is_usable_after() {
    assert_run(
        "\
double(xs: &mut [int]) -> int {
    mut sum := 0
    for x in xs {
        sum = sum + x
    }
    push(&mut xs, sum)
    return sum
}

main {
    mut nums := [1, 2]
    echo(double(&mut nums))
    echo(nums)
}
",
        "3\n[1, 2, 3]\n",
    );
}

#[test]
fn a_for_loop_over_an_owned_array_still_moves_it() {
    let src = "\
main {
    nums := [1, 2]
    for x in nums {
        echo(x)
    }
    echo(nums)
}
";
    assert_eq!(ids(src), ["SFR-E0028"]);
    assert_eq!(lines(src, "SFR-E0028"), [6]);
}

#[test]
fn the_element_of_an_implicitly_borrowed_loop_cannot_be_moved() {
    // `p` is a `&Payment`: keeping it needs a copy, as under `for p in &ps`.
    let src = "\
struct Payment {
    cents: int
}

keep(ps: &[Payment]) -> [Payment] {
    out: [Payment] := []
    mut all := out
    for p in ps {
        push(&mut all, p)
    }
    return all
}

main {
    ps := [Payment(cents: 1)]
    echo(keep(&ps))
}
";
    let report = check_source("test.sfr", src);
    assert!(
        report.diagnostics.iter().any(|d| d.id == "SFR-E0034"),
        "{}",
        render_human(&report.diagnostics)
    );
}

#[test]
fn an_implicitly_borrowed_loop_freezes_what_it_loops_over() {
    let src = "\
grow(xs: &mut [int]) -> int {
    for x in xs {
        push(&mut xs, x)
    }
    return len(xs)
}

main {
    mut nums := [1]
    echo(grow(&mut nums))
}
";
    assert_eq!(ids(src), ["SFR-E0035"]);
    assert_eq!(lines(src, "SFR-E0035"), [3]);
}

#[test]
fn a_for_loop_over_a_field_of_an_owned_value_names_the_borrow_to_write() {
    let src = "\
struct Plan {
    tiers: [int]
}

main {
    plan := Plan(tiers: [1, 2])
    for t in plan.tiers {
        echo(t)
    }
}
";
    let d = only(src, "SFR-E0029");
    assert!(fix(&d).contains("`for t in &plan.tiers`"), "{}", fix(&d));
    assert_run(&src.replace("in plan.tiers", "in &plan.tiers"), "1\n2\n");
}

// ---------------------------------------------------------------------
// 2. A place of type `T` passed where a parameter wants `&T` is lent.
// ---------------------------------------------------------------------

#[test]
fn a_place_is_lent_where_a_parameter_wants_a_shared_borrow() {
    // The benchmark's shape: a loop item passed on, `is_exempt(p, &certs)`.
    assert_run(
        "\
struct Payment {
    payee: string,
    cents: int
}

is_exempt(p: &Payment, certs: &[string]) -> bool {
    return contains(certs, p.payee)
}

total(ps: &[Payment]) -> int {
    mut sum := 0
    for p in ps {
        sum = sum + p.cents
    }
    return sum
}

main {
    certs := [\"ada\"]
    payments := [Payment(payee: \"ada\", cents: 500), Payment(payee: \"bob\", cents: 5)]
    echo(total(payments))
    kept: [Payment] := []
    mut taxed := kept
    for p in payments {
        if !is_exempt(p, certs) {
            push(&mut taxed, p)
        }
    }
    echo(taxed)
    echo(certs)
}
",
        "505\n[Payment(payee: \"bob\", cents: 5)]\n[\"ada\"]\n",
    );
}

#[test]
fn a_borrow_a_field_an_element_and_a_constant_are_lent_too() {
    assert_run(
        "\
struct Point {
    x: int,
    y: int
}

struct Shape {
    corners: [Point],
    weights: [int]
}

const RATES := [7, 19]

add_up(xs: &[int]) -> int {
    mut total := 0
    for x in xs {
        total = total + x
    }
    return total
}

norm(p: &Point) -> int {
    return p.x + p.y
}

show(n: &int) -> int {
    return n + 1
}

through(s: &Shape) -> int {
    // `s` is itself a borrow: it is lent on.
    return add_up(s.weights) + norm(s.corners[0])
}

main {
    shape := Shape(corners: [Point(x: 1, y: 2)], weights: [3, 4])
    echo(add_up(shape.weights))
    echo(norm(shape.corners[0]))
    echo(through(shape))
    echo(add_up(RATES))
    n := 41
    echo(show(n))
    for p in &shape.corners {
        echo(norm(p))
    }
    echo(shape)
}
",
        "7\n3\n10\n26\n42\n3\nShape(corners: [Point(x: 1, y: 2)], weights: [3, 4])\n",
    );
}

#[test]
fn methods_generic_functions_and_function_values_lend_their_arguments() {
    assert_run(
        "\
struct Point {
    x: int
}

impl Point {
    same(self: &Point, other: &Point) -> bool {
        return self.x == other.x
    }
}

first[T](xs: &[T]) -> &T {
    return &xs[0]
}

size(xs: &[int]) -> int {
    return len(xs)
}

main {
    a := Point(x: 1)
    b := Point(x: 1)
    echo(a.same(b))
    nums := [5, 6, 7]
    echo(first(nums))
    echo(map(nums, fn(x) { x * 2 }))
    echo(count(nums, fn(x) { x > 5 }))
    f := size
    echo(f(nums))
    echo(nums)
    echo(b)
}
",
        "true\n5\n[10, 12, 14]\n2\n3\n[5, 6, 7]\nPoint(x: 1)\n",
    );
}

#[test]
fn a_mut_borrow_parameter_still_needs_the_borrow_written() {
    let src = "\
bump(xs: &mut [int]) -> int {
    push(&mut xs, 1)
    return len(xs)
}

main {
    mut nums := [1]
    echo(bump(nums))
}
";
    let d = only(src, "SFR-E0008");
    assert!(fix(&d).contains("`&mut nums`"), "{}", fix(&d));
}

#[test]
fn a_temporary_is_not_lent_implicitly() {
    let src = "\
size(xs: &[int]) -> int {
    return len(xs)
}

main {
    echo(size([1, 2]))
}
";
    assert_eq!(ids(src), ["SFR-E0008"]);
}

#[test]
fn an_implicit_loan_gets_every_check_a_written_one_gets() {
    // Lent and moved in one call (rule 4).
    let moved = "\
pair(xs: &[int], ys: [int]) -> int {
    return len(xs) + len([ys][0])
}

main {
    nums := [1]
    echo(pair(nums, nums))
}
";
    assert_eq!(ids(moved), ["SFR-E0035"]);
    // Next to a `&mut` loan of the same value (rule 3).
    let exclusive = "\
both(xs: &mut [int], ys: &[int]) -> int {
    push(&mut xs, len(ys))
    return len(xs)
}

main {
    mut nums := [1]
    echo(both(&mut nums, nums))
}
";
    assert_eq!(ids(exclusive), ["SFR-E0035"]);
    // A moved value cannot be lent (rule 6).
    let after_move = "\
size(xs: &[int]) -> int {
    return len(xs)
}

take(xs: [int]) -> int {
    return len([xs][0])
}

main {
    nums := [1]
    echo(take(nums))
    echo(size(nums))
}
";
    assert_eq!(ids(after_move), ["SFR-E0028"]);
    assert_eq!(lines(after_move, "SFR-E0028"), [12]);
    // While a borrow local holds it with `&mut` (rule 15).
    let frozen = "\
size(xs: &[int]) -> int {
    return len(xs)
}

main {
    mut nums := [1]
    r := &mut nums
    echo(size(nums))
    push(&mut r, 2)
}
";
    assert_eq!(ids(frozen), ["SFR-E0035"]);
}

#[test]
fn an_implicit_loan_of_a_local_cannot_be_returned() {
    // `first(xs)` lends the local `xs`; the borrow it returns would
    // outlive `xs` (rule 10), as `first(&xs)` would.
    let src = "\
first(xs: &[int]) -> &int {
    return &xs[0]
}

dangling() -> &int {
    xs := [1, 2]
    return first(xs)
}

main {
    echo(dangling())
}
";
    assert_eq!(ids(src), ["SFR-E0036"]);
    // Through a parameter it is fine, and the caller reads the owner.
    assert_run(
        "\
first(xs: &[int]) -> &int {
    return &xs[0]
}

head(xs: &[int]) -> &int {
    return first(xs)
}

main {
    nums := [7, 8]
    echo(head(nums))
}
",
        "7\n",
    );
}

#[test]
fn a_borrow_local_made_from_an_implicit_loan_freezes_the_owner() {
    let src = "\
first(xs: &[int]) -> &int {
    return &xs[0]
}

main {
    mut nums := [7, 8]
    r := first(nums)
    push(&mut nums, 9)
    echo(r)
}
";
    assert_eq!(ids(src), ["SFR-E0035"]);
    assert_eq!(lines(src, "SFR-E0035"), [8]);
}

// ---------------------------------------------------------------------
// 3. Built-ins written as methods.
// ---------------------------------------------------------------------

#[test]
fn built_ins_can_be_written_as_methods() {
    assert_run(
        "\
main {
    mut xs := [3, 1, 2]
    xs.push(9)
    echo(xs.len())
    echo(xs.contains(9))
    xs.sort()
    echo(xs)
    xs.reverse()
    echo(xs.pop())
    echo(xs.slice(0, 2))
    s := \"  a,b , c \"
    echo(s.trim())
    parts := s.trim().split(\",\")
    echo(parts)
    echo(parts.len())
    echo(parts.join(\"+\"))
    echo(s.trim().starts_with(\"a\"))
    echo(\"abc\".upper())
    echo(\"abc\".len())
    echo(\"12\".parse_int().unwrap_or(0) + 1)
    n := -4
    echo(n.abs())
    echo(n.min(2))
    echo(n.to_string() + \"!\")
    price := money(10.00d, \"EUR\")
    echo(price.amount())
    echo(price.currency())
    echo(price.mul(0.5d, Rounding.HalfUp))
    r := 0..4
    echo(r.len())
    echo(r.contains(3))
    echo(r.to_array())
}
",
        "4\ntrue\n[1, 2, 3, 9]\n1\n[9, 3]\n\
a,b , c\n[\"a\", \"b \", \" c\"]\n3\na+b + c\ntrue\nABC\n3\n13\n4\n-4\n-4!\n\
10.00\nEUR\nEUR 5.00\n4\ntrue\n[0, 1, 2, 3]\n",
    );
}

#[test]
fn a_method_form_built_in_lends_its_receiver_as_a_mut_self_method_does() {
    assert_run(
        "\
struct Ledger {
    entries: [int]
}

add(xs: &mut [int], v: int) -> int {
    xs.push(v)
    return xs.len()
}

main {
    mut ledger := Ledger(entries: [])
    ledger.entries.push(5)
    echo(add(&mut ledger.entries, 6))
    mut grid := [[1], [2]]
    grid[1].push(3)
    echo(grid)
    for row in &mut grid {
        row.push(0)
    }
    echo(grid)
    echo(ledger)
}
",
        "2\n[[1], [2, 3]]\n[[1, 0], [2, 3, 0]]\nLedger(entries: [5, 6])\n",
    );
}

#[test]
fn a_declared_method_wins_over_a_built_in_of_the_same_name() {
    assert_run(
        "\
struct Queue {
    items: [int]
}

impl Queue {
    len(self: &Queue) -> int {
        return 100 + len(self.items)
    }

    to_string(self: &Queue) -> string {
        return \"a queue\"
    }
}

trait Loud {
    upper(self: &Self) -> string
}

impl Loud for string {
    upper(self: &string) -> string {
        return self + \"!\"
    }
}

main {
    q := Queue(items: [1])
    echo(q.len())
    echo(q.to_string())
    echo(q.items.len())
    echo(\"hey\".upper())
    echo(upper(\"hey\"))
}
",
        "101\na queue\n1\nhey!\nHEY\n",
    );
}

#[test]
fn a_local_named_like_a_built_in_does_not_hide_its_method_form() {
    assert_run(
        "\
main {
    xs := [1, 2, 3]
    len := xs.len()
    ys := [4]
    echo(len + ys.len())
}
",
        "4\n",
    );
}

#[test]
fn a_method_form_push_needs_a_mutable_place() {
    let immutable = "\
main {
    xs := [1]
    xs.push(2)
    echo(xs)
}
";
    let d = only(immutable, "SFR-E0033");
    assert!(
        fix(&d).contains("on line 2 write `mut xs := [1]`"),
        "{}",
        fix(&d)
    );
    let shared = "\
add(xs: &[int]) -> int {
    xs.push(1)
    return len(xs)
}

main {
    nums := [1]
    echo(add(&nums))
}
";
    assert_eq!(ids(shared), ["SFR-E0033"]);
    let temporary = "\
make() -> [int] {
    return [1]
}

main {
    make().push(2)
}
";
    assert_eq!(ids(temporary), ["SFR-E0032"]);
    let frozen = "\
main {
    mut xs := [1]
    for x in &xs {
        xs.push(x)
    }
}
";
    assert_eq!(ids(frozen), ["SFR-E0035"]);
}

#[test]
fn a_built_in_is_a_method_only_of_a_receiver_it_accepts() {
    // `push` takes an array first, `trim` a string.
    for body in ["n := 5\n    n.push(1)", "xs := [1]\n    echo(xs.trim())"] {
        let src = format!("main {{\n    {body}\n}}\n");
        assert_eq!(ids(&src), ["SFR-E0040"], "{src}");
    }
    // Built-ins that are not about their first argument have no method
    // form: `panic`, `assert`, `assert_eq`, `print`, and the file and
    // environment built-ins, whose calls `@allow` checks by name.
    for call in [
        "\"boom\".panic()",
        "true.assert()",
        "1.assert_eq(1)",
        "\"x\".print()",
        "\"a.txt\".read_file()",
        "\"a.txt\".write_file(\"x\")",
        "\"HOME\".env()",
    ] {
        let src = format!("main {{\n    {call}\n}}\n");
        assert_eq!(ids(&src), ["SFR-E0040"], "{src}");
    }
}

#[test]
fn a_program_cannot_declare_a_built_in_name_so_the_method_form_is_the_built_in() {
    // Before v0.74 a program's own `len` took the name everywhere, and
    // `xs.len()` was not the built-in. Since v0.74 the names of the
    // built-ins are reserved (SFR-E0007), so `xs.len()` always means the
    // built-in, in a body and in a contract clause.
    let src = "\
len(xs: &[int]) -> int {
    return 42
}

main {
    xs := [1]
    echo(xs.len())
}
";
    let report = check_source("test.sfr", src);
    let d = &report.diagnostics[0];
    assert_eq!(d.id, "SFR-E0007", "{}", render_human(&report.diagnostics));
    assert_eq!(d.span.start.line, 1);
    assert!(fix(d).contains("`len_of`"), "{}", fix(d));
    // Renamed as the fix says, `xs.len()` is the built-in, and the
    // program's function written as a method names the plain call.
    let renamed = src.replace("len(xs: &[int])", "len_of(xs: &[int])");
    assert_run(&renamed, "1\n");
    let d = only(&renamed.replace("xs.len()", "xs.len_of()"), "SFR-E0040");
    assert!(fix(&d).contains("`len_of(xs)`"), "{}", fix(&d));
}

#[test]
fn a_method_form_built_in_checks_its_arguments_as_the_plain_call_does() {
    let arity = "\
main {
    mut xs := [1]
    xs.push()
}
";
    let d = only(arity, "SFR-E0009");
    assert!(
        d.message
            .contains("1 argument(s) after the receiver, found 0"),
        "{}",
        d.message
    );
    let wrong = "\
main {
    mut xs := [1]
    xs.push(\"two\")
}
";
    assert_eq!(ids(wrong), ["SFR-E0008"]);
    // A money built-in still names its rounding (v0.70), and the fix is a
    // call that compiles.
    let unrounded = "\
main {
    price := money(10.00d, \"EUR\")
    echo(price.mul(0.5d))
}
";
    let d = only(unrounded, "SFR-E0098");
    assert!(
        fix(&d).contains("`mul(price, 0.5d, Rounding.HalfUp)`"),
        "{}",
        fix(&d)
    );
}

#[test]
fn a_method_form_built_in_that_moves_its_receiver_next_to_the_loan_is_refused() {
    let src = "\
take(xs: [int]) -> int {
    return len(xs)
}

main {
    mut xs := [1]
    xs.push(take(xs))
}
";
    assert_eq!(ids(src), ["SFR-E0035"]);
}

// ---------------------------------------------------------------------
// 4. A function declared without `-> type` returns nothing.
// ---------------------------------------------------------------------

#[test]
fn a_function_without_a_return_type_is_called_as_a_statement() {
    // The benchmark's shape (t18).
    assert_run(
        "\
post_to(bal: &mut Map[int, money], acct: int, delta: money) {
    if sign(delta) == 0 {
        return
    }
    old := bal.get(acct).unwrap_or(money(0.00d, currency(delta)))
    bal.insert(acct, old + delta)
}

countdown(n: int) {
    if n == 0 {
        echo(\"go\")
        return
    }
    echo(n)
    countdown(n - 1)
}

main {
    balances: Map[int, money] := {}
    mut bal := balances
    post_to(&mut bal, 1000, money(5.00d, \"EUR\"))
    post_to(&mut bal, 1000, money(2.50d, \"EUR\"))
    post_to(&mut bal, 2000, money(0.00d, \"EUR\"))
    echo(bal)
    countdown(2)
}
",
        "{1000: EUR 7.50}\n2\n1\ngo\n",
    );
}

#[test]
fn methods_and_trait_methods_may_return_nothing() {
    assert_run(
        "\
struct Tally {
    seen: int
}

trait Counter {
    bump(self: &mut Self, by: int)
    reset(self: &mut Self) {
        self.bump(0)
    }
}

impl Counter for Tally {
    bump(self: &mut Tally, by: int) {
        self.seen = self.seen + by
    }
}

impl Tally {
    twice(self: &mut Tally) {
        self.bump(1)
        self.bump(1)
    }
}

drive[T: Counter](c: &mut T) {
    c.bump(10)
    c.reset()
}

main {
    mut t := Tally(seen: 0)
    t.twice()
    drive(&mut t)
    echo(t)
    mut d: dyn Counter := Tally(seen: 5)
    d.bump(1)
    echo(d)
}
",
        "Tally(seen: 12)\nTally(seen: 6)\n",
    );
}

#[test]
fn the_value_of_a_function_that_returns_nothing_cannot_be_used() {
    let decl = "\
log(n: int) {
    echo(n)
}

";
    for (body, line) in [
        ("x := log(1)\n    echo(x)", 6),
        ("echo(log(1))", 6),
        ("x := log(1) + 1\n    echo(x)", 6),
        ("xs := [log(1)]\n    echo(len(xs))", 6),
        ("echo(to_string(log(1)))", 6),
        ("if log(1) == log(2) {\n        echo(1)\n    }", 6),
        ("echo(\"{log(1)}\")", 6),
        ("f := log\n    f(1)", 6),
        ("xs := [1]\n    echo(map(&xs, log))", 7),
        ("xs := [1]\n    echo(map(&xs, fn(x) { log(x) }))", 7),
    ] {
        let src = format!("{decl}main {{\n    {body}\n}}\n");
        let report = check_source("test.sfr", &src);
        let first = report
            .diagnostics
            .first()
            .unwrap_or_else(|| panic!("accepted:\n{src}"));
        assert_eq!(
            first.id,
            "SFR-E0101",
            "{src}\n{}",
            render_human(&report.diagnostics)
        );
        assert_eq!(first.span.start.line, line, "{src}");
        assert_eq!(run_source("test.sfr", &src).stdout, "", "{src}");
    }
    let src = format!("{decl}main {{\n    total := log(1)\n    echo(total)\n}}\n");
    let d = only(&src, "SFR-E0101");
    assert!(d.message.contains("`log` returns nothing"), "{}", d.message);
    assert!(fix(&d).contains("log(n: int) -> int"), "{}", fix(&d));
}

#[test]
fn return_agrees_with_the_function_about_having_a_value() {
    let with_value = "\
log(n: int) {
    echo(n)
    return n
}

main {
    log(1)
}
";
    let d = only(with_value, "SFR-E0102");
    assert_eq!(d.span.start.line, 3);
    assert!(fix(&d).contains("`return`"), "{}", fix(&d));
    assert!(fix(&d).contains("log(n: int) -> int"), "{}", fix(&d));
    let without_value = "\
half(n: int) -> int {
    if n < 0 {
        return
    }
    return n / 2
}

main {
    echo(half(4))
}
";
    let d = only(without_value, "SFR-E0102");
    assert_eq!(d.span.start.line, 3);
    assert!(fix(&d).contains("`int`"), "{}", fix(&d));
    // In `main` a bare `return` is the existing error.
    assert_eq!(ids("main {\n    return\n}\n"), ["SFR-E0016"]);
    // In a closure, which always has a value.
    let closure = "\
main {
    f := fn(x: int) -> int {
        if x > 0 {
            return
        }
        x
    }
    echo(f(1))
}
";
    assert_eq!(ids(closure), ["SFR-E0102"]);
}

#[test]
fn a_function_with_a_return_type_still_returns_on_every_path() {
    let src = "\
half(n: int) -> int {
    if n > 0 {
        return n / 2
    }
}

main {
    echo(half(4))
}
";
    assert_eq!(ids(src), ["SFR-E0015"]);
    // And code after a bare `return` is still unreachable.
    let dead = "\
log(n: int) {
    return
    echo(n)
}

main {
    log(1)
}
";
    assert_eq!(ids(dead), ["SFR-E0017"]);
}

#[test]
fn a_declaration_that_is_neither_form_is_a_syntax_error_with_both_fixes() {
    let src = "\
log(n: int) int {
    echo(n)
}

main {
    log(1)
}
";
    let report = check_source("test.sfr", src);
    let first = &report.diagnostics[0];
    assert_eq!(first.id, "SFR-E0005");
    assert!(fix(first).contains("-> int"), "{}", fix(first));
}

#[test]
fn the_formatter_keeps_functions_without_a_return_type_and_bare_returns() {
    assert_formatted(
        "\
struct Tally {
    seen: int
}

trait Counter {
    bump(self: &mut Self, by: int)

    reset(self: &mut Self) {
        self.bump(0)
    }
}

impl Counter for Tally {
    bump(self: &mut Tally, by: int) {
        self.seen = self.seen + by
    }
}

log(n: int) {
    if n == 0 {
        return
    }
    echo(n)
}

pub note[T](x: &T) {
    return
}

main {
    log(1)
}
",
    );
}

// ---------------------------------------------------------------------
// 5. A `return` or `panic` after the function has already returned.
// ---------------------------------------------------------------------

#[test]
fn a_final_return_after_every_path_has_returned_is_accepted() {
    // The benchmark's shape (t14, t22): `return 0` after an `if` / `else`
    // that returns in both branches.
    assert_run(
        "\
rate(days: int) -> int {
    if days > 30 {
        return 5
    } else {
        return 0
    }
    return 0
}

kind(n: int) -> string {
    match n {
        0 { return \"zero\" }
        else { return \"some\" }
    }
    panic(\"unreachable\")
}

pick(xs: [int], first: bool) -> [int] {
    if first {
        return xs
    } else {
        return xs
    }
    return xs
}

main {
    echo(rate(31))
    echo(rate(1))
    echo(kind(0))
    echo(pick([1], true))
}
",
        "5\n0\nzero\n[1]\n",
    );
}

#[test]
fn any_other_statement_after_a_return_is_still_unreachable() {
    for (tail, line) in [
        ("echo(1)", 7),
        ("x := 1", 7),
        ("return 0\n    echo(1)", 8),
        ("if true {\n        return 0\n    }", 7),
    ] {
        let src = format!(
            "\
rate(days: int) -> int {{
    if days > 30 {{
        return 5
    }} else {{
        return 0
    }}
    {tail}
}}

main {{
    echo(rate(1))
}}
"
        );
        assert_eq!(ids(&src), ["SFR-E0017"], "{src}");
        assert_eq!(lines(&src, "SFR-E0017"), [line], "{src}");
    }
    // After `break` or `continue` nothing is accepted, a `return` included.
    let after_break = "\
f(xs: &[int]) -> int {
    for x in xs {
        break
        return x
    }
    return 0
}

main {
    nums := [1]
    echo(f(&nums))
}
";
    assert_eq!(ids(after_break), ["SFR-E0017"]);
}

#[test]
fn an_accepted_final_return_is_still_type_checked() {
    let src = "\
rate(days: int) -> int {
    if days > 30 {
        return 5
    } else {
        return 0
    }
    return \"none\"
}

main {
    echo(rate(1))
}
";
    assert_eq!(ids(src), ["SFR-E0008"]);
    assert_eq!(lines(src, "SFR-E0008"), [7]);
}

#[test]
fn the_formatter_keeps_a_final_return() {
    assert_formatted(
        "\
rate(days: int) -> int {
    if days > 30 {
        return 5
    } else {
        return 0
    }
    return 0
}

main {
    echo(rate(1))
}
",
    );
}

// ---------------------------------------------------------------------
// 6. Arguments are evaluated before a `&mut` first argument is used.
// ---------------------------------------------------------------------

#[test]
fn an_argument_may_read_what_the_first_argument_lends_as_mut() {
    assert_run(
        "\
struct Account {
    cents: int
}

impl Account {
    fee(self: &Account) -> int {
        return self.cents / 10
    }

    deposit(self: &mut Account, cents: int) -> int {
        self.cents = self.cents + cents
        return self.cents
    }
}

peek(m: &Map[string, int], k: string) -> int {
    return m.get(k).unwrap_or(0)
}

add(m: &mut Map[string, int], k: string, v: int) -> int {
    m.insert(k, v)
    return m.len()
}

inc(n: &mut int, by: int) -> int {
    n = n + by
    return n
}

main {
    mut totals := {\"a\": 1}
    totals.insert(\"a\", totals.get(\"a\").unwrap_or(0) + 4)
    totals.insert(\"b\", totals.len())
    add(&mut totals, \"c\", peek(&totals, \"a\") + peek(totals, \"b\"))
    echo(totals)
    mut xs := [10, 20]
    xs.push(xs.len())
    push(&mut xs, xs[0])
    push(&mut xs, len(xs))
    echo(xs)
    echo(inc(&mut xs[len(xs) - 1], xs[0]))
    mut acct := Account(cents: 100)
    echo(acct.deposit(acct.fee()))
    mut seen := {1}
    seen.insert(seen.len() + 1)
    echo(seen)
}
",
        "{\"a\": 5, \"b\": 1, \"c\": 6}\n[10, 20, 2, 10, 4]\n14\n110\n{1, 2}\n",
    );
}

#[test]
fn a_borrow_that_is_alive_in_the_call_still_conflicts_with_the_mut_loan() {
    let decl = "\
first(xs: &[int]) -> &int {
    return &xs[0]
}

both(xs: &mut [int], ys: &[int]) -> int {
    push(&mut xs, len(ys))
    return len(xs)
}

set(xs: &mut [int], v: &int) -> int {
    xs[0] = v + 1
    return xs[0]
}

take(xs: [int]) -> int {
    return len(xs)
}

grow(xs: &mut [int]) -> int {
    push(&mut xs, 0)
    return len(xs)
}

swap(n: int, xs: &mut [int]) -> int {
    push(&mut xs, n)
    return len(xs)
}

";
    for body in [
        // The second argument is itself a borrow passed to the call.
        "echo(both(&mut xs, &xs))",
        "echo(both(&mut xs, xs))",
        // A returned borrow carries its loan into the call (rule 12).
        "echo(set(&mut xs, first(&xs)))",
        // Read where it is written, it is still refused: conservative.
        "push(&mut xs, first(&xs))",
        // A move, and a second `&mut`, are never fine.
        "push(&mut xs, take(xs))",
        "push(&mut xs, grow(&mut xs))",
        // Only the first argument is taken last.
        "echo(swap(len(xs), &mut xs))",
    ] {
        let src = format!("{decl}main {{\n    mut xs := [1, 2]\n    {body}\n}}\n");
        assert_eq!(ids(&src), ["SFR-E0035"], "{src}");
    }
}

#[test]
fn a_closure_that_changes_a_value_is_still_its_only_use_in_the_call() {
    let src = "\
tally(total: &mut int, n: int) -> int {
    total = total + n
    return total
}

main {
    xs := [1, 2]
    mut total := 0
    echo(tally(&mut total, count(&xs, fn(x) {
        total = total + x
        true
    })))
}
";
    assert_eq!(ids(src), ["SFR-E0035"]);
}

#[test]
fn an_assignment_inside_an_argument_conflicts_with_a_loan_of_the_same_call() {
    // Before v0.72 the first two were accepted and stopped the interpreter
    // with `SFR-E0025`: the loan of `xs[5]` was made, then `xs` replaced.
    let decl = "\
inc(n: &mut int, by: int) -> int {
    n = n + by
    return n
}

show(n: &int, by: int) -> int {
    return n + by
}

struct Box {
    items: [int]
}

";
    for body in [
        "mut xs := [1, 2, 3, 4, 5, 6]\n    echo(inc(&mut xs[5], if c {\n        xs = [1]\n        0\n    } else {\n        1\n    }))",
        "mut xs := [1, 2, 3, 4, 5, 6]\n    echo(show(&xs[5], if c {\n        xs = [1]\n        0\n    } else {\n        1\n    }))",
        "mut b := Box(items: [1, 2])\n    echo(inc(&mut b.items[1], if c {\n        b.items = [1]\n        0\n    } else {\n        1\n    }))",
        "mut b := Box(items: [1, 2])\n    echo(show(&b.items[1], if c {\n        b.items = [1]\n        0\n    } else {\n        1\n    }))",
    ] {
        let src = format!("{decl}main {{\n    c := true\n    {body}\n}}\n");
        assert_eq!(ids(&src), ["SFR-E0035"], "{src}");
    }
    // Reading first and assigning after is fine: the value was copied.
    assert_run(
        &format!(
            "{decl}plus(a: int, b: int) -> int {{\n    return a + b\n}}\n\nmain {{\n    mut xs := [1, 2]\n    echo(plus(xs[1], if true {{\n        xs = [5]\n        0\n    }} else {{\n        1\n    }}))\n    echo(xs)\n}}\n"
        ),
        "2\n[5]\n",
    );
}

// ---------------------------------------------------------------------
// 7. `&x` as an argument of a built-in that reads it.
// ---------------------------------------------------------------------

#[test]
fn a_reading_built_in_takes_a_borrow_wherever_a_call_may_be_written() {
    // The benchmark's shape (t15): `for i in 0..len(&key)`.
    assert_run(
        "\
weigh(key: &[int], names: &[string]) -> int {
    mut total := 0
    for i in 0..len(&key) {
        total = total + key[i]
    }
    n := len(&key)
    if len(&key) > 1 && contains(&key, 2) {
        total = total + n
    }
    while total < len(&names) {
        total = total + 1
    }
    echo(join(&names, \"+\"))
    echo(slice(&key, 0, 1))
    return total + len(&names)
}

main {
    key := [1, 2, 3]
    names := [\"a\", \"b\"]
    echo(weigh(&key, &names))
    echo(len(&key) + len(&names[0]))
    echo(to_string(&key))
    echo(key)
}
",
        "a+b\n[1]\n11\n4\n[1, 2, 3]\n[1, 2, 3]\n",
    );
}

#[test]
fn a_borrow_is_still_refused_where_it_would_have_to_be_kept() {
    for (body, id) in [
        ("xs := [1]\n    ys := [&xs]\n    echo(len(ys))", "SFR-E0032"),
        ("xs := [1]\n    echo(&xs)", "SFR-E0032"),
        ("xs := [1]\n    echo(len(&xs) + &xs[0])", "SFR-E0032"),
        // A reading built-in does not change its argument.
        ("mut xs := [1]\n    echo(len(&mut xs))", "SFR-E0032"),
        // What `push` stores is moved in, never a borrow.
        (
            "mut xs := [[1]]\n    ys := [2]\n    push(&mut xs, &ys)",
            "SFR-E0032",
        ),
        ("echo(len(&[1, 2]))", "SFR-E0032"),
    ] {
        let src = format!("main {{\n    {body}\n}}\n");
        assert_eq!(ids(&src), [id], "{src}");
    }
    let d = only(
        "main {\n    mut xs := [1]\n    echo(len(&mut xs))\n}\n",
        "SFR-E0032",
    );
    assert!(fix(&d).contains("`len(xs)`"), "{}", fix(&d));
}

#[test]
fn a_borrow_read_by_a_built_in_is_checked_as_a_read() {
    // A moved value cannot be read through `&` either.
    let src = "\
take(xs: [int]) -> int {
    return len([xs][0])
}

main {
    xs := [1]
    echo(take(xs))
    echo(len(&xs))
}
";
    assert_eq!(ids(src), ["SFR-E0028"]);
}

// ---------------------------------------------------------------------
// 8. `SFR-E0029` offers the borrow as well as the copy.
// ---------------------------------------------------------------------

#[test]
fn moving_a_struct_out_of_a_borrowed_list_offers_a_borrow_and_a_clone() {
    // The benchmark's shape (t12).
    let src = "\
struct Tier {
    limit: int
}

struct Plan {
    tiers: [Tier]
}

top(plan: &Plan, i: int) -> int {
    t := plan.tiers[i]
    return t.limit
}

main {
    plan := Plan(tiers: [Tier(limit: 7)])
    echo(top(&plan, 0))
}
";
    let d = only(src, "SFR-E0029");
    assert_eq!(d.span.start.line, 10);
    assert!(fix(&d).contains("`t := &plan.tiers[i]`"), "{}", fix(&d));
    assert!(
        fix(&d).contains("`t := clone(plan.tiers[i])`"),
        "{}",
        fix(&d)
    );
    // Both fixes compile and give the same answer.
    for fixed in ["t := &plan.tiers[i]", "t := clone(plan.tiers[i])"] {
        assert_run(&src.replace("t := plan.tiers[i]", fixed), "7\n");
    }
}

#[test]
fn where_a_borrow_would_not_compile_only_the_clone_is_offered() {
    let decl = "\
struct Tier {
    limit: int
}

keep(t: Tier) -> int {
    return [t][0].limit
}

";
    for body in [
        // A `mut` local cannot hold a borrow (`SFR-E0031`).
        "mut t := tiers[0]\n    t.limit = 1\n    echo(t)",
        // A parameter that takes the value.
        "echo(keep(tiers[0]))",
        // An element of a new array.
        "echo([tiers[0]])",
    ] {
        let src = format!("{decl}main {{\n    tiers := [Tier(limit: 7)]\n    {body}\n}}\n");
        let d = only(&src, "SFR-E0029");
        assert!(fix(&d).contains("clone(tiers[0])"), "{}", fix(&d));
        assert!(!fix(&d).contains("&tiers[0]"), "{}", fix(&d));
    }
}

// ---------------------------------------------------------------------
// The shapes together, across files, and in the editor.
// ---------------------------------------------------------------------

#[test]
fn a_built_in_method_reads_a_returned_borrow_and_changes_through_a_returned_mut_borrow() {
    assert_run(
        "\
first(xs: &[int]) -> &int {
    return &xs[0]
}

row(grid: &mut [[int]], i: int) -> &mut [int] {
    return &mut grid[i]
}

main {
    mut grid := [[1], [2]]
    row(&mut grid, 1).push(5)
    echo(grid)
    echo(first(grid[1]).to_string() + \"!\")
    echo(first(grid[0]).max(0) + row(&mut grid, 1).len())
    echo(grid)
}
",
        "[[1], [2, 5]]\n2!\n3\n[[1], [2, 5]]\n",
    );
    // A shared borrow is not changed through.
    let src = "\
first_row(grid: &[[int]]) -> &[int] {
    return &grid[0]
}

main {
    grid := [[1]]
    first_row(grid).push(2)
}
";
    assert_eq!(ids(src), ["SFR-E0008"]);
}

#[test]
fn a_closure_that_pushes_with_the_method_form_follows_the_closure_rules() {
    // `seen.push(x)` in a closure lends `seen` as `&mut`, as
    // `push(&mut seen, x)` does: fine straight in a call that only calls
    // it, `SFR-E0088` when the closure is kept.
    assert_run(
        "\
main {
    xs := [1, 2, 3]
    mut seen: [int] := []
    echo(count(xs, fn(x) {
        seen.push(x * 2)
        x > 1
    }))
    echo(seen)
}
",
        "2\n[2, 4, 6]\n",
    );
    let kept = "\
main {
    mut seen: [int] := []
    f := fn(x: int) -> int { seen.push(x) }
    echo(f(1))
}
";
    assert_eq!(ids(kept), ["SFR-E0088"]);
}

#[test]
fn a_method_that_returns_nothing_cannot_be_bound_or_named_as_a_value() {
    let decl = "\
struct Tally {
    seen: int
}

impl Tally {
    twice(self: &mut Tally) {
        self.seen = self.seen + 2
    }
}

run(f: fn() -> int) -> int {
    return f()
}

";
    for body in ["f := t.twice", "f := Tally.twice", "echo(run(t.twice))"] {
        let src = format!("{decl}main {{\n    mut t := Tally(seen: 0)\n    {body}\n}}\n");
        let d = only(&src, "SFR-E0101");
        assert!(
            d.message.contains("cannot be used as a value"),
            "{}",
            d.message
        );
        assert!(
            fix(&d).contains("`twice(self: &mut Tally) -> int { ... }`"),
            "{}",
            fix(&d)
        );
    }
}

#[test]
fn an_impl_declares_a_result_exactly_when_its_trait_does() {
    let src = "\
trait Counter {
    bump(self: &mut Self, by: int)
}

struct Tally {
    seen: int
}

impl Counter for Tally {
    bump(self: &mut Tally, by: int) -> int {
        self.seen = self.seen + by
        return self.seen
    }
}

main {
    mut t := Tally(seen: 0)
    t.bump(1)
}
";
    let d = only(src, "SFR-E0056");
    assert!(
        fix(&d).contains("`bump(self: &mut Tally, by: int)`"),
        "{}",
        fix(&d)
    );
    let d = only(
        &src.replace(
            "bump(self: &mut Self, by: int)",
            "bump(self: &mut Self, by: int) -> int",
        )
        .replace(
            "bump(self: &mut Tally, by: int) -> int {",
            "bump(self: &mut Tally, by: int) {",
        )
        .replace("        return self.seen\n", ""),
        "SFR-E0056",
    );
    assert!(
        fix(&d).contains("`bump(self: &mut Tally, by: int) -> int`"),
        "{}",
        fix(&d)
    );
}

#[test]
fn the_shapes_work_through_an_import_alias_and_an_import_list() {
    let dir = std::env::temp_dir().join(format!(
        "sarfar-friction-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(
        dir.join("lib").join("ledger.sfr"),
        "\
pub struct Ledger {
    entries: [int]
}

pub post(l: &mut Ledger, n: int) {
    l.entries.push(n + l.entries.len())
}

pub size(l: &Ledger) -> int {
    mut n := 0
    for e in l.entries {
        n = n + 1
    }
    return n
}
",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    let run = |source: &str| run_source(main.to_str().unwrap(), source);
    let aliased = "\
import \"lib/ledger.sfr\" as ledger

main {
    mut l := ledger.Ledger(entries: [])
    ledger.post(&mut l, 3)
    ledger.post(&mut l, 3)
    echo(ledger.size(l))
    echo(l)
}
";
    let report = run(aliased);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "2\nLedger(entries: [3, 4])\n");
    let listed = "\
import \"lib/ledger.sfr\" (Ledger, post, size as entries_of)

main {
    mut l := Ledger(entries: [])
    post(&mut l, 3)
    echo(entries_of(l))
}
";
    let report = run(listed);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, "1\n");
    // The value of an imported function that returns nothing.
    let used = aliased.replace(
        "    ledger.post(&mut l, 3)\n    ledger.post",
        "    x := ledger.post(&mut l, 3)\n    ledger.post",
    );
    let report = check_source(main.to_str().unwrap(), &used);
    let found: Vec<&str> = report.diagnostics.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(
        found,
        ["SFR-E0101"],
        "{}",
        render_human(&report.diagnostics)
    );
    assert!(report.diagnostics[0]
        .message
        .contains("`ledger.post` returns nothing"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_test_block_and_a_generic_function_use_the_shapes() {
    let src = "\
note[T](seen: &mut [string], x: &T) {
    seen.push(to_string(x))
}

last[T](xs: &[T]) -> &T {
    return &xs[xs.len() - 1]
}

test \"notes\" {
    mut seen: [string] := []
    four := 4
    note(&mut seen, four)
    xs := [1, 2]
    note(&mut seen, xs)
    assert_eq(seen, [\"4\", \"[1, 2]\"])
    assert_eq(last(xs) + last(seen).len(), 8)
}

main {
    echo(1)
}
";
    assert_run(src, "1\n");
    let report = sarfarc::test_source("test.sfr", src);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.passed, 1);
    // A value of a type parameter has the methods of its bounds only.
    assert_eq!(
        ids(&src.replace("to_string(x)", "x.to_string()")),
        ["SFR-E0040"]
    );
}

#[test]
fn the_editor_knows_built_ins_as_methods_and_functions_without_a_result() {
    let src = "\
post(xs: &mut [int], n: int) {
    xs.push(n)
}

main {
    mut nums := [1]
    post(&mut nums, 2)
    size := nums.len()
    label := \" a \".trim()
    price := money(1.00d, \"EUR\")
    echo(size)
}
";
    assert_run(src, "2\n");
    // Hover: the call of `post` has no value; the method-form calls have
    // the built-ins' types.
    assert_eq!(
        type_at("t.sfr", src, 7, 5).map(|t| t.1),
        Some("nothing".into())
    );
    assert_eq!(
        type_at("t.sfr", src, 8, 18).map(|t| t.1),
        Some("int".into())
    );
    assert_eq!(
        type_at("t.sfr", src, 9, 20).map(|t| t.1),
        Some("string".into())
    );
    // Signature help inside a method-form call: the built-in's own
    // parameters, the first of which is the value before the dot.
    let open = src.replace("    echo(size)\n", "    nums.push(\n");
    let help = signature_help_at("t.sfr", &open, 11, 15).expect("help");
    assert_eq!(help.label, "push(xs: &mut [int], value: int) -> int");
    assert_eq!(help.active, 1);
    let open = src.replace("    echo(size)\n", "    echo(price.mul(0.5d, \n");
    let help = signature_help_at("t.sfr", &open, 11, 26).expect("help");
    assert_eq!(
        help.label,
        "mul(m: money, by: decimal, r: Rounding) -> money"
    );
    assert_eq!(help.active, 2);
    let open = src.replace("    echo(size)\n", "    post(\n");
    let help = signature_help_at("t.sfr", &open, 11, 10).expect("help");
    assert_eq!(help.label, "post(xs: &mut [int], n: int)");
    // Completion after a dot: the built-ins that take the value first,
    // each with the call it stands for.
    let labels = |line: &str, column: u32| -> Vec<(String, String)> {
        let open = src.replace("    echo(size)\n", line);
        completions_at("t.sfr", &open, 11, column)
            .into_iter()
            .map(|c| (c.label, c.detail))
            .collect()
    };
    let array = labels("    nums.\n", 10);
    assert!(
        array.contains(&(
            "push".into(),
            "push(xs: &mut [int], value: int) -> int".into()
        )),
        "{array:?}"
    );
    assert!(
        array.contains(&("len".into(), "len(xs: [int]) -> int".into())),
        "{array:?}"
    );
    assert!(
        !array.iter().any(|(l, _)| l == "trim" || l == "print"),
        "{array:?}"
    );
    let text = labels("    label.\n", 11);
    for name in ["len", "trim", "split", "starts_with", "upper", "parse_int"] {
        assert!(text.iter().any(|(l, _)| l == name), "{name}: {text:?}");
    }
    assert!(
        !text.iter().any(|(l, _)| l == "push" || l == "read_file"),
        "{text:?}"
    );
    let amount = labels("    price.\n", 11);
    for name in ["amount", "currency", "mul", "div", "prorate", "allocate"] {
        assert!(amount.iter().any(|(l, _)| l == name), "{name}: {amount:?}");
    }
    // A built-in called as a method is still a built-in to rename.
    let refused = prepare_rename_at("t.sfr", src, 2, 8).unwrap_err();
    assert!(refused.contains("built-in"), "{refused}");
}

#[test]
fn a_declared_method_is_what_completion_and_signature_help_show() {
    let src = "\
struct Queue {
    items: [int]
}

impl Queue {
    len(self: &Queue, scale: int) -> int {
        return scale * len(self.items)
    }
}

main {
    q := Queue(items: [1])
    echo(q.len(
}
";
    let help = signature_help_at("t.sfr", src, 13, 16).expect("help");
    assert_eq!(help.label, "len(self: &Queue, scale: int) -> int");
}

#[test]
fn the_shapes_run_inside_trait_defaults_generics_dyn_values_and_closures() {
    assert_run(
        "\
trait Counter {
    bump(self: &mut Self, by: int)
    add_all(self: &mut Self, xs: &[int]) {
        for x in xs {
            self.bump(x)
        }
    }
    total(self: &Self) -> int
}

struct Tally {
    seen: int,
    log: [int]
}

impl Counter for Tally {
    bump(self: &mut Tally, by: int) {
        self.seen = self.seen + by
        self.log.push(self.log.len() + by)
    }

    total(self: &Tally) -> int {
        return self.seen
    }
}

add_up(xs: &[int]) -> int {
    mut s := 0
    for x in xs {
        s = s + x
    }
    return s
}

drive[T: Counter](c: &mut T, xs: &[int]) -> int {
    c.add_all(xs)
    for x in xs {
        c.bump(add_up(xs) + x)
    }
    return c.total()
}

const RATES := [7, 19]

main {
    mut t := Tally(seen: 0, log: [])
    xs := [1, 2]
    echo(drive(&mut t, xs))
    echo(t)
    mut d: dyn Counter := Tally(seen: 1, log: [])
    d.add_all(xs)
    d.add_all(RATES)
    echo(d.total())
    f := fn(ys: &[int]) -> int {
        mut n := 0
        for y in ys {
            n = n + y
        }
        n + add_up(ys) + ys.len()
    }
    echo(f(xs))
    echo(RATES.len() + [1, 2, 3].len() + \"ab\".repeated(2).len())
    echo(xs)
}
",
        "12\nTally(seen: 12, log: [1, 3, 6, 8])\n30\n8\n9\n[1, 2]\n",
    );
}

#[test]
fn attacks_on_the_new_shapes_are_refused_before_the_program_runs() {
    // Each program tries to reach a moved slot or to alias a `&mut` loan
    // through one of the shapes v0.72 accepts. Each is refused with the id
    // given (its first diagnostic), and none starts.
    let decl = "\
struct Box {
    items: [int]
}

impl Box {
    drain(self: &mut Box) -> int {
        n := len(self.items)
        self.items = []
        return n
    }

    into_len(self: Box) -> int {
        return len(self.items)
    }

    absorb(self: &mut Box, other: &Box) -> int {
        for x in other.items {
            self.items.push(x)
        }
        return self.items.len()
    }
}

size(xs: &[int]) -> int {
    return len(xs)
}

take(xs: [int]) -> int {
    return len([xs][0])
}

first(xs: &[int]) -> &int {
    return &xs[0]
}

inc(n: &mut int, by: int) -> int {
    n = n + by
    return n
}

const RATES := [7, 19]

";
    let cases: &[(&str, &str, &str)] = &[
        // A lent place under a `&mut` loop loan of the same value.
        ("lend_under_mut_loop", "SFR-E0035", "mut xs := [1]\n    for v in &mut xs {\n        echo(size(xs))\n    }"),
        // A closure moves the array that the same call lends.
        ("lend_next_to_capture", "SFR-E0035", "xs := [1, 2]\n    echo(count(xs, fn(x) { take(xs) > x }))"),
        // The receiver drained by a later argument: a second `&mut`.
        ("push_while_draining", "SFR-E0035", "mut b := Box(items: [1])\n    b.items.push(b.drain())"),
        // The receiver moved by a later argument.
        ("push_while_moving", "SFR-E0035", "mut b := Box(items: [1])\n    b.items.push(b.into_len())"),
        // An element loan, then the array emptied by a later argument.
        ("element_then_drain", "SFR-E0035", "mut b := Box(items: [1])\n    echo(inc(&mut b.items[0], b.drain()))"),
        // The receiver lent again to its own method.
        ("absorb_itself", "SFR-E0035", "mut b := Box(items: [1])\n    echo(b.absorb(&b))"),
        ("absorb_itself_lent", "SFR-E0035", "mut b := Box(items: [1])\n    echo(b.absorb(b))"),
        // A lent place after it moved.
        ("lend_after_move", "SFR-E0028", "xs := [1]\n    echo(take(xs))\n    echo(size(xs))"),
        // A loop over a borrow does not hide a later move of the owner.
        ("loop_then_move_twice", "SFR-E0028", "xs := [1]\n    r := &xs\n    for x in r {\n        echo(x)\n    }\n    echo(take(xs))\n    echo(take(xs))"),
        // The element of a loop over a borrow kept past the loop.
        ("keep_borrowed_element", "SFR-E0034", "rows := [[1]]\n    r := &rows\n    mut kept: [[int]] := []\n    for row in r {\n        kept.push(row)\n    }"),
        // A constant is never changed through a method-form built-in.
        ("push_to_constant", "SFR-E0033", "RATES.push(1)"),
        // A borrow local made through a lent place, then the owner changed.
        ("borrow_local_then_push", "SFR-E0035", "mut xs := [1]\n    r := first(xs)\n    xs.push(2)\n    echo(r)"),
        // A method-form built-in that changes what a loop is reading.
        ("pop_inside_frozen_loop", "SFR-E0035", "mut xs := [1]\n    for x in &xs {\n        echo(xs.pop())\n    }"),
    ];
    for (name, id, body) in cases {
        let src = format!("{decl}main {{\n    {body}\n}}\n");
        let report = check_source("test.sfr", &src);
        let first = report
            .diagnostics
            .first()
            .unwrap_or_else(|| panic!("{name}: accepted"));
        assert_eq!(
            first.id,
            *id,
            "{name}:\n{}",
            render_human(&report.diagnostics)
        );
        let executed = run_source("test.sfr", &src);
        assert!(!executed.ok, "{name} ran");
        assert_eq!(executed.stdout, "", "{name}");
    }
}

#[test]
fn no_accepted_shape_reaches_a_moved_slot_at_run_time() {
    // The accepted neighbours of the attacks above, run: the interpreter's
    // own check (`SFR-E0025`) would stop any of them that the checker
    // should have refused.
    assert_run(
        "\
struct Box {
    items: [int]
}

impl Box {
    drain(self: &mut Box) -> int {
        n := len(self.items)
        self.items = []
        return n
    }

    absorb(self: &mut Box, other: &Box) -> int {
        for x in other.items {
            self.items.push(x)
        }
        return self.items.len()
    }
}

size(xs: &[int]) -> int {
    return len(xs)
}

inc(n: &mut int, by: int) -> int {
    n = n + by
    return n
}

main {
    mut b := Box(items: [1, 2])
    b.items.push(size(b.items) + b.items[0])
    echo(b)
    echo(inc(&mut b.items[0], b.items.len()))
    other := Box(items: [9])
    echo(b.absorb(other))
    drained := b.drain()
    b.items.push(drained)
    echo(b)
    echo(other)
    mut xs := [5]
    for x in &xs {
        echo(size(xs) + x)
    }
    last := xs.pop()
    xs.push(last + xs.len())
    echo(xs)
}
",
        "Box(items: [1, 2, 3])\n4\n4\nBox(items: [4])\nBox(items: [9])\n6\n[5]\n",
    );
}

// ---------------------------------------------------------------------
// After the second review: reading built-ins check their arguments
// against each other, and every suggested fix compiles when pasted in.
// ---------------------------------------------------------------------

/// `src` checks without a diagnostic.
fn assert_checks(src: &str) {
    let report = check_source("test.sfr", src);
    assert!(report.ok, "{src}\n{}", render_human(&report.diagnostics));
}

#[test]
fn a_reading_built_in_does_not_read_what_a_later_argument_changes() {
    // The receiver was copied first and changed after: `contains` looked
    // for the popped value in the array as it was. As for a declared
    // function, `look(xs, bump(&mut xs))`, this is a conflict.
    let decl = "\
bump(xs: &mut [int]) -> int {
    xs.push(9)
    return 9
}

wipe(rows: &mut [[int]]) -> int {
    rows = []
    return 1
}

look(a: &[int], k: int) -> bool {
    return a.contains(k)
}

";
    for body in [
        "mut xs := [1, 2, 3]\n    echo(xs.contains(xs.pop()))",
        "mut xs := [1, 2, 3]\n    echo(contains(xs, pop(&mut xs)))",
        "mut xs := [1, 2, 3]\n    echo(xs.contains(bump(&mut xs)))",
        "mut xs := [1, 2, 3]\n    echo(contains(&xs, bump(&mut xs)))",
        "mut xs := [1, 2, 3]\n    echo(look(xs, bump(&mut xs)))",
        "mut xs := [5, 6]\n    echo(xs.slice(0, xs.push(7)))",
        "mut xs := [5, 6]\n    echo(max(xs[0], xs.pop()))",
        "mut rows := [[1, 2], [3, 4]]\n    echo(contains(&rows, [wipe(&mut rows)]))",
        "mut rows := [[1, 2], [3, 4]]\n    echo(slice(&rows[1], 0, wipe(&mut rows)))",
    ] {
        let src = format!("{decl}main {{\n    {body}\n}}\n");
        assert_eq!(ids(&src), ["SFR-E0035"], "{src}");
    }
    // The fix does the change first, in a statement of its own.
    let src = format!("{decl}main {{\n    mut xs := [1, 2, 3]\n    echo(xs.contains(xs.pop()))\n    echo(xs)\n}}\n");
    let d = only(&src, "SFR-E0035");
    assert!(fix(&d).contains("`changed := xs.pop()`"), "{}", fix(&d));
    assert_run(
        &src.replace(
            "    echo(xs.contains(xs.pop()))",
            "    changed := xs.pop()\n    echo(xs.contains(changed))",
        ),
        "false\n[1, 2]\n",
    );
    // A change in the first argument is made before the later ones read.
    assert_run(
        &format!("{decl}main {{\n    mut xs := [1, 2, 3]\n    echo(max(xs.pop(), xs.len()))\n    echo(min(bump(&mut xs), xs.len()))\n    echo(xs)\n}}\n"),
        "3\n3\n[1, 2, 9]\n",
    );
}

#[test]
fn a_returned_borrow_read_by_a_built_in_is_not_assigned_under_it() {
    // A borrow a call returns keeps its loan into the call it is an
    // argument of (rule 12), a reading built-in included (rule 25).
    let decl = "\
row(g: &[[int]], i: int) -> &[int] {
    return &g[i]
}

first(xs: &[int]) -> &int {
    return &xs[1]
}

";
    for call in [
        "contains(row(&grid, 1), if c {\n        grid = []\n        3\n    } else {\n        0\n    })",
        "row(grid, 1).contains(if c {\n        grid = [[7, 7]]\n        3\n    } else {\n        0\n    })",
    ] {
        let src = format!("{decl}main {{\n    mut grid := [[1, 2], [3, 4]]\n    c := true\n    echo({call})\n}}\n");
        assert_eq!(ids(&src), ["SFR-E0035"], "{src}");
    }
    // Read where it is written, outside a call, the value is copied as
    // soon as the call returns: what runs after works on the copy.
    assert_run(
        &format!("{decl}main {{\n    mut nums := [10, 20, 30]\n    c := true\n    n := first(&nums) + if c {{\n        nums = [1]\n        0\n    }} else {{\n        0\n    }}\n    echo(n)\n    echo(nums)\n    mut grid := [[1, 2], [3, 4]]\n    echo(row(&grid, 1)[if c {{\n        grid = []\n        0\n    }} else {{\n        0\n    }}])\n    echo(grid)\n}}\n"),
        "20\n[1]\n3\n[]\n",
    );
}

#[test]
fn a_loop_over_a_capture_the_closure_changes_names_the_borrow_to_loop_over() {
    let src = "\
each(xs: &[int], f: fn(int) -> int) -> int {
    mut t := 0
    for x in xs {
        t = t + f(x)
    }
    return t
}

main {
    mut seen: [int] := [100]
    xs := [1, 2, 3]
    r := each(xs, fn(x: int) -> int {
        mut s := 0
        for v in seen {
            s = s + v
        }
        seen.push(x)
        s
    })
    echo(r)
    echo(seen)
}
";
    let d = only(src, "SFR-E0034");
    assert!(fix(&d).contains("`for v in &seen`"), "{}", fix(&d));
    assert_run(
        &src.replace("for v in seen {", "for v in &seen {"),
        "304\n[100, 1, 2, 3]\n",
    );
}

#[test]
fn the_fix_for_a_mut_borrow_in_a_reading_built_in_keeps_the_other_arguments() {
    let src = "main {\n    mut xs := [1]\n    echo(contains(&mut xs, 1))\n    echo(slice(&mut xs, 0, 1))\n}\n";
    let report = check_source("test.sfr", src);
    let fixes: Vec<&str> = report.diagnostics.iter().map(fix).collect();
    assert_eq!(
        report.diagnostics.len(),
        2,
        "{}",
        render_human(&report.diagnostics)
    );
    assert!(fixes[0].contains("`contains(xs, 1)`"), "{}", fixes[0]);
    assert!(fixes[1].contains("`slice(xs, 0, 1)`"), "{}", fixes[1]);
    assert_run(
        &src.replace("contains(&mut xs, 1)", "contains(xs, 1)")
            .replace("slice(&mut xs, 0, 1)", "slice(xs, 0, 1)"),
        "true\n[1]\n",
    );
}

#[test]
fn the_fix_for_a_use_next_to_a_mut_loan_compiles_for_every_type() {
    // A struct that would be moved next to its own `&mut` loan.
    let moved = "\
struct A {
    n: int
}

f(a: &mut A, b: A) -> int {
    a.n = a.n + b.n
    return a.n
}

main {
    mut a := A(n: 1)
    echo(f(&mut a, a))
}
";
    let d = only(moved, "SFR-E0035");
    assert!(fix(&d).contains("`before := clone(a)`"), "{}", fix(&d));
    assert!(!fix(&d).contains("a[0]"), "{}", fix(&d));
    assert_run(
        &moved.replace(
            "    echo(f(&mut a, a))",
            "    before := clone(a)\n    echo(f(&mut a, before))",
        ),
        "2\n",
    );
    // A map changed twice in one call.
    let twice = "\
main {
    mut m: Map[string, int] := {\"a\": 4}
    m.insert(\"a\", m.remove(\"a\").unwrap_or(0) + 1)
    echo(m)
}
";
    let d = only(twice, "SFR-E0035");
    assert!(
        fix(&d).contains("`changed := m.remove(\"a\").unwrap_or(0) + 1`"),
        "{}",
        fix(&d)
    );
    assert!(!fix(&d).contains("m[0]"), "{}", fix(&d));
    assert_run(
        &twice.replace(
            "    m.insert(\"a\", m.remove(\"a\").unwrap_or(0) + 1)",
            "    changed := m.remove(\"a\").unwrap_or(0) + 1\n    m.insert(\"a\", changed)",
        ),
        "{\"a\": 5}\n",
    );
    // A borrow a method returns, passed on next to the `&mut` loan.
    let returned = "\
struct Box {
    items: [int]
}

impl Box {
    head(self: &Box) -> &int {
        return &self.items[0]
    }
}

clobber(a: &mut Box, b: &int) {
    a.items = []
    echo(b)
}

main {
    mut bx := Box(items: [1, 2, 3])
    clobber(&mut bx, bx.head())
    echo(bx.items)
}
";
    let d = only(returned, "SFR-E0035");
    assert!(fix(&d).contains("`before := clone(bx)`"), "{}", fix(&d));
    assert_run(
        &returned.replace(
            "    clobber(&mut bx, bx.head())",
            "    before := clone(bx)\n    clobber(&mut bx, before.head())",
        ),
        "1\n[]\n",
    );
    // A read before a `&mut` loan that is not the first argument.
    let late = "\
swap(n: int, xs: &mut [int]) -> int {
    xs.push(n)
    return xs.len()
}

main {
    mut xs := [1, 2]
    echo(swap(len(xs), &mut xs))
}
";
    let d = only(late, "SFR-E0035");
    assert!(fix(&d).contains("`value := len(xs)`"), "{}", fix(&d));
    assert_run(
        &late.replace(
            "    echo(swap(len(xs), &mut xs))",
            "    value := len(xs)\n    echo(swap(value, &mut xs))",
        ),
        "3\n",
    );
    // An array of numbers keeps the fix it always had.
    let array = "\
both(a: &mut [int], b: &[int]) -> int {
    return 0
}

main {
    mut xs := [1]
    echo(both(&mut xs, &xs))
}
";
    let d = only(array, "SFR-E0035");
    assert!(fix(&d).contains("`first := xs[0]`"), "{}", fix(&d));
}

#[test]
fn the_fixes_for_a_function_without_a_result_keep_its_type_parameters() {
    let src = "\
trait Show {
    show(self: &Self) -> string
}

impl Show for int {
    show(self: &int) -> string {
        return \"n\"
    }
}

note[T: Show](x: &T) {
    echo(x.show())
}

loud[T](x: &T) {
    return 1
}

main {
    n := 4
    y := note(n)
    loud(n)
}
";
    let report = check_source("test.sfr", src);
    let got: Vec<(&str, &str)> = report
        .diagnostics
        .iter()
        .map(|d| (d.id.as_str(), fix(d)))
        .collect();
    assert_eq!(got.len(), 2, "{}", render_human(&report.diagnostics));
    assert_eq!(got[0].0, "SFR-E0102");
    assert!(
        got[0].1.contains("`loud[T](x: &T) -> int { ... }`"),
        "{}",
        got[0].1
    );
    assert_eq!(got[1].0, "SFR-E0101");
    assert!(
        got[1].1.contains("`note[T: Show](x: &T) -> int { ... }`"),
        "{}",
        got[1].1
    );
    assert_run(
        &src.replace(
            "note[T: Show](x: &T) {\n    echo(x.show())",
            "note[T: Show](x: &T) -> int {\n    echo(x.show())\n    return 1",
        )
        .replace("loud[T](x: &T) {", "loud[T](x: &T) -> int {")
        .replace("    y := note(n)\n", "    y := note(n)\n    echo(y)\n"),
        "n\n1\n",
    );
}

#[test]
fn the_fix_for_a_function_called_as_a_method_is_a_call_that_type_checks() {
    // The program's own `size` takes a string: `size(xs)` would not check,
    // so the fix does not offer it. (Before v0.74 this was a program's own
    // `len`, which is SFR-E0007 since the built-in names are reserved.)
    let own = "\
size(s: string) -> int {
    return 42
}

main {
    xs := [1]
    echo(xs.size())
}
";
    let d = only(own, "SFR-E0040");
    assert!(!fix(&d).contains("`size(xs)`"), "{}", fix(&d));
    assert!(fix(&d).contains("`size(s: string)`"), "{}", fix(&d));
    // A function whose first parameter takes the receiver: the plain call.
    let total = "\
total(xs: &[int], scale: int) -> int {
    return xs.len() * scale
}

main {
    xs := [1, 2]
    echo(xs.total(3))
    echo(xs.map(fn(x) { x + 1 }))
}
";
    let report = check_source("test.sfr", total);
    let fixes: Vec<&str> = report.diagnostics.iter().map(fix).collect();
    assert_eq!(fixes.len(), 2, "{}", render_human(&report.diagnostics));
    assert!(fixes[0].contains("`total(xs, 3)`"), "{}", fixes[0]);
    assert!(
        fixes[1].contains("`map(xs, fn(x) { x + 1 })`"),
        "{}",
        fixes[1]
    );
    assert_run(
        &total
            .replace("xs.total(3)", "total(xs, 3)")
            .replace("xs.map(fn(x) { x + 1 })", "map(xs, fn(x) { x + 1 })"),
        "6\n[2, 3]\n",
    );
    // The wrong number of arguments, or a first parameter of another
    // type: no call is offered.
    let wrong = total
        .replace("xs.total(3)", "xs.total()")
        .replace("    echo(xs.map(fn(x) { x + 1 }))\n", "");
    let d = only(&wrong, "SFR-E0040");
    assert!(!fix(&d).contains("`total(xs)`"), "{}", fix(&d));
}

#[test]
fn the_fix_for_a_changing_built_in_on_a_value_without_a_name_binds_it_mut() {
    let src = "\
mk() -> [int] {
    return [2, 1]
}

main {
    mk().sort()
    echo(mk().pop())
}
";
    let report = check_source("test.sfr", src);
    let got: Vec<(&str, &str)> = report
        .diagnostics
        .iter()
        .map(|d| (d.id.as_str(), fix(d)))
        .collect();
    assert_eq!(got.len(), 2, "{}", render_human(&report.diagnostics));
    for (id, text) in &got {
        assert_eq!(*id, "SFR-E0032");
        assert!(text.contains("`mut tmp := mk()`"), "{text}");
        assert!(!text.contains("`&tmp`"), "{text}");
    }
    assert!(got[0].1.contains("`tmp.sort()`"), "{}", got[0].1);
    assert!(got[1].1.contains("`tmp.pop()`"), "{}", got[1].1);
    assert_run(
        &src.replace(
            "    mk().sort()",
            "    mut tmp := mk()\n    tmp.sort()\n    echo(tmp)",
        )
        .replace(
            "    echo(mk().pop())",
            "    mut tmp2 := mk()\n    echo(tmp2.pop())",
        ),
        "[1, 2]\n1\n",
    );
    // A written `&mut` of a value without a name says `mut` too.
    let written = src.replace(
        "    mk().sort()\n    echo(mk().pop())",
        "    sort(&mut mk())",
    );
    let d = only(&written, "SFR-E0032");
    assert!(
        fix(&d).contains("`mut tmp := ...`") && fix(&d).contains("`&mut tmp`"),
        "{}",
        fix(&d)
    );
}

#[test]
fn the_fix_for_changing_a_loop_variable_names_the_loop_to_write() {
    // Over `&grid`: loop over `&mut grid`.
    let shared = "\
main {
    mut grid := [[2, 1]]
    for row in &grid {
        row.sort()
    }
    echo(grid)
}
";
    let d = only(shared, "SFR-E0033");
    assert!(fix(&d).contains("`for row in &mut grid`"), "{}", fix(&d));
    assert!(!fix(&d).contains("parameter"), "{}", fix(&d));
    assert_run(
        &shared.replace("for row in &grid", "for row in &mut grid"),
        "[[1, 2]]\n",
    );
    // Over an owned array: the variable cannot be declared `mut`.
    let owned = shared
        .replace("for row in &grid", "for row in grid")
        .replace("    echo(grid)\n", "");
    let d = only(&owned, "SFR-E0033");
    assert!(!fix(&d).contains("`mut row := ...`"), "{}", fix(&d));
    assert!(fix(&d).contains("`for row in &mut grid`"), "{}", fix(&d));
    assert!(fix(&d).contains("`mut row2 := row`"), "{}", fix(&d));
    assert_run(
        &owned.replace(
            "        row.sort()",
            "        mut row2 := row\n        row2.sort()\n        echo(row2)",
        ),
        "[1, 2]\n",
    );
    // Over a borrowed parameter, which cannot be lent as `&mut`: a copy.
    let param = "\
fix(g: &[[int]]) -> int {
    mut n := 0
    for row in g {
        row.sort()
        n = n + row[0]
    }
    return n
}

main {
    grid := [[2, 1]]
    echo(fix(grid))
}
";
    let d = only(param, "SFR-E0033");
    assert!(fix(&d).contains("`mut row2 := clone(row)`"), "{}", fix(&d));
    assert!(!fix(&d).contains("Change that parameter"), "{}", fix(&d));
    assert_run(
        &param.replace(
            "        row.sort()\n        n = n + row[0]",
            "        mut row2 := clone(row)\n        row2.sort()\n        n = n + row2[0]",
        ),
        "1\n",
    );
    // Written with `&mut`, the same fixes.
    let d = only(&shared.replace("row.sort()", "sort(&mut row)"), "SFR-E0033");
    assert!(fix(&d).contains("`for row in &mut grid`"), "{}", fix(&d));
}

#[test]
fn the_fix_for_moving_a_borrow_does_not_offer_a_borrow_where_none_is_taken() {
    // The value is pushed, by value: `&r` there is `SFR-E0032`.
    let src = "\
main {
    mut xs := [[1], [2]]
    mut ys: [[int]] := []
    r := &xs[0]
    ys.push(r)
    echo(ys)
}
";
    let d = only(src, "SFR-E0034");
    assert!(fix(&d).contains("`clone(r)`"), "{}", fix(&d));
    assert!(!fix(&d).contains("`&r`"), "{}", fix(&d));
    assert_run(&src.replace("ys.push(r)", "ys.push(clone(r))"), "[[1]]\n");
    // Bound with `:=`, a borrow local is offered, and compiles.
    let bound = "\
size(xs: &[int]) -> int {
    t := xs
    return len(t)
}

main {
    nums := [1, 2]
    echo(size(nums))
}
";
    let d = only(bound, "SFR-E0034");
    assert!(
        fix(&d).contains("`t := &xs`") && fix(&d).contains("`t := clone(xs)`"),
        "{}",
        fix(&d)
    );
    assert_run(&bound.replace("t := xs", "t := &xs"), "2\n");
    assert_run(&bound.replace("t := xs", "t := clone(xs)"), "2\n");
}

#[test]
fn a_function_that_returns_a_borrow_named_as_a_value_is_reported_once() {
    let src = "\
first(xs: &[int]) -> &int {
    return &xs[0]
}

main {
    f := first
    echo(1)
}
";
    assert_eq!(ids(src), ["SFR-E0031"]);
    assert_checks(&src.replace("    f := first\n", ""));
}

// v0.71 and v0.72 together, on the integration: the built-ins v0.71 gave
// longer forms are methods too, with the same forms and the same counts,
// and the fixes of a method-form call paste back as calls that compile
// and compute what the method meant.

/// The call a fix starts with, "Write `call`...".
fn written(fix: &str) -> &str {
    let start = fix.find('`').expect("a call in backticks") + 1;
    let end = start + fix[start..].find('`').expect("a closing backtick");
    &fix[start..end]
}

const MONEY_AND_DECIMALS: &str = "    m := money(10.05d, \"EUR\")\n    a := 10d\n    b := 3d\n    rate := 4d\n    x := money(1d, \"EUR\")\n    y := money(3d, \"EUR\")\n";

fn with_locals(line: &str) -> String {
    format!("main {{\n{MONEY_AND_DECIMALS}    echo({line})\n}}\n")
}

#[test]
fn the_longer_forms_of_v0_71_are_methods_too() {
    // Each method, the call it stands for, and the value of both.
    for (method, call, value) in [
        (
            "m.mul(0.5d, Rounding.HalfUp)",
            "mul(m, 0.5d, Rounding.HalfUp)",
            "EUR 5.03",
        ),
        (
            "m.mul(0.5d, Rounding.HalfEven)",
            "mul(m, 0.5d, Rounding.HalfEven)",
            "EUR 5.02",
        ),
        (
            "m.div(3, Rounding.HalfUp)",
            "div(m, 3, Rounding.HalfUp)",
            "EUR 3.35",
        ),
        (
            "a.div(b, 2, Rounding.HalfUp)",
            "div(a, b, 2, Rounding.HalfUp)",
            "3.33",
        ),
        (
            "a.div(b, 4, Rounding.Down)",
            "div(a, b, 4, Rounding.Down)",
            "3.3333",
        ),
        (
            "a.mul(b, 0, Rounding.HalfUp)",
            "mul(a, b, 0, Rounding.HalfUp)",
            "30",
        ),
        (
            "x.ratio(y, 4, Rounding.HalfUp)",
            "ratio(x, y, 4, Rounding.HalfUp)",
            "0.3333",
        ),
        (
            "x.ratio(y, 2, Rounding.Up)",
            "ratio(x, y, 2, Rounding.Up)",
            "0.34",
        ),
        (
            "2.7d.to_int(Rounding.Down)",
            "to_int(2.7d, Rounding.Down)",
            "2",
        ),
        (
            "2.5d.to_int(Rounding.HalfEven)",
            "to_int(2.5d, Rounding.HalfEven)",
            "2",
        ),
        ("2.7d.to_int()", "to_int(2.7d)", "2"),
        (
            "2.345d.to_fixed(2, Rounding.HalfEven)",
            "to_fixed(2.345d, 2, Rounding.HalfEven)",
            "2.34",
        ),
        (
            "m.prorate(17, 31, Rounding.HalfUp)",
            "prorate(m, 17, 31, Rounding.HalfUp)",
            "EUR 5.51",
        ),
        (
            "m.round_to(0, Rounding.HalfUp)",
            "round_to(m, 0, Rounding.HalfUp)",
            "EUR 10.00",
        ),
    ] {
        assert_run(&with_locals(method), &format!("{value}\n"));
        assert_run(&with_locals(call), &format!("{value}\n"));
    }
}

#[test]
fn a_method_form_call_without_its_rounding_is_sfr_e0098_with_a_fix_that_pastes() {
    for (call, fixed, value) in [
        ("m.mul(0.5d)", "mul(m, 0.5d, Rounding.HalfUp)", "EUR 5.03"),
        ("m.div(3)", "div(m, 3, Rounding.HalfUp)", "EUR 3.35"),
        (
            "a.div(b)",
            "div(a, b, 18, Rounding.HalfUp)",
            "3.333333333333333333",
        ),
        ("a.div(b, 2)", "div(a, b, 2, Rounding.HalfUp)", "3.33"),
        (
            "x.ratio(y)",
            "ratio(x, y, 18, Rounding.HalfUp)",
            "0.333333333333333333",
        ),
        ("x.ratio(y, 4)", "ratio(x, y, 4, Rounding.HalfUp)", "0.3333"),
        (
            "m.split(3)",
            "split(m, 3, Leftover.Spread)",
            "[EUR 3.35, EUR 3.35, EUR 3.35]",
        ),
        (
            "m.round_to(0)",
            "round_to(m, 0, Rounding.HalfUp)",
            "EUR 10.00",
        ),
        (
            "m.convert(\"USD\", 1.1d)",
            "convert(m, \"USD\", 1.1d, Rounding.HalfUp)",
            "USD 11.06",
        ),
    ] {
        let d = only(&with_locals(call), "SFR-E0098");
        assert_eq!(written(fix(&d)), fixed, "{call}");
        assert_run(&with_locals(fixed), &format!("{value}\n"));
    }
    // `ratio` with no argument after the receiver counts like `ratio(x)`.
    let d = only(&with_locals("x.ratio()"), "SFR-E0009");
    assert!(
        d.message
            .contains("expects 3 argument(s) after the receiver, found 0"),
        "{}",
        d.message
    );
    // Too many: both counts, as for the call.
    let d = only(&with_locals("2.5d.to_int(1, Rounding.Down)"), "SFR-E0009");
    assert!(
        d.message
            .contains("expects 0 or 1 argument(s) after the receiver, found 2"),
        "{}",
        d.message
    );
    let d = only(&with_locals("m.mul(a, b, 2, Rounding.HalfUp)"), "SFR-E0009");
    assert!(
        d.message
            .contains("expects 2 or 3 argument(s) after the receiver, found 4"),
        "{}",
        d.message
    );
    // Money's `mul` with places, in method form, names the call to write.
    let d = only(&with_locals("m.mul(0.5d, 2, Rounding.HalfUp)"), "SFR-E0009");
    assert!(
        fix(&d).contains("`mul(m, 0.5d, Rounding.HalfUp)`"),
        "{}",
        fix(&d)
    );
}

#[test]
fn a_quotient_inside_a_method_form_mul_gets_a_prorate_fix_that_pastes() {
    let d = only(
        &with_locals("m.mul(rate / 1200d, Rounding.HalfUp)"),
        "SFR-E0099",
    );
    assert_eq!(written(fix(&d)), "prorate(m, rate, 1200d, Rounding.HalfUp)");
    assert_run(
        &with_locals("prorate(m, rate, 1200d, Rounding.HalfUp)"),
        "EUR 0.03\n",
    );
    // The fix in method form compiles and gives the same.
    assert_run(
        &with_locals("m.prorate(rate, 1200d, Rounding.HalfUp)"),
        "EUR 0.03\n",
    );
    // A quotient as the receiver of a method: the `div` fix pastes.
    let d = only(&with_locals("(a / b).to_int(Rounding.Down)"), "SFR-E0099");
    assert!(
        fix(&d).contains("`div(a, b, 18, Rounding.HalfUp)`"),
        "{}",
        fix(&d)
    );
    assert_run(
        &with_locals("div(a, b, 18, Rounding.HalfUp).to_int(Rounding.Down)"),
        "3\n",
    );
    // A product past 18 places in method form is SFR-E0100 when it runs.
    let report = run_source("test.sfr", "main {\n    a := 0.000000001d\n    echo(a.mul(0.0000000001d, 18, Rounding.HalfUp))\n    echo(a * 0.0000000001d)\n}\n");
    assert!(!report.ok);
    assert_eq!(report.stdout, "0.000000000000000000\n");
    assert_eq!(report.diagnostics[0].id, "SFR-E0100");
}
