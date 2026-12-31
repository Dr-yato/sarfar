//! A function that only reads a parameter does not use up what it is given
//! (v0.91.1, `src/lend.rs`), and one that takes it still does.

use sarfarc::{check_source, run_source};

fn assert_run(src: &str, out: &str) {
    let report = run_source("test.sfr", src);
    let shown = sarfarc::render_human(&report.diagnostics);
    assert!(report.ok, "{shown}\n{src}");
    assert_eq!(report.stdout, out, "{src}");
}

/// `src` is refused with `ids`, by a check and before a run prints anything.
fn assert_refused(src: &str, ids: &[&str]) {
    let report = check_source("test.sfr", src);
    let found: Vec<&str> = report.diagnostics.iter().map(|d| d.id.as_str()).collect();
    let shown = sarfarc::render_human(&report.diagnostics);
    assert_eq!(found, ids, "{shown}\n{src}");
    let run = run_source("test.sfr", src);
    assert!(!run.ok && run.stdout.is_empty(), "{src}");
}

/// A program that hands `value` twice to a function `f` declared so.
fn twice(value: &str, functions: &str) -> String {
    format!("{functions}\n\nmain {{\n    a := {value}\n    echo(f(a))\n    echo(f(a))\n    echo(a)\n}}\n")
}

// ---------------------------------------------------------------------
// 1. What a function only reads stays.
// ---------------------------------------------------------------------

#[test]
fn every_way_to_read_leaves_the_value() {
    for (value, functions, out) in [
        (
            "[1, 2, 3]",
            "f(xs: [int]) -> int {\n    return len(xs) + xs[0] + sum(xs)\n}",
            "10\n10\n[1, 2, 3]\n",
        ),
        // A loop over the parameter, which takes a list it owns.
        (
            "[1, 2, 3]",
            "f(xs: [int]) -> int {\n    mut n := 0\n    for x in xs {\n        n = n + x\n    }\n    return n\n}",
            "6\n6\n[1, 2, 3]\n",
        ),
        (
            "[1, 2]",
            "f(xs: [int]) -> string {\n    ys := clone(xs)\n    return \"{xs == ys} {xs}\"\n}",
            "true [1, 2]\ntrue [1, 2]\n[1, 2]\n",
        ),
        (
            "{\"a\": 1, \"b\": 2}",
            "f(m: Map[string, int]) -> int {\n    mut n := m.len()\n    for _, v in m {\n        n = n + v\n    }\n    return n\n}",
            "5\n5\n{\"a\": 1, \"b\": 2}\n",
        ),
        (
            "Option.Some(value: [4])",
            "f(o: Option[[int]]) -> int {\n    match o {\n        Some(xs) { return xs[0] }\n        None { return 0 }\n    }\n}",
            "4\n4\nOption.Some(value: [4])\n",
        ),
        (
            "(1, [2])",
            "f(t: (int, [int])) -> int {\n    return t.0 + len(t.1)\n}",
            "2\n2\n(1, [2])\n",
        ),
        // Any type, so any list of it.
        (
            "[true]",
            "f[T](xs: [T]) -> int {\n    return len(xs)\n}",
            "1\n1\n[true]\n",
        ),
        // The rules of a contract read it too.
        (
            "[3]",
            "f(xs: [int]) -> int\n    requires len(xs) > 0\n    ensures result >= len(xs)\n{\n    return xs[0]\n}",
            "3\n3\n[3]\n",
        ),
    ] {
        assert_run(&twice(value, functions), out);
    }
}

#[test]
fn a_value_may_be_handed_on_to_any_depth_and_to_itself() {
    let mut functions = "g0(xs: [int]) -> int {\n    return len(xs)\n}\n".to_string();
    for i in 1..40 {
        functions += &format!("g{i}(xs: [int]) -> int {{\n    return g{}(xs)\n}}\n", i - 1);
    }
    functions += "f(xs: [int]) -> int {\n    return g39(xs) + g3(xs)\n}";
    assert_run(&twice("[1, 2]", &functions), "4\n4\n[1, 2]\n");
    let itself = "f(xs: [int]) -> int {\n    return from(xs, 0)\n}\n\nfrom(xs: [int], i: int) -> int {\n    if i == len(xs) {\n        return 0\n    }\n    return xs[i] + from(xs, i + 1)\n}";
    assert_run(&twice("[1, 2, 4]", itself), "7\n7\n[1, 2, 4]\n");
}

