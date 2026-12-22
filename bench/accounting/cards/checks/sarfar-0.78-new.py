"""Checks of what cards/sarfar-0.78.md adds to the 0.74 card: `money[EUR]`, rules in a declaration,
`@entry` with JSON, and secret values. Format: see check_card.py."""

ENTRY = '''struct Line {
    article: string,
    quantity: int,
    net: money[EUR],
    tax_rate: decimal,
    delivered: Option[date]
    invariant quantity > 0
}

struct Totals {
    net: money[EUR],
    tax: money[EUR],
    last_delivery: Option[date],
    items: int
}

@entry
invoice_totals(number: string, issued: date, lines: [Line]) -> Result[Totals, string] {
    if len(lines) == 0 {
        return Result.Err(error: "invoice {number} has no lines")
    }
    mut net: money[EUR] := money(0d, "EUR")
    mut tax: money[EUR] := money(0d, "EUR")
    mut delivered: [date] := []
    for l in &lines {
        net = net + l.net
        tax = tax + mul(l.net, l.tax_rate, Rounding.HalfUp)
        match l.delivered {
            Some(value) { delivered.push(value) }
            None { }
        }
    }
    sort(&mut delivered)
    last: Option[date] := if len(delivered) > 0 { Option.Some(value: delivered[len(delivered) - 1]) } else { Option.None }
    return Result.Ok(value: Totals(net: net, tax: tax, last_delivery: last, items: len(lines)))
}
'''


def line(**kw):
    d = {"article": '"A"', "quantity": "2", "net": '{"amount": "100.00", "currency": "EUR"}', "tax_rate": '"0.19"',
         "delivered": '"2026-03-05"'}
    d.update(kw)
    return "{" + ", ".join(f'"{k}": {v}' for k, v in d.items() if v is not None) + "}"


def doc(*lines, extra=""):
    return '{"number": "R-1", "issued": "2026-03-01", "lines": [' + ", ".join(lines) + "]" + extra + "}"


GOOD = doc(line(), line(article='"B"', net='{"amount": "0.50", "currency": "EUR"}', tax_rate="0.07", delivered="null"),
           line(article='"C"', quantity="1", delivered=None, net='{"amount": "5", "currency": "EUR"}', tax_rate='"0"'))
GOOD_OUT = '{"Ok":{"value":{"net":{"amount":"105.50","currency":"EUR"},"tax":{"amount":"19.04","currency":"EUR"},"last_delivery":"2026-03-05","items":3}}}'

# every type of the JSON bullet, read and written back
SHAPES = '''struct Inner {
    name: string,
    paid: bool
}

struct All {
    n: int,
    d: decimal,
    e: decimal,
    m: money,
    me: money[EUR],
    on: date,
    s: string,
    b: bool,
    xs: [int],
    inner: Inner,
    rates: Map[string, decimal],
    absent: Option[int],
    left_out: Option[int],
    present: Option[int]
}

@entry
echo_all(n: int, d: decimal, e: decimal, m: money, me: money[EUR], on: date, s: string, b: bool, xs: [int], inner: Inner, rates: Map[string, decimal], absent: Option[int], left_out: Option[int], present: Option[int]) -> All {
    return All(n: n, d: d, e: e, m: m, me: me, on: on, s: s, b: b, xs: xs, inner: inner, rates: rates, absent: absent, left_out: left_out, present: present)
}
'''
SHAPES_DOC = ('{"n": 3, "d": "0.19", "e": 0.19, "m": {"amount": "7", "currency": "JPY"}, "me": {"amount": "19.99", "currency": "EUR"}, '
              '"on": "2026-12-15", "s": "text", "b": true, "xs": [1, 2], "inner": {"name": "x", "paid": false}, '
              '"rates": {"USD": "1.0825"}, "absent": null, "present": 4}')
SHAPES_OUT = ('{"n":3,"d":"0.19","e":"0.19","m":{"amount":"7","currency":"JPY"},"me":{"amount":"19.99","currency":"EUR"},'
              '"on":"2026-12-15","s":"text","b":true,"xs":[1,2],"inner":{"name":"x","paid":false},'
              '"rates":{"USD":"1.0825"},"absent":null,"left_out":null,"present":4}')

