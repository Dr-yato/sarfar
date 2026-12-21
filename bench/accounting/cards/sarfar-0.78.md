SARFAR is a statically typed language with ownership and borrowing. Files end in `.sfr`.

## Basics
```sfr
// A function: parameters with types, `-> type`, and `return`. Without `-> type` it returns nothing.
square(n: int) -> int {
    return n * n
}

struct Point {
    x: int,
    y: int
}

// Methods go in `impl`; `self: &T` borrows, `self: &mut T` borrows to change, `self: T` takes.
impl Point {
    norm1(self: &Point) -> int {
        return abs(self.x) + abs(self.y)
    }
}

enum Shape {
    Circle(radius: int),
    Rect(w: int, h: int)
}

main {
    x := 5                       // immutable binding, type inferred
    mut total := 0               // `mut` allows `total = ...`
    total = total + square(x)
    p := Point(x: 3, y: -4)      // struct literal: named fields
    echo(p.norm1())              // 7
    xs: [int] := []              // array; an empty literal needs a type
    mut ys := [1, 2, 3]
    push(&mut ys, 4)             // functions that change an argument take `&mut`
    ys.push(5)                   // a built-in may also be written as a method: `ys.len()`, `s.trim()`
    ys[0] = 10
    echo(len(ys))                // 5
    for y in &ys {               // borrow the array while looping
        echo("y is {y}")         // interpolation: {expression}
    }
    for i, y in &ys { echo("{i}: {y}") }
    for i in 0..3 { echo(i) }    // 0, 1, 2 (`0..=3` includes 3)
    while total > 0 { total = total - 10 }
    if x > 3 && x != 4 { echo("big") } else if x == 3 { echo("three") } else { echo("small") }
    s := Shape.Rect(w: 2, h: 3)
    match s {
        Circle(radius) { echo(radius) }
        Rect(w, h) { echo(w * h) }
    }
    label := if x > 0 { "pos" } else { "neg" }   // `if` and `match` are expressions
}
```
- `break` leaves a `for` or `while` loop and `continue` goes on with its next round.
- `int` is 64-bit and checked: overflow and division by zero stop the program. `/` on `int` rounds toward zero, `%` is the remainder.
- Arrays, maps and structs are moved when passed or assigned. `int`, `bool`, `decimal`, `money`, `date` and `string` are copied, also when read out of a borrowed array or struct (`d := inv.due_date`, `s := parts[0]`). Use `clone(v)` for a copy of the others, or pass the value to a parameter of type `&T` (written `&v` or just `v`; `&mut v` must be written). `for x in xs` over a borrowed array loops over the borrow. `t := &xs[i]` borrows a struct out of an array.
- The names of built-in functions are reserved: do not declare a function called `sum`, `len`, `sign`, `parse_int`, `year`, `days_in_month` and so on (a local, a parameter or a field may have such a name).
- Strings: `+` joins, `len`, `split(s, sep)`, `join(xs, sep)`, `trim`, `contains(s, part)`, `to_string(v)`, `upper`, `lower`. Also `starts_with(s, p)`, `ends_with(s, p)`, `strip_prefix(s, p)` and `strip_suffix(s, p)` (an `Option[string]`), `words(s)` (split at whitespace), `chars(s)` (one string per character), `is_digit(s)` and `is_alpha(s)` (every character is one), `parse_int(s)` (a `Result[int, string]`), `replace(s, from, to)`, `pad_start(s, width, fill)`, `find(s, part)` (an `Option[int]` index), `char_code(c)` (the code of a one-character string: `char_code("A")` is `65`).
- Arrays: `len`, `push(&mut xs, v)`, `pop(&mut xs)` (the last element itself; an empty array stops the program), `contains(xs, v)`, `sort(&mut xs)`, `reverse(&mut xs)`, `slice(xs, from, to)` (a copy of the elements from index `from` up to, not including, `to`), `map(&xs, f)`, `filter(&xs, f)`, `fold(&xs, init, f)`, `sort_by(&mut xs, fn(a: T, b: T) -> bool { ... })` (stable; true when `a` goes first). Closures: `fn(a: int, b: int) -> int { a + b }`.
- `Map[K, V]`: literal `{"a": 1}` (empty `{}` needs a type), `m.get(k)` returns `Option[V]`, `m.insert(k, v)`, `m.has(k)`, `m.remove(k)`, `m.keys()` and `m.values()` in the order of the keys (sorted, not the order of insertion; `for k, v in &m` loops in the same order), `m.len()`, `for k, v in &m { ... }`.

