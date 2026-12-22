//! v0.81: the errors AI-written programs still make. Six shapes that
//! first attempts at accounting tasks kept writing. Where nothing unsound
//! is behind one it is accepted, and next to each accepted program sits a
//! twin that is really wrong and is still refused. Where a rule stands, its
//! fix names the edit: every such fix is pasted back here, and the program
//! that comes out is run and its result compared.

use sarfarc::{
    check_source, definition_at, format_source, references_at, rename_at, render_human, run_source,
    type_at, Diagnostic,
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

fn diagnostics(src: &str) -> Vec<Diagnostic> {
    let report = check_source("test.sfr", src);
    if !report.diagnostics.is_empty() {
        let executed = run_source("test.sfr", src);
        assert!(!executed.ok && executed.stdout.is_empty(), "{src}");
    }
    report.diagnostics
}

fn ids(src: &str) -> Vec<String> {
    diagnostics(src).into_iter().map(|d| d.id).collect()
}

/// The only diagnostic of `src`, which must have `id`.
fn only(src: &str, id: &str) -> Diagnostic {
    let mut found = diagnostics(src);
    assert_eq!(
        found.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(),
        [id],
        "{}\n{src}",
        render_human(&found)
    );
    found.remove(0)
}

fn fix(d: &Diagnostic) -> &str {
    d.suggested_fix.as_deref().unwrap_or("")
}

/// The code between backquotes in `text`, in order.
fn quoted(text: &str) -> Vec<&str> {
    text.split('`').skip(1).step_by(2).collect()
}

fn line(src: &str, number: usize) -> &str {
    src.lines().nth(number - 1).unwrap()
}

fn with_line(src: &str, number: usize, text: &str) -> String {
    let mut lines: Vec<&str> = src.lines().collect();
    lines[number - 1] = text;
    lines.join("\n") + "\n"
}

/// `text` with the name `name` replaced where it stands alone.
fn replace_name(text: &str, name: &str, new: &str) -> String {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(name) {
        let (before, after) = (&rest[..at], &rest[at + name.len()..]);
        out.push_str(before);
        let alone = !word(out.chars().last()) && !word(after.chars().next());
        out.push_str(if alone { new } else { name });
        rest = after;
    }
    out + rest
}

/// `src` with every declaration that `fix` says to write on a line.
fn paste_declarations(src: &str, fix: &str) -> String {
    let mut out = src.to_string();
    let mut pasted = 0;
    for part in fix.split("on line ").skip(1) {
        // "is declared on line 2" names a line and writes nothing on it.
        let Some((number, rest)) = part.split_once(" write ") else {
            continue;
        };
        let number: usize = number.parse().expect("a line number");
        let old = line(&out, number);
        let indent = &old[..old.len() - old.trim_start().len()];
        let new = quoted(rest)[0];
        let tail = if old.ends_with('{') && !new.ends_with('{') {
            " {"
        } else {
            ""
        };
        let new = format!("{indent}{new}{tail}");
        out = with_line(&out, number, &new);
        pasted += 1;
    }
    assert!(pasted > 0, "nothing to paste in: {fix}");
    out
}

/// `src` with the clone that `fix` puts on an earlier line, or at `d`.
fn paste_clone(src: &str, d: &Diagnostic) -> String {
    let fix = fix(d);
    let new = quoted(fix)
        .into_iter()
        .find(|q| q.starts_with("clone("))
        .unwrap_or_else(|| panic!("no clone in: {fix}"));
    let name = &new["clone(".len()..new.len() - 1];
    let mut numbers: Vec<usize> = fix
        .split("on line ")
        .skip(1)
        .map(|part| {
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().unwrap()
        })
        .collect();
    if numbers.is_empty() {
        numbers.push(d.span.start.line as usize);
    }
    let mut out = src.to_string();
    for number in numbers {
        let new = replace_name(line(&out, number), name, new);
        out = with_line(&out, number, &new);
    }
    out
}

/// Line and column (1-based) of the `nth` occurrence of `needle`.
fn pos_of(src: &str, needle: &str, nth: usize) -> (u32, u32) {
    let index = src.match_indices(needle).nth(nth).expect("found").0;
    let before = &src[..index];
    let line = before.matches('\n').count() as u32 + 1;
    let column = before.rsplit('\n').next().unwrap().chars().count() as u32 + 1;
    (line, column)
}

// ---------------------------------------------------------------------
// 1. A list used again after a function that only reads it.
// ---------------------------------------------------------------------

const SPREAD: &str = r#"spread(total: money[EUR], weights: [decimal]) -> [money[EUR]] {
    mut shares: [money[EUR]] := []
    if len(weights) == 0 {
        return shares
    }
    mut whole := 0d
    for w in &weights {
        whole = whole + w
    }
    for share in allocate(total, weights) {
        shares.push(share)
    }
    return shares
}

main {
    wt := [1d, 2d, 4d]
    freight := spread(money(100.00d, "EUR"), wt)
    storage := spread(money(10.00d, "EUR"), wt)
    echo(freight)
    echo(storage)
}
"#;

const SPREAD_OUT: &str = "[EUR 14.29, EUR 28.57, EUR 57.14]\n[EUR 1.43, EUR 2.86, EUR 5.71]\n";

#[test]
fn a_list_a_helper_only_reads_is_fixed_in_the_helpers_declaration() {
    let d = only(SPREAD, "SFR-E0028");
    assert_eq!(
        fix(&d),
        "`spread` only reads `wt`, so let it be borrowed: on line 1 write `spread(total: money[EUR], weights: &[decimal]) -> [money[EUR]]`. The calls stay as they are: each lends `wt`."
    );
    let pasted = paste_declarations(SPREAD, fix(&d));
    assert_run(&pasted, SPREAD_OUT);
    // The same amounts as with a copy.
    let cloned = SPREAD.replacen("\"EUR\"), wt)", "\"EUR\"), clone(wt))", 1);
    assert_run(&cloned, SPREAD_OUT);
}

#[test]
fn every_parameter_and_every_function_behind_the_errors_is_named_once() {
    let src = "\
lens(xs: [int], ys: [int]) -> int {
    return len(xs) + len(ys)
}

add(xs: [int]) -> int {
    return sum(xs)
}

main {
    a := [1, 2]
    b := [3]
    echo(lens(a, b))
    echo(add(a))
    echo(add(a))
    echo(add(b))
}
";
    let found = diagnostics(src);
    assert_eq!(found.len(), 3, "{}", render_human(&found));
    let both = "on line 1 write `lens(xs: &[int], ys: &[int]) -> int`";
    assert!(fix(&found[0]).contains(both), "{}", fix(&found[0]));
    assert!(fix(&found[2]).contains(both), "{}", fix(&found[2]));
    // The third use of `a` comes after a move by each function.
    assert!(
        fix(&found[1])
            .starts_with("`lens` and `add` only read `a`, so let it be borrowed: on line 1 write"),
        "{}",
        fix(&found[1])
    );
    // Pasting all of them gives a program that runs.
    let mut pasted = src.to_string();
    for d in &found {
        pasted = paste_declarations(&pasted, fix(d));
    }
    assert_run(&pasted, "3\n3\n3\n3\n");
}

#[test]
fn methods_generic_functions_and_moves_in_a_loop_too() {
    for (src, declared, out) in [
        (
            "struct Order {\n    items: [int]\n}\n\nimpl Order {\n    total(self: Order) -> int {\n        return sum(self.items)\n    }\n}\n\nmain {\n    o := Order(items: [1, 2])\n    echo(o.total())\n    echo(o.total())\n}\n",
            "on line 6 write `total(self: &Order) -> int`",
            "3\n3\n",
        ),
        (
            "size[T](xs: [T]) -> int {\n    return len(xs)\n}\n\nmain {\n    a := [true]\n    echo(size(a))\n    echo(size(a))\n}\n",
            "on line 1 write `size[T](xs: &[T]) -> int`",
            "1\n1\n",
        ),
        (
            "pub size(xs: [int]) -> int {\n    return len(xs)\n}\n\nmain {\n    a := [1]\n    for i in 0..2 {\n        echo(size(a) + i)\n    }\n}\n",
            "on line 1 write `pub size(xs: &[int]) -> int`",
            "1\n2\n",
        ),
        (
            "show(xs: [int]) {\n    echo(xs)\n}\n\nmain {\n    a := [1]\n    if len(a) > 0 {\n        show(a)\n    }\n    show(a)\n}\n",
            "on line 1 write `show(xs: &[int])`",
            "[1]\n[1]\n",
        ),
    ] {
        let found = diagnostics(src);
        assert_eq!(found.len(), 1, "{}", render_human(&found));
        assert!(fix(&found[0]).contains(declared), "{}", fix(&found[0]));
        assert_run(&paste_declarations(src, fix(&found[0])), out);
    }
}