NEVER_RUNS = '''@entry
f(n: int) -> int {
    panic("the function ran")
    return n
}
'''

STRICT = "Decoding is strict. A document with any of these is refused before the function runs"


def refused(claim, args, src=ENTRY, fn="invoice_totals"):
    return {"claim": claim, "call": (src, fn, args), "err": "SFR-E0122", "code": 5}


KEEP = '''main {
    a: money[EUR] := money(10d, "EUR")
    b: money[EUR] := money(4d, "EUR")
    r1: money[EUR] := a + b
    r2: money[EUR] := a - b
    r3: money[EUR] := mul(a, 0.19d, Rounding.HalfUp)
    r4: money[EUR] := div(a, 3, Rounding.HalfUp)
    r5: money[EUR] := prorate(a, 1, 3, Rounding.HalfUp)
    r6: money[EUR] := round_to(money(10.50d, "EUR"), 0, Rounding.HalfUp)
    r7: money[EUR] := sum([a, b])
    r8: [money[EUR]] := split(a, 3, Leftover.Spread)
    r9: [money[EUR]] := allocate(a, [1, 2])
    r10: money[EUR] := abs(b - a)
    r11: money[EUR] := min(a, b)
    r12: money[EUR] := max(a, b)
    echo("{r1} {r2} {r3} {r4} {r5} {r6} {r7} {r10} {r11} {r12}")
    echo(r8)
    echo(r9)
}
'''