## Option and Result
```sfr
half(n: int) -> Result[int, string] {
    if n % 2 != 0 {
        return Result.Err(error: "odd")
    }
    return Result.Ok(value: n / 2)
}

quarter(n: int) -> Result[int, string] {
    h := half(n)?                // `?` returns an Err to the caller
    return half(h)
}

main {
    match quarter(12) {
        Ok(value) { echo(value) }
        Err(error) { echo("failed: " + error) }
    }
    o := Option.Some(value: 3)
    echo(o.unwrap_or(0))
    n: Option[int] := Option.None
    if n.is_none() { echo("none") }
}
```
`Option[T]` is `Option.Some(value: x)` or `Option.None`; methods `unwrap_or`, `is_some`, `is_none`, `map`, `and_then`, `ok_or`, `expect`. `Result[T, E]` is `Result.Ok(value: x)` or `Result.Err(error: e)`; methods `map`, `map_err`, `and_then`, `unwrap_or_else`, `expect`. `panic(message)` stops the program.

An `Option` is moved like an array or a struct, not copied. `unwrap_or` and `expect` take it, so call one of them once, or on `clone(o)`; the other methods only look at it. For an `Option` field of a borrowed record write `clone(l.paid).unwrap_or(zero)`, or `match l.paid { Some(value) { ... } None { ... } }`, which leaves the record as it is.

## decimal: exact base-10 numbers
- A literal ends in `d`: `19.99d`, `5d`, `0.085d`, `-2.5d`. `0.1d + 0.2d == 0.3d`.
- `+ - * %` are exact (a product that needs more than 18 places stops the program). Comparisons work as usual. Overflow and division by zero stop the program.
- `/` never rounds on its own. `x / 100d` compiles because dividing by a literal made of 2s and 5s (`2d`, `4d`, `10d`, `100d`, `0.5d`) always ends. Any other division must say how it rounds: `div(a, b, places, Rounding.HalfUp)` gives `a / b` rounded once to `places` (0 to 18), and `mul(a, b, places, Rounding.HalfUp)` a rounded product. To take a fraction of an amount of money use `prorate` (below), not a quotient computed first.
- A value keeps its places: `3.40d * 3d` prints `10.20`.
- `decimal` never mixes with `int` or `float`: convert with `to_decimal(n)` (int to decimal) and `to_int(d)` (rounds toward zero). There is no conversion from `float`.
- `round_to(d, places)` rounds half away from zero to `places` (0 to 18): `round_to(2.345d, 2)` is `2.35`, `round_to(-2.345d, 2)` is `-2.35`. A third argument chooses another rounding: `round_to(d, 2, Rounding.Down)`. `to_int(d, Rounding.Down)` likewise.
- `abs`, `min`, `max`, `sign` take decimals. `sum(xs)` adds up an `[int]`, `[decimal]` or `[money]`; an empty `[money]` has no currency, so for a list that may be empty write `sum(xs, money(0d, "EUR"))`. `parse_decimal(s)` returns `Result[decimal, string]`.

