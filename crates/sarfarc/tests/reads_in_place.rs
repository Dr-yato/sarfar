//! v0.84: a run without a step limit, a memory limit, or an audit log reads
//! values where they are, and its loops walk arrays where they are. A run
//! with one of them goes on making the copies those count, op by op. So each
//! case here runs both ways, and both must print the same, stop at the same
//! place, and say the same. What is printed is written down too: the two
//! could be wrong together. `scripts/fuzz_runs.py --limits 0` looks for more.

use sarfarc::{render_human, run_source_with, Report, RunOptions};

fn both(src: &str) -> Report {
    let free = run_source_with("p.sfr", src, &RunOptions::default());
    let options = RunOptions {
        max_steps: Some(10_000_000),
        ..RunOptions::default()
    };
    let counted = run_source_with("p.sfr", src, &options);
    assert_eq!(free.stdout, counted.stdout);
    assert_eq!(
        render_human(&free.diagnostics),
        render_human(&counted.diagnostics)
    );
    assert_eq!(free.ok, counted.ok);
    free
}

#[track_caller]
fn prints(src: &str, stdout: &str) {
    let report = both(src);
    assert!(report.ok, "{}", render_human(&report.diagnostics));
    assert_eq!(report.stdout, stdout);
}

/// Prints `stdout`, then stops with `id` at `line` and `column`.
#[track_caller]
fn stops(src: &str, stdout: &str, at: (&str, u32, u32)) {
    let report = both(src);
    assert_eq!(report.stdout, stdout);
    assert_eq!(report.diagnostics.len(), 1, "{report:?}");
    let diag = &report.diagnostics[0];
    let start = diag.span.start;
    assert_eq!((&diag.id[..], start.line, start.column), at);
}

const ORDERS: &str = r#"
struct Line { name: string, quantity: int, price: int }
struct Order { customer: string, lines: [Line] }
line(name: string, quantity: int, price: int) -> Line {
    return Line(name: name, quantity: quantity, price: price)
}
orders() -> [Order] {
    return [
        Order(customer: "Ada", lines: [line("nut", 2, 5), line("bolt", 1, 7)]),
        Order(customer: "Ben", lines: [line("nut", 3, 5)]),
        Order(customer: "Cy", lines: [])
    ]
}
total(order: &Order) -> int {
    mut sum := 0
    for line in &order.lines { sum = sum + line.quantity * line.price }
    return sum
}
"#;

fn with_orders(main: &str) -> String {
    format!("{ORDERS}{main}")
}

#[test]
fn a_loop_variable_that_lends_its_element_reads_as_a_copy_does() {
    prints(
        &with_orders(
            r#"main {
    all := orders()
    for order in &all {
        for line in &order.lines { echo("{order.customer} {line.name} {line}") }
        echo(total(&order))
    }
    for i, order in &all { echo("{i} {order.customer} {len(order.lines)}") }
}"#,
        ),
        "Ada nut Line(name: \"nut\", quantity: 2, price: 5)\n\
         Ada bolt Line(name: \"bolt\", quantity: 1, price: 7)\n\
         17\n\
         Ben nut Line(name: \"nut\", quantity: 3, price: 5)\n\
         15\n0\n0 Ada 2\n1 Ben 1\n2 Cy 0\n",
    );
}

/// The array changes after the loop, or between two loops, and what was
/// kept of it is what it held then.
#[test]
fn what_a_loop_keeps_does_not_change_with_the_array() {
    prints(
        &with_orders(
            r#"main {
    mut all := orders()
    mut kept: [Line] := []
    mut names: [fn() -> string] := []
    for order in &all {
        for line in &order.lines {
            push(&mut kept, clone(line))
            own := clone(line)
            who := order.customer
            push(&mut names, fn() { own.name + who })
        }
    }
    all[0].lines[0].name = "changed"
    all[0].customer = "Zoe"
    all = []
    for line in &kept { echo(line.name) }
    for name in names { echo(name()) }
    echo(len(all))
}"#,
        ),
        "nut\nbolt\nnut\nnutAda\nboltAda\nnutBen\n0\n",
    );
}

