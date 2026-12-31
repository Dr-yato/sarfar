//! v0.33: loops over maps (`for key, value in &m`), and the prelude's
//! `sort_by`, `count`, and `position`.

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

// ---------------------------------------------------------------- maps

#[test]
fn a_loop_over_a_borrowed_map_gives_keys_and_values_in_key_order() {
    assert_run(
        &main_of(
            "\
ages := {\"lin\": 3, \"ada\": 36, \"bob\": 9}
for name in &ages {
    echo(name)
}
for name, age in &ages {
    echo(\"{name} is {age}\")
}
echo(ages)",
        ),
        "ada\nbob\nlin\nada is 36\nbob is 9\nlin is 3\n{\"ada\": 36, \"bob\": 9, \"lin\": 3}\n",
    );
}

#[test]
fn a_loop_over_an_owned_map_moves_it_and_owns_each_entry() {
    assert_run(
        "\
take(xs: [int]) -> int {
    return len(xs)
}

main {
    groups: Map[int, [int]] := {2: [1, 2], 1: [5]}
    for size, items in groups {
        echo(\"{size}: {take(items)}\")
    }
}
",
        "1: 1\n2: 2\n",
    );
    assert_static(
        &main_of("m := {1: 2}\nfor k, v in m {\n    echo(k)\n}\necho(m)"),
        "SFR-E0028",
    );
}

#[test]
fn values_of_a_borrowed_map_are_borrowed() {
    assert_static(
        "\
take(xs: [int]) -> int {
    return len([xs][0])
}

main {
    m := {1: [1]}
    for k, v in &m {
        echo(take(v))
    }
}
",
        "SFR-E0034",
    );
    assert_run(
        "\
total(xs: &[int]) -> int {
    return fold(&xs, 0, fn(a: int, b: int) -> int { a + b })
}

main {
    m := {\"a\": [1, 2], \"b\": [3]}
    for k, v in &m {
        echo(\"{k}={total(&v)}\")
    }
}
",
        "a=3\nb=3\n",
    );
}

#[test]
fn a_map_cannot_change_while_a_loop_borrows_it() {
    assert_static(
        &main_of("mut m := {1: 1}\nfor k, v in &m {\n    m.insert(k + 1, v)\n}"),
        "SFR-E0035",
    );
}

#[test]
fn a_map_is_not_iterated_mutably_with_one_name() {
    // v0.51: `for k, v in &mut m` changes values in place (mut_map_loops.rs);
    // one name over `&mut m` would only lend keys, which cannot change.
    assert_static(
        &main_of("mut m := {1: 1}\nfor k in &mut m {\n    echo(k)\n}"),
        "SFR-E0011",
    );
}

#[test]
fn key_and_value_names_are_immutable_and_typed() {
    assert_static(
        &main_of("m := {1: \"a\"}\nfor k, v in &m {\n    k = 2\n}"),
        "SFR-E0012",
    );
    assert_static(
        &main_of("m := {1: \"a\"}\nfor k, v in &m {\n    s: string := k\n}"),
        "SFR-E0008",
    );
}

// ---------------------------------------------------------------- prelude

#[test]
fn sort_by_sorts_with_a_comparison_and_keeps_ties_in_order() {
    assert_run(
        &main_of(
            "\
mut words := [\"pear\", \"fig\", \"banana\", \"kiwi\", \"apple\"]
sort_by(&mut words, fn(a: string, b: string) -> bool { len(a) < len(b) })
echo(words)
mut nums := [5, 1, 4, 1, 3]
echo(sort_by(&mut nums, fn(a: int, b: int) -> bool { a > b }))
echo(nums)
mut empty: [int] := []
sort_by(&mut empty, fn(a: int, b: int) -> bool { a < b })
echo(empty)",
        ),
        "[\"fig\", \"pear\", \"kiwi\", \"apple\", \"banana\"]\n5\n[5, 4, 3, 1, 1]\n[]\n",
    );
}

#[test]
fn sort_by_sorts_structs_and_tuples() {
    assert_run(
        "\
struct P {
    name: string,
    age: int
}

main {
    mut people := [P(name: \"c\", age: 30), P(name: \"a\", age: 20), P(name: \"b\", age: 30)]
    sort_by(&mut people, fn(x: P, y: P) -> bool { x.age > y.age })
    for p in &people {
        echo(p.name)
    }
    mut pairs := [(2, \"b\"), (1, \"z\"), (2, \"a\")]
    sort_by(&mut pairs, fn(x: (int, string), y: (int, string)) -> bool { x.0 < y.0 })
    echo(pairs)
}
",
        "c\nb\na\n[(1, \"z\"), (2, \"b\"), (2, \"a\")]\n",
    );
}

#[test]
fn count_and_position_answer_questions_about_an_array() {
    assert_run(
        &main_of(
            "\
xs := [3, 8, 1, 8, 10]
echo(count(&xs, fn(n: int) -> bool { n > 2 }))
echo(position(&xs, fn(n: int) -> bool { n == 8 }))
echo(position(&xs, fn(n: int) -> bool { n > 100 }))",
        ),
        "4\nOption.Some(value: 1)\nOption.None\n",
    );
}

#[test]
fn a_program_cannot_declare_its_own_sort_by() {
    // Until v0.73 a program's `sort_by` replaced the prelude's; since v0.74
    // the name is reserved (SFR-E0007).
    for (source, names) in [(
        "sort_by(n: int) -> int {\n    return n * 2\n}\n\nmain {\n    echo(sort_by(21))\n}\n",
        &[("sort_by", "a function of the prelude")][..],
    )] {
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
                    format!(
                        "`{name}` is {what}, and a program cannot declare a function of that name"
                    ),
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

// ---------------------------------------------------------------- reading elements

#[test]
fn reading_an_element_follows_loans_and_checks_bounds() {
    assert_run(
        &main_of(
            "\
grid := [[1, 2], [3, 4]]
r := &grid
echo(r[1][0])
for row in &grid {
    echo(row[1])
}
p := (\"a\", [5, 6])
echo(p.1[1])
mut xs := [7, 8, 9]
echo(xs[pop(&mut xs) - 8])",
        ),
        "3\n2\n4\n6\n8\n",
    );
    let report = run_source("test.sfr", &main_of("xs := [1]\ni := 3\necho(xs[i])"));
    assert_eq!(report.diagnostics[0].id, "SFR-E0021");
    assert_eq!(
        report.diagnostics[0].message,
        "index 3 is out of bounds for an array of length 1"
    );
}
