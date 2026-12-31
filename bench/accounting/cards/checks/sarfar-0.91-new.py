"""Checks of what cards/sarfar-0.91.md changes or adds to the 0.78 card: moving and lending, patterns of
variants with one field, `&mut` parameters, options read in place, contracts, strict decoding, secrets.
Format: see check_card.py."""
import importlib.util
from pathlib import Path

_s = importlib.util.spec_from_file_location("old_new", Path(__file__).parent / "sarfar-0.78-new.py")
_m = importlib.util.module_from_spec(_s)
_s.loader.exec_module(_m)
ENTRY, SHAPES, SHAPES_DOC, SHAPES_OUT, GOOD, GOOD_OUT, doc, line = (
    _m.ENTRY, _m.SHAPES, _m.SHAPES_DOC, _m.SHAPES_OUT, _m.GOOD, _m.GOOD_OUT, _m.doc, _m.line)


def run(claim, src, out):
    return {"claim": claim, "run": src, "out": out}


def stops(claim, src, err):
    return {"claim": claim, "run": src, "err": err}


def refused(claim, args, src=ENTRY, fn="invoice_totals"):
    return {"claim": claim, "call": (src, fn, args), "err": "SFR-E0122", "code": 5}


ROW = "struct R { n: int, xs: [int] }\n"
MAIN_ROWS = "main {\n    rows := [R(n: 1, xs: [1])]\n"

COPIED = "`int`, `bool`, `decimal`, `money`, `date` and `string` are copied, also when read out of a borrowed array or struct"
MOVED = "Arrays, maps, structs and `Option`s are moved: when assigned or stored (`ys := xs`, a field of a struct literal, `push`)"
KEEPS = "and when passed to a function that keeps its parameter (returns or stores it or its elements, or binds it to another name)"
READS = "A list that a function only reads (`len`, an index, a loop, a comparison, `match`, passing it on to a function that only reads) stays with the caller, whether declared `xs: [T]` or `xs: &[T]`"
MUT = "a function declares `rows: &mut [T]` and is called with `add(&mut rows, v)`. Inside it, `push(rows, v)`, `rows.push(v)`, `sort(rows)` and `rows[0] = v` work; another function of the program gets it as `&mut rows`."
ONE = "In a `match` arm, a variant with exactly one field takes a new name for it: `Circle(r)`, `Some(d)`, `Err(why)`."
SEVERAL = "A variant with several fields names them, `Rect(w, h)` or `Rect(w: a, h: b)`."
SHAPE = "enum Shape { Circle(radius: int), Rect(w: int, h: int) }\n"
LOCAL = "`unwrap_or` and `expect` take an `Option` in a local, so call one of them once, or on `clone(o)`; the others only look at it."
PLACE = "An `Option` field of a borrowed record is read in place when it holds a copied type: `l.paid.unwrap_or(zero)`."
OTHER = "For other contents write `clone(l.tags).unwrap_or(none)`, or a `match`, which leaves the record as it is."

REQ = "`requires` is checked on every call, before the body runs."
ENS = "`ensures` is checked at every `return`; `result` is the returned value."
INV = "`invariant` is about the fields of a struct and is checked whenever a value of it is built, by a literal or from JSON, and after every assignment to a field."
RES = "In a function that returns a `Result`, `result` is the value inside `Ok`, and an `Err` is returned without checking the `ensures`."
PAR = "A parameter named in an `ensures` is the value the caller passed, even if the body moved it; a `&mut` parameter is the value as the function leaves it."
ORDER = "Several lines are checked in the order written."
STOP = "The first that does not hold stops the program (`SFR-E0105`, with the rule and the values in it): nothing is returned, and no `match` or `?` catches it."
HOST = "Called by a host: an argument that breaks an `invariant` or a `requires` of the called function is refused before the body runs."
ANY = "Any other broken rule (an `ensures`, the `requires` of a helper, an `invariant` of a value the program builds) is an error of the program, not a refusal."
STEP = "Fields that only hold together change in one step: `a = Span(first: f, last: l, ..a)` (`..a` takes the other fields from `a`)."
LEND = "A field of a struct with an `invariant` cannot be lent as `&mut` (`push(&mut a.items, x)`): change a copy and assign it, `a.items = items`."

