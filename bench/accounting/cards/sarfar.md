SARFAR is a statically typed language with ownership and borrowing. Files end in `.sfr`.

## Basics
```sfr
// A function: parameters with types, `-> type`, and `return`.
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
    ys[0] = 10
    echo(len(ys))                // 4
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
- `int` is 64-bit and checked: overflow and division by zero stop the program. `/` on `int` rounds toward zero, `%` is the remainder.
- Values are moved when passed or assigned (except `int`, `bool`, `decimal`, `money`, which are copied). Use `clone(v)` for a copy, or pass `&v` to a parameter of type `&T`.
- Strings: `+` joins, `len`, `split(s, sep)`, `join(xs, sep)`, `trim`, `contains(s, part)`, `to_string(v)`, `upper`, `lower`.
- Arrays: `len`, `push(&mut xs, v)`, `pop(&mut xs)`, `contains(xs, v)`, `sort(&mut xs)`, `reverse(&mut xs)`, `slice(xs, from, to)` (a copy), `map(&xs, f)`, `filter(&xs, f)`, `fold(&xs, init, f)`, `sort_by(&mut xs, fn(a: T, b: T) -> bool { ... })` (stable; true when `a` goes first). Closures: `fn(a: int, b: int) -> int { a + b }`.
- `Map[K, V]`: literal `{"a": 1}` (empty `{}` needs a type), `m.get(k)` returns `Option[V]`, `m.insert(k, v)`, `m.has(k)`, `m.remove(k)`, `m.keys()` and `m.values()` in insertion order, `m.len()`, `for k, v in &m { ... }`.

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

## decimal: exact base-10 numbers
- A literal ends in `d`: `19.99d`, `5d`, `0.085d`, `-2.5d`. `0.1d + 0.2d == 0.3d`.
- `+ - * %` are exact; `/` rounds to 18 places. Comparisons work as usual. Overflow and division by zero stop the program.
- A value keeps its places: `3.40d * 3d` prints `10.20`.
- `decimal` never mixes with `int` or `float`: convert with `to_decimal(n)` (int to decimal) and `to_int(d)` (rounds toward zero). There is no conversion from `float`.
- `round_to(d, places)` rounds half away from zero to `places` (0 to 18): `round_to(2.345d, 2)` is `2.35`, `round_to(-2.345d, 2)` is `-2.35`.
- `abs`, `min`, `max` take decimals. `parse_decimal(s)` returns `Result[decimal, string]`.

## money: an exact amount in one currency
- `money(19.99d, "USD")` builds one from a decimal and an ISO 4217 code. Each currency has its number of minor units (EUR, USD, GBP: 2; JPY: 0; KWD: 3). An amount finer than the currency allows (`money(1.999d, "USD")`) or an unknown code stops the program; money is never rounded on the way in, so round first with `round_to`.
- `amount(m)` gives the decimal amount (with the currency's places) and `currency(m)` the code. Printing gives `USD 19.99`.
- `+`, `-` and comparisons work within one currency; mixing two currencies stops the program.
- `m * n` with an `int` is exact. `m * d` with a `decimal` is rounded to the currency's minor unit **half to even** (banker's rounding): `money(0.05d, "USD") * 0.5d` is `USD 0.02`. For half away from zero, write `money(round_to(amount(m) * d, 2), currency(m))`.
- `money * money`, `/` and `%` on money are compile errors. Divide with `split(m, n)`, which gives `n` parts that add up to `m` (the first parts one minor unit larger), or `allocate(m, ratios)`, which splits by `[int]` ratios with the largest-remainder method (ties go to the earlier part; a ratio of 0 gets nothing; no ratios, a negative ratio or only zeros stops the program). Both work on negative amounts.
- `convert(m, to, rate)` gives `rate` units of currency `to` per unit of `m`, rounded half to even to `to`'s minor unit. The rate must be above zero, otherwise the program stops.
- `abs`, `min`, `max` take money in one currency.
