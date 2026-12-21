//! v0.51: `for key, value in &mut m`, which changes a map's values in place.
//! Each `value` is a `&mut` loan of its entry, used as `v` in
//! `for v in &mut xs` is; `key` is a read-only copy; the map is hidden from
//! the body, so no entry can be added or removed while the loop runs.

use sarfarc::{
    check_source, completions_at, definition_at, format_source, references_at, rename_at,
    render_human, run_source, run_source_with, type_at, CompletionKind, Report, RunOptions,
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

/// `src` is rejected before it runs with `id`, and with nothing else.
fn assert_only(src: &str, id: &str) -> Report {
    let report = check_source("test.sfr", src);
    let ids: Vec<&str> = report.diagnostics.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids, [id], "{}", render_human(&report.diagnostics));
    let executed = run_source("test.sfr", src);
    assert!(!executed.ok);
    assert_eq!(executed.stdout, "");
    report
}

fn main_of(body: &str) -> String {
    let mut src = String::from("main {\n");
    for line in body.lines() {
        src.push_str("    ");
        src.push_str(line);
        src.push('\n');
    }
    src.push_str("}\n");
    src
}

// ---------------------------------------------------------------- allowed

#[test]
fn assigning_the_value_writes_the_map_in_place() {
    assert_run(
        &main_of(
            "\
mut prices := {\"tea\": 2.80d, \"cake\": 4.25d, \"coffee\": 3.50d}
for name, price in &mut prices {
    price = round_to(price * 110d / 100d, 2)
}
echo(prices)
mut counts := {3: 1, 1: 10, 2: 100}
for n, count in &mut counts {
    count = count * 2 + n
}
echo(counts)",
        ),
        "{\"cake\": 4.68, \"coffee\": 3.85, \"tea\": 3.08}\n{1: 21, 2: 202, 3: 5}\n",
    );
}