/// `break`, and then the array is written, moved, and walked again.
#[test]
fn an_array_is_free_again_after_the_loop() {
    prints(
        &with_orders(
            r#"
first(all: [Order], wanted: string) -> [Order] {
    for order in &all {
        if order.customer == wanted { return [clone(order)] }
        if order.customer == "none" { return [] }
    }
    return all
}
main {
    mut all := orders()
    for order in &all {
        if order.customer == "Ben" { break }
        echo(order.customer)
    }
    all[1].customer = "Bea"
    push(&mut all, Order(customer: "Di", lines: []))
    for order in &all {
        if len(order.lines) == 0 { continue }
        echo(order.customer)
    }
    echo(len(first(clone(all), "Bea")))
    echo(len(first(all, "Eve")))
}"#,
        ),
        "Ada\nAda\nBea\n1\n4\n",
    );
}

/// `for x in xs` moves the array into the loop, and each element out of it.
#[test]
fn a_loop_over_a_moved_array_gives_each_element_away() {
    prints(
        &with_orders(
            r#"main {
    mut lines: [Line] := []
    for order in orders() {
        for line in clone(order.lines) { push(&mut lines, line) }
    }
    for i, line in lines { echo("{i}{line.name}") }
    for (name, tags) in [("a", ["x"]), ("b", ["y", "z"])] { echo("{name}{len(tags)}{tags}") }
    for part in split("p,q,r", ",") { echo(part + part) }
}"#,
        ),
        "0nut\n1bolt\n2nut\na1[\"x\"]\nb2[\"y\", \"z\"]\npp\nqq\nrr\n",
    );
}

/// `&mut` lends each element to be written, numbers too.
#[test]
fn a_loop_over_a_mutable_loan_writes_the_array() {
    prints(
        r#"main {
    mut xs := [1, 2, 3]
    for x in &mut xs { x = x * 10 }
    for i, x in &mut xs { x = x + i }
    mut rows := [["a"], ["b", "c"]]
    for row in &mut rows {
        push(&mut row, "end")
        for text in &mut row { text = text + "!" }
    }
    mut counts: Map[string, int] := {"a": 1, "b": 2}
    for key, value in &mut counts { value = value + len(key) }
    echo("{xs} {rows} {counts}")
}"#,
        "[10, 21, 32] [[\"a!\", \"end!\"], [\"b!\", \"c!\", \"end!\"]] {\"a\": 2, \"b\": 3}\n",
    );
}

#[test]
fn maps_and_sets_are_walked_in_order() {
    prints(
        r#"struct Row { cells: Map[string, [int]], seen: Set[int] }
main {
    row := Row(cells: {"b": [2, 3], "a": [1]}, seen: {3, 1, 2})
    for key, cells in &row.cells { echo("{key}{cells}{len(cells)}") }
    for key in &row.cells { echo(key) }
    for n in &row.seen { echo(n) }
    none: Map[int, int] := {}
    for key, value in &none { echo(key + value) }
    echo("{row.cells.len()} {row.cells.keys()} {row.cells.values()} {row.seen.has(2)}")
}"#,
        "a[1]1\nb[2, 3]2\na\nb\n1\n2\n3\n2 [\"a\", \"b\"] [[1], [2, 3]] true\n",
    );
}

