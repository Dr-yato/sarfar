//! v0.19: `Map[K, V]` with `int` or `string` keys.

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
    assert!(!run_source("test.sfr", src).ok);
}

#[test]
fn literals_lookups_and_sorted_order() {
    assert_run(
        "\
main {
    ages := {\"lin\": 3, \"ada\": 36, \"bob\": 9}
    echo(ages)
    echo(ages.get(\"ada\"))
    echo(ages.get(\"zed\"))
    echo(ages.has(\"bob\"))
    echo(ages.len())
    echo(ages.keys())
    echo(ages.values())
    empty: Map[int, string] := {}
    echo(empty)
    echo(len(empty.keys()))
}
",
        "{\"ada\": 36, \"bob\": 9, \"lin\": 3}\nOption.Some(value: 36)\nOption.None\ntrue\n3\n[\"ada\", \"bob\", \"lin\"]\n[36, 9, 3]\n{}\n0\n",
    );
}

#[test]
fn insert_and_remove_change_the_map() {
    assert_run(
        "\
main {
    mut counts: Map[string, int] := {}
    for word in split(\"a b a c b a\", \" \") {
        n := counts.get(word).unwrap_or(0)
        counts.insert(word, n + 1)
    }
    echo(counts)
    echo(counts.insert(\"c\", 10))
    echo(counts.remove(\"b\"))
    echo(counts.remove(\"b\"))
    echo(counts)
    mut squares := {1: 1, 2: 4}
    squares.insert(3, 9)
    echo(squares)
}
",
        "{\"a\": 3, \"b\": 2, \"c\": 1}\nOption.Some(value: 1)\nOption.Some(value: 2)\nOption.None\n{\"a\": 3, \"c\": 10}\n{1: 1, 2: 4, 3: 9}\n",
    );
}

#[test]
fn maps_hold_any_values_and_compare_by_value() {
    assert_run(
        "\
struct P {
    x: int
}

main {
    groups := {\"evens\": [2, 4], \"odds\": [1]}
    echo(groups.get(\"evens\").unwrap_or([]))
    points := {\"o\": P(x: 0)}
    echo(points)
    echo({1: \"a\"} == {1: \"a\"})
    echo({1: \"a\"} == {1: \"b\"})
    copy := clone(groups)
    echo(copy == groups)
    nested := {\"m\": {1: true}}
    echo(nested)
}
",
        "[2, 4]\n{\"o\": P(x: 0)}\ntrue\nfalse\ntrue\n{\"m\": {1: true}}\n",
    );
}

#[test]
fn maps_move_and_borrow_like_arrays() {
    assert_static(
        "main {\n    m := {1: 2}\n    n := m\n    echo(m)\n}\n",
        "SFR-E0028",
    );
    assert_static(
        "main {\n    m := {1: 2}\n    m.insert(3, 4)\n}\n",
        "SFR-E0033",
    );
    // The map is lent as `&mut` to `insert`: a second loan of it in the
    // same call is a conflict. Reading it for an argument is fine since
    // v0.72: the read is done before `insert` runs.
    assert_static(
        "fill(m: &mut Map[int, int], from: &Map[int, int]) -> int {\n    m.insert(from.len(), 4)\n    return m.len()\n}\n\nmain {\n    mut m := {1: 2}\n    echo(fill(&mut m, &m))\n}\n",
        "SFR-E0035",
    );
    assert_run(
        "main {\n    mut m := {1: 2}\n    m.insert(m.len(), 4)\n    echo(m)\n}\n",
        "{1: 4}\n",
    );
    assert_run(
        "\
total(m: &Map[string, int]) -> int {
    mut sum := 0
    for k in m.keys() {
        sum = sum + m.get(k).unwrap_or(0)
    }
    return sum
}

bump(m: &mut Map[string, int], k: string) -> int {
    n := m.get(clone(k)).unwrap_or(0) + 1
    m.insert(k, n)
    return n
}

main {
    mut m := {\"a\": 1, \"b\": 2}
    bump(&mut m, \"a\")
    echo(total(&m))
}
",
        "4\n",
    );
}

#[test]
fn generic_code_can_use_maps() {
    assert_run(
        "\
count_all[T](xs: &[T], key: string) -> Map[string, int] {
    m := {clone(key): len(xs)}
    return m
}

main {
    xs := [1, 2, 3]
    echo(count_all(&xs, \"n\"))
}
",
        "{\"n\": 3}\n",
    );
}

#[test]
fn map_type_errors() {
    assert_static("main {\n    m := {}\n}\n", "SFR-E0048");
    assert_static("main {\n    m := {1: 2, \"a\": 3}\n}\n", "SFR-E0008");
    assert_static("main {\n    m := {1: 2, 3: \"x\"}\n}\n", "SFR-E0008");
    assert_static("main {\n    m := {true: 1}\n}\n", "SFR-E0008");
    assert_static("main {\n    m: Map[[int], int] := {}\n}\n", "SFR-E0008");
    assert_static(
        "main {\n    m := {1: 2}\n    echo(m.get(\"x\"))\n}\n",
        "SFR-E0008",
    );
    assert_static(
        "main {\n    m := {1: 2}\n    echo(m.nope())\n}\n",
        "SFR-E0040",
    );
    assert_static("main {\n    m := {1: 2}\n    echo(m[1])\n}\n", "SFR-E0011");
    assert_static("struct Map {\n    x: int\n}\nmain {\n}\n", "SFR-E0007");
}

#[test]
fn formatter_prints_map_literals() {
    let src = "main {\n    m := {\"a\":1,  2 :  3}\n}\n";
    // (type errors do not stop the formatter)
    assert_eq!(
        format_source("test.sfr", src).unwrap(),
        "main {\n    m := {\"a\": 1, 2: 3}\n}\n"
    );
    let multi = "main {\n    m := {\n        \"a\": 1,\n        \"b\": 2\n    }\n    echo(m)\n}\n";
    let formatted = format_source("test.sfr", multi).unwrap();
    assert_eq!(
        formatted,
        "main {\n    m := {\"a\": 1, \"b\": 2}\n    echo(m)\n}\n"
    );
    assert_run(&formatted, "{\"a\": 1, \"b\": 2}\n");
}

#[test]
fn an_empty_literal_takes_its_type_from_the_other_side_of_eq() {
    // From review: `m == {}` had no type for `{}`.
    assert_run(
        "main {\n    m := {1: 2}\n    echo(m == {})\n    e: Map[int, int] := {}\n    echo(e == {})\n    xs := [1]\n    echo(xs == [])\n}\n",
        "false\ntrue\nfalse\n",
    );
    let report = check_source("test.sfr", "main {\n    m := {}\n}\n");
    let fix = report.diagnostics[0]
        .suggested_fix
        .clone()
        .unwrap_or_default();
    assert!(fix.contains("Map["), "{fix}");
}