/// The other places a value can stand that is not the caller's to give:
/// in a record, in a list, behind a loan, in a loop, and twice in one call.
#[test]
fn a_part_a_loan_and_two_arguments_are_lent_too() {
    let src = r#"struct Order {
    lines: [int],
    tags: [[string]]
}

impl Order {
    total(self: Order) -> int {
        return sum(self.lines)
    }
}

size(xs: [int]) -> int {
    return len(xs)
}

tag(xs: [string]) -> string {
    return xs[0]
}

both(xs: [int], ys: [int]) -> int {
    return len(xs) * 10 + len(ys)
}

near(xs: &[int], ys: [int]) -> int {
    return len(xs) + len(ys)
}

of(order: &Order) -> int {
    return size(order.lines) + order.total()
}

main {
    order := Order(lines: [5, 6], tags: [["a"], ["b"]])
    echo(size(order.lines))
    echo(tag(order.tags[1]))
    for t in &order.tags {
        echo(tag(t))
    }
    echo(of(&order))
    echo(order.total() + order.total())
    xs := [1, 2]
    echo(both(xs, xs))
    echo(near(&xs, xs) + near(xs, xs))
    for x in &xs {
        echo(size(xs) + x)
    }
    // A value with no name, and a function named as a value.
    echo(size([7]) + size(slice(xs, 0, 1)))
    count := size
    echo(count(xs))
    rows := [xs_of(1), xs_of(3)]
    echo(map(&rows, size))
}

xs_of(n: int) -> [int] {
    return to_array(0..n)
}
"#;
    assert_run(src, "2\nb\na\nb\n13\n22\n22\n8\n3\n4\n2\n2\n[1, 3]\n");
}

/// One value read by many functions, as a report does.
#[test]
fn any_number_of_functions_may_read_one_value() {
    let mut src = String::new();
    for i in 0..40 {
        src += &format!("r{i}(xs: [int]) -> int {{\n    return len(xs) + {i}\n}}\n\n");
    }
    src += "main {\n    a := [1]\n    mut n := 0\n";
    for i in 0..40 {
        src += &format!("    n = n + r{i}(a)\n");
    }
    src += "    echo(\"{n} {a}\")\n}\n";
    assert_run(&src, "820 [1]\n");
}

/// The function itself uses its parameter after a loop over it, which
/// takes a list that is owned: called once or twice, it only reads.
#[test]
fn a_loop_over_a_parameter_leaves_it() {
    let average = "average(xs: [decimal]) -> decimal {\n    mut total := 0d\n    for x in xs {\n        total = total + x\n    }\n    return total / to_decimal(len(xs))\n}\n\nmain {\n    a := [1d, 2d]\n    echo(average(a))\n";
    let average = average.replace("total / to_decimal(len(xs))", "total * to_decimal(len(xs))");
    assert_run(&format!("{average}}}\n"), "6\n");
    assert_run(&format!("{average}    echo(average(a))\n}}\n"), "6\n6\n");
    // One that hands the elements out has used the list up.
    assert_refused(
        "out(rows: [[int]]) -> int {\n    mut kept: [[int]] := []\n    for row in rows {\n        kept.push(row)\n    }\n    return len(kept) + len(rows)\n}\n\nmain {\n    echo(out([[1]]))\n}\n",
        &["SFR-E0028"],
    );
}

/// `unwrap_or` takes the option it is called on, and reads a borrowed one.
#[test]
fn an_option_that_is_only_read_stays() {
    assert_run(
        "net(price: decimal, discount: Option[decimal]) -> decimal {\n    return price * (1d - discount.unwrap_or(0d))\n}\n\nmain {\n    discount := Option.Some(value: 0.1d)\n    for price in [1d, 2d] {\n        echo(net(price, discount))\n    }\n}\n",
        "0.9\n1.8\n",
    );
}