/// Every built-in that reads its arguments in place, on variables, parts of
/// them, literals, and results.
#[test]
fn built_ins_give_what_they_gave() {
    prints(
        r#"struct Item { name: string, tags: [string], n: int }
main {
    it := Item(name: " Tëst,one ", tags: ["x", "yy", "x"], n: -7)
    items := [clone(it)]
    i := 0
    echo("{len(it.name)} {len(items[i].name)} {len(items[0].tags)}")
    echo("{contains(it.name, "ë")} {contains(it.name, "one")} {contains(items[0].tags, "yy")} {contains(it.tags, "y")}")
    echo("{split(it.name, ",")} {split(it.name, "on")} {join(items[i].tags, "-")}{join(it.tags, "")}")
    echo("[{trim(it.name)}] [{trim_start(it.name)}] [{trim_end(it.name)}] {upper(it.name)} {lower(it.name)}")
    echo("{starts_with(it.name, " T")} {ends_with(it.name, "x")} {replace(it.name, "one", it.tags[1])}")
    echo("{find(it.name, "s")} {find(it.name, "q")} {slice(it.tags, 1, 3)} {slice(it.name, 1, 4)} {slice(it.tags[1], 0, 1)}")
    echo("{abs(it.n)} {min(it.n, 3)} {max(items[0].n, 3)} {sum([1, 2, it.n])} {to_string(it.n)}")
    echo("{parse_int("12")} {parse_int(it.name)} {parse_int("-5")?} {parse_int("+5").unwrap_or(it.n)} {parse_decimal("1.50")}")
}"#,
        "10 10 3\n\
         true true true false\n\
         [\" Tëst\", \"one \"] [\" Tëst,\", \"e \"] x-yy-xxyyx\n\
         [Tëst,one] [Tëst,one ] [ Tëst,one]  TËST,ONE   tëst,one \n\
         true false  Tëst,yy \n\
         Option.Some(value: 3) Option.None [\"yy\", \"x\"] Tës y\n\
         7 -7 3 -4 -7\n\
         Result.Ok(value: 12) Result.Err(error: \"` Tëst,one ` is not an integer\") -5 -7 Result.Ok(value: 1.50)\n",
    );
}

#[test]
fn map_and_set_methods_give_what_they_gave() {
    prints(
        r#"struct Book { by: Map[string, int], seen: Set[string] }
main {
    mut book := Book(by: {}, seen: {"q"})
    name := "ada"
    echo(book.by.insert(name, 1))
    echo(book.by.insert(name, 2))
    book.by.insert("b" + name, 3)
    echo("{book.by.get(name)} {book.by.get("c")} {book.by.get(name).unwrap_or(9)} {book.by.get("c").unwrap_or(9)}")
    echo("{book.by.has("bada")} {book.by.has("a")} {book.by.len()}")
    if !book.seen.insert(name) { echo("twice") }
    if !book.seen.insert(name) { echo("again") }
    echo("{book.seen.insert("r")} {book.seen.has(name)} {book.seen.len()} {book.seen}")
    mut lists: Map[int, [string]] := {}
    for i in 0..5 {
        mut list := lists.get(i % 2).unwrap_or([])
        push(&mut list, "{i}")
        lists.insert(i % 2, list)
    }
    echo("{lists} {name}")
    fallback := ["none"]
    echo("{lists.get(7).unwrap_or(clone(fallback))} {fallback}")
}"#,
        "Option.None\nOption.Some(value: 1)\n\
         Option.Some(value: 2) Option.None 2 9\n\
         true false 2\nagain\ntrue true 3 {\"ada\", \"q\", \"r\"}\n\
         {0: [\"0\", \"2\", \"4\"], 1: [\"1\", \"3\"]} ada\n\
         [\"none\"] [\"none\"]\n",
    );
}

#[test]
fn amounts_are_computed_as_before() {
    prints(
        r#"struct Bill { net: money[USD], rate: decimal, parts: [money[USD]] }
main {
    mut bill := Bill(net: money(10d, "USD"), rate: 0.0825d, parts: [money(1.25d, "USD"), money(2d, "USD")])
    tax := mul(bill.net, bill.rate, Rounding.HalfEven)
    bill.net = bill.net + tax + bill.parts[1]
    echo("{tax} {bill.net} {sum(bill.parts)} {bill.net > bill.parts[0]} {bill.parts[0] * 3}")
    echo("{round_to(amount(bill.net) * 0.15d, 2)} {to_decimal(len(bill.parts)) / 4d} {bill.rate == 0.08250d}")
}"#,
        "USD 0.82 USD 12.82 USD 3.25 true USD 3.75\n1.92 0.5 true\n",
    );
}