/// Programs where declaring the parameter a borrow would not compile, or
/// where nothing in this file could be changed: the fix is a copy.
#[test]
fn a_borrow_is_not_offered_where_it_would_not_compile() {
    for (src, out) in [
        // The function keeps the list.
        (
            "keep(xs: [int]) -> [int] {\n    return xs\n}\n\nmain {\n    a := [1]\n    b := keep(a)\n    echo(a)\n    echo(b)\n}\n",
            "[1]\n[1]\n",
        ),
        // It stores it in a struct.
        (
            "struct Box {\n    xs: [int]\n}\n\nput(xs: [int]) -> Box {\n    return Box(xs: xs)\n}\n\nmain {\n    a := [1]\n    b := put(a)\n    echo(a)\n    echo(b)\n}\n",
            "[1]\nBox(xs: [1])\n",
        ),
        // Another call passes a value with no name, which cannot be lent.
        (
            "size(xs: [int]) -> int {\n    return len(xs)\n}\n\nmain {\n    a := [1]\n    n := size(a)\n    echo(size([1, 2]) + n)\n    echo(a)\n}\n",
            "3\n[1]\n",
        ),
        // The body changes a copy of its own.
        (
            "more(xs: [int]) -> int {\n    mut ys := xs\n    ys.push(1)\n    return len(ys)\n}\n\nmain {\n    a := [1]\n    n := more(a)\n    echo(n)\n    echo(a)\n}\n",
            "2\n[1]\n",
        ),
        // A closure in the body takes it.
        (
            "make(xs: [int]) -> int {\n    f := fn() { len(xs) }\n    return f()\n}\n\nmain {\n    a := [1]\n    n := make(a)\n    echo(n)\n    echo(a)\n}\n",
            "1\n[1]\n",
        ),
        // The trait says how the method takes its value.
        (
            "trait Sized {\n    size(self: Self) -> int\n}\n\nstruct Bag {\n    xs: [int]\n}\n\nimpl Sized for Bag {\n    size(self: Bag) -> int {\n        return len(self.xs)\n    }\n}\n\nmain {\n    b := Bag(xs: [1])\n    n := b.size()\n    echo(n)\n    echo(b)\n}\n",
            "1\nBag(xs: [1])\n",
        ),
        // One of two branches moves it for good.
        (
            "keep(xs: [int]) -> [int] {\n    return xs\n}\n\nsize(xs: [int]) -> int {\n    return len(xs)\n}\n\nmain {\n    a := [1]\n    if len(a) > 0 {\n        echo(size(a))\n    } else {\n        echo(keep(a))\n    }\n    echo(a)\n}\n",
            "1\n[1]\n",
        ),
    ] {
        let d = only(src, "SFR-E0028");
        assert!(!fix(&d).contains("borrowed"), "{}", fix(&d));
        assert_run(&paste_clone(src, &d), out);
    }
}

#[test]
fn a_move_that_a_new_value_made_good_is_not_blamed() {
    let src = "\
keep(xs: [int]) -> [int] {
    return xs
}

size(xs: [int]) -> int {
    return len(xs)
}

main {
    mut a := [1]
    if len(a) > 0 {
        echo(keep(a))
        a = [2]
    } else {
        echo(size(a))
    }
    echo(a)
}
";
    let d = only(src, "SFR-E0028");
    assert!(fix(&d).starts_with("`size` only reads `a`"), "{}", fix(&d));
    assert_run(&paste_declarations(src, fix(&d)), "[1]\n[2]\n");
}

#[test]
fn a_struct_or_a_list_moved_into_a_value_in_a_loop_is_copied_there() {
    let src = "\
struct Payment {
    payee: string,
    items: [int]
}

main {
    mut payments: [Payment] := []
    items := [1, 2]
    for payee in [\"a\", \"b\"] {
        payments.push(Payment(payee: payee, items: items))
    }
    echo(payments)
}
";
    let d = only(src, "SFR-E0030");
    assert_eq!(
        fix(&d),
        "Write `clone(items)` here in place of `items`: each round then moves a copy, and `items` stays."
    );
    // `items:` before it is the field's name.
    let pasted = src.replace("items: items)", "items: clone(items))");
    assert_run(
        &pasted,
        "[Payment(payee: \"a\", items: [1, 2]), Payment(payee: \"b\", items: [1, 2])]\n",
    );
}

#[test]
fn a_closure_gets_a_copy_with_a_free_name() {
    let src = "\
main {
    xs := [1, 2]
    xs_copy := 7
    f := fn() { len(xs) }
    echo(len(xs) + f() + xs_copy)
}
";
    let d = only(src, "SFR-E0028");
    assert_eq!(
        fix(&d),
        "The closure takes `xs` with it. Give it a copy: write `xs_copy_ := clone(xs)` before the closure on line 4, and use `xs_copy_` in the closure."
    );
    let pasted = src.replace(
        "    f := fn() { len(xs) }",
        "    xs_copy_ := clone(xs)\n    f := fn() { len(xs_copy_) }",
    );
    assert_run(&pasted, "11\n");
    let in_loop = "\
main {
    xs := [1, 2]
    for i in 0..2 {
        f := fn() { len(xs) }
        echo(f() + i)
    }
}
";
    let d = only(in_loop, "SFR-E0030");
    assert!(
        fix(&d).contains("write `xs_copy := clone(xs)` inside the loop, before the closure"),
        "{}",
        fix(&d)
    );
}