/// The caller may change the value between two calls, and each call sees
/// it as it is then.
#[test]
fn each_call_reads_the_value_as_it_is_then() {
    let src = "f(xs: [int]) -> int {\n    return sum(xs)\n}\n\nmain {\n    mut a := [1]\n    for i in 0..3 {\n        echo(f(a))\n        a.push(i * 10)\n    }\n    a[0] = f(a)\n    a[f([0])] = a[0] + 1\n    echo(a)\n}\n";
    assert_run(src, "1\n1\n11\n[32, 0, 10, 20]\n");
}

// ---------------------------------------------------------------------
// 2. What a function takes is used up.
// ---------------------------------------------------------------------

/// Every way to keep a parameter, alone in its function. Each is one
/// program that must stay refused.
#[test]
fn a_value_that_is_really_used_up_is_still_refused() {
    for (why, functions) in [
        ("returned", "f(xs: [int]) -> [int] {\n    return xs\n}"),
        (
            "returned on one path only",
            "f(xs: [int]) -> [int] {\n    if len(xs) > 9 {\n        return xs\n    }\n    return [len(xs)]\n}",
        ),
        (
            "the value of a branch",
            "f(xs: [int]) -> [int] {\n    return if len(xs) > 9 { xs } else { [0] }\n}",
        ),
        (
            "stored in a struct",
            "struct Box {\n    xs: [int]\n}\n\nf(xs: [int]) -> Box {\n    return Box(xs: xs)\n}",
        ),
        ("stored in a list", "f(xs: [int]) -> int {\n    kept := [xs]\n    return len(kept)\n}"),
        (
            "stored in a map",
            "f(xs: [int]) -> int {\n    mut m: Map[int, [int]] := {}\n    m.insert(1, xs)\n    return m.len()\n}",
        ),
        (
            "stored in a variant",
            "f(xs: [int]) -> Option[[int]] {\n    return Option.Some(value: xs)\n}",
        ),
        (
            "bound to a name that changes it",
            "f(xs: [int]) -> int {\n    mut ys := xs\n    ys.push(1)\n    return len(ys)\n}",
        ),
        (
            "kept by a closure",
            "f(xs: [int]) -> int {\n    g := fn() { len(xs) }\n    return g()\n}",
        ),
        (
            "handed to a function that keeps it",
            "keep(xs: [int]) -> [int] {\n    return xs\n}\n\nf(xs: [int]) -> int {\n    return len(keep(xs))\n}",
        ),
        (
            "handed on twice to one that keeps it",
            "keep(xs: [int]) -> [int] {\n    return xs\n}\n\ng(xs: [int]) -> int {\n    return len(keep(xs))\n}\n\nf(xs: [int]) -> int {\n    return g(xs)\n}",
        ),
        (
            "handed to a function value",
            "use(xs: [int], g: fn([int]) -> int) -> int {\n    return g(xs)\n}\n\nf(xs: [int]) -> int {\n    return use(xs, fn(ys: [int]) -> int { len(ys) })\n}",
        ),
        (
            "read, then kept",
            "f(xs: [int]) -> [int] {\n    n := len(xs)\n    echo(n)\n    return xs\n}",
        ),
    ] {
        let src = twice("[1, 2]", functions);
        let report = check_source("test.sfr", &src);
        assert!(
            report.diagnostics.iter().any(|d| d.id == "SFR-E0028"),
            "{why}: {}",
            sarfarc::render_human(&report.diagnostics)
        );
        let run = run_source("test.sfr", &src);
        assert!(!run.ok && run.stdout.is_empty(), "{why}");
    }
    // Its elements, taken one by one.
    assert_refused(
        &twice(
            "[[1], [2]]",
            "f(rows: [[int]]) -> [[int]] {\n    mut out: [[int]] := []\n    for row in rows {\n        out.push(row)\n    }\n    return out\n}",
        ),
        &["SFR-E0028", "SFR-E0028"],
    );
}