/// Places with fields and indexes, read, lent, and written.
#[test]
fn places_inside_places_are_read_lent_and_written() {
    prints(
        &with_orders(
            r#"
double(line: &mut Line) -> int {
    line.quantity = line.quantity * 2
    return line.quantity
}
main {
    mut all := orders()
    mut grid := [[1, 2], [3, 4]]
    i := 1
    grid[i][0] = grid[0][i] + grid[i][i]
    grid[0][i - 1] = 9
    all[0].lines[i].price = all[0].lines[0].price + 1
    echo("{double(&mut all[0].lines[i])} {all[0].lines[i]} {total(&all[0])}")
    push(&mut all[i].lines, clone(all[0].lines[i]))
    echo("{grid} {len(all[i].lines)} {all[i].lines[1].name}")
}"#,
        ),
        "2 Line(name: \"bolt\", quantity: 2, price: 6) 22\n[[9, 2], [6, 4]] 2 bolt\n",
    );
}

#[test]
fn what_goes_wrong_is_said_as_before() {
    let head = "struct Row { cells: [int] }\nmain {\n    rows := [Row(cells: [1])]\n    echo(1)\n";
    for (line, at) in [
        ("    echo(rows[0].cells[1])\n", ("SFR-E0021", 5, 10)),
        ("    echo(len(rows[2].cells))\n", ("SFR-E0021", 5, 14)),
        (
            "    echo(slice(rows[0].cells, 0, 2))\n",
            ("SFR-E0021", 5, 10),
        ),
        ("    echo(split(\"a\", \"\"))\n", ("SFR-E0047", 5, 10)),
        (
            "    echo(abs(-9223372036854775807 - 1))\n",
            ("SFR-E0020", 5, 10),
        ),
        ("    echo(rows[0].cells[0] / 0)\n", ("SFR-E0019", 5, 10)),
        (
            "    echo(parse_int(\"x{rows[0].cells[0]}\")?)\n",
            ("SFR-E0050", 5, 10),
        ),
        (
            "    echo(money(rows[0].cells[0] * 0.001d, \"USD\"))\n",
            ("SFR-E0071", 5, 10),
        ),
    ] {
        let line = line.replace("rows[0].cells[0] * 0.001d", "0.001d");
        stops(&format!("{head}{line}}}\n"), "1\n", at);
    }
}

/// `unwrap_or` runs without a call of its own, and still counts as one
/// against the recursion limit, and still gives the fallback's own value.
#[test]
fn unwrap_or_gives_the_value_or_the_fallback() {
    prints(
        r#"half(n: int) -> Result[int, string] {
    if n % 2 == 1 { return Result.Err(error: "odd") }
    return Result.Ok(value: n / 2)
}
main {
    names := ["a", "b"]
    none: Option[[string]] := Option.None
    echo("{half(4).unwrap_or(0)} {half(5).unwrap_or(0)} {none.unwrap_or(clone(names))}")
    echo("{Option.Some(value: names).unwrap_or([])}")
}"#,
        "2 0 [\"a\", \"b\"]\n[\"a\", \"b\"]\n",
    );
}

/// An enum's payload, a value as deep as the program likes, and a copy of it.
#[test]
fn a_deep_value_is_copied_compared_and_dropped() {
    prints(
        r#"enum List { End, Cons(head: int, tail: List) }
grow(n: int, tail: List) -> List {
    if n == 0 { return tail }
    return grow(n - 1, List.Cons(head: n, tail: tail))
}
main {
    list := grow(60000, List.End)
    lists := [clone(list), list]
    mut same := 0
    for one in &lists {
        if one == lists[0] { same = same + 1 }
    }
    echo(same)
}"#,
        "2\n",
    );
}