HOSTED = '''struct Part {
    n: int
    invariant n > 0
}

half(n: int) -> int
    requires n % 2 == 0
{
    return n / 2
}

@entry
f(n: int, part: Part) -> Result[Part, string]
    requires n < 100
    ensures result.n <= 40
{
    if n < 50 { return Result.Ok(value: Part(n: n)) }
    if n == 50 { return Result.Err(error: "fifty") }
    return Result.Ok(value: Part(n: half(n)))
}
'''


def host(claim, n, part=1, **want):
    return {"claim": claim, "call": (HOSTED, "f", f'{{"n": {n}, "part": {{"n": {part}}}}}'), **want}


SPAN = '''struct Span {
    first: date,
    last: date,
    items: [int]
    invariant first <= last
}

main {
    mut a := Span(first: date(2026, 1, 1), last: date(2026, 1, 31), items: [1])
    f := date(2026, 3, 1)
    l := date(2026, 3, 31)
'''
FORM = "a decimal in another form than a JSON number (`\"abc\"`, `\"NaN\"`, `\" 1\"`, `\"+1\"`, `\"1_000\"`; `\"1e2\"` is read as `100`)"
DEC = '@entry\nf(d: decimal, m: money[EUR]) -> [string] {\n    return [to_string(d), to_string(m)]\n}\n'


def dec(d, m='"1"'):
    return f'{{"d": {d}, "m": {{"amount": {m}, "currency": "EUR"}}}}'


HOW = ("How each type is written in JSON, in both directions: `int` is a number without a point (`3`); `decimal` a string (`\"0.19\"`; the number `0.19` is read as well, exactly, also as an `amount`); "
       "`money` and `money[EUR]` an object `{\"amount\": \"19.99\", \"currency\": \"EUR\"}`; `date` a string `\"2026-12-15\"`; `string` and `bool` as they are; `[T]` an array; a struct an object with its fields as keys; "
       "an enum's variant without fields the string of its name; `Map[string, V]` an object; `Option[T]` is `null` (or, in a document that is read, the key left out) for `Option.None`, and the value itself otherwise.")
KIND = "enum Kind { Book, Film }\n\n@entry\nf(k: Kind) -> Kind {\n    return k\n}\n"
SECRET = 'struct P {\n    name: string,\n    iban: secret[string]\n}\n\n'
STORED = "A parameter or a field declared so is read from the document as a string and is a secret from then on. It can be stored, passed on and compared with another secret (`a == secret(\"x\")`), not printed, joined, interpolated, measured or cut (`SFR-E0117`)."
MASK = "`mask(s, 4)` gives a plain `string`, `****` and the last 4 characters (`\"****3000\"`); it stops the program when that is more than half of the value."