#[test]
fn the_key_is_a_copy_and_the_loop_runs_in_key_order() {
    assert_run(
        &main_of(
            "\
mut m := {\"b\": 1, \"a\": 2, \"c\": 3}
mut seen: [string] := []
for key, value in &mut m {
    push(&mut seen, key)
    value = len(seen)
}
echo(seen)
echo(m)
mut empty: Map[int, int] := {}
for k, v in &mut empty {
    echo(\"never\")
}
echo(empty.len())",
        ),
        "[\"a\", \"b\", \"c\"]\n{\"a\": 1, \"b\": 2, \"c\": 3}\n0\n",
    );
}

#[test]
fn the_value_is_lent_on_and_written_through_fields_and_elements() {
    assert_run(
        "\
struct Item {
    count: int,
    sold: [int]
}

inc(n: &mut int) -> int {
    n = n + 1
    return n
}

main {
    mut lists := {\"a\": [1], \"b\": []}
    for k, xs in &mut lists {
        push(&mut xs, 7)
        xs[0] = xs[0] * 10
    }
    echo(lists)
    mut stock := {\"apples\": Item(count: 5, sold: []), \"pears\": Item(count: 2, sold: [])}
    for name, item in &mut stock {
        item.count = item.count - 1
        push(&mut item.sold, 1)
        inc(&mut item.count)
        inc(&mut item.sold[0])
    }
    for name, item in &stock {
        echo(\"{name}: {item.count} {item.sold}\")
    }
    mut hits := {1: 0, 2: 5}
    for k, n in &mut hits {
        inc(&mut n)
    }
    echo(hits)
}
",
        "{\"a\": [10, 7], \"b\": [70]}\napples: 5 [2]\npears: 2 [2]\n{1: 1, 2: 6}\n",
    );
}

#[test]
fn nested_loops_change_maps_and_arrays_inside_a_map() {
    assert_run(
        &main_of(
            "\
mut nested := {\"x\": {1: 1, 2: 2}, \"y\": {3: 3}}
for name, inner in &mut nested {
    for k, v in &mut inner {
        v = v * 100
    }
    inner.insert(0, len(name))
}
echo(nested)
mut grid := {1: [1, 2], 2: [3]}
for k, row in &mut grid {
    for cell in &mut row {
        cell = cell + k
    }
}
echo(grid)",
        ),
        "{\"x\": {0: 1, 1: 100, 2: 200}, \"y\": {0: 1, 3: 300}}\n{1: [2, 3], 2: [5]}\n",
    );
}

#[test]
fn a_map_reached_through_a_parameter_a_field_an_element_or_a_borrow_local() {
    assert_run(
        "\
struct Shop {
    prices: Map[string, int]
}

raise(prices: &mut Map[string, int], by: int) -> int {
    for name, price in &mut prices {
        price = price + by
    }
    return prices.len()
}

main {
    mut shop := Shop(prices: {\"a\": 1, \"b\": 2})
    echo(raise(&mut shop.prices, 10))
    for name, price in &mut shop.prices {
        price = price * 2
    }
    echo(shop.prices)
    mut days := [{1: 1}, {2: 2}]
    for k, v in &mut days[1] {
        v = 0
    }
    echo(days)
    mut m := {5: 5}
    {
        r := &mut m
        for k, v in &mut r {
            v = v + k
        }
    }
    echo(m)
}
",
        "2\n{\"a\": 22, \"b\": 24}\n[{1: 1}, {2: 0}]\n{5: 10}\n",
    );
}

#[test]
fn break_continue_and_return_leave_the_changes_made_so_far() {
    assert_run(
        "\
first_big(m: &mut Map[int, int]) -> int {
    for k, v in &mut m {
        v = -v
        if v < -10 {
            return k
        }
    }
    return 0
}

main {
    mut m := {1: 1, 2: 2, 3: 3, 4: 4}
    for k, v in &mut m {
        if k == 2 {
            continue
        }
        if k == 4 {
            break
        }
        v = v * 10
    }
    echo(m)
    mut n := {1: 5, 2: 50, 3: 500}
    echo(first_big(&mut n))
    echo(n)
    m.insert(9, 9)
    echo(m.len())
}
",
        "{1: 10, 2: 2, 3: 30, 4: 4}\n2\n{1: -5, 2: -50, 3: 500}\n5\n",
    );
}

#[test]
fn formatting_keeps_a_mutable_map_loop() {
    let src = "\
main {
    mut m := {\"a\": 1}
    for key, value in &mut m {
        value = value + len(key)
    }
    echo(m)
}
";
    assert_eq!(format_source("test.sfr", src).expect("formats"), src);
    let messy = "main {\n    mut m := {\"a\": 1}\n    for key,value in &mut   m {\n        value=value+len(key)\n    }\n    echo(m)\n}\n";
    assert_eq!(format_source("test.sfr", messy).expect("formats"), src);
}

#[test]
fn a_mutable_map_loop_charges_steps_like_other_loops() {
    let entries: Vec<String> = (0..300).map(|i| format!("{i}: {i}")).collect();
    let src = format!(
        "main {{\n    mut m := {{{}}}\n    for k, v in &mut m {{\n        v = v + 1\n    }}\n    echo(m.len())\n}}\n",
        entries.join(", ")
    );
    let limited = |steps: u64| RunOptions {
        max_steps: Some(steps),
        ..RunOptions::default()
    };
    // v0.79: building the map spends about 600 steps, and a limit below
    // that stops it there; this one stops the loop.
    let report = run_source_with("loop.sfr", &src, &limited(1500));
    assert!(!report.ok);
    assert_eq!(report.diagnostics.len(), 1, "{report:?}");
    assert_eq!(report.diagnostics[0].id, "SFR-E0064");
    // Stopped in the loop, after the map was built.
    assert_eq!(report.diagnostics[0].span.start.line, 3);
    let unlimited = run_source("loop.sfr", &src);
    assert!(unlimited.ok, "{}", render_human(&unlimited.diagnostics));
    assert_eq!(unlimited.stdout, "300\n");
    assert_eq!(
        run_source_with("loop.sfr", &src, &limited(100_000)),
        unlimited
    );
}

// ---------------------------------------------------------------- rejected

#[test]
fn the_key_cannot_be_written() {
    assert_only(
        &main_of("mut m := {1: 1}\nfor k, v in &mut m {\n    k = 2\n}"),
        "SFR-E0012",
    );
    assert_only(
        &main_of("mut m := {\"a\": 1}\nfor k, v in &mut m {\n    k = \"b\"\n}"),
        "SFR-E0012",
    );
}

#[test]
fn the_map_is_hidden_from_the_body() {
    for body in [
        "m.insert(k + 1, v)",
        "m.remove(k)",
        "echo(m)",
        "echo(m.len())",
        "x := m.get(k)",
        "m = {}",
    ] {
        let src = main_of(&format!(
            "mut m := {{1: 1}}\nfor k, v in &mut m {{\n    {body}\n}}"
        ));
        let report = assert_only(&src, "SFR-E0035");
        let message = &report.diagnostics[0].message;
        assert!(message.contains("a `for` loop"), "{body}: {message}");
    }
    // Through a `&mut` parameter, too.
    assert_only(
        "\
grow(m: &mut Map[int, int]) -> int {
    for k, v in &mut m {
        m.insert(k + 1, v)
    }
    return 0
}

main {
    mut m := {1: 1}
    echo(grow(&mut m))
}
",
        "SFR-E0035",
    );
}

#[test]
fn the_map_must_be_mutable() {
    assert_only(
        &main_of("m := {1: 1}\nfor k, v in &mut m {\n    v = 2\n}"),
        "SFR-E0033",
    );
    assert_only(
        "\
peek(m: &Map[int, int]) -> int {
    for k, v in &mut m {
        v = 2
    }
    return 0
}

main {
    m := {1: 1}
    echo(peek(&m))
}
",
        "SFR-E0033",
    );
    assert_only(
        "const M := {1: 1}\n\nmain {\n    for k, v in &mut M {\n        v = 2\n    }\n}\n",
        "SFR-E0033",
    );
}

#[test]
fn the_value_is_borrowed_not_owned() {
    assert_only(
        "\
take(s: [string]) -> [string] {
    return s
}

main {
    mut m := {1: [\"a\"]}
    for k, v in &mut m {
        echo(take(v))
    }
}
",
        "SFR-E0034",
    );
    assert_only(
        &main_of("mut m := {1: [1]}\nmut keep: [[int]] := []\nfor k, v in &mut m {\n    push(&mut keep, v)\n}"),
        "SFR-E0034",
    );
}

#[test]
fn one_name_over_a_mutable_map_is_rejected_with_a_fix() {
    let report = assert_only(
        &main_of("mut m := {1: 1}\nfor k in &mut m {\n    echo(k)\n}"),
        "SFR-E0011",
    );
    let diag = &report.diagnostics[0];
    assert!(
        diag.message.contains("`for k in &mut m`"),
        "{}",
        diag.message
    );
    let fix = diag.suggested_fix.as_deref().unwrap_or_default();
    assert!(fix.contains("for k, value in &mut m"), "{fix}");
    assert!(fix.contains("&m"), "{fix}");
    assert_eq!(diag.expected_type.as_deref(), Some("two names"));
    // A tuple pattern as the one name is the same mistake, reported once.
    assert_only(
        &main_of("mut m := {1: 1}\nfor (a, b) in &mut m {\n    echo(a)\n}"),
        "SFR-E0011",
    );
}

#[test]
fn a_tuple_pattern_for_the_value_is_still_rejected_over_mut() {
    let report = assert_only(
        &main_of("mut m := {1: (1, 2)}\nfor k, (a, b) in &mut m {\n    echo(a)\n}"),
        "SFR-E0043",
    );
    let fix = report.diagnostics[0]
        .suggested_fix
        .as_deref()
        .unwrap_or_default();
    assert!(fix.contains("value.0"), "{fix}");
    // Over `&m` it is still allowed, and so is writing the parts by position.
    assert_run(
        &main_of(
            "\
mut m := {1: (1, 2)}
for k, value in &mut m {
    value.0 = value.0 + 10
}
for k, (a, b) in &m {
    echo(\"{k}: {a} {b}\")
}",
        ),
        "1: 11 2\n",
    );
}

#[test]
fn a_set_is_still_not_iterated_mutably_and_the_fix_builds_a_new_set() {
    let report = assert_only(
        &main_of("mut s := {1, 2}\nfor x in &mut s {\n    x = x + 1\n}"),
        "SFR-E0011",
    );
    let diag = &report.diagnostics[0];
    assert!(diag.message.contains("order"), "{}", diag.message);
    let fix = diag.suggested_fix.as_deref().unwrap_or_default();
    assert!(fix.contains("new set"), "{fix}");
    assert_only(
        &main_of("mut s := {1, 2}\nfor i, x in &mut s {\n    echo(i)\n}"),
        "SFR-E0011",
    );
}

// ---------------------------------------------------------------- editors

const PRICES: &str = "\
main {
    mut prices := {\"tea\": 2.80d}
    for name, price in &mut prices {
        price = price + 1d
        echo(\"{name}: {price}\")
    }
}
";

fn pos_of(src: &str, needle: &str, nth: usize, offset: u32) -> (u32, u32) {
    let index = src
        .match_indices(needle)
        .nth(nth)
        .unwrap_or_else(|| panic!("`{needle}` #{nth} not found"))
        .0;
    let before = &src[..index];
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() as u32 + 1;
    (line, column + offset)
}

#[test]
fn loop_names_navigate_hover_and_complete() {
    let src = PRICES;
    assert!(check_source("main.sfr", src).ok);
    let def = |needle: &str, nth: usize, offset: u32| {
        let (line, column) = pos_of(src, needle, nth, offset);
        definition_at("main.sfr", src, line, column)
            .map(|loc| (loc.span.start.line, loc.span.start.column))
    };
    let price_decl = Some(pos_of(src, "price in", 0, 0));
    let name_decl = Some(pos_of(src, "name, price", 0, 0));
    assert_eq!(def("price = ", 0, 0), price_decl);
    assert_eq!(def("price + 1d", 0, 0), price_decl);
    assert_eq!(def("{price}", 0, 1), price_decl);
    assert_eq!(def("{name}", 0, 1), name_decl);
    // `&mut prices` goes to the map.
    assert_eq!(
        def("&mut prices", 0, 5),
        Some(pos_of(src, "prices :=", 0, 0))
    );
    // Hover: the value is a `&mut` loan, the key a `string`.
    let hover = |needle: &str, offset: u32| {
        let (line, column) = pos_of(src, needle, 0, offset);
        type_at("main.sfr", src, line, column).map(|(_, ty)| ty)
    };
    assert_eq!(hover("price in", 0).as_deref(), Some("&mut decimal"));
    assert_eq!(hover("name, price", 0).as_deref(), Some("string"));
    // Completion inside the body offers both names with their types.
    let typing = src.replace(
        "        echo(\"{name}: {price}\")\n",
        "        echo(\"{name}: {price}\")\n        pr\n",
    );
    let (line, column) = pos_of(&typing, "        pr\n", 0, 10);
    let got = completions_at("main.sfr", &typing, line, column);
    let price = got.iter().find(|c| c.label == "price").expect("price");
    assert_eq!(price.kind, CompletionKind::Variable);
    assert_eq!(price.detail, "decimal");
    let typing = typing.replace("        pr\n", "        na\n");
    let (line, column) = pos_of(&typing, "        na\n", 0, 10);
    let got = completions_at("main.sfr", &typing, line, column);
    let name = got.iter().find(|c| c.label == "name").expect("name");
    assert_eq!(name.detail, "string");
}

#[test]
fn loop_names_have_references_and_rename() {
    let src = PRICES;
    let (line, column) = pos_of(src, "price = ", 0, 0);
    let mut found: Vec<(u32, u32)> = references_at("main.sfr", src, line, column, true, &[])
        .iter()
        .map(|loc| (loc.span.start.line, loc.span.start.column))
        .collect();
    found.sort_unstable();
    let mut wanted = vec![
        pos_of(src, "price in", 0, 0),
        pos_of(src, "price = ", 0, 0),
        pos_of(src, "price + 1d", 0, 0),
        pos_of(src, "{price}", 0, 1),
    ];
    wanted.sort_unstable();
    assert_eq!(found, wanted);
    let edits = rename_at("main.sfr", src, line, column, "cost", &[]).expect("renames");
    assert_eq!(edits.len(), 4, "{edits:?}");
    let (line, column) = pos_of(src, "{name}", 0, 1);
    let edits = rename_at("main.sfr", src, line, column, "item", &[]).expect("renames");
    assert_eq!(edits.len(), 2, "{edits:?}");
    // Renaming the value to the key's name would merge two bindings.
    let (line, column) = pos_of(src, "price in", 0, 0);
    assert!(rename_at("main.sfr", src, line, column, "name", &[]).is_err());
}

// ------------------------------------------------- with method values (v0.50)

const ITEM: &str = "\
struct Item {
    count: int
}

impl Item {
    bump(self: &mut Item) -> int {
        self.count = self.count + 1
        return self.count
    }

    total(self: &Item) -> int {
        return self.count
    }
}

struct Person {
    name: string,
    age: int
}

impl Person {
    older(self: &Person, other: &Person) -> bool {
        return self.age > other.age
    }
}

";

#[test]
fn a_method_value_changes_the_value_through_its_loan() {
    // `item` is a `&mut Item` loan of the entry: `Item.bump(&mut item)`
    // passes it on to the method value, called directly or through a local.
    let src = format!(
        "{ITEM}{}",
        main_of(
            "\
mut stock := {\"pears\": Item(count: 5), \"apples\": Item(count: 1)}
for name, item in &mut stock {
    Item.bump(&mut item)
    bump := Item.bump
    echo(\"{name}: {bump(&mut item)}\")
}
items := stock.values()
echo(map(&items, Item.total))"
        )
    );
    assert_run(&src, "apples: 3\npears: 7\n[3, 7]\n");
}

#[test]
fn sort_by_with_a_method_value_sorts_each_value_in_place() {
    // `members` is a `&mut [Person]` loan; `sort_by` lends each pair to the
    // borrowing `Person.older`.
    let src = format!(
        "{ITEM}{}",
        main_of(
            "\
mut teams := {\"red\": [Person(name: \"ada\", age: 36), Person(name: \"bo\", age: 41)], \"blue\": [Person(name: \"cy\", age: 29), Person(name: \"di\", age: 52)]}
for team, members in &mut teams {
    sort_by(&mut members, Person.older)
    names := map(&members, fn(p) { clone(p.name) })
    echo(\"{team}: {names}\")
}
echo(teams)"
        )
    );
    assert_run(
        &src,
        "blue: [\"di\", \"cy\"]\nred: [\"bo\", \"ada\"]\n{\"blue\": [Person(name: \"di\", age: 52), Person(name: \"cy\", age: 29)], \"red\": [Person(name: \"bo\", age: 41), Person(name: \"ada\", age: 36)]}\n",
    );
}

#[test]
fn method_values_keep_the_loop_rules() {
    // A shared loop gives no `&mut` to pass on.
    assert_only(
        &format!(
            "{ITEM}{}",
            main_of(
                "\
mut stock := {\"apples\": Item(count: 1)}
for name, item in &stock {
    Item.bump(&mut item)
}"
            )
        ),
        "SFR-E0033",
    );
    // A method value whose argument names the map's owner still mentions it.
    let shop = "\
struct Shop {
    prices: Map[string, int]
}

impl Shop {
    size(self: &Shop) -> int {
        return self.prices.len()
    }
}

";
    let report = assert_only(
        &format!(
            "{shop}{}",
            main_of(
                "\
mut shop := Shop(prices: {\"tea\": 3})
for name, price in &mut shop.prices {
    price = price + Shop.size(&shop)
}"
            )
        ),
        "SFR-E0035",
    );
    assert!(report.diagnostics[0].message.contains("`shop`"));
    // A closure still never keeps the loan.
    assert_only(
        &format!(
            "{ITEM}{}",
            main_of(
                "\
mut stock := {\"apples\": Item(count: 1)}
for name, item in &mut stock {
    total := fn() { Item.total(&item) }
}"
            )
        ),
        "SFR-E0060",
    );
    // `item.bump` without a call is a bound method, which cannot hold the
    // loop's loan (v0.65; SFR-E0073 before).
    assert_only(
        &format!(
            "{ITEM}{}",
            main_of(
                "\
mut stock := {\"apples\": Item(count: 1)}
for name, item in &mut stock {
    bump := item.bump
}"
            )
        ),
        "SFR-E0060",
    );
    // A `&mut self` method value is never lent a copy, in the loop too.
    assert_only(
        &format!(
            "{ITEM}{}",
            main_of(
                "\
mut stock := {\"apples\": Item(count: 1)}
for name, item in &mut stock {
    copies := [clone(item)]
    echo(map(&copies, Item.bump))
}"
            )
        ),
        "SFR-E0008",
    );
}

#[test]
fn hover_and_definition_inside_the_loop_know_the_method_value_and_the_loan() {
    let src = format!(
        "{ITEM}{}",
        main_of(
            "\
mut stock := {\"apples\": Item(count: 1)}
for name, item in &mut stock {
    Item.bump(&mut item)
    bump := Item.bump
    bump(&mut item)
}"
        )
    );
    assert!(check_source("main.sfr", &src).ok);
    let at = |needle: &str, offset: u32| {
        let (line, column) = pos_of(&src, needle, 0, offset);
        (
            type_at("main.sfr", &src, line, column).map(|(_, ty)| ty),
            definition_at("main.sfr", &src, line, column)
                .map(|loc| (loc.span.start.line, loc.span.start.column)),
        )
    };
    // Called, `Item.bump(...)` shows the call's result, as any call does;
    // named as a value, its own type. Both go to the method.
    let (ty, def) = at("Item.bump(&mut", 5);
    assert_eq!(ty.as_deref(), Some("int"));
    assert_eq!(def, Some(pos_of(&src, "bump(self", 0, 0)));
    let (ty, def) = at("Item.bump\n", 5);
    assert_eq!(ty.as_deref(), Some("fn(&mut Item) -> int"));
    assert_eq!(def, Some(pos_of(&src, "bump(self", 0, 0)));
    // The loan passed on: a use reads as the entry's value, as `v` in
    // `for v in &mut xs` does, and the loop's name shows the loan.
    let (ty, def) = at("item)", 0);
    assert_eq!(ty.as_deref(), Some("Item"));
    assert_eq!(def, Some(pos_of(&src, "item in", 0, 0)));
    assert_eq!(at("item in", 0).0.as_deref(), Some("&mut Item"));
}
