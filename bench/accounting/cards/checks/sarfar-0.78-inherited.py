# Checks of sarfar-0.78.md from its first line up to "## Rules in a declaration",
# except the first bullet of "## money" (covered by another file).
# Every expected value is worked out from the card's words, then run on the binary.
#
# Left out on purpose (the card is false or cannot be shown here):
# - "`m.keys()` and `m.values()` in insertion order" (the words of the 0.74 card) was FALSE: maps keep
#   their keys in key order (docs/grammar.md: "Entries are kept in key order"). The 0.78 card now says
#   so, and sarfar-0.78-new.py checks the corrected sentence.
# - "Files end in `.sfr`": the runner always names the file a.sfr; not shown.

CHECKS = [
    # ---------------------------------------------------------------- first line
    {"claim": "SARFAR is a statically typed language",
     "check": """main {
    mut x := 5
    x = "five"
}
""", "err": "SFR-E0008"},
    {"claim": "with ownership and borrowing",
     "run": """main {
    xs := [1, 2]
    ys := xs
    echo(len(xs))
}
""", "err": "SFR-E0028"},

    # ---------------------------------------------------------------- Basics code block
    {"claim": "A function: parameters with types, `-> type`, and `return`.",
     "run": """square(n: int) -> int {
    return n * n
}
main { echo(square(7)) }
""", "out": "49"},
    {"claim": "Without `-> type` it returns nothing.",
     "check": """f(n: int) {
    echo(n)
}
main {
    x := f(1)
}
""", "err": "SFR-E0101"},
    {"claim": "Without `-> type` it returns nothing.",
     "check": """f(n: int) {
    return n
}
main { f(1) }
""", "err": "SFR-E0102"},
    {"claim": "Methods go in `impl`; `self: &T` borrows, `self: &mut T` borrows to change, `self: T` takes.",
     "run": """struct C { n: int }
impl C {
    get(self: &C) -> int { return self.n }
    bump(self: &mut C) { self.n = self.n + 1 }
    take(self: C) -> int { return self.n }
}
main {
    mut c := C(n: 1)
    echo(c.get())
    c.bump()
    echo(c.get())
    echo(c.take())
}
""", "out": "1\n2\n2"},
    {"claim": "`self: &T` borrows",
     "check": """struct C { n: int }
impl C {
    bad(self: &C) { self.n = 2 }
}
main {
    c := C(n: 1)
    c.bad()
}
""", "err": "SFR-E0033"},
    {"claim": "`self: T` takes",
     "run": """struct C { n: int }
impl C {
    take(self: C) -> int { return self.n }
}
main {
    c := C(n: 1)
    echo(c.take())
    echo(c.n)
}
""", "err": "SFR-E0028"},
    {"claim": "echo(p.norm1()) // 7",
     "run": """struct Point { x: int, y: int }
impl Point {
    norm1(self: &Point) -> int { return abs(self.x) + abs(self.y) }
}
main {
    p := Point(x: 3, y: -4)
    echo(p.norm1())
}
""", "out": "7"},
    {"claim": "x := 5 // immutable binding, type inferred",
     "check": """main {
    x := 5
    x = 6
}
""", "err": "SFR-E0012"},
    {"claim": "mut total := 0 // `mut` allows `total = ...`",
     "run": """main {
    mut total := 0
    total = total + 5
    echo(total)
}
""", "out": "5"},
    {"claim": "// struct literal: named fields",
     "check": """struct Point { x: int, y: int }
main {
    p := Point(3, -4)
}
""", "err": "SFR-E0041"},
    {"claim": "xs: [int] := [] // array; an empty literal needs a type",
     "check": """main {
    xs := []
}
""", "err": "SFR-E0018"},
    {"claim": "xs: [int] := [] // array; an empty literal needs a type",
     "run": """main {
    xs: [int] := []
    echo(len(xs))
}
""", "out": "0"},
    {"claim": "push(&mut ys, 4) // functions that change an argument take `&mut`",
     "run": """main {
    mut ys := [1, 2, 3]
    push(&mut ys, 4)
    echo(len(ys))
}
""", "out": "4"},
    {"claim": "a built-in may also be written as a method: `ys.len()`, `s.trim()`",
     "run": """main {
    mut ys := [1, 2]
    ys.push(5)
    echo(ys.len())
    s := "  hi "
    echo("[" + s.trim() + "]")
}
""", "out": "3\n[hi]"},
    {"claim": "echo(len(ys)) // 5",
     "run": """main {
    mut ys := [1, 2, 3]
    push(&mut ys, 4)
    ys.push(5)
    ys[0] = 10
    echo(len(ys))
    echo(ys[0])
}
""", "out": "5\n10"},
    {"claim": "echo(\"y is {y}\") // interpolation: {expression}",
     "run": """main {
    y := 4
    echo("y is {y} and {y * 2}")
}
""", "out": "y is 4 and 8"},
    {"claim": "for i, y in &ys { echo(\"{i}: {y}\") }",
     "run": """main {
    ys := [10, 20]
    for i, y in &ys { echo("{i}: {y}") }
}
""", "out": "0: 10\n1: 20"},
    {"claim": "for i in 0..3 { echo(i) } // 0, 1, 2 (`0..=3` includes 3)",
     "run": """main {
    for i in 0..3 { echo(i) }
    echo("-")
    for i in 0..=3 { echo(i) }
}
""", "out": "0\n1\n2\n-\n0\n1\n2\n3"},
    {"claim": "if x > 3 && x != 4 { echo(\"big\") } else if x == 3 { echo(\"three\") } else { echo(\"small\") }",
     "run": """main {
    for x in [3, 4, 5] {
        if x > 3 && x != 4 { echo("big") } else if x == 3 { echo("three") } else { echo("small") }
    }
}
""", "out": "three\nsmall\nbig"},
    {"claim": "Rect(w, h) { echo(w * h) }",
     "run": """enum Shape { Circle(radius: int), Rect(w: int, h: int) }
main {
    s := Shape.Rect(w: 2, h: 3)
    match s {
        Circle(radius) { echo(radius) }
        Rect(w, h) { echo(w * h) }
    }
}
""", "out": "6"},
    {"claim": "`if` and `match` are expressions",
     "run": """main {
    x := -2
    label := if x > 0 { "pos" } else { "neg" }
    echo(label)
    s := match x { 0 { "zero" } _ { "other" } }
    echo(s)
}
""", "out": "neg\nother"},
    {"claim": "while total > 0 { total = total - 10 }",
     "run": """main {
    mut total := 25
    while total > 0 { total = total - 10 }
    echo(total)
}
""", "out": "-5"},

    # ---------------------------------------------------------------- int
    {"claim": "`int` is 64-bit and checked: overflow and division by zero stop the program.",
     "run": """main {
    x := 9223372036854775807
    echo(x)
    y := -9223372036854775807
    echo(y - 1)
}
""", "out": "9223372036854775807\n-9223372036854775808"},
    {"claim": "`int` is 64-bit and checked: overflow and division by zero stop the program.",
     "run": """main {
    x := 9223372036854775807
    echo(x + 1)
}
""", "err": "SFR-E0020"},
    {"claim": "`int` is 64-bit and checked: overflow and division by zero stop the program.",
     "run": """main {
    x := 4294967296
    echo(x * x)
}
""", "err": "SFR-E0020"},
    {"claim": "`int` is 64-bit and checked: overflow and division by zero stop the program.",
     "run": """main {
    z := 0
    echo(7 / z)
}
""", "err": "SFR-E0019"},
    {"claim": "`/` on `int` rounds toward zero, `%` is the remainder.",
     "run": """main {
    echo(7 / 2)
    echo(-7 / 2)
    echo(7 % 3)
    echo(-7 % 2)
}
""", "out": "3\n-3\n1\n-1"},

    # ---------------------------------------------------------------- moves and copies
    {"claim": "Arrays, maps and structs are moved when passed or assigned.",
     "run": """main {
    xs := [1, 2]
    ys := xs
    echo(len(xs))
}
""", "err": "SFR-E0028"},
    {"claim": "Arrays, maps and structs are moved when passed or assigned.",
     "run": """main {
    m := {"a": 1}
    n := m
    echo(m.len())
}
""", "err": "SFR-E0028"},
    {"claim": "Arrays, maps and structs are moved when passed or assigned.",
     "run": """struct P { x: int }
main {
    p := P(x: 1)
    q := p
    echo(p.x)
}
""", "err": "SFR-E0028"},
    {"claim": "Arrays, maps and structs are moved when passed or assigned.",
     "run": """f(xs: [int]) -> int { return len(xs) }
main {
    xs := [1, 2]
    echo(f(xs))
    echo(len(xs))
}
""", "err": "SFR-E0028"},
    {"claim": "`int`, `bool`, `decimal`, `money`, `date` and `string` are copied",
     "run": """main {
    a := 5
    b := a
    f := true
    g := f
    d := 1.5d
    e := d
    m := money(1d, "EUR")
    n := m
    dt := date(2026, 1, 2)
    dt2 := dt
    s := "hi"
    t := s
    echo("{a} {b} {f} {g} {d} {e} {m} {n} {dt} {dt2} {s} {t}")
}
""", "out": "5 5 true true 1.5 1.5 EUR 1.00 EUR 1.00 2026-01-02 2026-01-02 hi hi"},
    {"claim": "also when read out of a borrowed array or struct (`d := inv.due_date`, `s := parts[0]`)",
     "run": """struct Inv { due_date: date, name: string, total: money, rate: decimal }
show(inv: &Inv, parts: &[string]) {
    d := inv.due_date
    n := inv.name
    t := inv.total
    r := inv.rate
    s := parts[0]
    echo("{d} {n} {t} {r} {s}")
    echo(inv.name)
    echo(parts[0])
}
main {
    inv := Inv(due_date: date(2026, 1, 2), name: "A1", total: money(5d, "EUR"), rate: 0.5d)
    parts := ["x", "y"]
    show(&inv, &parts)
}
""", "out": "2026-01-02 A1 EUR 5.00 0.5 x\nA1\nx"},
    {"claim": "Use `clone(v)` for a copy of the others",
     "run": """struct P { tags: [string] }
main {
    xs := [1, 2]
    mut ys := clone(xs)
    ys.push(3)
    echo(len(xs))
    echo(len(ys))
    p := P(tags: ["a"])
    mut q := clone(p)
    q.tags.push("b")
    echo(len(p.tags))
    echo(len(q.tags))
}
""", "out": "2\n3\n1\n2"},
    {"claim": "or pass the value to a parameter of type `&T` (written `&v` or just `v`; `&mut v` must be written)",
     "run": """f(xs: &[int]) -> int { return len(xs) }
main {
    xs := [1, 2]
    echo(f(&xs))
    echo(f(xs))
    echo(len(xs))
}
""", "out": "2\n2\n2"},
    {"claim": "`&mut v` must be written",
     "check": """f(xs: &mut [int]) { xs.push(3) }
main {
    mut xs := [1, 2]
    f(xs)
}
""", "err": "SFR-E0008"},
    {"claim": "`&mut v` must be written",
     "run": """f(xs: &mut [int]) { xs.push(3) }
main {
    mut xs := [1, 2]
    f(&mut xs)
    echo(len(xs))
}
""", "out": "3"},
    {"claim": "`for x in xs` over a borrowed array loops over the borrow.",
     "run": """f(xs: &[int]) {
    for x in xs { echo(x) }
    echo(len(xs))
}
main {
    xs := [1, 2]
    f(&xs)
    echo(len(xs))
}
""", "out": "1\n2\n2\n2"},
    {"claim": "`t := &xs[i]` borrows a struct out of an array.",
     "run": """struct P { x: int }
main {
    xs := [P(x: 1), P(x: 2)]
    t := &xs[1]
    echo(t.x)
    echo(len(xs))
}
""", "out": "2\n2"},

    # ---------------------------------------------------------------- reserved names
    {"claim": "The names of built-in functions are reserved: do not declare a function called `sum`, `len`, `sign`, `parse_int`, `year`, `days_in_month` and so on",
     "check": """sum(x: int) -> int { return x }
main { echo(1) }
""", "err": "SFR-E0007"},
    {"claim": "do not declare a function called `sum`, `len`, `sign`, `parse_int`, `year`, `days_in_month`",
     "check": """len(x: int) -> int { return x }
main { echo(1) }
""", "err": "SFR-E0007"},
    {"claim": "do not declare a function called `sum`, `len`, `sign`, `parse_int`, `year`, `days_in_month`",
     "check": """sign(x: int) -> int { return x }
main { echo(1) }
""", "err": "SFR-E0007"},
    {"claim": "do not declare a function called `sum`, `len`, `sign`, `parse_int`, `year`, `days_in_month`",
     "check": """parse_int(x: int) -> int { return x }
main { echo(1) }
""", "err": "SFR-E0007"},
    {"claim": "do not declare a function called `sum`, `len`, `sign`, `parse_int`, `year`, `days_in_month`",
     "check": """year(x: int) -> int { return x }
main { echo(1) }
""", "err": "SFR-E0007"},
    {"claim": "do not declare a function called `sum`, `len`, `sign`, `parse_int`, `year`, `days_in_month`",
     "check": """days_in_month(x: int) -> int { return x }
main { echo(1) }
""", "err": "SFR-E0007"},
    {"claim": "(a local, a parameter or a field may have such a name)",
     "run": """struct S { len: int, year: int }
f(sum: int) -> int { return sum + 1 }
main {
    sum := 3
    len := 4
    s := S(len: 1, year: 2)
    echo(f(sum) + len + s.len + s.year)
}
""", "out": "11"},

    # ---------------------------------------------------------------- strings
    {"claim": "Strings: `+` joins, `len`, `split(s, sep)`, `join(xs, sep)`, `trim`, `contains(s, part)`, `to_string(v)`, `upper`, `lower`.",
     "run": """main {
    echo("ab" + "cd")
    echo(len("abc"))
    parts := split("a,b,c", ",")
    echo(len(parts))
    echo(parts[1])
    echo(join(["x", "y", "z"], "-"))
    echo("[" + trim("  hi  ") + "]")
    echo(contains("hello", "ell"))
    echo(contains("hello", "xyz"))
    echo(to_string(42) + "!")
    echo(upper("abC"))
    echo(lower("AbC"))
}
""", "out": "abcd\n3\n3\nb\nx-y-z\n[hi]\ntrue\nfalse\n42!\nABC\nabc"},
    {"claim": "Also `starts_with(s, p)`, `ends_with(s, p)`, `strip_prefix(s, p)` and `strip_suffix(s, p)` (an `Option[string]`)",
     "run": """main {
    echo(starts_with("invoice", "inv"))
    echo(starts_with("invoice", "x"))
    echo(ends_with("invoice", "ice"))
    echo(ends_with("invoice", "inv"))
    echo(strip_prefix("INV-12", "INV-").unwrap_or("none"))
    echo(strip_prefix("X-12", "INV-").unwrap_or("none"))
    echo(strip_suffix("a.csv", ".csv").unwrap_or("none"))
    echo(strip_suffix("a.txt", ".csv").is_none())
}
""", "out": "true\nfalse\ntrue\nfalse\n12\nnone\na\ntrue"},
    {"claim": "`words(s)` (split at whitespace), `chars(s)` (one string per character)",
     "run": """main {
    w := words("  a  b\\tc\\n d ")
    echo(len(w))
    echo(join(w, "|"))
    c := chars("abc")
    echo(len(c))
    echo(c[2])
}
""", "out": "4\na|b|c|d\n3\nc"},
    {"claim": "`is_digit(s)` and `is_alpha(s)` (every character is one)",
     "run": """main {
    echo(is_digit("123"))
    echo(is_digit("12a"))
    echo(is_alpha("abc"))
    echo(is_alpha("ab1"))
}
""", "out": "true\nfalse\ntrue\nfalse"},
    {"claim": "`parse_int(s)` (a `Result[int, string]`)",
     "run": """main {
    match parse_int("42") {
        Ok(value) { echo(value + 1) }
        Err(error) { echo("err") }
    }
    match parse_int("4x") {
        Ok(value) { echo(value) }
        Err(error) { echo("err") }
    }
}
""", "out": "43\nerr"},
    {"claim": "`replace(s, from, to)`, `pad_start(s, width, fill)`, `find(s, part)` (an `Option[int]` index)",
     "run": """main {
    echo(replace("a-b-c", "-", "+"))
    echo(pad_start("7", 3, "0"))
    echo(find("hello", "l").unwrap_or(-1))
    echo(find("hello", "z").unwrap_or(-1))
}
""", "out": "a+b+c\n007\n2\n-1"},
    {"claim": "`char_code(c)` (the code of a one-character string: `char_code(\"A\")` is `65`)",
     "run": """main {
    echo(char_code("A"))
    echo(char_code("a"))
}
""", "out": "65\n97"},

    # ---------------------------------------------------------------- arrays
    {"claim": "`contains(xs, v)`, `sort(&mut xs)`, `reverse(&mut xs)`",
     "run": """main {
    mut xs := [3, 1, 2]
    echo(len(xs))
    push(&mut xs, 5)
    echo(len(xs))
    echo(pop(&mut xs))
    echo(len(xs))
    echo(contains(xs, 2))
    echo(contains(xs, 9))
    sort(&mut xs)
    echo("{xs[0]}{xs[1]}{xs[2]}")
    reverse(&mut xs)
    echo("{xs[0]}{xs[1]}{xs[2]}")
}
""", "out": "3\n4\n5\n3\ntrue\nfalse\n123\n321"},
    {"claim": "`slice(xs, from, to)` (a copy of the elements",
     "run": """main {
    xs := [10, 20, 30, 40]
    mut s := slice(xs, 1, 3)
    s[0] = 99
    echo(len(s))
    echo(s[1])
    echo(xs[1])
    echo(len(xs))
}
""", "out": "2\n30\n20\n4"},
    {"claim": "`map(&xs, f)`, `filter(&xs, f)`, `fold(&xs, init, f)`",
     "run": """main {
    xs := [1, 2, 3, 4]
    d := map(&xs, fn(x: int) -> int { x * 2 })
    echo(d[3])
    e := filter(&xs, fn(x: int) -> bool { x % 2 == 0 })
    echo(len(e))
    echo(e[0])
    echo(fold(&xs, 100, fn(acc: int, x: int) -> int { acc - x }))
    echo(len(xs))
}
""", "out": "8\n2\n2\n90\n4"},
    {"claim": "`sort_by(&mut xs, fn(a: T, b: T) -> bool { ... })` (stable; true when `a` goes first)",
     "run": """struct P { k: int, n: string }
main {
    mut xs := [P(k: 2, n: "a"), P(k: 1, n: "b"), P(k: 2, n: "c"), P(k: 1, n: "d")]
    sort_by(&mut xs, fn(a: P, b: P) -> bool { a.k < b.k })
    for p in &xs { echo(p.n) }
}
""", "out": "b\nd\na\nc"},
    {"claim": "Closures: `fn(a: int, b: int) -> int { a + b }`.",
     "run": """main {
    add := fn(a: int, b: int) -> int { a + b }
    echo(add(2, 3))
}
""", "out": "5"},

    # ---------------------------------------------------------------- maps
    {"claim": "`Map[K, V]`: literal `{\"a\": 1}` (empty `{}` needs a type)",
     "check": """main {
    m := {}
}
""", "err": "SFR-E0048"},
    {"claim": "`Map[K, V]`: literal `{\"a\": 1}` (empty `{}` needs a type)",
     "run": """main {
    m := {"a": 1}
    e: Map[string, int] := {}
    echo(m.len())
    echo(e.len())
}
""", "out": "1\n0"},
    {"claim": "`m.get(k)` returns `Option[V]`, `m.insert(k, v)`, `m.has(k)`, `m.remove(k)`",
     "run": """main {
    mut m := {"b": 1}
    m.insert("a", 2)
    echo(m.get("a").unwrap_or(0))
    echo(m.get("z").is_none())
    echo(m.has("b"))
    echo(m.has("z"))
    m.remove("b")
    echo(m.has("b"))
}
""", "out": "2\ntrue\ntrue\nfalse\nfalse"},
    {"claim": "`m.len()`, `for k, v in &m { ... }`",
     "run": """main {
    mut m := {"a": 1}
    m.insert("b", 2)
    echo(m.len())
    mut total := 0
    for k, v in &m { total = total + v }
    echo(total)
    echo(m.len())
}
""", "out": "2\n3\n2"},
    # "`m.keys()` and `m.values()` in insertion order" is false (key order); see the top of the file.
    # Only the part that holds for one entry inserted after another with a larger key is not
    # worth a check: it would not tell insertion order from key order.

    # ---------------------------------------------------------------- Option and Result
    {"claim": "h := half(n)? // `?` returns an Err to the caller",
     "run": """half(n: int) -> Result[int, string] {
    if n % 2 != 0 { return Result.Err(error: "odd") }
    return Result.Ok(value: n / 2)
}
q(n: int) -> Result[int, string] {
    h := half(n)?
    echo("not reached")
    return half(h)
}
main {
    match q(3) {
        Ok(value) { echo(value) }
        Err(error) { echo("failed: " + error) }
    }
    match q(12) {
        Ok(value) { echo(value) }
        Err(error) { echo("failed: " + error) }
    }
}
""", "out": "failed: odd\nnot reached\n3"},
    {"claim": "`Option[T]` is `Option.Some(value: x)` or `Option.None`; methods `unwrap_or`, `is_some`, `is_none`",
     "run": """main {
    a := Option.Some(value: 3)
    b: Option[int] := Option.None
    echo(a.unwrap_or(0))
    echo(b.unwrap_or(0))
    c := Option.Some(value: 3)
    d: Option[int] := Option.None
    echo(c.is_some())
    echo(d.is_some())
    e := Option.Some(value: 3)
    f: Option[int] := Option.None
    echo(e.is_none())
    echo(f.is_none())
}
""", "out": "3\n0\ntrue\nfalse\nfalse\ntrue"},
    {"claim": "`map`, `and_then`, `ok_or`, `expect`. `Result[T, E]`",
     "run": """main {
    o := Option.Some(value: 3)
    echo(o.map(fn(x: int) -> int { x * 10 }).unwrap_or(0))
    p := Option.Some(value: 3)
    echo(p.and_then(fn(x: int) -> Option[int] { Option.Some(value: x + 1) }).unwrap_or(0))
    q := Option.Some(value: 3)
    echo(q.and_then(fn(x: int) -> Option[int] { Option.None }).is_none())
    n: Option[int] := Option.None
    match n.ok_or("missing") {
        Ok(value) { echo(value) }
        Err(error) { echo("err " + error) }
    }
    s := Option.Some(value: 7)
    echo(s.expect("must"))
}
""", "out": "30\n4\ntrue\nerr missing\n7"},
    {"claim": "methods `unwrap_or`, `is_some`, `is_none`, `map`, `and_then`, `ok_or`, `expect`",
     "run": """main {
    n: Option[int] := Option.None
    echo(n.expect("no value here"))
}
""", "err": "no value here"},
    {"claim": "`Result[T, E]` is `Result.Ok(value: x)` or `Result.Err(error: e)`; methods `map`, `map_err`, `and_then`, `unwrap_or_else`, `expect`.",
     "run": """f(ok: bool) -> Result[int, string] {
    if ok { return Result.Ok(value: 4) }
    return Result.Err(error: "bad")
}
main {
    echo(f(true).map(fn(x: int) -> int { x * 2 }).unwrap_or_else(fn(e: string) -> int { 0 }))
    match f(false).map_err(fn(e: string) -> string { "wrapped " + e }) {
        Ok(value) { echo(value) }
        Err(error) { echo(error) }
    }
    echo(f(true).and_then(fn(x: int) -> Result[int, string] { Result.Ok(value: x + 1) }).expect("x"))
    echo(f(false).unwrap_or_else(fn(e: string) -> int { len(e) }))
    echo(f(true).expect("x"))
}
""", "out": "8\nwrapped bad\n5\n3\n4"},
    {"claim": "methods `map`, `map_err`, `and_then`, `unwrap_or_else`, `expect`.",
     "run": """main {
    r: Result[int, string] := Result.Err(error: "boom")
    echo(r.expect("needed"))
}
""", "err": "needed"},
    {"claim": "`panic(message)` stops the program.",
     "run": """main {
    echo("before")
    x := 1
    if x > 0 { panic("stop here") }
    echo("after")
}
""", "err": "stop here"},

    # ---------------------------------------------------------------- decimal
    {"claim": "A literal ends in `d`: `19.99d`, `5d`, `0.085d`, `-2.5d`. `0.1d + 0.2d == 0.3d`.",
     "run": """main {
    echo(19.99d)
    echo(5d)
    echo(0.085d)
    echo(-2.5d)
    echo(0.1d + 0.2d == 0.3d)
}
""", "out": "19.99\n5\n0.085\n-2.5\ntrue"},
    {"claim": "`+ - * %` are exact",
     "run": """main {
    echo(1.25d + 0.005d)
    echo(1.25d - 0.005d)
    echo(1.25d * 0.5d)
    echo(7.5d % 2d)
    echo(0.000000001d * 0.000000001d)
}
""", "out": "1.255\n1.245\n0.625\n1.5\n0.000000000000000001"},
    {"claim": "(a product that needs more than 18 places stops the program)",
     "run": """main {
    a := 0.0000000001d
    b := 0.000000001d
    echo(a * b)
}
""", "err": "SFR-E0100"},
    {"claim": "Comparisons work as usual.",
     "run": """main {
    echo(1.5d < 2d)
    echo(2.50d == 2.5d)
    echo(3d >= 3.0d)
    echo(-1d > 0d)
}
""", "out": "true\ntrue\ntrue\nfalse"},
    {"claim": "Overflow and division by zero stop the program.",
     "run": """main {
    a := 1000000000000000000000d
    echo(a * a * a * a)
}
""", "err": "SFR-E0020"},
    {"claim": "Overflow and division by zero stop the program.",
     "run": """main {
    z := 0d
    echo(div(1d, z, 2, Rounding.HalfUp))
}
""", "err": "SFR-E0019"},
    {"claim": "Overflow and division by zero stop the program.",
     "run": """main {
    z := 0d
    echo(5d % z)
}
""", "err": "SFR-E0019"},
    {"claim": "`/` never rounds on its own.",
     "check": """main {
    x := 7d
    echo(x / 3d)
}
""", "err": "SFR-E0099"},
    {"claim": "`/` never rounds on its own.",
     "check": """main {
    x := 7d
    y := 2d
    echo(x / y)
}
""", "err": "SFR-E0099"},
    {"claim": "`x / 100d` compiles because dividing by a literal made of 2s and 5s (`2d`, `4d`, `10d`, `100d`, `0.5d`) always ends.",
     "run": """main {
    x := 7d
    echo(x / 100d)
    echo(x / 2d)
    echo(x / 4d)
    echo(x / 10d)
    echo(x / 0.5d)
}
""", "out": "0.07\n3.5\n1.75\n0.7\n14"},
    {"claim": "`div(a, b, places, Rounding.HalfUp)` gives `a / b` rounded once to `places` (0 to 18)",
     "run": """main {
    echo(div(2d, 3d, 4, Rounding.HalfUp))
    echo(div(2d, 3d, 0, Rounding.HalfUp))
    echo(div(2d, 3d, 18, Rounding.HalfUp))
    echo(div(1d, 8d, 2, Rounding.HalfUp))
}
""", "out": "0.6667\n1\n0.666666666666666667\n0.13"},
    {"claim": "`div(a, b, places, Rounding.HalfUp)` gives `a / b` rounded once to `places` (0 to 18)",
     "check": """main {
    echo(div(2d, 3d, 19, Rounding.HalfUp))
}
""", "err": "SFR-E0087"},
    {"claim": "`mul(a, b, places, Rounding.HalfUp)` a rounded product",
     "run": """main {
    echo(mul(1.25d, 0.5d, 2, Rounding.HalfUp))
    echo(mul(1.25d, 0.5d, 2, Rounding.Down))
}
""", "out": "0.63\n0.62"},
    {"claim": "A value keeps its places: `3.40d * 3d` prints `10.20`.",
     "run": """main {
    echo(3.40d * 3d)
}
""", "out": "10.20"},
    {"claim": "`decimal` never mixes with `int` or `float`",
     "check": """main {
    echo(1.5d + 1)
}
""", "err": "SFR-E0008"},
    {"claim": "`decimal` never mixes with `int` or `float`",
     "check": """main {
    echo(1.5d + 1.5)
}
""", "err": "SFR-E0008"},
    {"claim": "convert with `to_decimal(n)` (int to decimal) and `to_int(d)` (rounds toward zero).",
     "run": """main {
    echo(to_decimal(7) + 0.5d)
    echo(to_int(7.9d))
    echo(to_int(-7.9d))
}
""", "out": "7.5\n7\n-7"},
    {"claim": "There is no conversion from `float`.",
     "check": """main {
    echo(to_decimal(1.5))
}
""", "err": "SFR-E0008"},
    {"claim": "`round_to(d, places)` rounds half away from zero to `places` (0 to 18): `round_to(2.345d, 2)` is `2.35`, `round_to(-2.345d, 2)` is `-2.35`.",
     "run": """main {
    echo(round_to(2.345d, 2))
    echo(round_to(-2.345d, 2))
    echo(round_to(2.344d, 2))
    echo(round_to(2.5d, 0))
    echo(round_to(2.345d, 18))
}
""", "out": "2.35\n-2.35\n2.34\n3\n2.345000000000000000"},
    {"claim": "`round_to(d, places)` rounds half away from zero to `places` (0 to 18)",
     "check": """main {
    echo(round_to(2.345d, 19))
}
""", "err": "SFR-E0087"},
    {"claim": "A third argument chooses another rounding: `round_to(d, 2, Rounding.Down)`. `to_int(d, Rounding.Down)` likewise.",
     "run": """main {
    echo(round_to(2.345d, 2, Rounding.Down))
    echo(round_to(-2.349d, 2, Rounding.Down))
    echo(to_int(7.9d, Rounding.Down))
    echo(to_int(7.5d, Rounding.HalfUp))
    echo(to_int(-7.5d, Rounding.HalfUp))
    echo(to_int(7.1d, Rounding.Up))
}
""", "out": "2.34\n-2.34\n7\n8\n-8\n8"},
    {"claim": "`abs`, `min`, `max`, `sign` take decimals.",
     "run": """main {
    echo(abs(-2.5d))
    echo(min(1.5d, 2.25d))
    echo(max(1.5d, 2.25d))
    echo(sign(-0.5d))
    echo(sign(0d))
    echo(sign(3.1d))
}
""", "out": "2.5\n1.5\n2.25\n-1\n0\n1"},
    {"claim": "`sum(xs)` adds up an `[int]`, `[decimal]` or `[money]`",
     "run": """main {
    echo(sum([1, 2, 3]))
    echo(sum([1.5d, 2.25d]))
    echo(sum([money(1.50d, "EUR"), money(2d, "EUR")]))
}
""", "out": "6\n3.75\nEUR 3.50"},
    {"claim": "an empty `[money]` has no currency, so for a list that may be empty write `sum(xs, money(0d, \"EUR\"))`.",
     "run": """main {
    e: [money] := []
    echo(sum(e))
}
""", "err": "SFR-E0047"},
    {"claim": "an empty `[money]` has no currency, so for a list that may be empty write `sum(xs, money(0d, \"EUR\"))`.",
     "run": """main {
    e: [money] := []
    echo(sum(e, money(0d, "EUR")))
    echo(sum([money(1.50d, "EUR")], money(0d, "EUR")))
}
""", "out": "EUR 0.00\nEUR 1.50"},
    {"claim": "`parse_decimal(s)` returns `Result[decimal, string]`.",
     "run": """main {
    match parse_decimal("12.50") {
        Ok(value) { echo(value + 1d) }
        Err(error) { echo("err") }
    }
    match parse_decimal("12,5") {
        Ok(value) { echo(value) }
        Err(error) { echo("err") }
    }
}
""", "out": "13.50\nerr"},

    # ---------------------------------------------------------------- money (from the second bullet on)
    {"claim": "`money(19.99d, \"USD\")` builds one from a decimal and an ISO 4217 code.",
     "run": """main {
    echo(money(19.99d, "USD"))
}
""", "out": "USD 19.99"},
    {"claim": "Each currency has its number of minor units (EUR, USD, GBP: 2; JPY: 0; KWD: 3).",
     "run": """main {
    echo(amount(money(5d, "EUR")))
    echo(amount(money(5d, "USD")))
    echo(amount(money(5d, "GBP")))
    echo(amount(money(5d, "JPY")))
    echo(amount(money(5d, "KWD")))
}
""", "out": "5.00\n5.00\n5.00\n5\n5.000"},
    {"claim": "An amount finer than the currency allows (`money(1.999d, \"USD\")`) or an unknown code stops the program.",
     "run": """main {
    d := 1.999d
    echo(money(d, "USD"))
}
""", "err": "SFR-E0071"},
    {"claim": "An amount finer than the currency allows",
     "run": """main {
    d := 1.5d
    echo(money(d, "JPY"))
}
""", "err": "SFR-E0071"},
    {"claim": "An amount finer than the currency allows",
     "run": """main {
    echo(money(1.234d, "KWD"))
    d := 1.2345d
    echo(money(d, "KWD"))
}
""", "err": "SFR-E0071"},
    {"claim": "or an unknown code stops the program.",
     "run": """main {
    c := "XYZ"
    echo(money(1d, c))
}
""", "err": "SFR-E0071"},
    {"claim": "`money(d, \"USD\", Rounding.HalfUp)` rounds `d` to the minor unit instead.",
     "run": """main {
    echo(money(1.995d, "USD", Rounding.HalfUp))
    echo(money(1.994d, "USD", Rounding.HalfUp))
}
""", "out": "USD 2.00\nUSD 1.99"},
    {"claim": "Nothing rounds without saying how.",
     "check": """main {
    m := money(1d, "EUR")
    echo(mul(m, 0.5d))
}
""", "err": "SFR-E0098"},
    # One line per value: HalfUp HalfEven HalfDown Up Down Floor Ceiling.
    # 2.5 tells HalfUp from HalfEven and HalfDown; 3.5 tells HalfEven from HalfDown; 2.4 tells Up
    # from HalfUp; -2.6 tells Floor from Down and Up from Ceiling; -2.5 the half rules below zero.
    {"claim": "`Rounding` is one of `Rounding.HalfUp` (ties away from zero: commercial rounding), `Rounding.HalfEven` (banker's), `Rounding.HalfDown`, `Rounding.Up` (away from zero), `Rounding.Down` (toward zero), `Rounding.Floor`, `Rounding.Ceiling`.",
     "run": """main {
    xs := [2.5d, 3.5d, -2.5d, 2.4d, 2.6d, -2.6d]
    for x in &xs {
        echo("{x}: {round_to(x, 0, Rounding.HalfUp)} {round_to(x, 0, Rounding.HalfEven)} {round_to(x, 0, Rounding.HalfDown)} {round_to(x, 0, Rounding.Up)} {round_to(x, 0, Rounding.Down)} {round_to(x, 0, Rounding.Floor)} {round_to(x, 0, Rounding.Ceiling)}")
    }
}
""", "out": "2.5: 3 2 2 3 2 2 3\n3.5: 4 4 3 4 3 3 4\n-2.5: -3 -2 -2 -3 -2 -3 -2\n2.4: 2 2 2 3 2 2 3\n2.6: 3 3 3 3 2 2 3\n-2.6: -3 -3 -3 -3 -2 -3 -2"},
    {"claim": "`+`, `-`, comparisons, `abs`, `min`, `max` work within one currency",
     "run": """main {
    a := money(1.50d, "EUR")
    b := money(0.75d, "EUR")
    echo(a + b)
    echo(a - b)
    echo(a > b)
    echo(a == b)
    echo(abs(b - a))
    echo(min(a, b))
    echo(max(a, b))
}
""", "out": "EUR 2.25\nEUR 0.75\ntrue\nfalse\nEUR 0.75\nEUR 0.75\nEUR 1.50"},
    {"claim": "mixing two currencies stops the program.",
     "run": """main {
    a: money := money(1d, "EUR")
    b: money := money(1d, "USD")
    echo(a + b)
}
""", "err": "SFR-E0070"},
    {"claim": "mixing two currencies stops the program.",
     "run": """main {
    a: money := money(1d, "EUR")
    b: money := money(1d, "USD")
    echo(a - b)
}
""", "err": "SFR-E0070"},
    {"claim": "mixing two currencies stops the program.",
     "run": """main {
    a: money := money(1d, "EUR")
    b: money := money(1d, "USD")
    echo(a < b)
}
""", "err": "SFR-E0070"},
    {"claim": "mixing two currencies stops the program.",
     "run": """main {
    a: money := money(1d, "EUR")
    b: money := money(1d, "USD")
    echo(min(a, b))
}
""", "err": "SFR-E0070"},
    {"claim": "mixing two currencies stops the program.",
     "run": """main {
    a: money := money(1d, "EUR")
    b: money := money(1d, "USD")
    echo(max(a, b))
}
""", "err": "SFR-E0070"},
    {"claim": "`m * n` with an `int` is exact.",
     "run": """main {
    a := money(0.10d, "EUR")
    echo(a * 3)
    echo(3 * a)
}
""", "out": "EUR 0.30\nEUR 0.30"},
    {"claim": "`sign(m)` is `-1`, `0` or `1`.",
     "run": """main {
    echo(sign(money(-1.5d, "EUR")))
    echo(sign(money(0d, "EUR")))
    echo(sign(money(0.01d, "EUR")))
}
""", "out": "-1\n0\n1"},
    {"claim": "`mul(m, d, Rounding.HalfUp)`: money times a `decimal` or `int` (a rate, a percentage as `0.19d`), exact, then rounded once to the minor unit.",
     "run": """main {
    m := money(10.05d, "EUR")
    echo(mul(m, 0.19d, Rounding.HalfUp))
    echo(mul(m, 0.19d, Rounding.Down))
    echo(mul(m, 3, Rounding.HalfUp))
}
""", "out": "EUR 1.91\nEUR 1.90\nEUR 30.15"},
    {"claim": "`div(m, d, Rounding.HalfUp)`: money divided by a `decimal` or `int`.",
     "run": """main {
    m := money(10d, "EUR")
    echo(div(m, 3d, Rounding.HalfUp))
    echo(div(m, 3, Rounding.Up))
}
""", "out": "EUR 3.33\nEUR 3.34"},
    {"claim": "`prorate(m, part, whole, Rounding.HalfUp)`: `m * part / whole`, exact, rounded once; `part` and `whole` are two `int`s, two `decimal`s, or two `money` values (`prorate(m, 15, 31, r)`, `prorate(m, 19d, 100d, r)`, `prorate(m, paid, invoiced, r)`).",
     "run": """main {
    m := money(100d, "EUR")
    r := Rounding.HalfUp
    paid := money(1d, "EUR")
    invoiced := money(3d, "EUR")
    echo(prorate(m, 15, 31, r))
    echo(prorate(m, 19d, 100d, r))
    echo(prorate(m, paid, invoiced, r))
    echo(prorate(money(0.10d, "EUR"), 15, 100, r))
}
""", "out": "EUR 48.39\nEUR 19.00\nEUR 33.33\nEUR 0.02"},
    {"claim": "`ratio(a, b, places, Rounding.HalfUp)`: one amount divided by another, a `decimal` rounded to `places`.",
     "run": """main {
    a := money(1d, "EUR")
    b := money(3d, "EUR")
    echo(ratio(a, b, 4, Rounding.HalfUp))
    echo(ratio(b, a, 2, Rounding.HalfUp))
}
""", "out": "0.3333\n3.00"},
    {"claim": "To apply such a share to money, use `prorate(m, a, b, r)` instead.",
     "run": """main {
    m := money(100d, "EUR")
    a := money(1d, "EUR")
    b := money(3d, "EUR")
    echo(prorate(m, a, b, Rounding.HalfUp))
}
""", "out": "EUR 33.33"},
    {"claim": "`round_to(m, 0, Rounding.HalfUp)`: money rounded to a coarser unit (whole euros).",
     "run": """main {
    echo(round_to(money(12.50d, "EUR"), 0, Rounding.HalfUp))
    echo(round_to(money(12.49d, "EUR"), 0, Rounding.HalfUp))
}
""", "out": "EUR 13.00\nEUR 12.00"},
    {"claim": "`m * d` with a `decimal`, `m / x`, `m % x` and `money * money` are compile errors",
     "check": """main {
    m := money(1d, "EUR")
    echo(m * 0.5d)
}
""", "err": "SFR-E0097"},
    {"claim": "`m * d` with a `decimal`, `m / x`, `m % x` and `money * money` are compile errors",
     "check": """main {
    m := money(1d, "EUR")
    echo(m / 2)
}
""", "err": "SFR-E0008"},
    {"claim": "`m * d` with a `decimal`, `m / x`, `m % x` and `money * money` are compile errors",
     "check": """main {
    m := money(1d, "EUR")
    echo(m % 2)
}
""", "err": "SFR-E0008"},
    {"claim": "`m * d` with a `decimal`, `m / x`, `m % x` and `money * money` are compile errors",
     "check": """main {
    m := money(1d, "EUR")
    echo(m * m)
}
""", "err": "SFR-E0008"},
    {"claim": "`split(m, n, Leftover.Spread)` gives `n` parts that add up to `m`: each is `m / n` rounded toward zero, and the left-over minor units go one each to the first parts (`Leftover.Spread`), all to the first part (`Leftover.First`), or all to the last part (`Leftover.Last`).",
     "run": """main {
    echo(split(money(1.01d, "EUR"), 3, Leftover.Spread))
    echo(split(money(1.01d, "EUR"), 3, Leftover.First))
    echo(split(money(1.01d, "EUR"), 3, Leftover.Last))
    echo(split(money(1.01d, "EUR"), 4, Leftover.Spread))
    echo(sum(split(money(1.01d, "EUR"), 3, Leftover.Spread)))
}
""", "out": "[EUR 0.34, EUR 0.34, EUR 0.33]\n[EUR 0.35, EUR 0.33, EUR 0.33]\n[EUR 0.33, EUR 0.33, EUR 0.35]\n[EUR 0.26, EUR 0.25, EUR 0.25, EUR 0.25]\nEUR 1.01"},
    # 0.10 by 1:2:4 is 1.43, 2.86, 5.71 cents: floors 1, 2, 5, two cents left go to the largest
    # remainders (.86, .71). 0.05 by money 1:2 is 1.67, 3.33: the one cent goes to the first.
    {"claim": "`allocate(m, weights)` splits in proportion to `[int]`, `[decimal]` or `[money]` weights with the largest-remainder method",
     "run": """main {
    echo(allocate(money(0.10d, "EUR"), [1, 2, 4]))
    echo(allocate(money(100d, "EUR"), [70, 30]))
    echo(allocate(money(1.00d, "EUR"), [0.5d, 0.25d, 0.25d]))
    echo(allocate(money(0.05d, "EUR"), [money(1d, "EUR"), money(2d, "EUR")]))
}
""", "out": "[EUR 0.01, EUR 0.03, EUR 0.06]\n[EUR 70.00, EUR 30.00]\n[EUR 0.50, EUR 0.25, EUR 0.25]\n[EUR 0.02, EUR 0.03]"},
    {"claim": "(ties go to the earlier part;",
     "run": """main {
    echo(allocate(money(0.01d, "EUR"), [1, 1]))
    echo(allocate(money(0.02d, "EUR"), [1, 1, 1]))
    echo(allocate(money(1.00d, "EUR"), [1, 1, 1]))
}
""", "out": "[EUR 0.01, EUR 0.00]\n[EUR 0.01, EUR 0.01, EUR 0.00]\n[EUR 0.34, EUR 0.33, EUR 0.33]"},
    {"claim": "a weight of 0 gets nothing;",
     "run": """main {
    echo(allocate(money(0.01d, "EUR"), [0, 1, 1]))
    echo(allocate(money(1d, "EUR"), [2, 0, 1]))
}
""", "out": "[EUR 0.00, EUR 0.01, EUR 0.00]\n[EUR 0.67, EUR 0.00, EUR 0.33]"},
    {"claim": "no weights, a negative weight or only zeros stops the program)",
     "run": """main {
    w: [int] := []
    echo(len(allocate(money(1d, "EUR"), w)))
}
""", "err": "SFR-E0047"},
    {"claim": "no weights, a negative weight or only zeros stops the program)",
     "run": """main {
    echo(len(allocate(money(1d, "EUR"), [1, -1, 2])))
}
""", "err": "SFR-E0047"},
    {"claim": "no weights, a negative weight or only zeros stops the program)",
     "run": """main {
    echo(len(allocate(money(1d, "EUR"), [0, 0])))
}
""", "err": "SFR-E0047"},
    {"claim": "Both work on negative amounts.",
     "run": """main {
    echo(split(money(-1.01d, "EUR"), 3, Leftover.Spread))
    echo(split(money(-1.01d, "EUR"), 3, Leftover.Last))
    echo(allocate(money(-0.10d, "EUR"), [1, 2, 4]))
    echo(allocate(money(-0.01d, "EUR"), [1, 1]))
}
""", "out": "[EUR -0.34, EUR -0.34, EUR -0.33]\n[EUR -0.33, EUR -0.33, EUR -0.35]\n[EUR -0.01, EUR -0.03, EUR -0.06]\n[EUR -0.01, EUR 0.00]"},
    {"claim": "`convert(m, to, rate, Rounding.HalfUp)` multiplies (`rate` = units of `to` per unit of `m`'s currency); `convert_div(m, to, rate, Rounding.HalfUp)` divides (`rate` = units of `m`'s currency per unit of `to`).",
     "run": """main {
    m := money(10d, "EUR")
    echo(convert(m, "USD", 1.0851d, Rounding.HalfUp))
    echo(convert(m, "JPY", 161.234d, Rounding.HalfUp))
    echo(convert_div(m, "USD", 0.9216d, Rounding.HalfUp))
    echo(convert_div(m, "USD", 0.8d, Rounding.HalfUp))
}
""", "out": "USD 10.85\nJPY 1612\nUSD 10.85\nUSD 12.50"},
    {"claim": "The rate must be above zero, otherwise the program stops.",
     "run": """main {
    r := 0d
    echo(convert(money(10d, "EUR"), "USD", r, Rounding.HalfUp))
}
""", "err": "SFR-E0047"},
    {"claim": "The rate must be above zero, otherwise the program stops.",
     "run": """main {
    r := -1d
    echo(convert(money(10d, "EUR"), "USD", r, Rounding.HalfUp))
}
""", "err": "SFR-E0047"},
    {"claim": "The rate must be above zero, otherwise the program stops.",
     "run": """main {
    r := 0d
    echo(convert_div(money(10d, "EUR"), "USD", r, Rounding.HalfUp))
}
""", "err": "SFR-E0047"},
    {"claim": "The rate must be above zero, otherwise the program stops.",
     "run": """main {
    r := -2d
    echo(convert_div(money(10d, "EUR"), "USD", r, Rounding.HalfUp))
}
""", "err": "SFR-E0047"},
    {"claim": "`amount(m)` gives the decimal amount (with the currency's places) and `currency(m)` the code",
     "run": """main {
    m := money(19.9d, "USD")
    echo(amount(m))
    echo(amount(m) * 2d)
    echo(currency(m))
    echo(amount(money(7d, "KWD")))
}
""", "out": "19.90\n39.80\nUSD\n7.000"},
    {"claim": "Printing gives `USD 19.99`.",
     "run": """main {
    m := money(19.99d, "USD")
    echo(m)
    echo(to_string(m))
    echo("{m}")
}
""", "out": "USD 19.99\nUSD 19.99\nUSD 19.99"},

    # ---------------------------------------------------------------- date
    {"claim": "`date(2026, 12, 15)` builds one (an impossible day stops the program)",
     "run": """main {
    echo(date(2026, 12, 15))
    m := 2
    echo(date(2026, m, 30))
}
""", "err": "SFR-E0103"},
    {"claim": "`parse_date(\"2026-12-15\")` returns `Result[date, string]` for exactly `YYYY-MM-DD`.",
     "run": """main {
    xs := ["2026-12-15", "2026-12-5", "15.12.2026", "2026-02-30", " 2026-12-15", "2026-12-15T00:00", "26-12-15"]
    for s in &xs {
        match parse_date(s) {
            Ok(value) { echo("ok {value}") }
            Err(error) { echo("err") }
        }
    }
}
""", "out": "ok 2026-12-15\nerr\nerr\nerr\nerr\nerr\nerr"},
    {"claim": "Printing and `to_string(d)` give `2026-12-15`.",
     "run": """main {
    d := date(2026, 12, 15)
    echo(d)
    echo("due " + to_string(d))
}
""", "out": "2026-12-15\ndue 2026-12-15"},
    {"claim": "Dates compare with `==`, `<`, `<=` and so on, and can be map keys.",
     "run": """main {
    a := date(2026, 1, 31)
    b := date(2026, 2, 1)
    echo(a < b)
    echo(a <= a)
    echo(a == b)
    echo(a != b)
    echo(b > a)
    echo(b >= a)
    mut m: Map[date, int] := {}
    m.insert(date(2026, 3, 1), 1)
    m.insert(date(2026, 1, 1), 2)
    echo(m.get(date(2026, 1, 1)).unwrap_or(0))
}
""", "out": "true\ntrue\nfalse\ntrue\ntrue\ntrue\n2"},
    {"claim": "`year(d)`, `month(d)`, `day(d)`, `weekday(d)` (1 Monday to 7 Sunday), `day_of_year(d)`, `days_in_month(d)`, `is_leap_year(y)`, `start_of_month(d)`, `end_of_month(d)`.",
     "run": """main {
    d := date(2024, 3, 15)
    echo(year(d))
    echo(month(d))
    echo(day(d))
    echo(weekday(d))
    echo(weekday(date(2026, 12, 21)))
    echo(weekday(date(2026, 12, 20)))
    echo(day_of_year(d))
    echo(days_in_month(date(2024, 2, 10)))
    echo(days_in_month(date(2023, 2, 10)))
    echo(is_leap_year(2024))
    echo(is_leap_year(1900))
    echo(is_leap_year(2000))
    echo(start_of_month(d))
    echo(end_of_month(d))
    echo(end_of_month(date(2023, 2, 3)))
}
""", "out": "2024\n3\n15\n5\n1\n7\n75\n29\n28\ntrue\nfalse\ntrue\n2024-03-01\n2024-03-31\n2023-02-28"},
    {"claim": "`days_between(a, b)` is the calendar days from `a` to `b` (negative when `b` is earlier); `add_days(d, n)`.",
     "run": """main {
    a := date(2026, 1, 31)
    b := date(2026, 3, 1)
    echo(days_between(a, b))
    echo(days_between(b, a))
    echo(add_days(a, 1))
    echo(add_days(a, -31))
}
""", "out": "29\n-29\n2026-02-01\n2025-12-31"},
    {"claim": "`b - a` and `d + 1` do not compile.",
     "check": """main {
    a := date(2026, 1, 31)
    b := date(2026, 3, 1)
    echo(b - a)
}
""", "err": "SFR-E0104"},
    {"claim": "`b - a` and `d + 1` do not compile.",
     "check": """main {
    d := date(2026, 1, 31)
    echo(d + 1)
}
""", "err": "SFR-E0104"},
    {"claim": "`add_months(d, n, MonthEnd.Clamp)` and `add_years(d, n, MonthEnd.Clamp)` take the last day when the month is too short (31 January plus one month is 28 or 29 February)",
     "run": """main {
    echo(add_months(date(2026, 1, 31), 1, MonthEnd.Clamp))
    echo(add_months(date(2024, 1, 31), 1, MonthEnd.Clamp))
    echo(add_months(date(2026, 1, 15), 1, MonthEnd.Clamp))
    echo(add_months(date(2026, 3, 31), -1, MonthEnd.Clamp))
    echo(add_years(date(2024, 2, 29), 1, MonthEnd.Clamp))
    echo(add_years(date(2024, 2, 29), 4, MonthEnd.Clamp))
}
""", "out": "2026-02-28\n2024-02-29\n2026-02-15\n2026-02-28\n2025-02-28\n2028-02-29"},
    {"claim": "`MonthEnd.Reject` stops the program instead.",
     "run": """main {
    echo(add_months(date(2026, 1, 15), 1, MonthEnd.Reject))
    echo(add_months(date(2026, 1, 31), 1, MonthEnd.Reject))
}
""", "err": "SFR-E0103"},
    {"claim": "`MonthEnd.Reject` stops the program instead.",
     "run": """main {
    echo(add_years(date(2024, 2, 29), 1, MonthEnd.Reject))
}
""", "err": "SFR-E0103"},
    {"claim": "`months_between(a, b, MonthEnd.Clamp)` counts whole months the same way.",
     "run": """main {
    echo(months_between(date(2026, 1, 31), date(2026, 2, 28), MonthEnd.Clamp))
    echo(months_between(date(2026, 1, 31), date(2026, 2, 27), MonthEnd.Clamp))
    echo(months_between(date(2026, 1, 15), date(2026, 4, 14), MonthEnd.Clamp))
    echo(months_between(date(2026, 1, 15), date(2026, 4, 15), MonthEnd.Clamp))
}
""", "out": "1\n0\n2\n3"},
    {"claim": "Work out each date of a schedule from the start date, not from the previous date.",
     "run": """main {
    start := date(2026, 1, 31)
    echo(add_months(start, 2, MonthEnd.Clamp))
    echo(add_months(add_months(start, 1, MonthEnd.Clamp), 1, MonthEnd.Clamp))
}
""", "out": "2026-03-31\n2026-03-28"},
    # 2026-02-28 to 2026-03-31 tells all four apart: Actual 31; 30E/360 32 (D2 31 -> 30);
    # 30/360 US 30 (D1 last of February -> 30, then D2 31 -> 30); Bond Basis 33 (D1 stays 28,
    # so D2 stays 31).
    {"claim": "Interest days: `day_count(a, b, DayCount.Actual)`, `DayCount.Thirty360European` (30E/360), `DayCount.Thirty360US`, `DayCount.Thirty360BondBasis`.",
     "run": """main {
    a := date(2026, 2, 28)
    b := date(2026, 3, 31)
    echo(day_count(a, b, DayCount.Actual))
    echo(day_count(a, b, DayCount.Thirty360European))
    echo(day_count(a, b, DayCount.Thirty360US))
    echo(day_count(a, b, DayCount.Thirty360BondBasis))
}
""", "out": "31\n32\n30\n33"},
    {"claim": "It returns days; divide with `prorate(m, days, 360, Rounding.HalfUp)`.",
     "run": """main {
    m := money(1000d, "EUR")
    days := day_count(date(2026, 1, 15), date(2026, 3, 15), DayCount.Thirty360European)
    echo(days)
    echo(prorate(m, days, 360, Rounding.HalfUp))
}
""", "out": "60\nEUR 166.67"},
]