CHECKS = [
    # ---- copied, moved, lent
    run(COPIED, ROW + 'main {\n    rows := [R(n: 1, xs: [1])]\n    names := ["a", "b"]\n    n := rows[0].n\n    s := names[0]\n    t := s\n    echo("{n} {s} {t} {names[0]} {rows[0].n}")\n}\n', "1 a a a 1"),
    stops(MOVED, "main {\n    xs := [1]\n    ys := xs\n    echo(len(xs))\n}\n", "SFR-E0028"),
    stops(MOVED, ROW + "main {\n    xs := [1]\n    r := R(n: 1, xs: xs)\n    echo(len(xs))\n}\n", "SFR-E0028"),
    stops(MOVED, "main {\n    xs := [1]\n    mut all_of: [[int]] := []\n    all_of.push(xs)\n    echo(len(xs))\n}\n", "SFR-E0028"),
    stops(MOVED, 'main {\n    m := {"a": 1}\n    k := m\n    echo(m.len())\n}\n', "SFR-E0028"),
    stops(MOVED, "main {\n    o := Option.Some(value: 3)\n    p := o\n    echo(o.is_some())\n}\n", "SFR-E0028"),
    stops(KEEPS, "f(xs: [int]) -> [int] {\n    return xs\n}\n\nmain {\n    xs := [1]\n    echo(f(xs))\n    echo(xs)\n}\n", "SFR-E0028"),
    stops(KEEPS, ROW + "f(xs: [int]) -> R {\n    return R(n: 1, xs: xs)\n}\n\nmain {\n    xs := [1]\n    echo(f(xs).n)\n    echo(xs)\n}\n", "SFR-E0028"),
    stops(KEEPS, "f(xs: [int]) -> int {\n    ys := xs\n    return len(ys)\n}\n\nmain {\n    xs := [1]\n    echo(f(xs))\n    echo(xs)\n}\n", "SFR-E0028"),
    stops(KEEPS, ROW + "f(rows: [R]) -> [R] {\n    mut kept: [R] := []\n    for r in rows { kept.push(r) }\n    return kept\n}\n\n" + MAIN_ROWS + "    echo(len(f(rows)))\n    echo(len(rows))\n}\n", "SFR-E0028"),
    run("The old name cannot be used afterwards; `clone(v)` makes a copy.", "main {\n    xs := [1]\n    mut ys := clone(xs)\n    ys.push(2)\n    echo(xs)\n    echo(ys)\n}\n", "[1]\n[1, 2]"),
    run(READS, ROW + "f(rows: [R]) -> int {\n    mut t := len(rows)\n    for r in rows { t = t + r.n }\n    return t + rows[0].n\n}\n\ng(rows: [R]) -> int {\n    return f(rows)\n}\n\nh(rows: [R]) -> bool {\n    return rows == [R(n: 1, xs: [1])]\n}\n\n"
        + MAIN_ROWS + "    echo(f(rows))\n    echo(g(rows))\n    echo(h(rows))\n    echo(len(rows))\n}\n", "3\n3\ntrue\n1"),
    run(READS, "first(xs: [Option[int]]) -> int {\n    return match xs[0] {\n        Some(d) { d }\n        None { 0 }\n    }\n}\n\nmain {\n    xs := [Option.Some(value: 4)]\n    echo(first(xs))\n    echo(first(xs))\n}\n", "4\n4"),
    run(READS, "f(xs: &[int]) -> int {\n    return sum(xs)\n}\n\nmain {\n    xs := [1, 2]\n    echo(f(xs))\n    echo(f(&xs))\n}\n", "3\n3"),
    run("(an argument for `&T` is `&v` or just `v`)", "f(xs: &[int]) -> int {\n    return sum(xs)\n}\n\nmain {\n    xs := [1, 2]\n    echo(f(xs) + f(&xs))\n}\n", "6"),
    # ---- &mut parameters
    run(MUT, "add(rows: &mut [int], v: int) {\n    push(rows, v)\n    rows.push(v + 1)\n    rows[0] = 9\n    sort(rows)\n}\n\ntwice(rows: &mut [int], v: int) {\n    add(&mut rows, v)\n    add(&mut rows, v)\n}\n\nmain {\n    mut rows := [7]\n    add(&mut rows, 3)\n    echo(rows)\n    twice(&mut rows, 1)\n    echo(rows)\n}\n", "[3, 4, 9]\n[1, 2, 2, 4, 9, 9, 9]"),
    stops(MUT, "add(rows: &mut [int]) {\n    push(rows, 1)\n}\n\nmain {\n    mut rows := [7]\n    add(rows)\n}\n", "SFR-E0008"),
    stops(MUT, "add(rows: &mut [int]) {\n    push(rows, 1)\n}\n\nmore(rows: &mut [int]) {\n    add(rows)\n}\n\nmain {\n    mut rows := [7]\n    more(&mut rows)\n}\n", "SFR-E0008"),
    run("`for r in &mut rows { r.n = 0 }` changes the elements.", ROW + "main {\n    mut rows := [R(n: 1, xs: []), R(n: 2, xs: [])]\n    for r in &mut rows { r.n = 0 }\n    echo(rows[0].n + rows[1].n)\n}\n", "0"),
    stops("A parameter that is not `&mut` cannot be changed.", "f(n: int) -> int {\n    n = 2\n    return n\n}\n\nmain {\n    echo(f(1))\n}\n", "SFR-E0012"),
    stops("A parameter that is not `&mut` cannot be changed.", "f(xs: [int]) -> int {\n    xs.push(1)\n    return len(xs)\n}\n\nmain {\n    echo(f([1]))\n}\n", "SFR-E0033"),
    # ---- patterns
    run(ONE, SHAPE + 'main {\n    s := Shape.Circle(radius: 2)\n    match s {\n        Circle(r) { echo(r) }\n        Rect(w, h) { echo(w * h) }\n    }\n    o := Option.Some(value: 3)\n    match o {\n        Some(d) { echo(d) }\n        None { }\n    }\n    e: Result[int, string] := Result.Err(error: "bad")\n    match e {\n        Ok(n) { echo(n) }\n        Err(why) { echo(why) }\n    }\n}\n', "2\n3\nbad"),
    stops("A name that is already in scope is refused there: write `Some(value: d)`.", "main {\n    d := 4\n    o := Option.Some(value: 3)\n    match o {\n        Some(d) { echo(d) }\n        None { echo(d) }\n    }\n}\n", "SFR-E0043"),
    run("A name that is already in scope is refused there: write `Some(value: d)`.", "main {\n    d := 4\n    o := Option.Some(value: 3)\n    match o {\n        Some(value: d) { echo(d) }\n        None { echo(d) }\n    }\n}\n", "3"),
    run(SEVERAL, SHAPE + "main {\n    for s in [Shape.Rect(w: 2, h: 5)] {\n        match s {\n            Circle(r) { echo(r) }\n            Rect(w, h) { echo(w - h) }\n        }\n        match s {\n            Circle(r) { echo(r) }\n            Rect(w: a, h: b) { echo(a - b) }\n        }\n    }\n}\n", "-3\n-3"),
    stops(SEVERAL, SHAPE + "main {\n    s := Shape.Rect(w: 2, h: 5)\n    match s {\n        Circle(r) { echo(r) }\n        Rect(a, b) { echo(a - b) }\n    }\n}\n", "SFR-E0043"),
    # ---- closures
    run("`all(&xs, f)`, `any(&xs, f)`.", "main {\n    xs := [1, 2]\n    echo(all(&xs, fn(x) { x > 1 }))\n    echo(any(&xs, fn(x) { x > 1 }))\n}\n", "false\ntrue"),
    run("Closures: `fn(a: int, b: int) -> int { a + b }`; passed to a function they need no types: `sum(map(&lines, fn(l) { l.quantity }))`.", "struct L { quantity: int }\n\nmain {\n    add := fn(a: int, b: int) -> int { a + b }\n    lines := [L(quantity: 2), L(quantity: 3)]\n    echo(add(1, 2))\n    echo(sum(map(&lines, fn(l) { l.quantity })))\n    echo(fold(&lines, 0, fn(a, l) { a + l.quantity }))\n}\n", "3\n5\n5"),
    # ---- options
    stops(LOCAL, "main {\n    o := Option.Some(value: 3)\n    echo(o.unwrap_or(0))\n    echo(o.is_some())\n}\n", "SFR-E0028"),
    stops(LOCAL, 'main {\n    o := Option.Some(value: 3)\n    echo(o.expect("none"))\n    echo(o.is_some())\n}\n', "SFR-E0028"),
    run(LOCAL, 'main {\n    o := Option.Some(value: 3)\n    echo(clone(o).unwrap_or(0))\n    echo(o.is_some())\n    echo(o.is_none())\n    echo(o.map(fn(n) { n + 1 }).is_some())\n    echo(o.and_then(fn(n) { Option.Some(value: n) }).is_some())\n    echo(o.ok_or("none").is_ok())\n    echo(o.unwrap_or(0))\n}\n', "3\ntrue\nfalse\ntrue\ntrue\ntrue\n3"),
    run(PLACE, 'struct L { paid: Option[money[EUR]] }\n\nmain {\n    xs := [L(paid: Option.Some(value: money(5d, "EUR"))), L(paid: Option.None)]\n    zero := money(0d, "EUR")\n    for l in &xs {\n        echo(l.paid.unwrap_or(zero))\n        echo(l.paid.is_some())\n    }\n}\n', "EUR 5.00\ntrue\nEUR 0.00\nfalse"),
    run(OTHER, 'struct L { tags: Option[[string]] }\n\nmain {\n    xs := [L(tags: Option.Some(value: ["a"])), L(tags: Option.None)]\n    for l in &xs {\n        none: [string] := []\n        echo(len(clone(l.tags).unwrap_or(none)))\n        match l.tags {\n            Some(t) { echo(len(t)) }\n            None { echo("none") }\n        }\n        echo(l.tags.is_some())\n    }\n}\n', "1\n1\ntrue\n0\nnone\nfalse"),
    stops(OTHER, 'struct L { tags: Option[[string]] }\n\nmain {\n    xs := [L(tags: Option.None)]\n    for l in &xs {\n        none: [string] := []\n        echo(len(l.tags.unwrap_or(none)))\n    }\n}\n', "SFR-E0029"),
    run("`decimal` never mixes with `int`:", "main {\n    echo(to_decimal(3) + 0.5d)\n    echo(to_int(-2.7d))\n}\n", "3.5\n-2"),
    stops("`decimal` never mixes with `int`:", "main {\n    n := 3\n    echo(0.5d + n)\n}\n", "SFR-E0008"),
    # ---- contracts, inside a program
    stops(REQ, 'f(n: int) -> int\n    requires n > 0\n{\n    echo("body")\n    return n\n}\n\nmain {\n    n := f(0)\n}\n', "SFR-E0105"),
    run(REQ, 'f(n: int) -> int\n    requires n > 0\n{\n    echo("body")\n    return n\n}\n\nmain {\n    echo(f(1))\n}\n', "body\n1"),
    {"claim": REQ, "run": 'f(n: int) -> int\n    requires n > 0\n{\n    echo("body")\n    return n\n}\n\nmain {\n    echo("start")\n    n := f(0)\n}\n', "out": "start", "code": 1},
    run(ENS, "f(n: int) -> int\n    ensures result > n\n{\n    if n > 5 { return n + 1 }\n    return n + 2\n}\n\nmain {\n    echo(f(1) + f(6))\n}\n", "10"),
    stops(ENS, "f(n: int) -> int\n    ensures result > n\n{\n    if n > 5 { return n }\n    return n + 2\n}\n\nmain {\n    echo(f(1))\n    echo(f(6))\n}\n", "SFR-E0105"),
    stops(INV, "struct A {\n    n: int\n    invariant n > 0\n}\n\nmain {\n    a := A(n: 0)\n    echo(a.n)\n}\n", "SFR-E0105"),
    stops(INV, "struct A {\n    n: int\n    invariant n > 0\n}\n\nmain {\n    mut a := A(n: 1)\n    a.n = 2\n    a.n = 0\n}\n", "SFR-E0105"),
    host(INV, 1, part=0, err="SFR-E0122", code=5),
    run(RES, 'f(n: int) -> Result[int, string]\n    ensures result > 0\n{\n    if n == 5 { return Result.Err(error: "five") }\n    return Result.Ok(value: n)\n}\n\nmain {\n    echo(f(5).is_ok())\n    echo(f(1).is_ok())\n}\n', "false\ntrue"),
    stops(RES, "f(n: int) -> Result[int, string]\n    ensures result > 0\n{\n    return Result.Ok(value: n)\n}\n\nmain {\n    echo(f(0).is_ok())\n}\n", "SFR-E0105"),
    run("An `Option` is checked whole.", "f(n: int) -> Option[int]\n    ensures result.is_some()\n{\n    return Option.Some(value: n)\n}\n\nmain {\n    echo(f(1))\n}\n", "Option.Some(value: 1)"),
    stops("An `Option` is checked whole.", "f(n: int) -> Option[int]\n    ensures result.is_some()\n{\n    return Option.None\n}\n\nmain {\n    echo(f(1))\n}\n", "SFR-E0105"),
    run(PAR, "f(xs: [int]) -> [int]\n    ensures len(result) == len(xs) + 1\n{\n    mut ys := xs\n    ys.push(1)\n    return ys\n}\n\nmain {\n    echo(f([3]))\n}\n", "[3, 1]"),
    stops(PAR, "f(xs: &mut [int])\n    ensures len(xs) == 2\n{\n    push(xs, 1)\n}\n\nmain {\n    mut xs := [1]\n    f(&mut xs)\n    echo(xs)\n    f(&mut xs)\n}\n", "xs = [1, 1, 1]"),
    stops(ORDER, "f(n: int) -> int\n    requires n > 0\n    requires 10 / n > 1\n{\n    return n\n}\n\nmain {\n    echo(f(0))\n}\n", "requires n > 0"),
    stops(STOP, 'f(n: int) -> int\n    requires n > 0\n{\n    return n\n}\n\nmain {\n    echo(f(0))\n}\n', "does not meet `requires n > 0` (line 2): n = 0"),
    {"claim": STOP, "run": 'f(n: int) -> Result[int, string]\n    ensures result > 0\n{\n    return Result.Ok(value: n)\n}\n\ng(n: int) -> Result[int, string] {\n    x := f(n)?\n    return Result.Ok(value: x)\n}\n\nmain {\n    match g(1) {\n        Ok(n) { echo(n) }\n        Err(why) { echo("caught") }\n    }\n    match g(0) {\n        Ok(n) { echo(n) }\n        Err(why) { echo("caught") }\n    }\n}\n', "out": "1", "code": 1},
    # ---- contracts, called by a host
    host("To refuse a request in the body, return `Result.Err`.", 50, out='{"Err":{"error":"fifty"}}', code=4),
    host(HOST, 30, out='{"Ok":{"value":{"n":30}}}'),
    host(HOST, 30, part=0, err="SFR-E0122", code=5),
    host(HOST, 100, err="SFR-E0122", code=5),
    host(ANY, 41, err="ensures result.n <= 40", code=1),
    host(ANY, 51, err="requires n % 2 == 0", code=1),
    host(ANY, 0, err="invariant n > 0", code=1),
    host(ANY, 0, err="SFR-E0105", code=1),
    run(STEP, SPAN + '    a = Span(first: f, last: l, ..a)\n    echo("{a.first} {a.last} {a.items[0]}")\n}\n', "2026-03-01 2026-03-31 1"),
    stops(STEP, SPAN + "    a.first = f\n    a.last = l\n}\n", "SFR-E0105"),
    stops(LEND, SPAN + "    push(&mut a.items, 2)\n}\n", "SFR-E0106"),
    run(LEND, SPAN + "    mut items := clone(a.items)\n    items.push(2)\n    a.items = items\n    echo(a.items)\n}\n", "[1, 2]"),
    run("Your own functions and structs may have rules too.", "struct A {\n    n: int\n    invariant n > 0\n}\n\nf(a: A) -> int\n    ensures result > 0\n{\n    return a.n\n}\n\nmain {\n    echo(f(A(n: 1)))\n}\n", "1"),
    # ---- @entry
    {"claim": "`@entry` on the line before a top-level function marks a function a host calls (`sarfar call`). The document is one JSON object with one key for each parameter.",
     "call": (ENTRY, "invoice_totals", GOOD), "out": GOOD_OUT},
    {"claim": HOW, "call": (SHAPES, "echo_all", SHAPES_DOC), "out": SHAPES_OUT},
    {"claim": HOW, "call": (DEC, "f", dec("0.19", "1234567.89")), "out": '["0.19","EUR 1234567.89"]'},
    {"claim": HOW, "call": (KIND, "f", '{"k": "Film"}'), "out": '"Film"'},
    refused("an unknown variant;", '{"k": "Song"}', KIND, "f"),
] + [refused(FORM, dec(d), DEC, "f") for d in ('"abc"', '"NaN"', '" 1"', '"+1"', '"1_000"')] + [
    refused(FORM, dec('"1"', a), DEC, "f") for a in ('"abc"', '"NaN"', '" 1"', '"+1"', '"1_000"')] + [
    {"claim": FORM, "call": (DEC, "f", dec('"1e2"', '"1e2"')), "out": '["100","EUR 100.00"]'},
    refused("an amount finer than its currency allows (`19.999` EUR; `19.990` is `19.99`);", dec('"1"', '"19.999"'), DEC, "f"),
    {"claim": "an amount finer than its currency allows (`19.999` EUR; `19.990` is `19.99`);", "call": (DEC, "f", dec('"1"', '"19.990"')), "out": '["1","EUR 19.99"]'},
    refused("a day the calendar does not have, or one not written `YYYY-MM-DD`;", doc(line(delivered='"2026-02-30"'))),
    refused("a day the calendar does not have, or one not written `YYYY-MM-DD`;", doc(line(delivered='"20260228"'))),
    refused("a day the calendar does not have, or one not written `YYYY-MM-DD`;", doc(line(delivered='"28.02.2026"'))),
    {"claim": "There is no negative zero.", "call": (DEC, "f", dec('"-0.00"', '"-0.00"')), "out": '["0.00","EUR 0.00"]'},
    run("There is no negative zero.", 'main {\n    echo(round_to(-0.001d, 2))\n    echo(money(-0.001d, "EUR", Rounding.HalfUp))\n}\n', "0.00\nEUR 0.00"),
    # ---- secrets
    {"claim": STORED, "call": (SECRET + '@entry\nf(p: P, tax_id: secret[string]) -> [string] {\n    ids := [p.iban, tax_id]\n    return [p.name, mask(ids[0], 4), to_string(ids[1] == secret("12345678"))]\n}\n', "f",
                               '{"p": {"name": "ACME", "iban": "DE89370400440532013000"}, "tax_id": "12345678"}'), "out": '["ACME","****3000","true"]'},
] + [{"claim": STORED, "check": 'main {\n    s := secret("DE89370400440532013000")\n    ' + st + "\n}\n", "err": "SFR-E0117"}
     for st in ("echo(s)", 't := "x" + s\n    echo(t)', 't := "{s}"\n    echo(t)', "echo(len(s))", "echo(slice(s, 0, 4))")] + [
    {"claim": "A value that holds a secret cannot be the result of an `@entry` function: copy the other fields into a struct without it.",
     "check": SECRET + "@entry\nf(p: P) -> P {\n    return p\n}\n", "err": "SFR-E0117"},
    run(MASK, 'main {\n    t: string := mask(secret("DE89370400440532013000"), 4)\n    echo(t)\n    echo(mask(secret("12345678"), 4))\n}\n', "****3000\n****5678"),
    stops(MASK, 'main {\n    echo(mask(secret("1234567"), 4))\n}\n', "SFR-E0119"),
]
