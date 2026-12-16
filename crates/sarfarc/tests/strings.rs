//! v0.15: string and number built-ins.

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
}

fn assert_runtime(src: &str, id: &str) {
    assert!(check_source("test.sfr", src).ok, "should pass check");
    let report = run_source("test.sfr", src);
    assert!(
        report.diagnostics.iter().any(|d| d.id == id),
        "expected {id} in {}",
        render_human(&report.diagnostics)
    );
}

fn main_with(body: &str) -> String {
    format!("main {{\n{body}\n}}\n")
}

#[test]
fn splitting_joining_and_trimming() {
    assert_run(
        &main_with(
            "    parts := split(\"a,b,,c\", \",\")
    echo(parts)
    echo(join(parts, \"-\"))
    echo(trim(\"  hi there \\t\"))
    echo(chars(\"héé\"))
    echo(split(\"one\", \",\"))",
        ),
        "[\"a\", \"b\", \"\", \"c\"]\na-b--c\nhi there\n[\"h\", \"é\", \"é\"]\n[\"one\"]\n",
    );
}

#[test]
fn case_prefixes_and_replacement() {
    assert_run(
        &main_with(
            "    echo(upper(\"Straße\"))
    echo(lower(\"ÀB\"))
    echo(starts_with(\"sarfar\", \"sar\"))
    echo(ends_with(\"sarfar\", \"sar\"))
    echo(contains(\"sarfar\", \"rfa\"))
    echo(replace(\"a-b-c\", \"-\", \"+\"))",
        ),
        "STRASSE\nàb\ntrue\nfalse\ntrue\na+b+c\n",
    );
}

#[test]
fn to_string_prints_like_echo() {
    assert_run(
        "\
struct P {
    x: int
}

main {
    echo(to_string(42) + \"!\")
    echo(len(to_string(true)))
    echo(to_string([1, 2]))
    echo(to_string(P(x: 1)))
}
",
        "42!\n4\n[1, 2]\nP(x: 1)\n",
    );
}

#[test]
fn numbers() {
    assert_run(
        &main_with(
            "    echo(abs(-5))
    echo(min(3, -2))
    echo(max(3, -2))
    echo(pow(2, 10))
    echo(pow(7, 0))",
        ),
        "5\n-2\n3\n1024\n1\n",
    );
    assert_runtime(&main_with("    echo(pow(2, 64))"), "SFR-E0020");
    assert_runtime(&main_with("    echo(pow(2, -1))"), "SFR-E0047");
    assert_runtime(
        &main_with("    echo(abs(-9223372036854775807 - 1))"),
        "SFR-E0020",
    );
}

#[test]
fn sort_and_reverse_change_the_array_in_place() {
    assert_run(
        &main_with(
            "    mut xs := [3, 1, 2]
    sort(&mut xs)
    echo(xs)
    reverse(&mut xs)
    echo(xs)
    mut words := [\"pear\", \"apple\", \"fig\"]
    sort(&mut words)
    echo(words)",
        ),
        "[1, 2, 3]\n[3, 2, 1]\n[\"apple\", \"fig\", \"pear\"]\n",
    );
}

#[test]
fn string_concatenation_with_plus() {
    assert_run(
        &main_with("    name := \"sar\"\n    echo(name + \"far\" + to_string(1))"),
        "sarfar1\n",
    );
    assert_static(&main_with("    echo(\"a\" + 1)"), "SFR-E0008");
}

#[test]
fn bad_arguments() {
    assert_runtime(&main_with("    echo(split(\"abc\", \"\"))"), "SFR-E0047");
    assert_runtime(
        &main_with("    echo(replace(\"abc\", \"\", \"x\"))"),
        "SFR-E0047",
    );
    assert_static(&main_with("    echo(split(1, \",\"))"), "SFR-E0008");
    assert_static(&main_with("    echo(join([1, 2], \",\"))"), "SFR-E0008");
    assert_static(
        &main_with("    xs := [true]\n    sort(&mut xs)"),
        "SFR-E0008",
    );
    assert_static(&main_with("    xs := [1]\n    sort(&mut xs)"), "SFR-E0033");
    assert_static(&main_with("    mut xs := [1]\n    sort(xs)"), "SFR-E0008");
    assert_static(&main_with("    echo(trim(\"a\", \"b\"))"), "SFR-E0009");
}

#[test]
fn a_function_named_trim_is_refused() {
    // Until v0.73 a function of the program took a built-in's name. Since
    // v0.74 those names are reserved for the built-ins (SFR-E0007), so that a
    // contract clause that calls one means the built-in whatever the program
    // declares; the fix names the built-in and a free name.
    for (source, names) in [
        (
            "trim(s: string) -> string {\n    return \"mine\"\n}\n\nmain {\n    echo(trim(\" x \"))\n}\n",
            &[("trim", "a built-in function")][..],
        ),
    ] {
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
                    format!("`{name}` is {what}, and a program cannot declare a function of that name"),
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

#[test]
fn any_string_expression_can_start_a_concatenation() {
    assert_run(
        "\
struct User {
    name: string
}

greet(u: &User) -> string {
    return u.name + \"!\"
}

main {
    u := User(name: \"ada\")
    words := [\"x\", \"y\"]
    echo(greet(&u) + words[1] + upper(u.name))
}
",
        "ada!yADA\n",
    );
}