/// The body of a loop over `clone(xs)` may change `xs`, which is what the
/// clone is for (the fix of `SFR-E0035` writes one): the loop walks what the
/// array held when it began, whichever way the body changes it.
#[test]
fn a_loop_over_a_clone_does_not_see_what_its_body_changes() {
    prints(
        r#"struct Bag { items: [[int]], n: int }
impl Bag {
    grow(self: &mut Bag) -> int {
        self.items[0] = []
        return push(&mut self.items, [self.n])
    }
}
add(xs: &mut [int]) -> int {
    mut turns := 0
    for x in clone(xs) {
        push(&mut xs, x)
        turns = turns + 1
    }
    return turns
}
main {
    mut xs := [1, 2, 3]
    for x in clone(xs) { push(&mut xs, x * 10) }
    echo(xs)
    for i, x in clone(xs) {
        if len(xs) > 2 { pop(&mut xs) }
        echo("{i} {x}")
    }
    echo("{add(&mut xs)} {xs}")
    for x in clone(xs) {
        xs[1] = xs[1] + x
        echo(x)
    }
    for x in clone(xs) { xs = [x] }
    echo(xs)
    mut bag := Bag(items: [[1, 2], [3]], n: 4)
    for item in clone(bag.items) { echo("{bag.grow()} {item}") }
    for i, item in clone(bag.items) {
        for n in &mut bag.items[i] { n = n + 1 }
        reverse(&mut bag.items)
        echo(item)
    }
    echo(bag)
    mut rows := [[1, 2], [3, 4]]
    for row in &mut rows {
        for x in clone(row) { push(&mut row, x) }
    }
    echo(rows)
}"#,
        "[1, 2, 3, 10, 20, 30]\n\
         0 1\n1 2\n2 3\n3 10\n4 20\n5 30\n\
         2 [1, 2, 1, 2]\n1\n2\n1\n2\n[2]\n\
         3 [1, 2]\n4 [3]\n\
         []\n[3]\n[4]\n[4]\n\
         Bag(items: [[], [3], [6], [4]], n: 4)\n\
         [[1, 2, 1, 2], [3, 4, 3, 4]]\n",
    );
}

/// A call that is made without a frame meets the recursion limit where one
/// with a frame does, and at every depth near it.
#[test]
fn unwrap_or_counts_as_a_call_at_the_recursion_limit() {
    let limit = 100_000; // `DEFAULT_RECURSION_LIMIT`
    for last in [
        "counts.get(\"b\").unwrap_or(7)",
        "counts.get(\"a\").unwrap_or(1 + 1)",
        "parse_int(\"x\").unwrap_or(n)",
    ] {
        let mut stopped = 0;
        for depth in limit - 3..limit + 2 {
            let report = both(&format!(
                r#"down(n: int, counts: &Map[string, int]) -> int {{
    if n == 0 {{ return {last} }}
    return down(n - 1, &counts)
}}
main {{
    counts := {{"a": 1}}
    echo(down({depth}, &counts))
}}"#
            ));
            stopped += u32::from(!report.ok);
        }
        // The call of `down` itself is one, and `unwrap_or` another.
        assert_eq!(stopped, 3, "{last}");
    }
}

/// Indexes that are worked out wait on the stack, in the order written.
#[test]
fn several_worked_out_indexes_each_select_from_their_own_list() {
    prints(
        r#"struct Row { cells: [[int]] }
bump(xs: &mut [int]) -> int { return push(&mut xs, 0) }
main {
    mut rows := [Row(cells: [[1, 2, 3], [4, 5, 6]]), Row(cells: [[7, 8, 9]])]
    i := 0
    echo("{rows[i * 2].cells[i + 1][i + 2]} {rows[i + 1].cells[i * 2][1]} {len(rows[i + 0].cells[i + 1])}")
    rows[i * 2].cells[i + 1][i + 2] = 60
    echo(bump(&mut rows[i * 2].cells[i + 1]))
    for n in &rows[i * 2].cells[i + 1] { echo(n) }
    echo(rows)
}"#,
        "6 8 3\n4\n4\n5\n60\n0\n\
         [Row(cells: [[1, 2, 3], [4, 5, 60, 0]]), Row(cells: [[7, 8, 9]])]\n",
    );
}