CHECKS = [
 # ---- money[EUR]
 {"claim": "`money[EUR]` is the type of an amount that is always in euros (any code: `money[USD]`).",
  "run": 'fee(m: money[USD]) -> money[USD] {\n    return m + m\n}\n\nmain {\n    e: money[EUR] := money(1d, "EUR")\n    echo(e)\n    echo(fee(money(2d, "USD")))\n}\n',
  "out": "EUR 1.00\nUSD 4.00"},
 {"claim": "Plain `money` is an amount whose currency is known only while the program runs.",
  "check": 'add(a: money, b: money) -> money {\n    return a + b\n}\n\nmain {\n    echo(add(money(1d, "EUR"), money(1d, "USD")))\n}\n', "out": "", "code": 0},
 {"claim": "Plain `money` is an amount whose currency is known only while the program runs.",
  "run": 'add(a: money, b: money) -> money {\n    return a + b\n}\n\nmain {\n    echo(add(money(1d, "EUR"), money(1d, "USD")))\n}\n', "err": "SFR-E0070"},
 {"claim": "`money(0d, \"EUR\")` with the code written out is a `money[EUR]`, and `+`, `-`, `mul`, `div`, `prorate`, `round_to`, `sum`, `split`, `allocate`, `abs`, `min` and `max` keep the code.",
  "run": KEEP, "out": "EUR 14.00 EUR 6.00 EUR 1.90 EUR 3.33 EUR 3.33 EUR 11.00 EUR 14.00 EUR 6.00 EUR 4.00 EUR 10.00\n[EUR 3.34, EUR 3.33, EUR 3.33]\n[EUR 3.33, EUR 6.67]"},
 {"claim": "A `money[EUR]` goes anywhere a plain `money` goes.",
  "run": 'show(m: money) -> string {\n    return currency(m)\n}\n\nmain {\n    e: money[EUR] := money(1d, "EUR")\n    p: money := e\n    echo(show(e))\n    echo(p)\n}\n', "out": "EUR\nEUR 1.00"},
 {"claim": "Mixing `money[EUR]` with `money[USD]` does not compile.",
  "check": 'main {\n    e: money[EUR] := money(1d, "EUR")\n    u: money[USD] := money(1d, "USD")\n    echo(e + u)\n}\n', "err": "SFR-E0107"},
 {"claim": "Mixing `money[EUR]` with `money[USD]` does not compile.",
  "check": 'main {\n    e: money[EUR] := money(1d, "EUR")\n    u: money[USD] := money(1d, "USD")\n    echo(e < u)\n}\n', "err": "SFR-E0107"},
 {"claim": "A plain `money` that enters a `money[EUR]` place (a parameter, a field, a local with that type) is checked there while the program runs, and another currency stops the program.",
  "run": 'fee(m: money[EUR]) -> money[EUR] {\n    return m\n}\n\nmain {\n    code := "USD"\n    p := money(3d, code)\n    echo("before")\n    echo(fee(p))\n}\n', "err": "SFR-E0108"},
 {"claim": "A plain `money` that enters a `money[EUR]` place (a parameter, a field, a local with that type) is checked there while the program runs, and another currency stops the program.",
  "run": 'struct P {\n    net: money[EUR]\n}\n\nmain {\n    code := "USD"\n    p := money(3d, code)\n    x := P(net: p)\n    echo(x.net)\n}\n', "err": "SFR-E0108"},
 {"claim": "A plain `money` that enters a `money[EUR]` place (a parameter, a field, a local with that type) is checked there while the program runs, and another currency stops the program.",
  "run": 'main {\n    code := "USD"\n    p := money(3d, code)\n    q: money[EUR] := p\n    echo(q)\n}\n', "err": "SFR-E0108"},
 {"claim": "A plain `money` that enters a `money[EUR]` place (a parameter, a field, a local with that type) is checked there while the program runs, and another currency stops the program.",
  "run": 'main {\n    code := "EUR"\n    p := money(3d, code)\n    q: money[EUR] := p\n    echo(q)\n}\n', "out": "EUR 3.00"},

 # ---- rules in a declaration
 {"claim": "`requires` and `ensures` are checked on every call, and an `invariant` whenever a value of the struct is built, by a struct literal or from JSON. A call, a result or a literal that breaks one stops the program.",
  "run": 'half(n: int) -> int\n    requires n > 0\n{\n    return n / 2\n}\n\nmain {\n    echo(half(4))\n    echo(half(0))\n}\n', "err": "SFR-E0105"},
 {"claim": "`requires` and `ensures` are checked on every call, and an `invariant` whenever a value of the struct is built, by a struct literal or from JSON. A call, a result or a literal that breaks one stops the program.",
  "run": 'half(n: int) -> int\n    ensures result * 2 == n\n{\n    return n / 2\n}\n\nmain {\n    echo(half(4))\n    echo(half(3))\n}\n', "err": "SFR-E0105"},
 {"claim": "`requires` and `ensures` are checked on every call, and an `invariant` whenever a value of the struct is built, by a struct literal or from JSON. A call, a result or a literal that breaks one stops the program.",
  "run": 'struct L {\n    quantity: int\n    invariant quantity > 0\n}\n\nmain {\n    a := L(quantity: 1)\n    echo(a.quantity)\n    b := L(quantity: 0)\n    echo(b.quantity)\n}\n', "err": "SFR-E0105"},
 {"claim": "`requires` and `ensures` are checked on every call, and an `invariant` whenever a value of the struct is built, by a struct literal or from JSON. A call, a result or a literal that breaks one stops the program.",
  "run": 'struct L {\n    quantity: int\n    invariant quantity > 0\n}\n\nmain {\n    a := L.from_json("\\{\\"quantity\\": 2\\}")\n    echo(a.is_ok())\n    b := L.from_json("\\{\\"quantity\\": 0\\}")\n    echo(b.is_ok())\n}\n', "out": "true\nfalse"},

 # ---- @entry
 {"claim": "`@entry` on the line before a top-level function marks a function a host calls: `sarfar call file.sfr invoice_totals --args-file document.json`. The document is one JSON object with one key for each parameter.",
  "call": (ENTRY, "invoice_totals", GOOD), "out": GOOD_OUT},
 {"claim": "A file of entries needs no `main`.", "check": ENTRY, "out": "", "code": 0},
 {"claim": "It is decoded into the declared types of the parameters before the function runs, and what the function returns is written as one JSON document.",
  "call": (SHAPES, "echo_all", SHAPES_DOC), "out": SHAPES_OUT},
 {"claim": "How each type is written in JSON, in both directions: `int` is a number without a point (`3`); `decimal` a string (`\"0.19\"`; the number `0.19` is read as well, exactly); `money` and `money[EUR]` an object `{\"amount\": \"19.99\", \"currency\": \"EUR\"}`; `date` a string `\"2026-12-15\"`; `string` and `bool` as they are; `[T]` an array; a struct an object with its fields as keys; `Map[string, V]` an object; `Option[T]` is `null` (or, in a document that is read, the key left out) for `Option.None`, and the value itself otherwise.",
  "call": (SHAPES, "echo_all", SHAPES_DOC), "out": SHAPES_OUT},
 {"claim": STRICT, "call": (NEVER_RUNS, "f", '{"n": "1"}'), "err": "SFR-E0122", "code": 5},
 {"claim": STRICT, "call": (NEVER_RUNS, "f", '{"n": 1}'), "err": "the function ran", "code": 1},
 refused("an unknown key;", doc(line(), extra=', "note": "x"')),
 refused("an unknown key;", doc(line(colour='"red"'))),
 refused("a missing key, unless its type is an `Option`;", '{"number": "R-1", "lines": [' + line() + "]}"),
 refused("a missing key, unless its type is an `Option`;", doc(line(quantity=None))),
 {"claim": "a missing key, unless its type is an `Option`;", "call": (ENTRY, "invoice_totals", doc(line(delivered=None))),
  "out": '{"Ok":{"value":{"net":{"amount":"100.00","currency":"EUR"},"tax":{"amount":"19.00","currency":"EUR"},"last_delivery":null,"items":1}}}'},
 refused("a key written twice;", doc(line() [:-1] + ', "quantity": 3}')),
 refused("`null` where the type is not an `Option`;", doc(line(quantity="null"))),
 refused("`null` where the type is not an `Option`;", doc(line(net="null"))),
 refused("a value of another kind (`\"12\"` or `1.0` for an `int`, a bare number for a `money`);", doc(line(quantity='"12"'))),
 refused("a value of another kind (`\"12\"` or `1.0` for an `int`, a bare number for a `money`);", doc(line(quantity="1.0"))),
 refused("a value of another kind (`\"12\"` or `1.0` for an `int`, a bare number for a `money`);", doc(line(net="100.00"))),
 refused("an amount finer than its currency allows (`19.999` EUR);", doc(line(net='{"amount": "19.999", "currency": "EUR"}'))),
 refused("a currency other than the one `money[EUR]` names;", doc(line(net='{"amount": "19.99", "currency": "USD"}'))),
 refused("a day the calendar does not have;", doc(line(delivered='"2026-02-30"'))),
 refused("a day the calendar does not have;", '{"number": "R-1", "issued": "2025-02-29", "lines": [' + line() + "]}"),
 refused("a struct that breaks one of its `invariant` lines.", doc(line(quantity="0"))),
 {"claim": "The result: a struct is written with its fields in declared order, amounts and decimals as strings with their places (`\"5.00\"`, and `0.190d` as `\"0.190\"`), dates as `\"YYYY-MM-DD\"`, `Option.None` as `null`.",
  "call": ('struct R {\n    b: money[EUR],\n    a: decimal,\n    on: date,\n    none: Option[date]\n}\n\n@entry\nr(m: money[EUR]) -> R {\n    return R(b: m, a: 0.190d, on: date(2026, 1, 5), none: Option.None)\n}\n',
           "r", '{"m": {"amount": "5", "currency": "EUR"}}'),
  "out": '{"b":{"amount":"5.00","currency":"EUR"},"a":"0.190","on":"2026-01-05","none":null}'},
 {"claim": "A function that returns `Result[T, string]` gives `{\"Ok\":{\"value\":...}}` for `Result.Ok`, and `{\"Err\":{\"error\":\"...\"}}` for `Result.Err`: a rejection is the function's answer, not a crash.",
  "call": (ENTRY, "invoice_totals", GOOD), "out": GOOD_OUT},
 {"claim": "A function that returns `Result[T, string]` gives `{\"Ok\":{\"value\":...}}` for `Result.Ok`, and `{\"Err\":{\"error\":\"...\"}}` for `Result.Err`: a rejection is the function's answer, not a crash.",
  "call": (ENTRY, "invoice_totals", doc()), "out": '{"Err":{"error":"invoice R-1 has no lines"}}', "code": 4},
 {"claim": "The result type of an `@entry` function may not hold a secret (below).",
  "check": 'struct P {\n    name: string,\n    iban: secret[string]\n}\n\n@entry\nf(p: P) -> P {\n    return p\n}\n', "err": "SFR-E0117"},
 {"claim": "Outside an entry a program reads and writes JSON with `T.from_json(text)` for a struct `T`, `xs: [T] := from_json(text)?` for other types (both a `Result[T, string]`, with the same strict rules) and `to_json(v)`.",
  "run": 'struct P {\n    n: int\n}\n\nload(text: string) -> Result[int, string] {\n    xs: [P] := from_json(text)?\n    return Result.Ok(value: len(xs))\n}\n\nmain {\n    p := P.from_json("\\{\\"n\\": 1\\}")\n    match p {\n        Ok(value) { echo(to_json(value)) }\n        Err(error) { echo(error) }\n    }\n    echo(P.from_json("\\{\\"n\\": 1, \\"m\\": 2\\}").is_ok())\n    echo(load("[\\{\\"n\\": 1\\}, \\{\\"n\\": 2\\}]").unwrap_or_else(fn(e: string) -> int { -1 }))\n    echo(load("[\\{\\"n\\": \\"1\\"\\}]").unwrap_or_else(fn(e: string) -> int { -1 }))\n}\n',
  "out": '{"n":1}\nfalse\n2\n-1'},

 # ---- secrets
 {"claim": "A parameter or a field declared so is read from the document as a string and is a secret from then on. `secret(v)` wraps a plain value.",
  "call": ('struct P {\n    name: string,\n    iban: secret[string]\n}\n\n@entry\nf(p: P, tax_id: secret[string]) -> [string] {\n    return [p.name, mask(p.iban, 4), mask(tax_id, 2), redact(p), mask(secret("ABCDEFGH"), 3)]\n}\n',
           "f", '{"p": {"name": "ACME", "iban": "DE89370400440532013000"}, "tax_id": "12/345/67890"}'),
  "out": '["ACME","****3000","****90","P(name: \\"ACME\\", iban: <secret>)","****FGH"]'},
 {"claim": "A secret can be stored in a struct or an array, passed on, and compared with another secret of the same type (`a == b`, `a == secret(\"x\")`).",
  "run": 'struct P {\n    iban: secret[string]\n}\n\nlast4(s: secret[string]) -> string {\n    return mask(s, 4)\n}\n\nmain {\n    a := secret("DE89370400440532013000")\n    b := secret("DE89370400440532013000")\n    p := P(iban: a)\n    xs: [secret[string]] := [a, b]\n    echo(a == b)\n    echo(a == secret("x"))\n    echo(p.iban == xs[1])\n    echo(last4(p.iban))\n    echo(len(xs))\n}\n',
  "out": "true\nfalse\ntrue\n****3000\n2"},
] + [
 {"claim": "It cannot be printed, joined, interpolated, measured, cut or turned into text: `echo(s)`, `\"x\" + s`, `\"{s}\"`, `len(s)`, `slice(s, 0, 4)` and `to_string(s)` do not compile (`SFR-E0117`).",
  "check": 'main {\n    s := secret("DE89370400440532013000")\n    ' + stmt + "\n}\n", "err": "SFR-E0117"}
 for stmt in ('echo(s)', 't := "x" + s\n    echo(t)', 't := "{s}"\n    echo(t)', 'n := len(s)\n    echo(n)', 't := slice(s, 0, 4)\n    echo(t)', 't := to_string(s)\n    echo(t)')
] + [
 {"claim": "A value that holds a secret cannot be written with `to_json` or be the result of an `@entry` function: copy the other fields into a struct without the secret.",
  "check": 'struct P {\n    name: string,\n    iban: secret[string]\n}\n\nmain {\n    p := P(name: "ACME", iban: secret("DE89370400440532013000"))\n    echo(to_json(p))\n}\n', "err": "SFR-E0117"},
 {"claim": "A value that holds a secret cannot be written with `to_json` or be the result of an `@entry` function: copy the other fields into a struct without the secret.",
  "check": '@entry\nf(iban: secret[string]) -> [secret[string]] {\n    return [iban]\n}\n', "err": "SFR-E0117"},
 {"claim": "A value that holds a secret cannot be written with `to_json` or be the result of an `@entry` function: copy the other fields into a struct without the secret.",
  "call": ('struct P {\n    name: string,\n    iban: secret[string]\n}\n\nstruct Shown {\n    name: string,\n    account: string\n}\n\n@entry\nf(p: P) -> Shown {\n    return Shown(name: p.name, account: mask(p.iban, 4))\n}\n',
           "f", '{"p": {"name": "ACME", "iban": "DE89370400440532013000"}}'), "out": '{"name":"ACME","account":"****3000"}'},
 {"claim": "`mask(s, 4)` gives a plain `string`, `****` and the last 4 characters: `mask(secret(\"DE89370400440532013000\"), 4)` is `\"****3000\"`.",
  "run": 'main {\n    t: string := mask(secret("DE89370400440532013000"), 4)\n    echo(t + "!")\n    echo(len(t))\n}\n', "out": "****3000!\n8"},
 {"claim": "It keeps at most half of the value, so `mask(s, 4)` stops the program for a value of fewer than 8 characters.",
  "run": 'main {\n    echo(mask(secret("12345678"), 4))\n    echo(mask(secret("123456789"), 4))\n}\n', "out": "****5678\n****6789"},
 {"claim": "It keeps at most half of the value, so `mask(s, 4)` stops the program for a value of fewer than 8 characters.",
  "run": 'main {\n    code := "1234567"\n    s := secret(code)\n    echo("before")\n    echo(mask(s, 4))\n}\n', "err": "SFR-E0119"},
 {"claim": "`redact(v)` gives the text of any value with `<secret>` in place of every secret in it.",
  "run": 'struct P {\n    name: string,\n    ids: [secret[string]]\n}\n\nmain {\n    p := P(name: "ACME", ids: [secret("a"), secret("b")])\n    t: string := redact(p)\n    echo(t)\n    echo(redact(secret("x")))\n    echo(redact(5))\n}\n',
  "out": 'P(name: "ACME", ids: [<secret>, <secret>])\n<secret>\n5'},
 # ---- corrections to the inherited text (the 0.74 card said "in insertion order", which is false)
 {"claim": "`m.keys()` and `m.values()` in the order of the keys (sorted, not the order of insertion; `for k, v in &m` loops in the same order)",
  "run": 'main {\n    mut m: Map[string, int] := {}\n    m.insert("z", 1)\n    m.insert("a", 2)\n    m.insert("m", 3)\n    echo(join(m.keys(), ","))\n    echo(m.values())\n    for k, v in &m {\n        echo("{k}={v}")\n    }\n}\n',
  "out": "a,m,z\n[2, 3, 1]\na=2\nm=3\nz=1"},
 {"claim": "`pop(&mut xs)` (the last element itself; an empty array stops the program)",
  "run": 'main {\n    mut xs := [1, 2, 3]\n    n: int := pop(&mut xs)\n    echo(n)\n    echo(len(xs))\n}\n', "out": "3\n2"},
 {"claim": "`pop(&mut xs)` (the last element itself; an empty array stops the program)",
  "run": 'main {\n    mut xs: [int] := []\n    echo("before")\n    echo(pop(&mut xs))\n}\n', "err": "SFR-E0037"},
 {"claim": "`slice(xs, from, to)` (a copy of the elements from index `from` up to, not including, `to`)",
  "run": 'main {\n    xs := [10, 20, 30, 40]\n    ys := slice(xs, 1, 3)\n    echo(ys)\n    echo(len(xs))\n}\n', "out": "[20, 30]\n4"},
 # ---- Option values are moved (added for round 4: the documents have fields that may be absent)
 {"claim": "An `Option` is moved like an array or a struct, not copied. `unwrap_or` and `expect` take it, so call one of them once, or on `clone(o)`; the other methods only look at it.",
  "run": 'main {\n    o := Option.Some(value: 3)\n    echo(o.is_some())\n    echo(o.is_none())\n    echo(clone(o).unwrap_or(0))\n    echo(clone(o).expect("none"))\n    echo(clone(o).map(fn(n: int) -> int { n + 1 }).unwrap_or(0))\n    echo(clone(o).and_then(fn(n: int) -> Option[int] { Option.Some(value: n * 2) }).unwrap_or(0))\n    echo(clone(o).ok_or("none").is_ok())\n    echo(o.unwrap_or(0))\n}\n',
  "out": "true\nfalse\n3\n3\n4\n6\ntrue\n3"},
 {"claim": "An `Option` is moved like an array or a struct, not copied. `unwrap_or` and `expect` take it, so call one of them once, or on `clone(o)`; the other methods only look at it.",
  "check": 'main {\n    o := Option.Some(value: 3)\n    echo(o.unwrap_or(0))\n    echo(o.is_some())\n}\n', "err": "SFR-E0028"},
 {"claim": "An `Option` is moved like an array or a struct, not copied. `unwrap_or` and `expect` take it, so call one of them once, or on `clone(o)`; the other methods only look at it.",
  "check": 'main {\n    o := Option.Some(value: 3)\n    echo(o.expect("none"))\n    echo(o.is_some())\n}\n', "err": "SFR-E0028"},
 {"claim": "An `Option` is moved like an array or a struct, not copied. `unwrap_or` and `expect` take it, so call one of them once, or on `clone(o)`; the other methods only look at it.",
  "run": 'main {\n    o := Option.Some(value: 3)\n    echo(o.map(fn(n: int) -> int { n + 1 }).is_some())\n    echo(o.is_some())\n}\n', "out": "true\ntrue"},
 {"claim": "An `Option` is moved like an array or a struct, not copied. `unwrap_or` and `expect` take it, so call one of them once, or on `clone(o)`; the other methods only look at it.",
  "run": 'main {\n    o := Option.Some(value: 3)\n    echo(o.and_then(fn(n: int) -> Option[int] { Option.Some(value: n) }).is_some())\n    echo(o.is_some())\n}\n', "out": "true\ntrue"},
 {"claim": "An `Option` is moved like an array or a struct, not copied. `unwrap_or` and `expect` take it, so call one of them once, or on `clone(o)`; the other methods only look at it.",
  "run": 'main {\n    o := Option.Some(value: 3)\n    echo(o.ok_or("none").is_ok())\n    echo(o.is_some())\n}\n', "out": "true\ntrue"},
 {"claim": "For an `Option` field of a borrowed record write `clone(l.paid).unwrap_or(zero)`, or `match l.paid { Some(value) { ... } None { ... } }`, which leaves the record as it is.",
  "run": 'struct L {\n    paid: Option[money[EUR]]\n}\n\nmain {\n    xs := [L(paid: Option.Some(value: money(5d, "EUR"))), L(paid: Option.None)]\n    zero := money(0d, "EUR")\n    for l in &xs {\n        echo(clone(l.paid).unwrap_or(zero))\n        match l.paid {\n            Some(value) { echo(value) }\n            None { echo("none") }\n        }\n        echo(l.paid.is_some())\n    }\n}\n',
  "out": "EUR 5.00\nEUR 5.00\ntrue\nEUR 0.00\nnone\nfalse"},
 {"claim": "For an `Option` field of a borrowed record write `clone(l.paid).unwrap_or(zero)`, or `match l.paid { Some(value) { ... } None { ... } }`, which leaves the record as it is.",
  "check": 'struct L {\n    paid: Option[money[EUR]]\n}\n\nmain {\n    xs := [L(paid: Option.None)]\n    for l in &xs {\n        echo(l.paid.unwrap_or(money(0d, "EUR")))\n    }\n}\n', "err": "SFR-E0029"},
 {"claim": "`break` leaves a `for` or `while` loop and `continue` goes on with its next round.",
  "run": 'main {\n    mut total := 0\n    for i in 0..10 {\n        if i % 2 == 0 { continue }\n        if i > 6 { break }\n        total = total + i\n    }\n    echo(total)\n    mut n := 0\n    while true {\n        n = n + 1\n        if n == 3 { break }\n    }\n    echo(n)\n    mut k := 0\n    mut odd := 0\n    while k < 5 {\n        k = k + 1\n        if k % 2 == 0 { continue }\n        odd = odd + 1\n    }\n    echo(odd)\n}\n',
  "out": "9\n3\n3"},
]