#[test]
fn a_function_of_another_file_is_not_told_to_change() {
    let dir = std::env::temp_dir().join(format!("sarfar-first-try-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "size(xs: [int]) -> int {\n    return len(xs)\n}\n",
    )
    .unwrap();
    let main = dir.join("main.sfr");
    std::fs::write(
        &main,
        "import \"lib.sfr\"\n\nmain {\n    a := [1]\n    n := size(a)\n    echo(n)\n    echo(a)\n}\n",
    )
    .unwrap();
    let text = std::fs::read_to_string(&main).unwrap();
    let report = check_source(main.to_str().unwrap(), &text);
    std::fs::remove_file(dir.join("lib.sfr")).unwrap();
    std::fs::remove_file(&main).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(
        fix(&report.diagnostics[0]),
        "`a` is moved on line 5. Write `clone(a)` there in place of `a`: a copy is moved, and `a` stays."
    );
}

/// Review of v0.81: two edits of which one needs the other are written
/// together, and an edit in another file is never named by its line.
#[test]
fn edits_that_depend_on_each_other_are_written_together() {
    let src = "f(v: [int]) -> int {\n    return len(v)\n}\n\ng(w: [int]) -> int {\n    return f(w)\n}\n\nmain {\n    a := [1]\n    echo(f(a))\n    echo(a)\n    b := [2]\n    echo(g(b))\n    echo(b)\n}\n";
    let found = diagnostics(src);
    assert_eq!(found.len(), 2);
    assert_eq!(
        fix(&found[1]),
        "`g` only reads `b`, so let it be borrowed: on line 5 write `g(w: &[int]) -> int`. That needs `f` declared the same way: on line 1 write `f(v: &[int]) -> int`. The calls stay as they are: each lends `b`."
    );
    // The first alone leaves only the second error, and the second alone
    // leaves none.
    let first = paste_declarations(src, fix(&found[0]));
    assert_eq!(ids(&first), ["SFR-E0028"]);
    assert_run(&paste_declarations(src, fix(&found[1])), "1\n[1]\n1\n[2]\n");
}

/// Two files with the same error: each fix names lines of its own file.
#[test]
fn a_fix_never_names_a_line_of_another_file() {
    let dir = std::env::temp_dir().join(format!("sarfar-two-files-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("lib.sfr"),
        "look(v: [int]) -> int {\n    return len(v)\n}\n\nuse_it() {\n    a := [1]\n    echo(look(a))\n    echo(a)\n}\n",
    )
    .unwrap();
    let main = "import \"lib.sfr\"\n\nmain {\n    b := [1]\n    echo(look(b))\n    echo(b)\n    use_it()\n}\n";
    let path = dir.join("main.sfr");
    std::fs::write(&path, main).unwrap();
    let report = check_source(path.to_str().unwrap(), main);
    std::fs::remove_file(dir.join("lib.sfr")).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    assert_eq!(report.diagnostics.len(), 2);
    for d in &report.diagnostics {
        if d.file.ends_with("lib.sfr") {
            assert!(
                fix(d).contains("on line 1 write `look(v: &[int]) -> int`"),
                "{}",
                fix(d)
            );
        } else {
            assert_eq!(
                fix(d),
                "`b` is moved on line 5. Write `clone(b)` there in place of `b`: a copy is moved, and `b` stays."
            );
        }
    }
}

/// Trying the edits is bounded by the size of the program, counted, so the
/// fixes are the same on every machine.
#[test]
fn trying_the_edits_is_bounded() {
    let program = |functions: usize, extra: &str, literal: bool| {
        let mut src = String::new();
        for i in 0..functions {
            src.push_str(&format!(
                "size{i}(xs: [int]) -> int {{\n    return len(xs)\n}}\n\n"
            ));
        }
        src.push_str("main {\n");
        for i in 0..functions {
            src.push_str(&format!(
                "    a{i} := [1]\n    echo(size{i}(a{i}))\n    echo(a{i})\n"
            ));
        }
        if literal {
            // `size0` cannot take a borrow: this value has no name.
            src.push_str("    echo(size0([1]))\n");
        }
        src + extra + "}\n"
    };
    // All together, in one trial.
    let found = diagnostics(&program(40, "", false));
    assert_eq!(found.len(), 40);
    for (i, d) in found.iter().enumerate() {
        assert!(
            fix(d).contains(&format!("write `size{i}(xs: &[int]) -> int`")),
            "{}",
            fix(d)
        );
    }
    // One that fails is left out, and the others are tried one by one.
    let found = diagnostics(&program(3, "", true));
    assert!(fix(&found[0]).contains("Write `clone(a0)` there"));
    assert!(fix(&found[1]).contains("write `size1(xs: &[int]) -> int`"));
    assert!(fix(&found[2]).contains("write `size2(xs: &[int]) -> int`"));
    // In a large body there is one trial.
    let long = "    echo(1 + 2 + 3)\n".repeat(8_000);
    let found = diagnostics(&program(3, &long, false));
    assert!(fix(&found[2]).contains("write `size2(xs: &[int]) -> int`"));
    let found = diagnostics(&program(3, &long, true));
    assert!(found.iter().all(|d| fix(d).contains("Write `clone(")));
    // What is not touched costs nothing: the errors of a small function
    // beside a large one.
    let beside = format!("{SPREAD}\nlarge() {{\n{long}}}\n");
    let d = only(&beside, "SFR-E0028");
    assert!(fix(&d).contains("on line 1 write"), "{}", fix(&d));
}

// ---------------------------------------------------------------------
// 2. `Some(d)`: a lone name in a variant with one field.
// ---------------------------------------------------------------------

const SHAPES: &str = "\
enum Shape {
    Circle(radius: int),
    Rect(w: int, h: int),
    Empty
}

enum State {
    Pending,
    Paid(on: int)
}

";

fn shapes(body: &str) -> String {
    format!("{SHAPES}main {{\n{body}}}\n")
}

#[test]
fn a_lone_name_binds_the_one_field() {
    assert_run(
        &shapes(
            "    due: Option[date] := Option.Some(value: date(2026, 1, 31))
    match due {
        Some(d) { echo(year(d)) }
        None { echo(\"none\") }
    }
    for s in [Shape.Circle(radius: 3), Shape.Circle(radius: 1), Shape.Rect(w: 2, h: 5), Shape.Empty] {
        text := match s {
            Circle(r) if r > 2 { \"big {r}\" }
            Circle(_) { \"small\" }
            Rect(w, h) { to_string(w * h) }
            Empty { \"-\" }
        }
        echo(text)
    }
    r: Result[int, string] := Result.Err(error: \"no\")
    match r {
        Ok(n) { echo(n) }
        Err(why) { echo(why) }
    }
    match due {
        whole @ Some(d) { echo(\"{whole} {d}\") }
        None { }
    }
    match (due, 2) {
        (Some(value: d), n) if n > 1 { echo(d) }
        else { }
    }
",
        ),
        "2026\nbig 3\nsmall\n10\n-\nno\nOption.Some(value: 2026-01-31) 2026-01-31\n2026-01-31\n",
    );
}

#[test]
fn it_works_nested_in_or_patterns_and_in_for_and_let() {
    assert_run(
        "\
enum Move {
    In(amount: int),
    Out(sum: int),
    Fee(of: Option[int])
}

enum Cents {
    Cents(amount: int)
}

signed(m: Move) -> int {
    return match m {
        In(a) | Out(a) if a < 0 { 0 }
        In(a) { a }
        Out(a) { -a }
        Fee(of: Some(f)) { -f }
        Fee(None) { 0 }
    }
}

main {
    for m in [Move.In(amount: 5), Move.Out(sum: 3), Move.Out(sum: -3), Move.Fee(of: Option.Some(value: 2)), Move.Fee(of: Option.None)] {
        echo(signed(m))
    }
    for Cents(c) in [Cents.Cents(amount: 7)] {
        echo(c)
    }
    Cents(k) := Cents.Cents(amount: 9)
    Cents(_) := Cents.Cents(amount: 8)
    echo(k)
}
",
        "5\n-3\n0\n-2\n0\n7\n9\n",
    );
}

/// `Some(None)` is `Some(value: None)`: a test for the variant, which does
/// not cover the others.
#[test]
fn a_variant_without_fields_is_tested_for_not_bound() {
    let nested = |arms: &str| {
        format!(
            "main {{\n    o: Option[Option[int]] := Option.Some(value: Option.Some(value: 1))\n    match o {{\n{arms}    }}\n}}\n"
        )
    };
    assert_run(
        &nested("        Some(None) { echo(\"inner\") }\n        Some(d) { echo(d) }\n        None { echo(\"none\") }\n"),
        "Option.Some(value: 1)\n",
    );
    assert_eq!(
        ids(&nested(
            "        Some(None) { echo(\"inner\") }\n        None { echo(\"none\") }\n"
        )),
        ["SFR-E0044"]
    );
    // In `for` and `:=` the pattern must match every value.
    assert_eq!(
        ids("enum Box {\n    Box(of: Option[int])\n}\n\nmain {\n    Box(None) := Box.Box(of: Option.Some(value: 1))\n}\n"),
        ["SFR-E0092"]
    );
}

/// Names that read as something else stay errors, each with the pattern to
/// write, which compiles.
#[test]
fn a_name_that_reads_as_something_else_is_refused_with_the_pattern_to_write() {
    let state = "    s := Option.Some(value: State.Paid(on: 3))\n    match s {\n        ARM { echo(1) }\n        else { echo(0) }\n    }\n";
    let int = "    o := Option.Some(value: 3)\n    match o {\n        ARM { echo(1) }\n        else { echo(0) }\n    }\n";
    for (body, arm, write, out) in [
        (state, "Some(Paid)", "Some(value: Paid(on))", "1\n"),
        (state, "Some(Pendng)", "Some(value: Pending)", "0\n"),
        (int, "Some(LIMIT)", "Some(value) if value == LIMIT", "0\n"),
        (int, "Some(None)", "Some(value)", "1\n"),
        (int, "Some(Circle)", "Some(value)", "1\n"),
        (int, "Some(Amount)", "Some(value)", "1\n"),
        (int, "Some(d: x)", "Some(value: x)", "1\n"),
    ] {
        let program =
            |arm: &str| format!("const LIMIT := 5\n\n{}", shapes(&body.replace("ARM", arm)));
        let d = only(&program(arm), "SFR-E0043");
        assert!(quoted(fix(&d)).contains(&write), "{arm}: {}", fix(&d));
        assert_run(&program(write), out);
    }
}

/// Review of v0.81: `Some(approved)` beside a parameter `approved` took
/// every value and read as a test for one.
#[test]
fn a_name_already_in_scope_does_not_stand_alone() {
    let pay = |arm: &str| {
        format!("decide(code: Option[string], approved: string) -> string {{\n    return match code {{\n        {arm} {{ \"PAY\" }}\n        else {{ \"hold\" }}\n    }}\n}}\n\nmain {{\n    echo(decide(Option.Some(value: \"X\"), \"A\"))\n    echo(decide(Option.Some(value: \"A\"), \"A\"))\n}}\n")
    };
    let d = only(&pay("Some(approved)"), "SFR-E0043");
    assert_eq!(
        fix(&d),
        "To test for the value of `approved`, compare it in the arm's guard: `Some(value) if value == approved`. To bind the field under this name on purpose, hiding the other one: `Some(value: approved)`."
    );
    assert_run(&pay("Some(value) if value == approved"), "hold\nPAY\n");
    assert_run(&pay("Some(value: approved)"), "PAY\nPAY\n");
    // Where the field's own name is taken, the guard's name is a free one.
    let taken = |arm: &str| {
        format!("main {{\n    value := 7\n    want := 2\n    match Option.Some(value: 2) {{\n        {arm} {{ echo(value) }}\n        else {{ echo(0) }}\n    }}\n}}\n")
    };
    let d = only(&taken("Some(want)"), "SFR-E0043");
    let write = "Some(value: value2) if value2 == want";
    assert!(quoted(fix(&d)).contains(&write), "{}", fix(&d));
    assert_run(&taken(write), "7\n");

    let enums = "enum Move {\n    In(amount: int),\n    Out(sum: int),\n    Fee(of: Option[int])\n}\n\nenum Cents {\n    Cents(amount: int)\n}\n\nconst floor_of := 3\n\n";
    let one = "SFR-E0043";
    for (body, count) in [
        // Nested, an or-pattern, after `@`, a constant, a loop variable.
        ("n := 1\n    match Move.In(amount: 2) {\n        Fee(of: Some(n)) { }\n        else { }\n    }", 1),
        ("n := 1\n    match Move.In(amount: 2) {\n        In(n) | Out(n) { }\n        else { }\n    }", 2),
        ("n := 1\n    match Option.Some(value: 2) {\n        all @ Some(n) { }\n        else { }\n    }", 1),
        ("match Option.Some(value: 2) {\n        Some(floor_of) { }\n        else { }\n    }", 1),
        ("for n in 0..2 {\n        match Option.Some(value: 2) {\n            Some(n) { }\n            else { }\n        }\n    }", 1),
        // In a closure, around it or its own parameter.
        ("n := 1\n    f := fn(o: Option[int]) -> int { match o { Some(n) { n } else { 0 } } }", 1),
        ("f := fn(o: Option[int], n: int) -> int { match o { Some(n) { n } else { 0 } } }", 1),
        // A name an outer arm binds is in scope in its body.
        ("match Option.Some(value: 2) {\n        Some(d) {\n            match Option.Some(value: 3) {\n                Some(d) { }\n                else { }\n            }\n        }\n        else { }\n    }", 1),
        // `for` and `:=`.
        ("n := 1\n    for Cents(n) in [Cents.Cents(amount: 1)] { }", 1),
        ("n := 1\n    if true {\n        Cents(n) := Cents.Cents(amount: 1)\n    }", 1),
    ] {
        let src = format!("{enums}main {{\n    {body}\n}}\n");
        assert_eq!(ids(&src), vec![one; count], "{body}");
    }
    // A name an earlier arm, match, loop, or block bound is not in scope.
    assert_run(
        &format!("{enums}main {{\n    for m in [Move.In(amount: 1), Move.Out(sum: 2)] {{\n        match m {{\n            In(d) {{ echo(d) }}\n            Out(d) {{ echo(d) }}\n            else {{ }}\n        }}\n        match m {{\n            In(d) {{ echo(d) }}\n            else {{ }}\n        }}\n    }}\n    for d in 0..1 {{ }}\n    if true {{\n        d := 1\n        echo(d)\n    }}\n    Cents(d) := Cents.Cents(amount: 9)\n    echo(d)\n}}\n"),
        "1\n1\n2\n1\n9\n",
    );
    // Declared after the match, too.
    assert_run("main {\n    match Option.Some(value: 1) {\n        Some(d) { echo(d) }\n        None { }\n    }\n    d := 2\n    echo(d)\n}\n", "1\n2\n");
}

/// Rename does not make the pattern the rule refuses.
#[test]
fn a_rename_never_makes_a_lone_name_hide_another() {
    let src = "f(o: Option[int], limit: int) -> int {\n    return match o {\n        Some(d) { d + limit }\n        None { limit }\n    }\n}\n\nmain {\n    echo(f(Option.Some(value: 1), 2))\n}\n";
    let rename = |needle: &str, offset: u32, new: &str| {
        let (line, column) = pos_of(src, needle, 0);
        rename_at("test.sfr", src, line, column + offset, new, &[])
    };
    assert!(rename("limit: int", 0, "d").is_err());
    assert!(rename("Some(d)", 5, "limit").is_err());
    assert!(rename("Some(d)", 5, "due").is_ok());
    // A parameter the arm does not read.
    let unused = src.replace("d + limit", "d");
    let (line, column) = pos_of(&unused, "limit: int", 0);
    assert!(rename_at("test.sfr", &unused, line, column, "d", &[]).is_err());
}

/// `raduis` for `radius`, where the arm then computes with another
/// `radius`: a wrong result, not an undefined name.
#[test]
fn a_mistyped_field_name_does_not_let_another_binding_in() {
    let area = |arm: &str| {
        format!(
            "{SHAPES}area(radius: int, s: Shape) -> int {{\n    return match s {{\n        {arm}\n        else {{ 0 }}\n    }}\n}}\n\nmain {{\n    echo(area(100, Shape.Circle(radius: 2)))\n}}\n"
        )
    };
    let d = only(&area("Circle(raduis) { radius * radius }"), "SFR-E0043");
    assert!(
        fix(&d).starts_with("Write the field's name, `Circle(radius)`."),
        "{}",
        fix(&d)
    );
    assert_run(&area("Circle(radius) { radius * radius }"), "4\n");
    // A guard is part of the arm.
    assert_eq!(
        ids(&area("Circle(raduis) if radius > 1 { 1 }")),
        ["SFR-E0043"]
    );
    // The name is used: it was meant.
    assert_run(&area("Circle(raduis) { raduis * radius }"), "200\n");
    // Nothing outside has the field's name: the use is undefined.
    assert_eq!(
        ids(&shapes(
            "    match Shape.Circle(radius: 2) {\n        Circle(raduis) { echo(radius) }\n        else { }\n    }\n"
        )),
        ["SFR-E0006"]
    );
    // In `for` and `:=` the rest of the block is not looked at.
    assert_eq!(
        ids("enum Cents {\n    Cents(amount: int)\n}\n\nmain {\n    amount := 1\n    Cents(amuont) := Cents.Cents(amount: 2)\n    echo(amount)\n}\n"),
        ["SFR-E0043"]
    );
}

#[test]
fn variants_with_two_fields_and_structs_still_name_their_fields() {
    for arms in [
        "Rect(a) { echo(a) }",
        "Rect(a, b) { echo(a) }",
        "Rect(w, b) { echo(w) }",
        "Rect(_) { echo(1) }",
    ] {
        let src = shapes(&format!(
            "    match Shape.Empty {{\n        {arms}\n        else {{ }}\n    }}\n"
        ));
        assert!(ids(&src).iter().all(|id| id == "SFR-E0043"), "{arms}");
        assert!(!ids(&src).is_empty(), "{arms}");
    }
    let point = "struct P {\n    x: int\n}\n\nmain {\n    match P(x: 1) {\n        P(a) { echo(a) }\n    }\n}\n";
    assert_eq!(ids(point), ["SFR-E0043"]);
    // Two names for one field: a pair is taken apart, anything else is not.
    let pair = "main {\n    o := Option.Some(value: (1, 2))\n    match o {\n        Some(a, b) { echo(a) }\n        None { }\n    }\n}\n";
    let found = diagnostics(pair);
    assert!(
        fix(&found[0]).contains("Write `Some(value: (a, b))`."),
        "{}",
        fix(&found[0])
    );
    assert_run(&pair.replace("Some(a, b)", "Some(value: (a, b))"), "1\n");
}

#[test]
fn a_pattern_that_needs_its_fields_name_is_one_error_with_the_pattern() {
    for (written, write) in [
        ("Some((a, b))", "Some(value: (a, b))"),
        ("Some((1, _))", "Some(value: (1, _))"),
    ] {
        let src = |arm: &str| {
            format!("main {{\n    o := Option.Some(value: (1, 2))\n    match o {{\n        {arm} {{ echo(1) }}\n        else {{ }}\n    }}\n}}\n")
        };
        let d = only(&src(written), "SFR-E0005");
        assert_eq!(quoted(fix(&d)), [write]);
        assert_run(&src(write), "1\n");
    }
    for (written, write) in [
        ("Some(3)", "Some(value: 3)"),
        ("Some(-1 | 3)", "Some(value: -1 | 3)"),
        ("Some(1..=9)", "Some(value: 1..=9)"),
        ("Some(..=9)", "Some(value: ..=9)"),
        ("Some(n @ 1..=9)", "Some(value: n @ 1..=9)"),
    ] {
        let src = |arm: &str| {
            format!("main {{\n    o := Option.Some(value: 3)\n    match o {{\n        {arm} {{ echo(1) }}\n        else {{ }}\n    }}\n}}\n")
        };
        let d = only(&src(written), "SFR-E0005");
        assert_eq!(quoted(fix(&d)), [write]);
        assert_run(&src(write), "1\n");
    }
}

#[test]
fn arms_with_a_lone_name_are_covered_and_repeated_like_any_other() {
    assert_eq!(
        ids("main {\n    match Option.Some(value: 1) {\n        Some(d) { echo(d) }\n    }\n}\n"),
        ["SFR-E0044"]
    );
    assert_eq!(
        ids("main {\n    match Option.Some(value: 1) {\n        Some(d) { echo(d) }\n        Some(value) { echo(value) }\n        None { }\n    }\n}\n"),
        ["SFR-E0043"]
    );
    assert_eq!(
        ids("main {\n    match Option.Some(value: 1) {\n        Some(d) if d > 1 { echo(d) }\n        None { }\n    }\n}\n"),
        ["SFR-E0044"]
    );
}

/// An arm with an error does not also leave its variant "not covered".
#[test]
fn a_wrong_pattern_is_not_reported_as_a_missing_one() {
    for arm in ["Some(Big) { }", "Some(value: Big()) { }", "Some(a, b) { }"] {
        let src = format!("f(o: Option[int]) -> int {{\n    match o {{\n        {} {{ return 1 }}\n        None {{ return 0 }}\n    }}\n}}\n\nmain {{\n}}\n", arm.trim_end_matches(" { }"));
        let found = ids(&src);
        assert!(found.iter().all(|id| id == "SFR-E0043"), "{arm}: {found:?}");
    }
    // A match that is only incomplete still is.
    assert_eq!(
        ids("main {\n    match Option.Some(value: 1) {\n        Some(d) { echo(d) }\n    }\n}\n"),
        ["SFR-E0044"]
    );
}

#[test]
fn a_secret_bound_by_a_lone_name_stays_a_secret() {
    let src = |body: &str| {
        format!("main {{\n    o := Option.Some(value: secret(\"DE89370400440532013000\"))\n    match o {{\n        Some(s) {{ {body} }}\n        None {{ }}\n    }}\n}}\n")
    };
    assert_run(&src("echo(mask(s, 4))"), "****3000\n");
    for body in [
        "echo(s)",
        "echo(\"{s}\")",
        "echo(\"iban \" + s)",
        "echo(len(s))",
    ] {
        assert_eq!(ids(&src(body)), ["SFR-E0117"], "{body}");
    }
}

#[test]
fn what_a_lone_name_binds_moves_and_copies_like_any_binding() {
    // Two owners: the option keeps its list.
    assert_run(
        "take(xs: [int]) -> [int] {\n    return xs\n}\n\nmain {\n    o := Option.Some(value: [1])\n    match o {\n        Some(xs) { echo(take(xs)) }\n        None { }\n    }\n    echo(o)\n}\n",
        "[1]\nOption.Some(value: [1])\n",
    );
    assert_eq!(
        ids("take(xs: [int]) -> [int] {\n    return xs\n}\n\nmain {\n    match Option.Some(value: [1]) {\n        Some(xs) {\n            echo(take(xs))\n            echo(xs)\n        }\n        None { }\n    }\n}\n"),
        ["SFR-E0028"]
    );
    assert_eq!(
        ids("main {\n    match Option.Some(value: 1) {\n        Some(d) { d = 2 }\n        None { }\n    }\n}\n"),
        ["SFR-E0012"]
    );
}

#[test]
fn the_formatter_keeps_a_lone_name_as_written() {
    let src = "\
main {
    match Option.Some(value: 1) {
        Some(d) {
            echo(d)
        }
        Some(_) {
            echo(0)
        }
        None {
        }
    }
    match Option.Some(value: 1) {
        Some(value: d) {
            echo(d)
        }
        else {
        }
    }
}
";
    assert_eq!(format_source("test.sfr", src).unwrap(), src);
    let spaced = src
        .replace("Some(d)", "Some( d )")
        .replace("Some(_)", "Some( _ )");
    assert_eq!(format_source("test.sfr", &spaced).unwrap(), src);
}

#[test]
fn editors_see_a_lone_name_as_the_local_it_binds() {
    let src = shapes(
        "    match Shape.Circle(radius: 2) {
        Circle(r) { echo(r + 1) }
        else { }
    }
    o: Option[Option[int]] := Option.Some(value: Option.None)
    match o {
        Some(None) { }
        else { }
    }
",
    );
    let at = |needle: &str, offset: u32| {
        let (line, column) = pos_of(&src, needle, 0);
        (line, column + offset)
    };
    let (bound, used) = (at("Circle(r)", 7), at("echo(r +", 5));
    for (line, column) in [bound, used] {
        assert_eq!(
            type_at("test.sfr", &src, line, column)
                .map(|(_, ty)| ty)
                .as_deref(),
            Some("int")
        );
        let found = definition_at("test.sfr", &src, line, column).expect("a definition");
        assert_eq!((found.span.start.line, found.span.start.column), bound);
        let refs = references_at("test.sfr", &src, line, column, true, &[]);
        assert_eq!(refs.len(), 2);
        // The local is renamed, in the pattern too, and nothing else.
        let edits = rename_at("test.sfr", &src, line, column, "size", &[]).unwrap();
        assert!(edits.iter().all(|e| e.new_text == "size"), "{edits:?}");
        assert_eq!(edits.len(), 2);
    }
    // The field is renamed where it is declared and built, not here.
    let (line, column) = at("radius: int", 0);
    let edits = rename_at("test.sfr", &src, line, column, "size", &[]).unwrap();
    assert_eq!(edits.len(), 2, "{edits:?}");
    // `Some(None)` names the variant, which the prelude declares.
    let (line, column) = at("Some(None)", 5);
    assert!(definition_at("test.sfr", &src, line, column).is_none());
}

/// In a file reached through an import alias, whose items are kept under
/// the alias's name.
#[test]
fn lone_names_in_an_aliased_file() {
    let dir = std::env::temp_dir().join(format!("sarfar-lone-name-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let lib = |arm: &str| {
        format!("pub enum Kind {{\n    Fee(cents: int),\n    Free\n}}\n\nconst limit := 5\n\nd() -> int {{\n    return 9\n}}\n\npub cost(k: Kind) -> int {{\n    return match k {{\n        {arm}\n        else {{ 0 }}\n    }}\n}}\n")
    };
    let main = "import \"lib.sfr\" as lib\n\nmain {\n    k := lib.Kind.Fee(cents: 3)\n    echo(lib.cost(k))\n    match lib.Kind.Fee(cents: 4) {\n        Fee(d) { echo(d) }\n        Free { }\n    }\n}\n";
    let path = dir.join("main.sfr");
    std::fs::write(&path, main).unwrap();
    let run = |arm: &str| {
        std::fs::write(dir.join("lib.sfr"), lib(arm)).unwrap();
        run_source(path.to_str().unwrap(), main)
    };
    let good = run("Fee(d) { d + limit }");
    let bad = run("Fee(limit) { 1 }");
    std::fs::remove_file(dir.join("lib.sfr")).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    assert!(good.ok, "{}", render_human(&good.diagnostics));
    assert_eq!(good.stdout, "8\n4\n");
    assert_eq!(bad.diagnostics.len(), 1);
    assert_eq!(bad.diagnostics[0].id, "SFR-E0043");
}

// ---------------------------------------------------------------------
// 3. A `&mut` borrow handed on to a built-in that takes one.
// ---------------------------------------------------------------------

#[test]
fn a_mutable_borrow_is_passed_on_to_a_built_in_without_a_second_mut() {
    assert_run(
        "\
struct Book {
    rows: [int],
    seen: Set[int],
    by: Map[string, int]
}

change(rows: &mut [int]) -> int {
    push(rows, 5)
    rows.push(1)
    push(rows, 9)
    sort(rows)
    reverse(rows)
    sort_by(rows, fn(a, b) { a < b })
    rows.sort()
    rows.reverse()
    return pop(rows) + rows.pop()
}

fill(m: &mut Map[string, int], s: &mut Set[int]) {
    m.insert(\"a\", 1)
    m.remove(\"b\")
    s.insert(4)
    s.remove(5)
}

grow(grid: &mut [[int]]) {
    for row in &mut grid {
        push(row, 0)
    }
}

main {
    mut xs := [3]
    echo(change(&mut xs))
    echo(xs)
    r := &mut xs
    push(r, 2)
    sort(r)
    echo(xs)
    mut m := {\"b\": 2}
    mut s := {5}
    fill(&mut m, &mut s)
    echo(m)
    echo(s)
    mut grid := [[1], [2]]
    grow(&mut grid)
    echo(grid)
    f := fn(ys: &mut [int]) { push(ys, 8) }
    f(&mut xs)
    echo(xs)
}
",
        "4\n[9, 5]\n[2, 5, 9]\n{\"a\": 1}\n{4}\n[[1, 0], [2, 0]]\n[2, 5, 9, 8]\n",
    );
}

#[test]
fn a_borrow_passed_on_is_still_exclusive() {
    let f = |body: &str| {
        format!("two(a: &mut [int], b: int) -> int {{\n    return b\n}}\n\nf(rows: &mut [int]) {{\n{body}}}\n\nmain {{\n    mut xs := [1, 2]\n    f(&mut xs)\n    echo(xs)\n}}\n")
    };
    for body in [
        "    push(rows, pop(rows))\n",
        "    rows.push(pop(rows))\n",
        "    push(rows, two(&mut rows, 1))\n",
        "    sort_by(rows, fn(a, b) { len(rows) > 0 })\n",
        "    for x in rows {\n        push(rows, x)\n    }\n",
        "    for x in &mut rows {\n        push(rows, 1)\n    }\n",
    ] {
        let found = ids(&f(body));
        assert!(!found.is_empty(), "{body}");
        assert!(
            found
                .iter()
                .all(|id| id == "SFR-E0035" || id == "SFR-E0060"),
            "{body}: {found:?}"
        );
    }
    // A borrow of the array that is still used afterwards.
    let loan = "main {\n    mut xs := [1]\n    r := &mut xs\n    q := &mut r\n    push(r, 1)\n    push(q, 2)\n}\n";
    assert!(!ids(loan).is_empty());
    let shared = "main {\n    mut xs := [1]\n    r := &mut xs\n    first := &r[0]\n    push(r, 1)\n    echo(first)\n}\n";
    assert!(!ids(shared).is_empty());
    // The argument that reads is evaluated first, as with `&mut rows`.
    assert_run(&f("    push(rows, len(rows))\n"), "[1, 2, 2]\n");
    // A contract clause only reads.
    assert_eq!(
        ids("f(rows: &mut [int]) -> int\n    requires pop(rows) > 0\n{\n    return 1\n}\n\nmain {\n    mut xs := [1]\n    echo(f(&mut xs))\n}\n"),
        ["SFR-E0106"]
    );
}

/// A name a `match` arm binds is a copy, also of a `&mut` value: the fix
/// says to copy it once more, and the pasted program runs.
#[test]
fn a_name_of_an_arm_is_changed_in_a_mut_copy() {
    let src = "h(o: &mut Option[[int]]) {\n    match o {\n        Some(xs) {\n            push(xs, 10)\n            echo(xs)\n        }\n        None { }\n    }\n}\n\nmain {\n    mut o := Option.Some(value: [1])\n    h(&mut o)\n    echo(o)\n}\n";
    let d = only(src, "SFR-E0008");
    assert_eq!(
        fix(&d),
        "`xs` is a copy that cannot change. Write `mut xs2 := clone(xs)` as the first line of the block that line 3 opens, `push(&mut xs2, 10)` here, and `xs2` in place of `xs` in all of it; what `xs` was copied from stays as it is."
    );
    let pasted = src
        .replace(
            "            push(xs, 10)",
            "            mut xs2 := clone(xs)\n            push(&mut xs2, 10)",
        )
        .replace("echo(xs)", "echo(xs2)");
    assert_run(&pasted, "[1, 10]\nOption.Some(value: [1])\n");
}

/// What is not a `&mut` borrow still has to be lent, and the fix is the
/// whole call.
#[test]
fn an_owned_or_shared_array_is_still_lent_by_hand() {
    let owned =
        "main {\n    mut xs := [2, 1]\n    push(xs, len(xs) + 1)\n    sort(xs)\n    echo(xs)\n}\n";
    let found = diagnostics(owned);
    assert_eq!(found.len(), 2);
    assert_eq!(
        fix(&found[0]),
        "Lend the array mutably: `push(&mut xs, len(xs) + 1)`."
    );
    assert_eq!(fix(&found[1]), "Lend the array mutably: `sort(&mut xs)`.");
    assert_run(
        &owned
            .replace("push(xs,", "push(&mut xs,")
            .replace("sort(xs)", "sort(&mut xs)"),
        "[1, 2, 3]\n",
    );
    let fixed = "main {\n    xs := [2]\n    push(xs, 1)\n}\n";
    let d = only(fixed, "SFR-E0008");
    assert_eq!(
        fix(&d),
        "Lend the array mutably: `push(&mut xs, 1)`. Declare it with `mut`: on line 2 write `mut xs := [2]`."
    );
    let shared = "f(rows: &[int]) {\n    push(rows, 1)\n}\n\nmain {\n    f([1])\n}\n";
    let d = &diagnostics(shared)[0];
    assert_eq!(
        fix(d),
        "`rows` is lent to be read only. Declare it as `rows: &mut [int]`, pass `&mut` where the function is called, and write `push(&mut rows, 1)`."
    );
    // A function of the program still wants the `&mut` written.
    assert_eq!(
        ids("g(rows: &mut [int]) {\n    push(rows, 1)\n}\n\nf(rows: &mut [int]) {\n    g(rows)\n}\n\nmain {\n    mut xs := [1]\n    f(&mut xs)\n}\n"),
        ["SFR-E0008"]
    );
}

// ---------------------------------------------------------------------
// 4. Reading an `Option` of a copied type through a borrow.
// ---------------------------------------------------------------------

const LINE: &str = "\
struct Line {
    id: string,
    paid: Option[money[EUR]],
    checked: Result[int, string],
    parts: Option[[int]],
    iban: Option[secret[string]]
}

make() -> Line {
    return Line(id: \"a\", paid: Option.Some(value: money(5.00d, \"EUR\")), checked: Result.Err(error: \"no\"), parts: Option.Some(value: [1]), iban: Option.None)
}

";

#[test]
fn an_option_of_a_copied_type_is_read_through_a_borrow() {
    assert_run(
        &format!(
            "{LINE}open(l: &Line, zero: money[EUR]) -> money[EUR] {{
    return l.paid.unwrap_or(zero) + l.paid.expect(\"paid\")
}}

through(o: &Option[int], m: &mut Option[int]) -> int {{
    a := o.unwrap_or(1) + m.unwrap_or(2)
    m = Option.None
    return a + m.unwrap_or(10) + o.unwrap_or(1)
}}

main {{
    zero := money(0d, \"EUR\")
    l := make()
    echo(open(&l, zero))
    echo(l.paid.unwrap_or_else(fn() {{ money(1d, \"EUR\") }}))
    echo(l.checked.unwrap_or(3))
    echo(l.checked.unwrap_or_else(fn(e) {{ len(e) }}))
    echo(l.checked.ok().unwrap_or(4))
    echo(Option.unwrap_or(l.paid, zero))
    lines := [make(), make()]
    mut total: money[EUR] := zero
    for x in &lines {{
        total = total + x.paid.unwrap_or(zero)
    }}
    echo(total)
    echo(lines[1].paid.unwrap_or(zero))
    echo(l.paid)
    mut o := Option.Some(value: 7)
    p := Option.Some(value: 5)
    echo(through(&p, &mut o))
    echo(o)
}}
"
        ),
        "EUR 10.00\nEUR 5.00\n3\n2\n4\nEUR 5.00\nEUR 10.00\nEUR 5.00\nOption.Some(value: EUR 5.00)\n27\nOption.None\n",
    );
}

#[test]
fn a_payload_that_moves_is_still_not_taken_out_of_a_borrow() {
    let f = |body: &str| {
        format!("{LINE}f(l: &Line) {{\n    {body}\n}}\n\nmain {{\n    l := make()\n    f(&l)\n}}\n")
    };
    let d = only(&f("echo(l.parts.unwrap_or([]))"), "SFR-E0029");
    assert!(fix(&d).contains("`clone(l.parts)`"), "{}", fix(&d));
    assert_run(&f("echo(clone(l.parts).unwrap_or([]))"), "[1]\n");
    assert_eq!(
        ids("f(o: &Option[[int]]) {\n    echo(o.unwrap_or([]))\n}\n\nmain {\n    o := Option.Some(value: [1])\n    f(&o)\n}\n"),
        ["SFR-E0034"]
    );
    // A generic payload may be anything.
    assert_eq!(
        ids("get[T](o: &Option[T], other: T) -> T {\n    return o.unwrap_or(other)\n}\n\nmain {\n    o := Option.Some(value: 1)\n    echo(get(&o, 2))\n}\n"),
        ["SFR-E0034"]
    );
    // Only the prelude's methods: one of the program may do anything.
    assert_eq!(
        ids("impl Option {\n    mine(self: Option[T]) -> bool {\n        return self.is_some()\n    }\n}\n\nf(o: &Option[int]) {\n    echo(o.mine())\n}\n\nmain {\n    o := Option.Some(value: 1)\n    f(&o)\n}\n"),
        ["SFR-E0034"]
    );
    // An owned option still moves into the call, and its fix compiles.
    let owned = "main {\n    o := Option.Some(value: 1)\n    a := o.unwrap_or(0)\n    echo(o.unwrap_or(a))\n}\n";
    let d = only(owned, "SFR-E0028");
    assert_run(&paste_clone(owned, &d), "1\n");
}

#[test]
fn a_secret_read_through_a_borrow_stays_a_secret() {
    let f = |body: &str| {
        format!("{LINE}f(l: &Line) {{\n    {body}\n}}\n\nmain {{\n    l := make()\n    f(&l)\n}}\n")
    };
    assert_run(
        &f("echo(mask(l.iban.unwrap_or(secret(\"12345678\")), 4))"),
        "****5678\n",
    );
    assert_eq!(
        ids(&f("echo(l.iban.unwrap_or(secret(\"12345678\")))")),
        ["SFR-E0117"]
    );
}

#[test]
fn a_contract_reads_an_option_field_and_nothing_else_changes_there() {
    let src = |clause: &str| {
        format!("struct Line {{\n    paid: Option[int],\n    rule: Option[fn(int) -> bool]\n}}\n\nf(l: &Line) -> int\n    requires {clause}\n{{\n    return 1\n}}\n\nmain {{\n    echo(f(Line(paid: Option.Some(value: 0), rule: Option.None)))\n}}\n")
            .replace("echo(f(Line(", "l := Line(")
            .replace("rule: Option.None)))", "rule: Option.None)\n    echo(f(&l))")
    };
    assert_run(&src("l.paid.unwrap_or(1) >= 0"), "1\n");
    let report = run_source("test.sfr", &src("l.paid.unwrap_or(1) > 0"));
    assert_eq!(report.diagnostics[0].id, "SFR-E0105");
    // A function value in the field is not known where the rule stands.
    assert!(!ids(&src("l.rule.unwrap_or(fn(n: int) -> bool { true })(1)")).is_empty());
}

// ---------------------------------------------------------------------
// 5. An error in a pattern is the only one reported.
// ---------------------------------------------------------------------

#[test]
fn the_names_of_a_wrong_pattern_say_nothing_about_their_type() {
    let f = |arm: &str| {
        format!("{SHAPES}f(m: Map[string, money[EUR]]) -> money[EUR] {{\n    match m.get(\"a\") {{\n        {arm}\n        else {{ return money(0d, \"EUR\") }}\n    }}\n}}\n\nmain {{\n}}\n")
    };
    for (arm, count) in [
        ("Some(x, y) { return x - money(1d, \"EUR\") }", 2),
        ("Some(x: z) { return z - money(1d, \"EUR\") }", 1),
        ("Some(X) { return X + money(1d, \"EUR\") }", 1),
        ("Nothing(x) { return money(1d, \"EUR\") + x * 2 }", 1),
        ("Some(value: Rect(w)) { return w - money(1d, \"EUR\") }", 1),
    ] {
        let found = ids(&f(arm));
        assert_eq!(found.len(), count, "{arm}: {found:?}");
        assert!(found.iter().all(|id| id == "SFR-E0043"), "{arm}: {found:?}");
    }
    // Every operator, on either side.
    for op in ["+", "-", "*", "/", "%", "==", "<", ">="] {
        for body in [format!("z {op} 1.5d"), format!("1.5d {op} z")] {
            let src = format!("main {{\n    match Option.Some(value: 1) {{\n        Some(x: z) {{ echo({body}) }}\n        else {{ }}\n    }}\n}}\n");
            assert_eq!(ids(&src), ["SFR-E0043"], "{body}");
        }
    }
}

#[test]
fn alternatives_that_disagree_are_the_only_error() {
    let src = |arm: &str| {
        format!("enum E {{\n    A(x: int),\n    B(y: string),\n    C\n}}\n\nmain {{\n    match E.C {{\n        {arm}\n        else {{ }}\n    }}\n}}\n")
    };
    // `v` is an `int` in one and a `string` in the other.
    assert_eq!(ids(&src("A(v) | B(v) { echo(v + 1) }")), ["SFR-E0065"]);
    assert_eq!(ids(&src("A(v) | B(v) { echo(v + \"a\") }")), ["SFR-E0065"]);
    // Bound in the second alternative only.
    assert_eq!(
        ids(&src("A(x) | B(y) { echo(y) }")),
        ["SFR-E0065", "SFR-E0065"]
    );
}

// ---------------------------------------------------------------------
// 6. `mut x = x`, and an assignment to a binding without `mut`.
// ---------------------------------------------------------------------

/// `src` with the statement at `d` replaced by the text `fix` names after
/// `write `, and any declaration it names on a line.
fn paste_statement(src: &str, d: &Diagnostic, write: &str) -> String {
    assert!(quoted(fix(d)).contains(&write), "{write}\n{}", fix(d));
    let number = d.span.start.line as usize;
    let old = line(src, number);
    let indent = &old[..old.len() - old.trim_start().len()];
    let out = with_line(src, number, &format!("{indent}{write}"));
    if fix(d).contains("on line ") && fix(d).contains(" write `mut ") && fix(d).contains("Declare")
    {
        paste_declarations(&out, fix(d).split(" To ").next().unwrap())
    } else {
        out
    }
}

#[test]
fn mut_with_an_equals_sign_is_one_error_that_names_the_edit() {
    // A later `mut` for a local of the same block.
    let late = "main {\n    acct_of: Map[string, int] := {}\n    mut acct_of = acct_of\n    acct_of.insert(\"a\", 1)\n    echo(acct_of)\n}\n";
    let d = only(late, "SFR-E0005");
    assert_eq!(
        fix(&d),
        "`acct_of` is declared on line 2. Declare it with `mut` there: on line 2 write `mut acct_of: Map[string, int] := {}`. Then remove this line."
    );
    let pasted = paste_declarations(late, fix(&d)).replace("    mut acct_of = acct_of\n", "");
    assert_run(&pasted, "{\"a\": 1}\n");
    for (src, write, out) in [
        // New bindings.
        ("main {\n    mut x = 1\n    x = x + 1\n    echo(x)\n}\n", "mut x := 1", "2\n"),
        (
            "main {\n    t: money[EUR] = money(1d, \"EUR\")\n    echo(t)\n}\n",
            "t: money[EUR] := money(1d, \"EUR\")",
            "EUR 1.00\n",
        ),
        // A name that only an earlier block had is new.
        (
            "main {\n    if true {\n        x := 5\n        echo(x)\n    }\n    mut x = 1\n    echo(x)\n}\n",
            "mut x := 1",
            "5\n1\n",
        ),
        // Parameters: a value of the function's own.
        (
            "f(xs: &[int]) -> int {\n    mut xs = xs\n    xs.push(1)\n    return len(xs)\n}\n\nmain {\n    a := [1]\n    echo(f(&a))\n    echo(a)\n}\n",
            "mut xs := clone(xs)",
            "2\n[1]\n",
        ),
        (
            "f(n: int) -> int {\n    mut n = n\n    n = n + 1\n    return n\n}\n\nmain {\n    echo(f(1))\n}\n",
            "mut n := n",
            "2\n",
        ),
        // Declared `mut` already.
        ("main {\n    mut n := 1\n    mut n = 2\n    echo(n)\n}\n", "n = 2", "2\n"),
        ("main {\n    n := 1\n    n: int = n + 2\n    echo(n)\n}\n", "n = n + 2", "3\n"),
        // A constant keeps its name.
        (
            "const LIMIT := 5\n\nmain {\n    mut LIMIT = LIMIT\n    echo(LIMIT)\n}\n",
            "mut LIMIT2 := clone(LIMIT)",
            "5\n",
        ),
    ] {
        let d = only(src, "SFR-E0005");
        assert_run(&paste_statement(src, &d, write), out);
    }
    // A name the block's own pattern or loop binds cannot be bound again.
    for (src, out) in [
        (
            "main {\n    match Option.Some(value: 1) {\n        Some(v) if v > 0 {\n            mut v = v\n            v = v + 1\n            echo(v)\n        }\n        else { }\n    }\n}\n",
            "2\n",
        ),
        (
            "main {\n    for v in 1..2 {\n        mut v = v\n        v = v + 1\n        echo(v)\n    }\n}\n",
            "2\n",
        ),
    ] {
        let d = only(src, "SFR-E0005");
        assert!(fix(&d).ends_with("Write `mut v2 := clone(v)`, and use `v2` in place of `v` from here on."), "{}", fix(&d));
        let pasted = src
            .replace("mut v = v", "mut v2 := clone(v)")
            .replace("v = v + 1", "v2 = v2 + 1")
            .replace("echo(v)", "echo(v2)");
        assert_run(&pasted, out);
    }
}

/// Review of v0.81: `total: money[EUR] := total + f` in a loop compiles and
/// leaves the outer `total` at zero. The fix is the assignment, whatever
/// block or name is around.
#[test]
fn a_name_of_an_outer_block_is_assigned_never_bound_again() {
    let sum = |declare: &str, stmt: &str| {
        format!("main {{\n    {declare}\n    fees := [money(2d, \"EUR\"), money(3d, \"EUR\")]\n    for f in &fees {{\n        {stmt}\n    }}\n    echo(total)\n}}\n")
    };
    for declare in [
        "mut total: money[EUR] := money(0d, \"EUR\")",
        "total: money[EUR] := money(0d, \"EUR\")",
        "total: money[EUR] := money(0d, \"EUR\") // so far",
    ] {
        for stmt in ["total: money[EUR] = total + f", "mut total = total + f"] {
            let src = sum(declare, stmt);
            let d = only(&src, "SFR-E0005");
            assert!(!fix(&d).contains(":= total"), "{}", fix(&d));
            assert_run(
                &paste_statement(&src, &d, "total = total + f"),
                "EUR 5.00\n",
            );
        }
    }
    for (src, write, out) in [
        // Two blocks out, in a branch, a closure, a `match` value.
        (
            "main {\n    mut n := 0\n    for i in 0..3 {\n        if i > 0 {\n            mut n = n + i\n        }\n    }\n    echo(n)\n}\n",
            "n = n + i",
            "3\n",
        ),
        (
            "main {\n    mut n := 0\n    x := match Option.Some(value: 4) {\n        Some(v) {\n            n: int = n + v\n            v\n        }\n        None { 0 }\n    }\n    echo(n + x)\n}\n",
            "n = n + v",
            "8\n",
        ),
        // Not read: `mut n = 5` still means the `n` outside.
        (
            "main {\n    mut n := 0\n    if true {\n        mut n = 5\n    }\n    echo(n)\n}\n",
            "n = 5",
            "5\n",
        ),
        // Through a `&mut` parameter and the variable of a loop over `&mut`.
        (
            "f(n: &mut int) {\n    if true {\n        n: int = n + 1\n    }\n}\n\nmain {\n    mut a := 1\n    f(&mut a)\n    echo(a)\n}\n",
            "n = n + 1",
            "2\n",
        ),
        (
            "main {\n    mut xs := [1, 2]\n    for x in &mut xs {\n        x: int = x + 1\n    }\n    echo(xs)\n}\n",
            "x = x + 1",
            "[2, 3]\n",
        ),
    ] {
        let d = only(src, "SFR-E0005");
        assert_run(&paste_statement(src, &d, write), out);
    }
    // A parameter gets its `mut` copy at the top of the body.
    let param = "f(n: int) -> int {\n    for i in 0..3 {\n        n: int = n + i\n    }\n    return n\n}\n\nmain {\n    echo(f(1))\n}\n";
    let d = only(param, "SFR-E0005");
    let pasted = paste_statement(param, &d, "n = n + i");
    assert!(
        fix(&d).contains("Write `mut n := n` as the first line of the body"),
        "{}",
        fix(&d)
    );
    assert_run(
        &pasted.replace("-> int {\n    for", "-> int {\n    mut n := n\n    for"),
        "4\n",
    );
    // So does a name of an outer pattern or loop, under its own name.
    let outer = "main {\n    for t in [10, 20] {\n        for f in [1, 2] {\n            t: int = t + f\n        }\n        echo(t)\n    }\n}\n";
    let d = only(outer, "SFR-E0005");
    assert!(
        fix(&d)
            .contains("Write `mut t2 := clone(t)` as the first line of the block that line opens")
            && fix(&d).contains("use `t2` in place of `t` in all of that block"),
        "{}",
        fix(&d)
    );
    let pasted = outer
        .replace("            t: int = t + f", "            t2 = t2 + f")
        .replace("[10, 20] {\n", "[10, 20] {\n        mut t2 := clone(t)\n")
        .replace("echo(t)", "echo(t2)");
    assert_run(&pasted, "13\n23\n");
}

/// `mut n = n` in an inner block may mean the outer `n` or a copy for the
/// block: the fix gives the edit for each, and the copy has its own name.
#[test]
fn mut_x_is_x_in_an_inner_block_names_both_edits() {
    let src = "main {\n    n := 1\n    for i in 0..3 {\n        mut n = n\n        n = n + i\n        echo(n)\n    }\n    echo(n)\n}\n";
    let d = only(src, "SFR-E0005");
    assert!(!fix(&d).contains("`mut n := clone(n)`"), "{}", fix(&d));
    let change = paste_declarations(src, fix(&d).split(" To ").next().unwrap())
        .replace("        mut n = n\n", "");
    assert_run(&change, "1\n2\n4\n4\n");
    let copy = paste_statement(src, &d, "mut n2 := clone(n)")
        .replace("mut n := 1", "n := 1")
        .replace("n = n + i", "n2 = n2 + i")
        .replace("        echo(n)", "        echo(n2)");
    assert_run(&copy, "1\n2\n3\n1\n");
}

/// A trailing comment stays, and a value over several lines is not cut.
#[test]
fn a_declaration_in_a_fix_can_be_pasted_over_its_line() {
    for (src, out) in [
        ("main {\n    c := 2 // so far\n    c = 3\n    echo(c)\n}\n", "3\n"),
        (
            "main {\n    xs := [\n        1,\n        2\n    ]\n    xs[0] = 5\n    echo(xs)\n}\n",
            "[5, 2]\n",
        ),
        (
            "main {\n    c := if true {\n        1\n    } else {\n        2\n    }\n    c = 3\n    echo(c)\n}\n",
            "3\n",
        ),
    ] {
        let d = only(src, "SFR-E0012");
        assert_run(&paste_declarations(src, fix(&d)), out);
    }
}

#[test]
fn an_error_in_the_value_is_reported_before_the_equals_sign() {
    let found = diagnostics("main {\n    mut x = )\n}\n");
    let d = &found[0];
    assert!(found.iter().all(|d| !d.message.contains("`:=`")));
    assert!(
        d.message.starts_with("expected an expression"),
        "{}",
        d.message
    );
}

#[test]
fn an_assignment_without_mut_names_the_declaration_to_write() {
    for (src, out) in [
        ("main {\n    c := 2\n    c = 3\n    echo(c)\n}\n", "3\n"),
        (
            "main {\n    amt: money[EUR] := money(0d, \"EUR\")\n    amt = money(2d, \"EUR\")\n    echo(amt)\n}\n",
            "EUR 2.00\n",
        ),
        (
            "main {\n    (a, b) := (1, 2)\n    b = a\n    echo(b)\n}\n",
            "1\n",
        ),
        ("main {\n    xs := [1]\n    xs[0] = 4\n    echo(xs)\n}\n", "[4]\n"),
    ] {
        let d = only(src, "SFR-E0012");
        assert_run(&paste_declarations(src, fix(&d)), out);
    }
    for (src, out) in [
        (
            "main {\n    xs := [1]\n    xs.push(2)\n    echo(xs)\n}\n",
            "[1, 2]\n",
        ),
        (
            "main {\n    m: Map[int, int] := {}\n    m.insert(1, 2)\n    echo(m)\n}\n",
            "{1: 2}\n",
        ),
    ] {
        let d = only(src, "SFR-E0033");
        assert_run(&paste_declarations(src, fix(&d)), out);
    }
}

#[test]
fn a_parameter_or_a_pattern_name_is_copied_into_a_mut_local() {
    let param = "f(xs: [int]) -> int {\n    xs[0] = 5\n    return xs[0]\n}\n\nmain {\n    echo(f([1]))\n}\n";
    let d = only(param, "SFR-E0012");
    assert_eq!(
        fix(&d),
        "`xs` is a parameter, which cannot be declared `mut`. Write `mut xs := xs` as the first line of the function's body: it then changes a value of its own. To change the caller's value instead, declare the parameter `xs: &mut [int]` and pass it as `&mut`."
    );
    assert_run(
        &param.replace("    xs[0] = 5", "    mut xs := xs\n    xs[0] = 5"),
        "5\n",
    );
    let bound = "main {\n    match Option.Some(value: 1) {\n        Some(v) {\n            v = 2\n            echo(v)\n        }\n        None { }\n    }\n}\n";
    let d = only(bound, "SFR-E0012");
    assert_eq!(
        fix(&d),
        "Copy it into a `mut` local: write `mut v2 := clone(v)` as the first line of the block that binds `v`, which line 3 opens, and use `v2` in place of `v` in all of it."
    );
    let pasted = bound
        .replace(
            "            v = 2",
            "            mut v2 := clone(v)\n            v2 = 2",
        )
        .replace("echo(v)", "echo(v2)");
    assert_run(&pasted, "2\n");
}