## money: an exact amount in one currency
- `money[EUR]` is the type of an amount that is always in euros (any code: `money[USD]`). Plain `money` is an amount whose currency is known only while the program runs. `money(0d, "EUR")` with the code written out is a `money[EUR]`, and `+`, `-`, `mul`, `div`, `prorate`, `round_to`, `sum`, `split`, `allocate`, `abs`, `min` and `max` keep the code. A `money[EUR]` goes anywhere a plain `money` goes. Mixing `money[EUR]` with `money[USD]` does not compile. A plain `money` that enters a `money[EUR]` place (a parameter, a field, a local with that type) is checked there while the program runs, and another currency stops the program.
- `money(19.99d, "USD")` builds one from a decimal and an ISO 4217 code. Each currency has its number of minor units (EUR, USD, GBP: 2; JPY: 0; KWD: 3). An amount finer than the currency allows (`money(1.999d, "USD")`) or an unknown code stops the program. `money(d, "USD", Rounding.HalfUp)` rounds `d` to the minor unit instead.
- Nothing rounds without saying how. `Rounding` is one of `Rounding.HalfUp` (ties away from zero: commercial rounding), `Rounding.HalfEven` (banker's), `Rounding.HalfDown`, `Rounding.Up` (away from zero), `Rounding.Down` (toward zero), `Rounding.Floor`, `Rounding.Ceiling`.
- `+`, `-`, comparisons, `abs`, `min`, `max` work within one currency; mixing two currencies stops the program. `m * n` with an `int` is exact. `sign(m)` is `-1`, `0` or `1`.
- Do arithmetic on the money value itself, so the currency is kept and checked:
  - `mul(m, d, Rounding.HalfUp)`: money times a `decimal` or `int` (a rate, a percentage as `0.19d`), exact, then rounded once to the minor unit.
  - `div(m, d, Rounding.HalfUp)`: money divided by a `decimal` or `int`.
  - `prorate(m, part, whole, Rounding.HalfUp)`: `m * part / whole`, exact, rounded once; `part` and `whole` are two `int`s, two `decimal`s, or two `money` values (`prorate(m, 15, 31, r)`, `prorate(m, 19d, 100d, r)`, `prorate(m, paid, invoiced, r)`).
  - `ratio(a, b, places, Rounding.HalfUp)`: one amount divided by another, a `decimal` rounded to `places`. To apply such a share to money, use `prorate(m, a, b, r)` instead.
  - `round_to(m, 0, Rounding.HalfUp)`: money rounded to a coarser unit (whole euros).
- `m * d` with a `decimal`, `m / x`, `m % x` and `money * money` are compile errors: use the functions above.
- `split(m, n, Leftover.Spread)` gives `n` parts that add up to `m`: each is `m / n` rounded toward zero, and the left-over minor units go one each to the first parts (`Leftover.Spread`), all to the first part (`Leftover.First`), or all to the last part (`Leftover.Last`). `allocate(m, weights)` splits in proportion to `[int]`, `[decimal]` or `[money]` weights with the largest-remainder method (ties go to the earlier part; a weight of 0 gets nothing; no weights, a negative weight or only zeros stops the program). Both work on negative amounts.
- Another currency: `convert(m, to, rate, Rounding.HalfUp)` multiplies (`rate` = units of `to` per unit of `m`'s currency); `convert_div(m, to, rate, Rounding.HalfUp)` divides (`rate` = units of `m`'s currency per unit of `to`). The rate must be above zero, otherwise the program stops.
- `amount(m)` gives the decimal amount (with the currency's places) and `currency(m)` the code, for printing or storing; arithmetic does not need them. Printing gives `USD 19.99`.

## date: a calendar day
- `date(2026, 12, 15)` builds one (an impossible day stops the program); `parse_date("2026-12-15")` returns `Result[date, string]` for exactly `YYYY-MM-DD`. Printing and `to_string(d)` give `2026-12-15`. Dates compare with `==`, `<`, `<=` and so on, and can be map keys.
- `year(d)`, `month(d)`, `day(d)`, `weekday(d)` (1 Monday to 7 Sunday), `day_of_year(d)`, `days_in_month(d)`, `is_leap_year(y)`, `start_of_month(d)`, `end_of_month(d)`.
- `days_between(a, b)` is the calendar days from `a` to `b` (negative when `b` is earlier); `add_days(d, n)`. `b - a` and `d + 1` do not compile.
- Months need the month-end rule: `add_months(d, n, MonthEnd.Clamp)` and `add_years(d, n, MonthEnd.Clamp)` take the last day when the month is too short (31 January plus one month is 28 or 29 February); `MonthEnd.Reject` stops the program instead. `months_between(a, b, MonthEnd.Clamp)` counts whole months the same way. Work out each date of a schedule from the start date, not from the previous date.
- Interest days: `day_count(a, b, DayCount.Actual)`, `DayCount.Thirty360European` (30E/360), `DayCount.Thirty360US`, `DayCount.Thirty360BondBasis`. It returns days; divide with `prorate(m, days, 360, Rounding.HalfUp)`.

## Rules in a declaration
A function's declaration may carry lines such as `requires n > 0` or `ensures sum(result) == total` between the return type and the body, and a struct may end with `invariant` lines (`invariant quantity > 0`). Keep them exactly as given. `requires` and `ensures` are checked on every call, and an `invariant` whenever a value of the struct is built, by a struct literal or from JSON. A call, a result or a literal that breaks one stops the program.

## A function a host calls with JSON: `@entry`
```sfr
struct Line {
    article: string,
    quantity: int,
    net: money[EUR],
    tax_rate: decimal,           // "0.19" in the document
    delivered: Option[date]      // null or left out in the document: Option.None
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
```
- `@entry` on the line before a top-level function marks a function a host calls: `sarfar call file.sfr invoice_totals --args-file document.json`. The document is one JSON object with one key for each parameter. It is decoded into the declared types of the parameters before the function runs, and what the function returns is written as one JSON document. The function itself neither parses nor builds JSON text. A file of entries needs no `main`.
- How each type is written in JSON, in both directions: `int` is a number without a point (`3`); `decimal` a string (`"0.19"`; the number `0.19` is read as well, exactly); `money` and `money[EUR]` an object `{"amount": "19.99", "currency": "EUR"}`; `date` a string `"2026-12-15"`; `string` and `bool` as they are; `[T]` an array; a struct an object with its fields as keys; `Map[string, V]` an object; `Option[T]` is `null` (or, in a document that is read, the key left out) for `Option.None`, and the value itself otherwise.
- Decoding is strict. A document with any of these is refused before the function runs (the call ends with an error; the function is not called): an unknown key; a missing key, unless its type is an `Option`; a key written twice; `null` where the type is not an `Option`; a value of another kind (`"12"` or `1.0` for an `int`, a bare number for a `money`); an amount finer than its currency allows (`19.999` EUR); a currency other than the one `money[EUR]` names; a day the calendar does not have; a struct that breaks one of its `invariant` lines. The function need not check any of this again.
- The result: a struct is written with its fields in declared order, amounts and decimals as strings with their places (`"5.00"`, and `0.190d` as `"0.190"`), dates as `"YYYY-MM-DD"`, `Option.None` as `null`. A function that returns `Result[T, string]` gives `{"Ok":{"value":...}}` for `Result.Ok`, and `{"Err":{"error":"..."}}` for `Result.Err`: a rejection is the function's answer, not a crash.
- The result type of an `@entry` function may not hold a secret (below).
- Outside an entry a program reads and writes JSON with `T.from_json(text)` for a struct `T`, `xs: [T] := from_json(text)?` for other types (both a `Result[T, string]`, with the same strict rules) and `to_json(v)`.

## Secret values
- `secret[string]` is a string that must not be shown: an account number, a tax id. A parameter or a field declared so is read from the document as a string and is a secret from then on. `secret(v)` wraps a plain value.
- A secret can be stored in a struct or an array, passed on, and compared with another secret of the same type (`a == b`, `a == secret("x")`). It cannot be printed, joined, interpolated, measured, cut or turned into text: `echo(s)`, `"x" + s`, `"{s}"`, `len(s)`, `slice(s, 0, 4)` and `to_string(s)` do not compile (`SFR-E0117`). A value that holds a secret cannot be written with `to_json` or be the result of an `@entry` function: copy the other fields into a struct without the secret.
- `mask(s, 4)` gives a plain `string`, `****` and the last 4 characters: `mask(secret("DE89370400440532013000"), 4)` is `"****3000"`. It keeps at most half of the value, so `mask(s, 4)` stops the program for a value of fewer than 8 characters. `redact(v)` gives the text of any value with `<secret>` in place of every secret in it.