/// A function that reads one parameter and keeps the other takes the one.
#[test]
fn each_parameter_is_judged_on_its_own() {
    let f = "f(read: [int], kept: [int]) -> [int] {\n    echo(len(read))\n    return kept\n}\n\n";
    assert_run(
        &format!("{f}main {{\n    a := [1]\n    echo(f(a, [2]))\n    echo(f(a, [3]))\n}}\n"),
        "1\n[2]\n1\n[3]\n",
    );
    let src = format!(
        "{f}main {{\n    a := [1]\n    b := [2]\n    echo(f(a, b))\n    echo(f(a, b))\n}}\n"
    );
    let report = check_source("test.sfr", &src);
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(report.diagnostics[0].message, "use of moved value `b`");
}

/// One function that reads and one that keeps: the second takes it.
#[test]
fn a_reader_does_not_excuse_a_keeper() {
    let two = "size(xs: [int]) -> int {\n    return len(xs)\n}\n\nkeep(xs: [int]) -> [int] {\n    return xs\n}\n\n";
    assert_run(
        &format!("{two}main {{\n    a := [1]\n    echo(size(a))\n    echo(keep(a))\n}}\n"),
        "1\n[1]\n",
    );
    assert_refused(
        &format!("{two}main {{\n    a := [1]\n    echo(keep(a))\n    echo(size(a))\n}}\n"),
        &["SFR-E0028"],
    );
    assert_refused(
        &format!("{two}main {{\n    a := [1]\n    if len(a) > 0 {{\n        echo(size(a))\n    }} else {{\n        echo(keep(a))\n    }}\n    echo(a)\n}}\n"),
        &["SFR-E0028"],
    );
    assert_refused(
        &format!("{two}main {{\n    a := [1]\n    for i in 0..2 {{\n        echo(size(a))\n        echo(keep(a))\n    }}\n}}\n"),
        &["SFR-E0030"],
    );
}

/// What is said of a function that keeps a value speaks of the program as it
/// is written, where nothing is borrowed.
#[test]
fn a_keeper_is_not_told_of_a_loan() {
    let src = "size(xs: [int]) -> int {\n    return len(xs)\n}\n\nkeep(xs: [int]) -> [int] {\n    return xs\n}\n\nf(xs: [int]) -> int {\n    n := size(xs) + len(keep(xs))\n    return n + size(xs)\n}\n\nmain {\n    a := [1]\n    echo(f(a))\n    echo(f(a))\n}\n";
    let report = check_source("test.sfr", src);
    assert!(!report.diagnostics.is_empty());
    for d in &report.diagnostics {
        assert_eq!(d.id, "SFR-E0028", "{}", d.message);
        assert!(!d.message.contains("borrowed"), "{}", d.message);
    }
}

/// Two parameters of one function, where what the body does with one says
/// nothing of the other, and the error names neither.
#[test]
fn a_keeper_of_one_does_not_keep_the_other() {
    let f = "f(read: [int], kept: [int], rows: [[int]]) -> int {\n    g := fn(i: int) -> int { kept[0] + i }\n    mut out: [[int]] := []\n    for row in rows {\n        out.push(row)\n    }\n    return g(1) + len(read) + len(out)\n}\n\n";
    assert_run(
        &format!("{f}main {{\n    a := [1]\n    echo(f(a, [2], [[3]]))\n    echo(f(a, [3], [[4]]))\n}}\n"),
        "5\n6\n",
    );
    let src = format!("{f}main {{\n    a := [1]\n    b := [2]\n    c := [[3]]\n    echo(f(a, b, c))\n    echo(f(a, b, c))\n}}\n");
    let report = check_source("test.sfr", &src);
    let told: Vec<&str> = report
        .diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(told, ["use of moved value `b`", "use of moved value `c`"]);
}

/// Lent by one parameter and kept by the other, in one call: the error is
/// the one of a value that is handed over twice, and the rest stays lent.
#[test]
fn one_value_for_a_reader_and_a_keeper_in_one_call() {
    let src = "f(xs: [int], ys: [int]) -> [int] {\n    echo(xs)\n    return ys\n}\n\nsize(xs: [int]) -> int {\n    return len(xs)\n}\n\nmain {\n    a := [1]\n    b := [2]\n    echo(size(b) + size(b))\n    echo(f(a, a))\n}\n";
    assert_refused(src, &["SFR-E0028"]);
    let report = check_source("test.sfr", src);
    assert_eq!(report.diagnostics[0].span.start.line, 14);
}

/// Checking again is bounded: a program that would take many rounds is
/// refused as it was, and costs no more than a fixed number of checks.
#[test]
fn a_search_that_does_not_end_soon_is_given_up() {
    // Each loop hands a part to the next function, which shows only when
    // the one before is lent to.
    let mut src = String::from("n0(x: [int]) -> int {\n    return len(x)\n}\n\n");
    let mut ty = "[int]".to_string();
    for i in 1..30 {
        ty = format!("[{ty}]");
        src += &format!(
            "n{i}(x: {ty}) -> int {{\n    mut n := 0\n    for y in x {{\n        n = n + n{}(y)\n    }}\n    return n\n}}\n\n",
            i - 1
        );
    }
    let value = "[".repeat(30) + "1" + &"]".repeat(30);
    src += &format!("main {{\n    a := {value}\n    echo(n29(a))\n    echo(n29(a))\n}}\n");
    assert_refused(&src, &["SFR-E0028"]);
}

/// While a function reads a value, nothing may change it.
#[test]
fn a_loan_keeps_its_rules() {
    // The other argument changes what this one lends.
    assert_refused(
        "f(xs: [int], ys: &mut [int]) -> int {\n    ys.push(9)\n    return len(xs)\n}\n\nmain {\n    mut a := [1]\n    echo(f(a, &mut a))\n}\n",
        &["SFR-E0028"],
    );
    assert_refused(
        "f(xs: [int], g: fn(int) -> int) -> int {\n    return g(1) + len(xs)\n}\n\nmain {\n    mut a := [1]\n    echo(f(a, fn(i: int) -> int {\n        a.push(i)\n        i\n    }))\n}\n",
        &["SFR-E0028"],
    );
}

// ---------------------------------------------------------------------
// 3. What a function takes is what it says, to other files and traits.
// ---------------------------------------------------------------------

#[test]
fn another_file_sees_the_declaration_alone() {
    let dir = std::env::temp_dir().join(format!("sarfar-reads-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // The library's own calls are lent to, and that changes nothing for a
    // file that uses it.
    std::fs::write(
        dir.join("lib.sfr"),
        "pub size(xs: [int]) -> int {\n    return len(xs)\n}\n\npub twice(xs: [int]) -> int {\n    return size(xs) + size(xs)\n}\n",
    )
    .unwrap();
    let path = dir.join("main.sfr");
    let check = |body: &str| {
        let src = format!("import \"lib.sfr\" as lib\n\nmain {{\n    a := [1]\n{body}}}\n");
        std::fs::write(&path, &src).unwrap();
        run_source(path.to_str().unwrap(), &src)
    };
    let once = check("    echo(lib.twice(a))\n");
    let again = check("    echo(lib.size(a))\n    echo(a)\n");
    std::fs::remove_file(dir.join("lib.sfr")).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    assert_eq!(once.stdout, "2\n");
    assert_eq!(again.diagnostics.len(), 1);
    assert_eq!(again.diagnostics[0].id, "SFR-E0028");
}

#[test]
fn a_method_of_a_trait_takes_what_the_trait_says() {
    let src = "trait Sized {\n    size(self: Self) -> int\n}\n\nstruct Bag {\n    xs: [int]\n}\n\nimpl Sized for Bag {\n    size(self: Bag) -> int {\n        return len(self.xs)\n    }\n}\n\nmain {\n    b := Bag(xs: [1])\n    echo(b.size())\n    echo(b.size())\n}\n";
    assert_refused(src, &["SFR-E0028"]);
}
