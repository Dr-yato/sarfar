# Language tour

This tour walks through SARFAR feature by feature. Each section was added with the version it names, and every console transcript in it is re-run by `scripts/check_readme.py` against the release binary. The front page is the [README](../README.md); what is implemented and what is not is in [status.md](status.md).

## A quick taste

[`examples/hello.sfr`](../examples/hello.sfr)

```sfr
main {
    name := "SARFAR"
    number := 100

    echo("Hello from {name}")
    echo(number + 50)
}
```

```console
$ sarfar run examples/hello.sfr
Hello from SARFAR
150
```

[`examples/flow.sfr`](../examples/flow.sfr): functions, conditions, loops, and arrays

```sfr
add(a: int, b: int) -> int {
    return a + b
}

main {
    total := add(100, 50)
    if total == 150 {
        echo("sum is {total}")
    } else {
        echo("unexpected")
    }
    mut n := 0
    repeat 3 {
        n = n + 1
    }
    echo(n)
    nums := [2, 4, 6]
    for x in nums {
        echo(x)
    }
}
```

```console
$ sarfar run examples/flow.sfr
sum is 150
3
2
4
6
```

All of the output shown in this tour comes from actually running `sarfar` 0.91.0.

## Language tour

Every snippet below was run against v0.79. The full EBNF is in [docs/grammar.md](grammar.md).

### Variables and mutation

Bindings are immutable unless you declare them with `mut`. Statements end at the newline, and semicolons are not accepted.

```sfr
main {
    name := "SARFAR"
    mut version := 0
    version = 1
    echo("{name} v{version}") // SARFAR v1
    echo(10 - 3 * 2) // 4
    echo((10 - 3) * 2) // 14
    echo(true) // true
}
```

### Types and inference

The types are `int` (signed 64-bit), `float` (64-bit, always finite, v0.26), `decimal` (exact, v0.30), `money` (an exact amount in a currency, v0.46), `string`, `bool`, and arrays `[T]`. Local types are inferred, and function signatures are written out. Type errors are caught **before the program runs**. See [docs/types.md](types.md).

```sfr
identity(n: int) -> int {
    return n
}

main {
    name := "SARFAR" // inferred: string
    nums: [int] := [] // optional annotation
    mut count := identity(2)
    if count == 2 {
        count = count + 1
    }
    echo("typed {name}") // typed SARFAR
    echo(count) // 3
    echo(nums) // []
}
```

### Functions, `if` / `else if` / `else`, arrays, `for`

```sfr
grade(score: int) -> string {
    if score >= 90 {
        return "A"
    } else if score >= 75 {
        return "B"
    } else {
        return "C"
    }
}

main {
    scores := [95, 80, 60]
    echo(scores[1]) // 80
    for s in clone(scores) {
        g := grade(s)
        echo("{s} -> {g}") // 95 -> A, 80 -> B, 60 -> C
    }
}
```

### Ranges and indexed loops

[`examples/ranges.sfr`](../examples/ranges.sfr):

```sfr
// Ranges and indexed loops (v0.28): a sieve of Eratosthenes, and a ranking
// that numbers its lines.

primes_below(limit: int) -> [int] {
    mut is_prime: [bool] := []
    for n in 0..limit {
        push(&mut is_prime, n >= 2)
    }
    for n in 2..limit {
        if is_prime[n] {
            mut multiple := n * n
            while multiple < limit {
                is_prime[multiple] = false
                multiple = multiple + n
            }
        }
    }
    mut primes: [int] := []
    for n, prime in &is_prime {
        if prime {
            push(&mut primes, n)
        }
    }
    return primes
}

main {
    echo(primes_below(30))

    scores := [88, 95, 71]
    names := ["ada", "grace", "linus"]
    for i, score in &scores {
        echo("{i + 1}. {names[i]}: {score}")
    }

    for row in 1..=3 {
        mut line := ""
        for col in 1..=3 {
            line = line + to_string(row * col) + " "
        }
        echo(trim(line))
    }
}
```

```console
$ sarfar run examples/ranges.sfr
[2, 3, 5, 7, 11, 13, 17, 19, 23, 29]
1. ada: 88
2. grace: 95
3. linus: 71
1 2 3
2 4 6
3 6 9
```

`for i in a..b` counts from `a` up to, not including, `b`, and `a..=b` includes `b`. The bounds are `int`s evaluated once. `for i, x in xs` (or `&xs`, `&mut xs`) also gives each element's position, from 0. Since v0.58 a range is also a value; see the next section.

### Ranges as values and steps

Since v0.58 `a..b` and `a..=b` are values of the built-in type `range`, copied like an `int`. A range can be bound, passed, returned, kept in a struct or an array, and printed. `step(r, n)` counts by `n`, and a negative `n` counts down. `len`, `contains`, and `to_array` take a range, and `r.start`, `r.end`, and `r.step` read it. [`examples/range_values.sfr`](../examples/range_values.sfr):

```sfr
// Ranges as values (v0.58): `a..b` and `a..=b` are values of type `range`,
// copied like an `int`. `step(r, n)` counts by `n`, down when `n` is
// negative, and `to_array` gives the numbers as an `[int]` for `map` and
// `filter`.

struct Shift {
    name: string,
    hours: range
}

impl Shift {
    length(self: &Shift) -> int {
        return len(self.hours)
    }
}

// The hours of a shift at which a round starts, one every `every` hours.
rounds(shift: &Shift, every: int) -> [int] {
    return to_array(step(shift.hours, every))
}

main {
    day := 0..24
    echo(day)
    echo(len(day))

    shifts := [Shift(name: "early", hours: 6..14), Shift(name: "late", hours: 14..=22)]
    for shift in &shifts {
        echo("{shift.name}: {shift.hours}, {shift.length()} hours, rounds at {rounds(&shift, 3)}")
    }
    echo(map(&shifts, Shift.length))
    hour := 15
    if contains(shifts[1].hours, hour) {
        echo("{hour}:00 is in the late shift")
    }

    countdown := step(10..=0, -2)
    echo(countdown)
    echo("from {countdown.start} to {countdown.end} by {countdown.step}")
    mut line := ""
    for n in countdown {
        line = line + "{n} "
    }
    echo(trim(line))

    evens := to_array(step(0..20, 2))
    echo(filter(&evens, fn(n) { n % 3 == 0 }))
    echo(step(0..10, 1) == 0..10)
}
```

```console
$ sarfar run examples/range_values.sfr
0..24
24
early: 6..14, 8 hours, rounds at [6, 9, 12]
late: 14..=22, 9 hours, rounds at [14, 17, 20]
[8, 9]
15:00 is in the late shift
step(10..=0, -2)
from 10 to 0 by -2
10 8 6 4 2 0
[0, 6, 12, 18]
true
```

`..` binds looser than `+` and `-` and tighter than comparisons, so `0..n + 1` is `0..(n + 1)`. Two ranges are equal when they are written alike, with the same step: `0..=9 != 0..10`. A range is never a map key or a set value, implements no trait (`impl Trait for range` is `SFR-E0039`; keep it in a struct), and cannot be a `dyn` value. `to_array(r)` gives its numbers as an `[int]` for `map`, `filter`, and `fold`. The prelude's `fold` now calls its function parameter `combine`; it was `step`.

An open range, `..5` or `10..`, is still only a `match` pattern (v0.42). As a value it is `SFR-E0082`, and so is a step of a literal `0`. A step of `0` that is only known when the program runs stops it with `SFR-E0047`. [`examples/errors/zero-step.sfr`](../examples/errors/zero-step.sfr):

```sfr
// A step of 0 would never reach the end of the range: SFR-E0082 (v0.58).
// A positive step counts up, and a negative one counts down.

main {
    for i in step(0..10, 0) {
        echo(i)
    }
}
```

```console
$ sarfar check examples/errors/zero-step.sfr
error[SFR-E0082]: a step of 0 would never reach the end of the range
  --> examples/errors/zero-step.sfr:5:26
  |
5 |     for i in step(0..10, 0) {
  |                          ^
  |
  = expected type: a step other than 0
  = actual type: 0
  = suggested fix: Use a step other than 0: a positive step counts up, as in `step(0..10, 2)`, and a negative one counts down, as in `step(10..=0, -1)`.
  = docs: docs/diagnostics.md#sfr-e0082
```

### Nested assignment and `len`

`len(x)` counts array elements or string characters, and nested indexes can be assigned. [`examples/matrix.sfr`](../examples/matrix.sfr):

```sfr
trace(m: &[[int]]) -> int {
    mut sum := 0
    mut i := 0
    repeat len(m) {
        sum = sum + m[i][i]
        i = i + 1
    }
    return sum
}

main {
    mut m := [[1, 2, 3], [4, 5, 6], [7, 8, 9]]
    echo(len(m)) // 3
    m[1][1] = 50
    m[2][len(m[2]) - 1] = 90
    echo(m)
    echo(trace(&m)) // 1 + 50 + 90
    echo(len("héllo")) // 5: Unicode scalars, not bytes
}
```

```console
$ sarfar run examples/matrix.sfr
3
[[1, 2, 3], [4, 50, 6], [7, 8, 90]]
141
5
```

### Standard library

`push`, `pop`, `contains`, `slice`, and `len`. Functions that change an array take `&mut`, so the change is visible at the call. [`examples/stack.sfr`](../examples/stack.sfr):

```sfr
unique(words: &[string]) -> [string] {
    mut seen: [string] := []
    for w in &words {
        if !contains(seen, w) {
            push(&mut seen, clone(w))
        }
    }
    return seen
}

main {
    mut stack: [int] := []
    push(&mut stack, 1)
    push(&mut stack, 2)
    push(&mut stack, 3)
    echo(pop(&mut stack)) // 3
    echo(stack) // [1, 2]

    words := ["to", "be", "or", "not", "to", "be"]
    echo(unique(&words))
    echo(slice(words, 2, 4)) // ["or", "not"]
    echo(slice("SARFAR", 0, 3)) // SAR
    echo(len(words))
}
```

```console
$ sarfar run examples/stack.sfr
3
[1, 2]
["to", "be", "or", "not"]
["or", "not"]
SAR
6
```

### `while`, `break`, `continue`

[`examples/search.sfr`](../examples/search.sfr):

```sfr
search(xs: &[int], target: int) -> int {
    mut low := 0
    mut high := len(xs) - 1
    while low <= high {
        mid := (low + high) / 2
        if xs[mid] == target {
            return mid
        }
        if xs[mid] < target {
            low = mid + 1
        } else {
            high = mid - 1
        }
    }
    return -1
}

main {
    nums := [2, 3, 5, 7, 11, 13, 17]
    echo(search(&nums, 11)) // 4
    echo(search(&nums, 4)) // -1

    mut total := 0
    for n in &nums {
        if n == 3 {
            continue // skip 3
        }
        if n > 11 {
            break // stop at the first n above 11
        }
        total = total + n
    }
    echo(total) // 2 + 5 + 7 + 11
}
```

`break` and `continue` work in `while`, `for`, and `repeat`, and always act on the innermost loop.

### Structs

[`examples/shapes.sfr`](../examples/shapes.sfr):

```sfr
// Structs (v0.12): declare, build with named fields, read and write fields,
// and lend a struct or one of its fields.

struct Point {
    x: int,
    y: int
}

struct Shape {
    name: string,
    corners: [Point]
}

perimeter_x(s: &Shape) -> int {
    mut total := 0
    for c in &s.corners {
        total = total + c.x
    }
    return total
}

nudge(p: &mut Point) -> int {
    p.x = p.x + 1
    return p.x
}

main {
    mut tri := Shape(name: "tri", corners: [Point(x: 0, y: 0), Point(x: 4, y: 0)])
    push(&mut tri.corners, Point(x: 2, y: 3))
    tri.corners[1].y = 1
    nudge(&mut tri.corners[0])
    echo(tri)
    echo("{tri.name} has {len(tri.corners)} corners")
    echo(perimeter_x(&tri)) // 1 + 4 + 2
    echo(tri.corners[2] == Point(x: 2, y: 3))
}
```

```console
$ sarfar run examples/shapes.sfr
Shape(name: "tri", corners: [Point(x: 1, y: 0), Point(x: 4, y: 1), Point(x: 2, y: 3)])
tri has 3 corners
7
true
```

A struct literal names every field, `Point(x: 2, y: 3)`, so it never collides with a `{ ... }` block. Structs move like arrays, a field read copies, and `&tri.corners` or `&mut tri.corners[0]` lends the whole struct, so every borrow rule above applies to fields unchanged.

### Default field values and `..base`

[`examples/settings.sfr`](../examples/settings.sfr) gives fields defaults and builds new values from old ones:

```sfr
// Default field values and update literals (v0.41): settings with
// defaults, and variants built from a base by changing a few fields.

struct Retry {
    times: int := 3,
    wait_ms: int := 250
}

struct Settings {
    name: string,
    port: int := 8080,
    debug: bool := false,
    retry: Retry := Retry(times: 3, wait_ms: 250),
    tags: [string] := []
}

describe(s: &Settings) -> string {
    mode := if s.debug { "debug" } else { "release" }
    return "{s.name}:{s.port} ({mode}, {s.retry.times} retries, tags {s.tags})"
}

main {
    base := Settings(name: "api")
    echo(describe(&base))

    dev := Settings(port: 3000, debug: true, ..clone(base))
    echo(describe(&dev))

    mut tagged := Settings(name: "worker", retry: Retry(times: 10))
    push(&mut tagged.tags, "batch")
    echo(describe(&tagged))

    // `base` is moved into the last one.
    quiet := Settings(retry: Retry(times: 1), ..base)
    echo(describe(&quiet))
}
```

```console
$ sarfar run examples/settings.sfr
api:8080 (release, 3 retries, tags [])
api:3000 (debug, 3 retries, tags [])
worker:8080 (release, 10 retries, tags ["batch"])
api:8080 (release, 1 retries, tags [])
```

v0.41 adds default field values. A field may declare one, `port: int := 8080`, and a literal may then leave that field out. A field without a default must still be written. `Retry()` works because every field of `Retry` has a default. Each literal gets a fresh copy of the default, so `push(&mut tagged.tags, ...)` changes only `tagged`. A default follows the rule for a constant's value (v0.36). It may use literals, constants, operators, interpolation, and array, tuple, map, set, struct, and variant literals. A call is not allowed:

```console
$ sarfar check server.sfr        # port: int := default_port()
error[SFR-E0041]: the default of `port` is not a constant: a call runs only when the program does
  --> server.sfr:7:18
  |
7 |     port: int := default_port()
  |                  ^^^^^^^^^^^^^^
  |
  = suggested fix: Build a default like a constant: from literals, constants, operators, and array, tuple, map, set, struct, or variant literals. Pass anything computed in the literal instead.
  = docs: docs/diagnostics.md#sfr-e0041
```

`Name(field: value, ..base)` is an update literal: the fields not written come from `base`, a value of the same struct. The written values run first, then `base`, which is moved whole, so write `..clone(base)` to keep using it. `..base` comes last, and enum variants take neither defaults nor `..base`.

### Tuples

[`examples/tuples.sfr`](../examples/tuples.sfr):

```sfr
// Tuples (v0.32): return several values at once, and take them apart.

// The smallest and the largest number, in one pass.
min_max(xs: &[int]) -> (int, int) {
    mut lo := xs[0]
    mut hi := xs[0]
    for x in &xs {
        lo = min(lo, x)
        hi = max(hi, x)
    }
    return (lo, hi)
}

// How many words of each length, as (length, count) pairs.
by_length(words: &[string]) -> [(int, int)] {
    mut counts: [(int, int)] := []
    for w in &words {
        n := len(w)
        mut at := -1
        for i, pair in &counts {
            if pair.0 == n {
                at = i
            }
        }
        if at < 0 {
            push(&mut counts, (n, 1))
        } else {
            counts[at].1 = counts[at].1 + 1
        }
    }
    return counts
}

main {
    nums := [7, -2, 15, 4]
    (lo, hi) := min_max(&nums)
    echo("range {lo}..{hi}")

    words := ["to", "be", "or", "not", "to", "be", "maybe"]
    for pair in by_length(&words) {
        (size, count) := pair
        echo("{count} word(s) of length {size}")
    }

    mut origin := (0, 0)
    origin.0 = 3
    echo(origin)
}
```

```console
$ sarfar run examples/tuples.sfr
range -2..15
5 word(s) of length 2
1 word(s) of length 3
1 word(s) of length 5
(3, 0)
```

A tuple, `(int, string)`, groups two or more values. `t.0` reads an element and `t.0 = v` writes one, and `(a, b) := t` takes it apart. Tuples move like structs and compare element by element. Since v0.37 `for` and `match` take tuples apart too; see [Tuple patterns](#tuple-patterns).

### Enums and `match`

[`examples/calc.sfr`](../examples/calc.sfr):

```sfr
// Enums and match (v0.13): a tiny expression evaluator and a stack machine.

enum Expr {
    Num(n: int),
    Add(left: Expr, right: Expr),
    Mul(left: Expr, right: Expr),
    Neg(inner: Expr)
}

eval(e: &Expr) -> int {
    match e {
        Num(n) {
            return n
        }
        Add(left, right) {
            return eval(&left) + eval(&right)
        }
        Mul(left: a, right: b) {
            return eval(&a) * eval(&b)
        }
        Neg(inner) {
            return -eval(&inner)
        }
    }
}

enum Op {
    Push(n: int),
    Add,
    Print
}

main {
    // (2 + 3) * -4
    e := Expr.Mul(left: Expr.Add(left: Expr.Num(n: 2), right: Expr.Num(n: 3)), right: Expr.Neg(inner: Expr.Num(n: 4)))
    echo(eval(&e))

    program := [Op.Push(n: 40), Op.Push(n: 2), Op.Add, Op.Print]
    mut stack: [int] := []
    for op in &program {
        match op {
            Push(n) {
                push(&mut stack, n)
            }
            Add {
                b := pop(&mut stack)
                a := pop(&mut stack)
                push(&mut stack, a + b)
            }
            Print {
                echo(stack)
            }
        }
    }
    echo(program[3])
}
```

```console
$ sarfar run examples/calc.sfr
-20
[42]
Op.Print
```

A `match` must cover every variant or end with `else { ... }`. Arms bind fields by name (`Circle(r)`, or `Rect(h: height)` to rename). An enum may refer to itself when some variant does not, which is how `Expr` above builds trees.

### Matching values and guards

[`examples/patterns.sfr`](../examples/patterns.sfr):

```sfr
// Patterns (v0.27): `match` on strings, ints, and bools, names that bind the
// value, and `if` guards. A tiny stack calculator runs a list of commands.

enum Step {
    Push(n: int),
    Run(op: string),
    Bad(word: string)
}

parse(word: string) -> Step {
    return match parse_int(word) {
        Ok(value) { Step.Push(n: value) }
        Err(error) { if len(word) == 1 { Step.Run(op: word) } else { Step.Bad(word: word) } }
    }
}

describe(n: int) -> string {
    return match n {
        0 { "zero" }
        1 { "one" }
        x if x < 0 { "negative" }
        x if x % 2 == 0 { "even" }
        else { "odd" }
    }
}

main {
    mut stack: [int] := []
    for word in split("4 5 + 3 * -2 x pow 9 / 0 / + 0 -7 8 1", " ") {
        match parse(word) {
            Push(n) {
                push(&mut stack, n)
            }
            Run(op) if len(stack) < 2 {
                echo("`{op}` needs two numbers")
            }
            Run(op) {
                b := pop(&mut stack)
                a := pop(&mut stack)
                result := match op {
                    "+" { a + b }
                    "-" { a - b }
                    "*" { a * b }
                    "/" if b != 0 { a / b }
                    "/" {
                        echo("cannot divide {a} by zero")
                        a
                    }
                    other {
                        echo("unknown operator `{other}`")
                        a
                    }
                }
                push(&mut stack, result)
            }
            Bad(word) {
                echo("skipping `{word}`")
            }
        }
    }
    for n in &stack {
        echo("{n} is {describe(n)}")
    }
    match len(stack) == 1 {
        true {
            echo("one result")
        }
        false {
            echo("{len(stack)} results")
        }
    }
}
```

```console
$ sarfar run examples/patterns.sfr
unknown operator `x`
skipping `pow`
cannot divide 3 by zero
`+` needs two numbers
3 is odd
0 is zero
-7 is negative
8 is even
1 is one
5 results
```

Since v0.27 a `match` also takes an `int`, a `string`, or a `bool`. An arm is a literal (`0`, `-1`, `"+"`, `true`), or a name such as `x` or `other` that matches any value and binds a copy of it. Any arm can add a guard, `pattern if cond`, and then runs only when `cond` holds; otherwise the next arm is tried, as `Run(op) if len(stack) < 2` and `"/" if b != 0` do above. A guarded arm does not count toward covering every case, so a `match` on an `int` or `string` needs `else` or an unguarded name arm (`SFR-E0044`), and an arm that can never run is `SFR-E0043`. Guards only read; moving a value in one is `SFR-E0034`.

### Nested patterns

[`examples/simplify.sfr`](../examples/simplify.sfr):

```sfr
// Nested patterns (v0.31): simplify arithmetic expressions by matching on
// the shape of their parts, `Add(left: Num(n: 0), right)` and so on.

enum Expr {
    Num(n: int),
    Var(name: string),
    Add(left: Expr, right: Expr),
    Mul(left: Expr, right: Expr)
}

// Simplify the parts first, then the whole.
simplify(e: Expr) -> Expr {
    return match e {
        Add(left, right) { rules(Expr.Add(left: simplify(left), right: simplify(right))) }
        Mul(left, right) { rules(Expr.Mul(left: simplify(left), right: simplify(right))) }
        else { e }
    }
}

rules(e: Expr) -> Expr {
    return match e {
        Add(left: Num(n: 0), right) { right }
        Add(left, right: Num(n: 0)) { left }
        Add(left: Num(n: a), right: Num(n: b)) { Expr.Num(n: a + b) }
        Mul(left: Num(n: 0)) { Expr.Num(n: 0) }
        Mul(right: Num(n: 0)) { Expr.Num(n: 0) }
        Mul(left: Num(n: 1), right) { right }
        Mul(left, right: Num(n: 1)) { left }
        else { e }
    }
}

show(e: &Expr) -> string {
    return match e {
        Num(n) { to_string(n) }
        Var(name) { name }
        Add(left, right) { "(" + show(&left) + " + " + show(&right) + ")" }
        Mul(left, right) { show(&left) + " * " + show(&right) }
    }
}

main {
    x := Expr.Var(name: "x")
    examples := [Expr.Add(left: Expr.Num(n: 0), right: Expr.Mul(left: Expr.Num(n: 1), right: clone(x))), Expr.Mul(left: Expr.Add(left: Expr.Num(n: 2), right: Expr.Num(n: 3)), right: clone(x)), Expr.Mul(left: clone(x), right: Expr.Add(left: Expr.Num(n: 0), right: Expr.Num(n: 0))), Expr.Add(left: clone(x), right: Expr.Var(name: "y"))]
    for e in &examples {
        simpler := simplify(clone(e))
        echo(show(&e) + "  =>  " + show(&simpler))
    }
}
```

```console
$ sarfar run examples/simplify.sfr
(0 + 1 * x)  =>  x
(2 + 3) * x  =>  5 * x
x * (0 + 0)  =>  0
(x + y)  =>  (x + y)
```

Since v0.31, after `field:` a pattern can hold a literal (`n: 0`), a variant of the field's enum (`left: Num(n: a)`, or a unit variant such as `value: None`), or a struct pattern (`center: Point(x: 0, y)`), to any depth. Exhaustiveness looks inside them, so `Some(value: Some(value: n))`, `Some(value: None)`, and `None` together need no `else`, and an arm that can never run is an error.

### Tuple patterns

[`examples/tuple_patterns.sfr`](../examples/tuple_patterns.sfr):

```sfr
// Tuple patterns (v0.37): take tuples apart in `for` loops and with `:=`,
// and `match` on several values at once.

// Every case of the two remainders, with `_` for "anything".
fizz(n: int) -> string {
    return match (n % 3, n % 5) {
        (0, 0) { "FizzBuzz" }
        (0, _) { "Fizz" }
        (_, 0) { "Buzz" }
        _ { to_string(n) }
    }
}

// The arms cover all four cases between them, so there is no `else`.
crossing(green: bool, walkers: bool) -> string {
    return match (green, walkers) {
        (true, false) { "go" }
        (true, true) { "wait for the walkers" }
        (false, _) { "stop" }
    }
}

main {
    mut words: [string] := []
    for n in 1..=15 {
        push(&mut words, fizz(n))
    }
    echo(join(words, " "))

    // (fruit, (count, cents)): the loop borrows `stock`, and the names are
    // copies of each part.
    stock := [("apples", (3, 50)), ("pears", (0, 75)), ("plums", (12, 25))]
    for i, (fruit, (count, cents)) in &stock {
        echo("{i + 1}. {fruit}: {count} at {cents}c")
    }

    mut total := 0
    for (_, (count, cents)) in &stock {
        total = total + count * cents
    }
    echo("worth {total}c")

    (fruit, (count, _)) := clone(stock[2])
    echo("most: {count} {fruit}")

    // Without `&`, the loop takes `stock` and each name owns its part.
    for (fruit, (count, _)) in stock {
        if count == 0 {
            echo("out of {fruit}")
        }
    }

    echo(crossing(true, false))
    echo(crossing(true, true))
    echo(crossing(false, true))
}
```

```console
$ sarfar run examples/tuple_patterns.sfr
1 2 Fizz 4 Buzz Fizz 7 8 Fizz Buzz 11 Fizz 13 14 FizzBuzz
1. apples: 3 at 50c
2. pears: 0 at 75c
3. plums: 12 at 25c
worth 450c
most: 12 plums
out of pears
go
wait for the walkers
stop
```

v0.37 adds tuple patterns. `for (a, b) in xs` and `for i, (a, b) in xs` take each element apart, over an array, a borrowed array, or the values of a map (`for key, (lo, hi) in &m`). Over `&stock` each name is a copy of its part and `stock` stays usable; over `stock` the loop takes the array and each name owns its part. `(a, (b, _)) := t` nests, and `_` matches anything and binds nothing. In `for` and `:=` a pattern must match every value, so a literal such as `(0, b)` there is an error (`SFR-E0092` since v0.66, `SFR-E0043` before). `match` takes a tuple, or a borrow of one, with tuple arms such as `(0, _)`, name arms, `_`, and guards, and a tuple written as the subject, `match (green, walkers)`, only reads its parts, so they stay usable afterwards. Arms may cover every case between them, as the three arms of `crossing` do, so it needs no `else`. A `match` that misses a case is `SFR-E0044`, which names one value no arm matches. Without the `(false, _)` arm:

```console
$ sarfar check crossing.sfr
error[SFR-E0044]: `match` on `(bool, bool)` does not cover: (false, _)
  --> crossing.sfr:2:18
  |
2 |     return match (green, walkers) {
  |                  ^^^^^^^^^^^^^^^^
  |
  = missing case: (false, _)
  = suggested fix: Add an arm for `(false, _)`, an arm that binds every element, such as `(a, b)`, or an `else { ... }` arm at the end.
  = docs: docs/diagnostics.md#sfr-e0044
```

### Or-patterns, range patterns, and `@`

[`examples/patterns2.sfr`](../examples/patterns2.sfr) sorts replies, ages, and support tickets:

```sfr
// Or-patterns, range patterns, and `@` bindings (v0.42): sorting replies,
// ages, and support tickets.

enum Reply {
    Status(code: int),
    Redirect(code: int, to: string),
    Dropped
}

enum Ticket {
    Bug(severity: int, title: string),
    Question(title: string),
    Praise(title: string),
    Spam
}

describe(r: &Reply) -> string {
    return match r {
        Status(code: 200 | 204) { "ok" }
        Status(code: c @ 400..=499) { "client error {c}" }
        Status(code: c @ 500..) { "server error {c}" }
        Status(code) { "status {code}" }
        Redirect(code: 301 | 308, to) { "moved for good to {to}" }
        Redirect(to) { "moved for now to {to}" }
        Dropped { "no reply" }
    }
}

bucket(age: int) -> string {
    return match age {
        ..0 { "not born yet" }
        0..=12 { "child" }
        13..=19 { "teen" }
        n @ 20..=64 if n % 10 == 0 { "a round {n}" }
        20..65 { "adult" }
        else { "senior" }
    }
}

triage(t: Ticket) -> string {
    return match t {
        Bug(severity: ..=2, title) { "fix now: {title}" }
        Bug(severity: s @ 3..=5, title) { "fix soon (severity {s}): {title}" }
        Bug(title) { "backlog: {title}" }
        Question(title) | Praise(title) if len(title) > 12 { "long note: {title}" }
        Question(title) | Praise(title) { "reply: {title}" }
        Spam { "delete" }
    }
}

agrees(word: string) -> bool {
    return match word {
        "y" | "yes" | "ok" | "sure" { true }
        else { false }
    }
}

main {
    replies := [Reply.Status(code: 200), Reply.Status(code: 404), Reply.Status(code: 503), Reply.Status(code: 302), Reply.Redirect(code: 301, to: "/new"), Reply.Redirect(code: 302, to: "/tmp"), Reply.Dropped]
    for r in replies {
        echo(describe(&r))
    }
    for age in [-1, 7, 15, 40, 41, 80] {
        echo("{age}: {bucket(age)}")
    }
    tickets := [Ticket.Bug(severity: 1, title: "crash on start"), Ticket.Bug(severity: 4, title: "typo"), Ticket.Bug(severity: 9, title: "color"), Ticket.Question(title: "export?"), Ticket.Praise(title: "love the new look"), Ticket.Spam]
    for t in tickets {
        echo(triage(t))
    }
    echo(agrees("sure"))
    echo(agrees("nope"))
    // `@` keeps the whole value next to the parts it matched.
    last := Option.Some(value: Reply.Status(code: 502))
    match last {
        Some(value: whole @ Status(code: 500..)) {
            echo("retry after {whole}")
        }
        Some(value: Dropped) | None {
            echo("nothing came back")
        }
        else {
            echo("done")
        }
    }
}
```

```console
$ sarfar run examples/patterns2.sfr
ok
client error 404
server error 503
status 302
moved for good to /new
moved for now to /tmp
no reply
-1: not born yet
7: child
15: teen
40: a round 40
41: adult
80: senior
fix now: crash on start
fix soon (severity 4): typo
backlog: color
reply: export?
long note: love the new look
delete
true
false
retry after Reply.Status(code: 502)
```

v0.42 adds three kinds of pattern to `match`. An or-pattern, `200 | 204`, matches when one of its alternatives does, tried left to right. It works at the top of an arm, after `field:`, and as an element of a tuple pattern, such as `(x, 0) | (0, x)`. A range pattern, `400..=499`, `..0`, or `500..`, matches an `int` between its bounds, written as in `for` loops; the bounds are `int` literals. `name @ pattern` binds a copy of the whole value the pattern matched, next to the parts it binds: `whole @ Status(code: 500..)`. A guard applies to the whole or-pattern. Exhaustiveness checks every alternative, and since ranges never cover every `int`, a `match` on an `int` still needs a name, `_`, or `else` arm at the end. `for` and `:=` take only names, `_`, tuple patterns, and since v0.66 struct patterns, so or-patterns and `@` there are `SFR-E0043`, and a range there is `SFR-E0092` (v0.66).

Every alternative must bind the same names, at the same types, so the arm can use them whichever one matched. Otherwise it is `SFR-E0065`:

```console
$ sarfar check sizes.sfr         # Circle(r) | Square(side) { r }
error[SFR-E0065]: `r` is bound in the first alternative of this or-pattern but not in this one
  --> sizes.sfr:8:21
  |
8 |         Circle(r) | Square(side) { r }
  |                     ^^^^^^
  |
  = suggested fix: Each alternative of an or-pattern must bind the same names, so the arm can use them whichever alternative matched. Bind the name in every alternative, or split the or-pattern into separate arms.
  = docs: docs/diagnostics.md#sfr-e0065

error[SFR-E0065]: `side` is bound here but not in the first alternative of this or-pattern
  --> sizes.sfr:8:28
  |
8 |         Circle(r) | Square(side) { r }
  |                            ^^^^
  |
  = suggested fix: Each alternative of an or-pattern must bind the same names, so the arm can use them whichever alternative matched. Bind the name in every alternative, or split the or-pattern into separate arms.
  = docs: docs/diagnostics.md#sfr-e0065
```

### Struct patterns

Since v0.66 a struct is taken apart with the pattern syntax of a variant, `Point(x: 0, y)`, in `match`, in `for`, and with `:=`. [`examples/struct_patterns.sfr`](../examples/struct_patterns.sfr):

```sfr
// Struct patterns (v0.66): `match` on a struct, and take structs apart in
// `for` loops and with `:=`.

struct Point {
    x: int,
    y: int
}

struct Order {
    item: string,
    count: int,
    rush: bool
}

enum Celsius {
    C(degrees: int)
}

// A field set to a value tests it; a field alone binds it. The last arm
// binds every field, so the arms cover every `Point`.
where(p: &Point) -> string {
    return match p {
        Point(x: 0, y: 0) { "the origin" }
        Point(x: 0, y) { "on the y axis at {y}" }
        Point(x, y: 0) { "on the x axis at {x}" }
        Point(x, y) { "at ({x}, {y})" }
    }
}

// Arms cover a struct together, field by field, as they do a tuple.
label(o: &Order) -> string {
    return match o {
        Order(rush: true, count: 1..=9, item) { "rush: {item}" }
        Order(rush: true, item) { "rush, bulk: {item}" }
        Order(rush: false, item, count) { "{count} x {item}" }
    }
}

main {
    points := [Point(x: 0, y: 0), Point(x: 0, y: 4), Point(x: 3, y: 0), Point(x: 1, y: 2)]
    for p in &points {
        echo(where(&p))
    }

    // The loop borrows `points`; `x` and `y` are copies of each one's fields.
    mut far := 0
    for Point(x, y) in &points {
        far = max(far, x * x + y * y)
    }
    echo("farthest squared: {far}")

    orders := [Order(item: "tea", count: 2, rush: true), Order(item: "cups", count: 40, rush: true), Order(item: "pots", count: 3, rush: false)]
    for i, o in &orders {
        echo("{i + 1}. {label(&o)}")
    }

    // `:=` moves the struct and each name owns its field; `count: n`
    // renames, and fields left out are not bound.
    Order(item, count: n) := clone(orders[2])
    echo("{n} {item}")

    // An enum with one variant is taken apart like a struct.
    C(degrees) := Celsius.C(degrees: 21)
    echo("{degrees} C")

    // Without `&`, the loop takes `orders`, and each name owns its field.
    for Order(item, rush) in orders {
        if rush {
            echo("hurry: {item}")
        }
    }
}
```

```console
$ sarfar run examples/struct_patterns.sfr
the origin
on the y axis at 4
on the x axis at 3
at (1, 2)
farthest squared: 16
1. rush: tea
2. rush, bulk: cups
3. 3 x pots
3 pots
21 C
hurry: tea
hurry: cups
```

A field alone binds it, `field: name` renames it, `field: pattern` tests it, and a field left out matches anything, so `Point()` matches every `Point`. There is no `..`, as variant patterns never had one. A `match` on a struct is exhaustive when its arms cover every value field by field, as for a tuple, and `SFR-E0044` names a missing value such as `Point(x: 1)`. A field named twice in one pattern is `SFR-E0007`. An enum with one variant is taken apart like a struct: `C(degrees) := reading`.

Ownership follows tuple patterns:

- `:=` and a `for` loop without `&` move the value, and each name owns its field.
- A loop over `&xs` binds copies.
- A loop over `&mut xs` cannot take its elements apart (`SFR-E0043`).

A pattern in `for` or `:=` must match every value, so a literal, a range, or a variant of an enum with other variants there is `SFR-E0092`. That covers tuple patterns too, which were `SFR-E0043` before v0.66:

```sfr
struct Point {
    x: int,
    y: int
}

main {
    p := Point(x: 3, y: 4)
    Point(x: 0, y) := p
    echo(y)
}
```

```console
$ sarfar check refutable.sfr
error[SFR-E0092]: a pattern in `for` or `:=` must match every value, and `0` does not
  --> refutable.sfr:8:14
  |
8 |     Point(x: 0, y) := p
  |              ^
  |
  = expected type: a pattern that matches every value
  = actual type: 0
  = suggested fix: Bind a name here and compare it with `if`, or use `match`, with an arm for this pattern and one for the other values.
  = docs: docs/diagnostics.md#sfr-e0092
```

### `if` and `match` as values

[`examples/expressions.sfr`](../examples/expressions.sfr):

```sfr
// Expressions (v0.22): `if` and `match` produce values, so a branch can be
// bound, passed to a function, or returned directly. Every branch has the
// same type, and a `match` must cover every variant.

enum Shape {
    Circle(r: int),
    Rect(w: int, h: int),
    Empty
}

grade(score: int) -> string {
    return if score >= 90 { "A" } else if score >= 80 { "B" } else if score >= 70 { "C" } else { "F" }
}

area(s: &Shape) -> int {
    return match s {
        Circle(r) { 3 * r * r }
        Rect(w, h) { w * h }
        Empty { 0 }
    }
}

// An arm can run statements before it produces its value, and can leave the
// function with `return`.
parse_or(text: string, fallback: int) -> int {
    return match parse_int(text) {
        Ok(value: n) { n }
        Err(error: why) {
            echo("cannot use `{text}`: {why}")
            fallback
        }
    }
}

describe(o: Option[int]) -> string {
    n := match o {
        Some(value: n) { n }
        None {
            return "nothing"
        }
    }
    return "got {n}"
}

main {
    for score in [95, 83, 71, 40] {
        echo("{score} -> {grade(score)}")
    }

    shapes := [Shape.Circle(r: 2), Shape.Rect(w: 3, h: 4), Shape.Empty]
    mut total := 0
    for s in shapes {
        total = total + area(&s)
    }
    echo("total area: {total}")

    mut evens := 0
    for n in [1, 2, 3, 4, 5, 6, 7, 8, 9, 10] {
        evens = evens + (if n % 2 == 0 { n } else { 0 })
    }
    echo("sum of evens: {evens}")

    echo(parse_or("42", 0))
    echo(parse_or("forty-two", -1))
    echo(describe(Option.Some(value: 7)))
    echo(describe(Option.None))
}
```

```
$ sarfar run examples/expressions.sfr
95 -> A
83 -> B
71 -> C
40 -> F
total area: 24
sum of evens: 30
42
cannot use `forty-two`: `forty-two` is not an integer
-1
got 7
nothing
```

`if` and `match` produce a value wherever an expression is allowed. A branch is a block whose last expression is its value, with statements allowed before it. Every branch has one type (`SFR-E0008`), an `if` needs an `else`, and a branch with no value is `SFR-E0052`. A `match` follows the statement's arm and exhaustiveness rules (`SFR-E0043`, `SFR-E0044`). A branch may `return` or use `?`, but `break` and `continue` cannot leave the expression (`SFR-E0038`). Moves work as for blocks: `x := if c { s } else { t }` moves both `s` and `t`, so neither is usable afterwards. A string interpolation ends at the first `}`, so bind an `if` or `match` to a local before putting it in `"{...}"`. A line that starts with `if` or `match` is still the statement.

### Methods

[`examples/account.sfr`](../examples/account.sfr):

```sfr
// Methods (v0.14): an account with a ledger. `self: &T` reads, `self: &mut T`
// changes, and the call site borrows the receiver the way `self` says.

enum Entry {
    Deposit(amount: int),
    Withdraw(amount: int)
}

impl Entry {
    signed(self: &Entry) -> int {
        match self {
            Deposit(amount) {
                return amount
            }
            Withdraw(amount) {
                return -amount
            }
        }
    }
}

struct Account {
    owner: string,
    ledger: [Entry]
}

impl Account {
    open(owner: string) -> Account {
        return Account(owner: owner, ledger: [])
    }

    balance(self: &Account) -> int {
        mut total := 0
        for e in &self.ledger {
            total = total + e.signed()
        }
        return total
    }

    deposit(self: &mut Account, amount: int) -> int {
        push(&mut self.ledger, Entry.Deposit(amount: amount))
        return self.balance()
    }

    withdraw(self: &mut Account, amount: int) -> bool {
        if amount > self.balance() {
            return false
        }
        push(&mut self.ledger, Entry.Withdraw(amount: amount))
        return true
    }
}

main {
    mut acct := Account.open("ada")
    acct.deposit(100)
    acct.deposit(50)
    echo(acct.withdraw(30)) // true
    echo(acct.withdraw(500)) // false: not enough
    echo("{acct.owner} has {acct.balance()}")
    echo(acct.ledger)
}
```

```console
$ sarfar run examples/account.sfr
true
false
ada has 120
[Entry.Deposit(amount: 100), Entry.Deposit(amount: 50), Entry.Withdraw(amount: 30)]
```

`acct.deposit(100)` is `Account.deposit(&mut acct, 100)`: the `self` type in the signature says how the receiver is lent, and the usual borrow rules apply to it.

### Strings and numbers

[`examples/text.sfr`](../examples/text.sfr):

```sfr
// Strings and numbers (v0.15): parse CSV-like lines into structs, then
// report on them with the string built-ins.

struct Row {
    name: string,
    city: string,
    score: int
}

// Digits only; a later release adds `parse_int` with error handling.
digits(s: string) -> int {
    mut n := 0
    for c in chars(s) {
        n = n * 10 + index_of(c)
    }
    return n
}

index_of(c: string) -> int {
    all := chars("0123456789")
    mut i := 0
    while i < len(all) {
        if all[i] == c {
            return i
        }
        i = i + 1
    }
    return 0
}

title(s: string) -> string {
    letters := chars(lower(s))
    return upper(letters[0]) + join(slice(letters, 1, len(letters)), "")
}

main {
    lines := ["ada, LONDON, 91", "linus,helsinki ,78", " grace,new york,88"]
    mut rows: [Row] := []
    for line in &lines {
        parts := split(line, ",")
        push(&mut rows, Row(name: title(trim(parts[0])), city: title(trim(parts[1])), score: digits(trim(parts[2]))))
    }
    mut names: [string] := []
    mut best := 0
    for r in &rows {
        push(&mut names, clone(r.name))
        best = max(best, r.score)
    }
    sort(&mut names)
    echo(join(names, ", "))
    echo("best score: " + to_string(best))
    echo(rows[2])
    echo(replace("a-b-c", "-", " / "))
}
```

```console
$ sarfar run examples/text.sfr
Ada, Grace, Linus
best score: 91
Row(name: "Grace", city: "New york", score: 88)
a / b / c
```

The full list of built-ins is in [docs/grammar.md](grammar.md#built-in-functions). `+` joins two strings.

### More string built-ins

[`examples/textkit.sfr`](../examples/textkit.sfr):

```sfr
// More string built-ins (v0.34): read a small config, then print a report
// in aligned columns.

parse_entry(line: string) -> Option[(string, string)] {
    text := trim(line)
    if len(text) == 0 || starts_with(text, "#") {
        return Option.None
    }
    at := find(text, "=").unwrap_or(-1)
    if at < 0 {
        return Option.None
    }
    key := trim(slice(text, 0, at))
    value := trim(slice(text, at + 1, len(text)))
    return Option.Some(value: (key, value))
}

main {
    config := "# settings\nname = SARFAR\r\nversion = v0.34\n\nmotto = fast  safe   simple\n"
    for line in lines(config) {
        match parse_entry(line) {
            Some(value: entry) {
                (key, value) := entry
                shown := strip_prefix(value, "v").unwrap_or(value)
                echo(pad_end(key, 8, ".") + " " + pad_start(shown, 6, " "))
            }
            None {
            }
        }
    }
    motto := "fast  safe   simple"
    echo(words(motto))
    echo(repeated("=-", 5))
    echo(last_find("a/b/c.txt", "/"))
    code := char_code("S")
    echo("{code} {from_char_code(code + 1)}")
    for token in ["42", "abc", " ", "x1"] {
        echo("{token}: digit={is_digit(token)} alpha={is_alpha(token)} space={is_space(token)}")
    }
}
```

```console
$ sarfar run examples/textkit.sfr
name.... SARFAR
version.   0.34
motto... fast  safe   simple
["fast", "safe", "simple"]
=-=-=-=-=-
Option.Some(value: 3)
83 T
42: digit=true alpha=false space=false
abc: digit=false alpha=true space=false
 : digit=false alpha=false space=true
x1: digit=false alpha=false space=false
```

v0.34 adds `lines`, `words`, `pad_start`, `pad_end`, `repeated`, `last_find`, `strip_prefix`, `strip_suffix`, `char_code`, `from_char_code`, `is_digit`, `is_alpha`, and `is_space`. Bad arguments, such as a fill that is not one character, are `SFR-E0047`.

### Formatting numbers and text

Interpolation stays `"{x}"`, with no format specs inside the braces: since v0.61 a template calls functions instead. `pad_start`, `pad_end`, and the new `pad_center` align columns; `to_fixed` writes a `float` or, since v0.61, a `decimal` with a fixed number of places; `group_digits` puts a separator between each three digits of an `int`, a `decimal`, or a `money`; `to_base` and `parse_int_base` write and read bases 2 to 36, and the prelude's `hex`, `oct`, and `bin` call them; `trim_start` and `trim_end` trim one side. [`examples/formatting.sfr`](../examples/formatting.sfr) prints an aligned invoice:

```sfr
// Formatting numbers and text (v0.61). Interpolation stays `"{x}"`, with
// no format specs inside the braces: a template calls functions instead.
// `pad_start`, `pad_end`, and `pad_center` align columns, `to_fixed` writes
// a fixed number of places, `group_digits` puts a separator between each
// three digits, and `hex` writes an int in base 16.

struct Line {
    item: string,
    qty: int,
    price: money
}

impl Line {
    total(self: &Line) -> money {
        return self.price * self.qty
    }
}

// One row of the table: the item on the left, numbers on the right.
row(item: string, qty: string, price: string, total: string) -> string {
    return pad_end(item, 14, " ") + pad_start(qty, 7, " ") + pad_start(price, 12, " ") + pad_start(total, 16, " ")
}

main {
    lines := [Line(item: "Laptop", qty: 12, price: money(1299.99d, "USD")), Line(item: "Monitor", qty: 30, price: money(249.5d, "USD")), Line(item: "Cable", qty: 1500, price: money(4.25d, "USD"))]
    rule := repeated("-", 49)
    echo(pad_center(" Invoice {hex(48879)} ", 49, "="))
    echo(row("item", "qty", "price", "total"))
    echo(rule)
    mut sum := money(0d, "USD")
    for line in &lines {
        sum = sum + line.total()
        echo(row(clone(line.item), group_digits(line.qty, ","), group_digits(amount(line.price), ","), group_digits(line.total(), ",")))
    }
    echo(rule)
    rate := 0.0825d
    tax := mul(sum, rate, Rounding.HalfUp)
    echo(row("subtotal", "", "", group_digits(sum, ",")))
    echo(row("tax {to_fixed(rate * 100d, 2)}%", "", "", group_digits(tax, ",")))
    echo(row("total", "", "", group_digits(sum + tax, ",")))
    echo(trim_end(row("per unit", "", to_string(div(amount(sum), 1542d, 4, Rounding.HalfUp)), "")))
}
```

```console
$ sarfar run examples/formatting.sfr
================= Invoice beef ==================
item              qty       price           total
-------------------------------------------------
Laptop             12    1,299.99   USD 15,599.88
Monitor            30      249.50    USD 7,485.00
Cable           1,500        4.25    USD 6,375.00
-------------------------------------------------
subtotal                            USD 29,459.88
tax 8.25%                            USD 2,430.44
total                               USD 31,890.32
per unit                  19.1050
```

A value that rounds to zero is written without a `-`: `to_fixed(-0.001, 2)` is `"0.00"`, which was `"-0.00"` before v0.61. A literal number of places or base out of range is `SFR-E0087` before the program runs, as in [`examples/errors/bad-places.sfr`](../examples/errors/bad-places.sfr); one known only when the program runs stops it with `SFR-E0047`:

```sfr
// A float is written with 0 to 17 places: SFR-E0087 (v0.61). A number of
// places, or a base, known only when the program runs is SFR-E0047.

main {
    echo(to_fixed(3.14159, 20))
}
```

```console
$ sarfar check examples/errors/bad-places.sfr
error[SFR-E0087]: `to_fixed` takes places from 0 to 17, found 20
  --> examples/errors/bad-places.sfr:5:28
  |
5 |     echo(to_fixed(3.14159, 20))
  |                            ^^
  |
  = expected type: places from 0 to 17
  = actual type: 20
  = suggested fix: Pass a number of places from 0 to 17.
  = docs: docs/diagnostics.md#sfr-e0087
```

The rules, and why there are no format specs, are in [docs/grammar.md](grammar.md#formatting-numbers-and-text-v061).

### Generics

[`examples/inventory.sfr`](../examples/inventory.sfr):

```sfr
// Generics (v0.16): a generic lookup table used for two element types,
// returning the prelude's `Option` (v0.17) for a key that may be missing.

struct Entry[V] {
    key: string,
    value: V
}

struct Table[V] {
    entries: [Entry[V]]
}

impl Table {
    new() -> Table[V] {
        return Table(entries: [])
    }

    put(self: &mut Table[V], key: string, value: V) -> int {
        return push(&mut self.entries, Entry(key: key, value: value))
    }

    get(self: &Table[V], key: string) -> Option[V] {
        for e in &self.entries {
            if e.key == key {
                return Option.Some(value: clone(e.value))
            }
        }
        return Option.None
    }
}

main {
    mut stock: Table[int] := Table.new()
    stock.put("apples", 12)
    stock.put("pears", 3)
    echo(stock.get("pears").unwrap_or(0))
    echo(stock.get("plums").unwrap_or(0))

    mut notes: Table[string] := Table.new()
    notes.put("apples", "keep cool")
    echo(notes.get("apples").unwrap_or("-"))
    echo(notes.get("pears"))
}
```

```console
$ sarfar run examples/inventory.sfr
3
0
keep cool
Option.None
```

Type arguments are inferred: `Table.new()` learns `V` from the annotation, `Option.Some(value: ...)` from its field. A type parameter cannot stand for a borrow, which keeps references out of data structures.

### Traits

[`examples/traits.sfr`](../examples/traits.sfr) (excerpt):

```sfr
trait Shape {
    name(self: &Self) -> string
    area(self: &Self) -> int
}

struct Square {
    side: int
}

impl Shape for Square {
    name(self: &Square) -> string {
        return "square"
    }

    area(self: &Square) -> int {
        return self.side * self.side
    }
}

// One function, any type that implements the trait.
describe[T: Shape](x: &T) -> string {
    return "{x.name()} with area {x.area()}"
}

main {
    s := Square(side: 3)
    echo(describe(&s))
    echo(s.area())          // on a known type: an ordinary method call
}
```

```console
$ sarfar run examples/traits.sfr
square with area 9
rect with area 10
tile with area 4
10
square with area 9
14
```

A `trait` lists method signatures with no bodies; each takes `self` first (`Self`, `&Self`, or `&mut Self`), and `Self` names the implementing type. `impl Trait for Type` implements it for a struct or enum and must provide exactly the trait's methods with the trait's signatures: a missing method is `SFR-E0054`, an extra one `SFR-E0055`, a different signature `SFR-E0056`, an unknown trait `SFR-E0053`. A bound `[T: Shape]` (or `[T: A + B]`) lets a generic function call the trait's methods on a `T`, and a call must use a type that implements the bounds (`SFR-E0057`).

Since v0.29 a trait method may have a default body, and `int`, `float`, `string`, and `bool` can implement traits. [`examples/defaults.sfr`](../examples/defaults.sfr) (excerpt):

```sfr
trait Label {
    label(self: &Self) -> string

    framed(self: &Self) -> string {
        text := self.label()
        mut line := ""
        for i in 0..len(text) {
            line = line + "-"
        }
        return "+{line}+\n|{text}|\n+{line}+"
    }
}

impl Label for int {
    label(self: &int) -> string {
        return "#{self}"
    }
}

main {
    echo(42.framed())
}
```

```console
$ sarfar run examples/defaults.sfr
+---+
|#42|
+---+
+---+
|TEA|
+---+
[ invoice 7: 19.50 ]
#1 / #2 / #3
ZEBRA
```

An impl may leave out a method that has a default, or replace it. A default is checked once, where it is written, and can only use the trait's own methods on `self`.

Dispatch through a bound is static, with no lookup at run time: a call on a known type is the plain `Type.method` call of v0.14, and before the program runs each function with bounds is copied for every list of types it is called with, with each call through a bound renamed to the implementing type's function. Ownership and borrowing need no new rules, and a type argument is still never a borrow. A type's inherent and trait methods share one namespace, bounds are only allowed on functions, and arrays and maps cannot implement a trait yet. Only a call on a `dyn` value (v0.56, next section) is looked up when the program runs.

### Trait objects: `dyn Trait`

Since v0.56 `dyn Shape` is a type: a value of any type that implements `Shape`. It can be a local, a parameter, a result, a field, an array element, a map value, or a type argument (`Option[dyn Shape]`), so one array can hold circles, squares, and groups of shapes. A method called on it runs the method of the value's own type, found when the program runs. [`examples/shapes_dyn.sfr`](../examples/shapes_dyn.sfr) (excerpt; `Circle`, `Square`, their impls, and `largest` are left out):

```sfr
trait Shape {
    name(self: &Self) -> string

    area(self: &Self) -> float

    describe(self: &Self) -> string {
        return "{self.name()} with area {to_fixed(self.area(), 2)}"
    }
}

// A group is a shape made of shapes: its field holds `dyn Shape` values.
struct Group {
    label: string,
    items: [dyn Shape]
}

// Borrows the shapes; a method on each element dispatches on its type.
total_area(shapes: &[dyn Shape]) -> float {
    mut total := 0.0
    for s in &shapes {
        total = total + s.area()
    }
    return total
}

// A `&Circle` or a `&Square` converts to a `&dyn Shape` where one is
// expected.
show(s: &dyn Shape) -> string {
    return "one {s.name()}: {s.describe()}"
}

main {
    // Without the type, two types in one array are SFR-E0008, whose fix
    // suggests this annotation.
    mut shapes: [dyn Shape] := [Circle(r: 1.0), Square(side: 2.0)]
    pair := Group(label: "pair", items: [Square(side: 1.0), Circle(r: 0.5)])
    push(&mut shapes, pair)
    count := describe_all(&shapes)
    echo("{count} shapes")
    echo("total area: {to_fixed(total_area(&shapes), 2)}")
    match largest(&shapes) {
        Some(value) {
            echo("largest: {shapes[value].name()}")
        }
        None {
            echo("no shapes")
        }
    }
    c := Circle(r: 2.0)
    echo(show(&c))
    // `echo` prints the value behind the `dyn`.
    echo(shapes[1])
}
```

```console
$ sarfar run examples/shapes_dyn.sfr
- circle with area 3.14
- a 2.0 by 2.0 square
- group pair of 2 with area 1.79
3 shapes
total area: 8.93
largest: square
one circle: circle with area 12.57
Square(side: 2.0)
```

A value converts to a `dyn` only where one is expected: in an annotated binding, an argument, a field, a returned value, or an element of an array whose type says so. `&Circle` converts to `&dyn Shape`, but `&mut Circle` does not convert to `&mut dyn Shape`, because the callee could store a `Square` there, and an array `[Circle]` does not convert to `[dyn Shape]`. A `dyn` value is the concrete value itself, with no wrapper; it moves like any value that is not a copy type, and `echo` prints what it holds. `dyn A + B` needs both traits.

A trait can follow `dyn` only if each of its methods takes `self` first and does not mention `Self` anywhere else (`SFR-E0079`); a bound, `[T: Shape]`, has no such limit. A `match` on a `dyn` value is `SFR-E0080`, since its type is only known when the program runs; the fix suggests an enum with a variant for each type. `==` and `contains` do not compare `dyn` values. `Shape.area` names no code, because each type has its own `area`. It is `SFR-E0073`, whose fix writes a closure that calls `area` on any `dyn Shape`.

Without a type, an array of two different types is `SFR-E0008`. When both types implement a trait, the fix gives the array a `dyn` element type. [`examples/errors/mixed-shapes.sfr`](../examples/errors/mixed-shapes.sfr) (excerpt):

```sfr
main {
    xs := [Circle(r: 1), Square(side: 2)]
    echo(len(xs))
}
```

```console
$ sarfar check examples/errors/mixed-shapes.sfr
error[SFR-E0008]: type mismatch: expected `Circle`, found `Square`
  --> examples/errors/mixed-shapes.sfr:29:26
   |
29 |     xs := [Circle(r: 1), Square(side: 2)]
   |                          ^^^^^^^^^^^^^^^
   |
   = expected type: Circle
   = actual type: Square
   = suggested fix: The elements have different types, `Circle` and `Square`, which both implement trait `Shape`. To keep both, give the array the type `[dyn Shape]`: `xs: [dyn Shape] := [...]`.
   = docs: docs/diagnostics.md#sfr-e0008
```

### Floats

[`examples/stats.sfr`](../examples/stats.sfr):

```sfr
// Floats (v0.26): summary statistics of some measurements. Floats never
// mix with ints on their own: `to_float` and `to_int` convert.

mean(xs: &[float]) -> float {
    total := fold(&xs, 0.0, fn(sum: float, x: float) -> float { sum + x })
    return total / to_float(len(xs))
}

std_dev(xs: &[float]) -> float {
    m := mean(&xs)
    squares := map(&xs, fn(x: float) -> float { (x - m) * (x - m) })
    return sqrt(mean(&squares))
}

main {
    readings := [12.5, 9.75, 14.0, 11.25, 10.5]
    mut sorted := clone(readings)
    sort(&mut sorted)
    echo("readings: {readings}")
    echo("min {sorted[0]}, max {sorted[len(sorted) - 1]}")
    echo("mean: " + to_fixed(mean(&readings), 2))
    echo("std dev: " + to_fixed(std_dev(&readings), 3))
    average := mean(&readings)
    above := filter(&readings, fn(x: float) -> bool { x > average })
    echo("above the mean: {above}")
    percent := to_int(round(to_float(len(above)) / to_float(len(readings)) * 100.0))
    echo("{percent}% of readings are above the mean")
    echo(parse_float("2.5e3"))
}
```

```console
$ sarfar run examples/stats.sfr
readings: [12.5, 9.75, 14.0, 11.25, 10.5]
min 9.75, max 14.0
mean: 11.60
std dev: 1.505
above the mean: [12.5, 14.0]
40% of readings are above the mean
Result.Ok(value: 2500.0)
```

`float` is a 64-bit binary floating-point number, written `1.5`, `0.25`, `2e10`, or `2.5e-3`. Arithmetic takes two `int`s or two `float`s, never one of each: `to_float(n)` and `to_int(x)` convert, and `1 + 2.0` is a type error whose fix says so. `floor`, `ceil`, `round`, `sqrt`, `parse_float`, and `to_fixed(x, digits)` are built in, and `abs`, `min`, `max`, `pow`, and `sort` take floats too.

Like integers, floats are checked: **a `float` is always finite**. `1.0 / 0.0` stops the program with `SFR-E0019`, `1e308 * 10.0` with `SFR-E0020`, and `sqrt(-1.0)` with `SFR-E0047`, so there is no infinity and no NaN, `==` means equal, and `<` sorts every value. `echo` writes the shortest text that reads back as the same float (`1.0`, `0.30000000000000004`, `1e20`). Floats are binary, so for money an exact decimal type is still on the roadmap.

### Decimals: exact money

[`examples/invoice.sfr`](../examples/invoice.sfr):

```sfr
// Decimals (v0.30): an invoice. `decimal` is exact base-10 arithmetic, so
// cents never drift: 0.1d + 0.2d is exactly 0.3d.

struct Line {
    item: string,
    unit_price: decimal,
    qty: int
}

impl Line {
    total(self: &Line) -> decimal {
        return self.unit_price * to_decimal(self.qty)
    }
}

struct Invoice {
    lines: [Line],
    tax_rate: decimal
}

impl Invoice {
    subtotal(self: &Invoice) -> decimal {
        return fold(&self.lines, 0.00d, fn(sum: decimal, l: Line) -> decimal { sum + l.total() })
    }

    tax(self: &Invoice) -> decimal {
        return round_to(self.subtotal() * self.tax_rate, 2)
    }

    total(self: &Invoice) -> decimal {
        return self.subtotal() + self.tax()
    }
}

main {
    invoice := Invoice(lines: [Line(item: "coffee", unit_price: 3.40d, qty: 3), Line(item: "croissant", unit_price: 2.15d, qty: 2), Line(item: "juice", unit_price: 5.00d, qty: 1)], tax_rate: 0.085d)
    for l in &invoice.lines {
        echo("{l.qty} x {l.item} @ {l.unit_price} = {l.total()}")
    }
    echo("subtotal: {invoice.subtotal()}")
    echo("tax:      {invoice.tax()}")
    echo("total:    {invoice.total()}")

    // Split three ways: the rounding remainder goes to the first share.
    share := div(invoice.total(), 3d, 2, Rounding.HalfUp)
    first := invoice.total() - share * 2d
    echo("shares: {first}, {share}, {share}")
    echo(0.1d + 0.2d == 0.3d)
}
```

```console
$ sarfar run examples/invoice.sfr
3 x coffee @ 3.40 = 10.20
2 x croissant @ 2.15 = 4.30
1 x juice @ 5.00 = 5.00
subtotal: 19.50
tax:      1.66
total:    21.16
shares: 7.06, 7.05, 7.05
true
```

`decimal` is exact base-10 arithmetic: a literal ends in `d` (`19.99d`, `5d`), `0.1d + 0.2d == 0.3d`, and a value keeps the places it was written with, so `3.40d * 3d` prints `10.20`. Since v0.71 a result is exact or the source says how it rounds: `/` keeps the operator only for a divisor such as `4d`, `100d`, or `0.5d`, whose quotients always end, and every other quotient is `div(a, b, places, r)` (see "Division says how it rounds" below). `round_to(d, places)` rounds half away from zero, and a product that would need more than 18 places stops the program. Overflow and division by zero stop the program, as for `int`. A `decimal` never mixes with `int` or `float`: `to_decimal(n)`, `to_int(d)`, and `to_float(d)` convert, and there is deliberately no conversion from `float`.

### Money with currencies

[`examples/money.sfr`](../examples/money.sfr):

```sfr
// Money (v0.46): an invoice with tax, split three ways. A `money` value is
// an exact amount in one currency. Two currencies never mix by accident, and
// `split` and `allocate` hand out every cent, so the parts add up exactly.
// Since v0.70 nothing rounds silently: `mul` and `convert` name their
// rounding, and `split` says where a left-over cent goes.

struct Line {
    item: string,
    price: money,
    qty: int
}

impl Line {
    total(self: &Line) -> money {
        return self.price * self.qty
    }
}

struct Invoice {
    currency: string,
    lines: [Line],
    tax_rate: decimal
}

impl Invoice {
    subtotal(self: &Invoice) -> money {
        return fold(&self.lines, money(0d, self.currency), fn(sum: money, l: Line) -> money { sum + l.total() })
    }

    // Rounded once to the cent, a tie away from zero: commercial rounding.
    tax(self: &Invoice) -> money {
        return mul(self.subtotal(), self.tax_rate, Rounding.HalfUp)
    }

    total(self: &Invoice) -> money {
        return self.subtotal() + self.tax()
    }
}

main {
    invoice := Invoice(currency: "EUR", lines: [Line(item: "pasta", price: money(12.50d, "EUR"), qty: 2), Line(item: "salad", price: money(8.90d, "EUR"), qty: 1), Line(item: "water", price: money(3.20d, "EUR"), qty: 3)], tax_rate: 0.085d)
    for l in &invoice.lines {
        echo("{l.qty} x {l.item} @ {l.price} = {l.total()}")
    }
    total := invoice.total()
    echo("subtotal: {invoice.subtotal()}")
    echo("tax:      {invoice.tax()}")
    echo("total:    {total}")

    // Three equal shares: the first share takes the cent left over.
    shares := split(total, 3, Leftover.Spread)
    for i, share in &shares {
        echo("guest {i + 1}: {share}")
    }
    echo(shares[0] + shares[1] + shares[2] == total)

    // Shares of 3:2:2, by largest remainder.
    echo(allocate(total, [3, 2, 2]))

    // One guest pays in dollars, at a rate the program is given.
    echo(convert(shares[0], "USD", 1.0842d, Rounding.HalfUp))
    echo(amount(total))
}
```

```console
$ sarfar run examples/money.sfr
2 x pasta @ EUR 12.50 = EUR 25.00
1 x salad @ EUR 8.90 = EUR 8.90
3 x water @ EUR 3.20 = EUR 9.60
subtotal: EUR 43.50
tax:      EUR 3.70
total:    EUR 47.20
guest 1: EUR 15.74
guest 2: EUR 15.73
guest 3: EUR 15.73
true
[EUR 20.23, EUR 13.49, EUR 13.48]
USD 17.07
47.20
```

A `money` value is an exact amount in one currency. `money(19.99d, "USD")` builds one from a `decimal` and an ISO 4217 code taken from a fixed table of 33 currencies, each with its number of minor units: `JPY` has 0 places, `USD` and `EUR` have 2, and `KWD` has 3. Nothing is ever rounded on the way in. An unknown code (`"usd"` included) or an amount finer than the currency allows, such as `money(1.999d, "USD")`, stops the program with `SFR-E0071`. `parse_money("USD 19.99")` returns a `Result` for text that comes from outside the program. `+`, `-`, and comparisons work within one currency. `*` by an `int` is exact. Since v0.70 money times a `decimal` names its rounding, `mul(m, d, r)`, and rounds the exact product once to the currency's minor units: the tax above, 43.50 × 0.085 = 3.6975, is `EUR 3.70` with `Rounding.HalfUp`, and `mul(money(0.25d, "USD"), 0.5d, Rounding.HalfEven)` is `USD 0.12`. `split(m, n, leftover)` and `allocate(m, weights)` hand out every minor unit, so the parts always add up to `m`. `convert(m, to, rate, r)` takes the rate from the program: SARFAR has no exchange rates. The next section has the rest of v0.70's money arithmetic.

Two currencies never meet silently. Adding, comparing, sorting, or `assert_eq` across currencies stops the program with `SFR-E0070`:

[`examples/errors/mixed-currencies.sfr`](../examples/errors/mixed-currencies.sfr):

```sfr
// Adding euros to dollars stops the program with SFR-E0070: convert first. Both are plain `money` here; with `money[USD]` and `money[EUR]` it would not compile (two-currencies.sfr).
main {
    dollars: money := money(10d, "USD")
    euros: money := money(5d, "EUR")
    echo(dollars)
    echo(dollars + euros)
}
```

```console
$ sarfar run examples/errors/mixed-currencies.sfr
USD 10.00
error[SFR-E0070]: `+` needs money in one currency, found `USD` and `EUR`
  --> examples/errors/mixed-currencies.sfr:6:10
  |
6 |     echo(dollars + euros)
  |          ^^^^^^^^^^^^^^^
  |
  = suggested fix: SARFAR never converts on its own. Convert one side first with a rate you supply, for example `convert(m, "USD", rate, Rounding.HalfUp)`, or keep the currencies apart.
  = docs: docs/diagnostics.md#sfr-e0070
```

`money * money`, a number added to money, `/`, and `%` are type errors (`SFR-E0008`), each with a fix that names `div`, `ratio`, `prorate`, `split`, or `allocate`. Money is copied like a `decimal`. It works in arrays, maps (as a value), structs, closures with inferred types (`sort_by(&mut prices, fn(a, b) { a < b })`), and `impl Trait for money`. It is not a set value, a map key, or a `match` scrutinee. A constant or a struct field default cannot hold it, because building one is a call.

### Money arithmetic that says how it rounds

Since v0.70 nothing rounds money silently, and nothing needs the number taken out of a `money` value to calculate. Every call that rounds names a `Rounding` from the prelude: `HalfUp` (a tie away from zero, the commercial rule), `HalfEven` (banker's), `HalfDown`, `Up`, `Down`, `Floor`, or `Ceiling`, with the meanings of Python's `decimal` module. `split` names a `Leftover`, `Spread`, `First`, or `Last`, for the minor units left over. Each rounding call forms the exact result and rounds it once:

- `mul(m, d, r)` and `div(m, d, r)` multiply or divide money by a `decimal` or an `int`;
- `prorate(m, part, whole, r)` is `m * part / whole`;
- `ratio(a, b, places, r)` gives two amounts' ratio as a `decimal` (since v0.71 with its places and rounding named), and `sign(x)` the sign of an amount;
- `convert(m, to, rate, r)` multiplies by a rate, and `convert_div(m, to, rate, r)` divides by one quoted the other way round;
- `round_to(m, places, r)` rounds to a coarser unit, and `money(d, code, r)` rounds a decimal into a currency;
- `allocate` also takes `[decimal]` and `[money]` weights.

`Rounding` and `Leftover` values are copied like a `bool`. [`examples/rounding.sfr`](../examples/rounding.sfr):

```sfr
// Money arithmetic that says how it rounds (v0.70). Nothing here rounds
// silently, and nothing takes the number out of a `money` value to
// calculate: `mul`, `div`, and `prorate` name their rounding, `split` says
// where left-over cents go, and `ratio` and `sign` read amounts as they are.

struct Line {
    item: string,
    net: money,
    vat_rate: decimal
}

impl Line {
    // Rounded once to the cent; a tie goes away from zero, the commercial
    // rule. `self.net * self.vat_rate` does not compile (SFR-E0097).
    vat(self: &Line) -> money {
        return mul(self.net, self.vat_rate, Rounding.HalfUp)
    }
}

main {
    lines := [Line(item: "desk", net: money(249.95d, "EUR"), vat_rate: 0.19d), Line(item: "books", net: money(33.50d, "EUR"), vat_rate: 0.07d)]
    mut net := money(0d, "EUR")
    mut vat := money(0d, "EUR")
    for line in &lines {
        echo("{line.item}: {line.net} + {line.vat()}")
        net = net + line.net
        vat = vat + line.vat()
    }
    gross := net + vat
    echo("net {net}, vat {vat}, gross {gross}")

    // The books' VAT is 2.345: a tie. Half to even would give 2.34.
    echo(mul(lines[1].net, lines[1].vat_rate, Rounding.HalfEven))

    // A share of an amount, exact until the one rounding: 2 % discount,
    // and rent for 17 of 31 days.
    echo(prorate(gross, 2, 100, Rounding.HalfUp))
    echo(prorate(money(1200d, "EUR"), 17, 31, Rounding.HalfUp))

    // The net price inside a gross price.
    echo(div(money(59.99d, "EUR"), 1.19d, Rounding.HalfUp))

    // Six instalments. The parts always add up; the call says who gets
    // the five cents left over.
    echo(split(gross, 6, Leftover.First))
    echo(split(gross, 6, Leftover.Last))
    echo(split(gross, 6, Leftover.Spread))

    // Shipping shared in proportion to the lines' amounts.
    echo(allocate(money(100d, "EUR"), [lines[0].net, lines[1].net]))

    // Two amounts as a number, here a percentage rounded once to two
    // places, and the sign of a balance.
    echo(ratio(vat * 100, net, 2, Rounding.HalfUp))
    balance := money(300d, "EUR") - gross
    if sign(balance) < 0 {
        echo("still due: {-balance}")
    }

    // Another currency, at 1 EUR = 1.0842 USD: euros to dollars multiplies
    // by the rate, and dollars back to euros divides by the same rate.
    usd := convert(gross, "USD", 1.0842d, Rounding.HalfUp)
    echo(usd)
    echo(convert_div(usd, "EUR", 1.0842d, Rounding.HalfUp))
    echo(convert_div(money(250d, "USD"), "EUR", 1.0842d, Rounding.HalfUp))
    echo(convert(gross, "JPY", 163.25d, Rounding.Down))

    // Whole euros, and a decimal into money: each names its rounding.
    echo(round_to(gross, 0, Rounding.HalfUp))
    echo(money(37.5d * 12.345d, "EUR", Rounding.HalfUp))
}
```

```console
$ sarfar run examples/rounding.sfr
desk: EUR 249.95 + EUR 47.49
books: EUR 33.50 + EUR 2.35
net EUR 283.45, vat EUR 49.84, gross EUR 333.29
EUR 2.34
EUR 6.67
EUR 658.06
EUR 50.41
[EUR 55.59, EUR 55.54, EUR 55.54, EUR 55.54, EUR 55.54, EUR 55.54]
[EUR 55.54, EUR 55.54, EUR 55.54, EUR 55.54, EUR 55.54, EUR 55.59]
[EUR 55.55, EUR 55.55, EUR 55.55, EUR 55.55, EUR 55.55, EUR 55.54]
[EUR 88.18, EUR 11.82]
17.58
still due: EUR 33.29
USD 361.35
EUR 333.29
EUR 230.58
JPY 54409
EUR 333.00
EUR 462.94
```

`money * decimal` no longer compiles: it is the new `SFR-E0097`, whose fix is the `mul` call to write. `split(m, n)`, `convert(m, to, rate)`, and the other rounding calls without their last argument are the new `SFR-E0098`, whose fix is the call with `Rounding.HalfUp` or `Leftover.Spread` added. [`examples/errors/money-times-decimal.sfr`](../examples/errors/money-times-decimal.sfr):

```sfr
// Money times a decimal would have to round without saying how. It does not
// compile (SFR-E0097); the fix names the call to write.
main {
    net := money(33.50d, "EUR")
    echo(net * 0.07d)
}
```

```console
$ sarfar run examples/errors/money-times-decimal.sfr
error[SFR-E0097]: money times a `decimal` must say how it rounds
  --> examples/errors/money-times-decimal.sfr:5:10
  |
5 |     echo(net * 0.07d)
  |          ^^^^^^^^^^^
  |
  = expected type: mul(money, decimal, Rounding)
  = actual type: money and decimal
  = suggested fix: Write `mul(net, 0.07d, Rounding.HalfUp)`: the exact product, rounded once to the currency's minor unit. `Rounding.HalfUp` rounds a tie away from zero (the commercial rule); `Rounding.HalfEven` is what `*` did before v0.70; the others are `HalfDown`, `Up`, `Down`, `Floor`, and `Ceiling`. Money times an `int` is exact and keeps `*`.
  = docs: docs/diagnostics.md#sfr-e0097
```

The rounding results are tested against 9,709 calls whose expected values come from Python's `decimal` module (`scripts/rounding_vectors.py`). The table of what to write for each calculation is in "Money arithmetic that says how it rounds (v0.70)" in [docs/types.md](types.md).

### Division says how it rounds

Since v0.71 a `decimal` result is exact, or rounded once as the source says, or the program stops. Until v0.70 decimal `/` rounded every quotient to 18 places without a word: a loan that worked out `monthly := rate / 1200d` before `mul(balance, monthly, Rounding.HalfUp)` paid USD 81.00 where the exact 81.005 rounds to USD 81.01.

- `/` keeps the operator only for a divisor whose quotients always end: a decimal literal or a constant whose digits have no prime factor but 2 and 5, such as `100d`, `4d`, `0.5d`, or `const PERCENT := 100d`. Every other decimal division is `SFR-E0099`.
- `prorate(m, a, b, r)` folds a quotient into the money it scales, and `div(a, b, places, r)` and `mul(a, b, places, r)` give the exact quotient or product of two decimals rounded once to 0 to 18 places.
- `ratio(a, b, places, r)` names its places and its rounding; `ratio(a, b)` is `SFR-E0098`. `to_int(d, r)` and `to_fixed(d, places, r)` name the rounding of a decimal, while `to_int(d)` still truncates.
- A product or an accepted quotient that would need more than 18 places stops the program with `SFR-E0100`, whose fix is `mul(a, b, 18, r)` or `div(a, b, 18, r)`. `int / int` is unchanged.

[`examples/division.sfr`](../examples/division.sfr):

```sfr
// Division says how it rounds (v0.71). A decimal `/` is exact or it does
// not compile: only a divisor such as `100d` or `4d`, whose quotients always
// end, keeps the operator. Every other quotient names its places and its
// rounding with `div`, or is folded into the money it scales with `prorate`.

struct Loan {
    balance: money,
    yearly_pct: decimal
}

impl Loan {
    // A month's interest: balance * pct / 1200, exact, rounded once.
    // `mul(self.balance, self.yearly_pct / 1200d, ...)` does not compile
    // (SFR-E0099): the monthly rate would have to round first.
    interest(self: &Loan) -> money {
        return prorate(self.balance, self.yearly_pct, 1200d, Rounding.HalfUp)
    }
}

const PERCENT := 100d

main {
    loan := Loan(balance: money(24301.50d, "USD"), yearly_pct: 4d)
    echo("interest: {loan.interest()}")

    // A percentage as a fraction: dividing by 100 is exact.
    vat := 19d / PERCENT
    echo("vat rate: {vat}")
    echo("vat: {mul(money(249.95d, "EUR"), vat, Rounding.HalfUp)}")

    // A quotient that does not end names its places and its rounding.
    third := div(1d, 3d, 6, Rounding.HalfEven)
    echo("a third: {third}")
    echo("monthly rate: {div(loan.yearly_pct, 1200d, 8, Rounding.HalfUp)}")

    // Two amounts as a percentage, rounded once.
    paid := money(49.84d, "EUR")
    due := money(283.45d, "EUR")
    echo("paid: {ratio(paid * 100, due, 2, Rounding.HalfUp)}%")

    // A decimal to a whole number, and as text, rounded as named.
    echo(to_int(2.5d, Rounding.HalfEven))
    echo(to_fixed(2.345d, 2, Rounding.HalfEven))
}
```

```console
$ sarfar run examples/division.sfr
interest: USD 81.01
vat rate: 0.19
vat: EUR 47.49
a third: 0.333333
monthly rate: 0.00333333
paid: 17.58%
2
2.34
```

The monthly rate worked out first does not compile, and the fix is the one call that replaces both lines. [`examples/errors/decimal-division.sfr`](../examples/errors/decimal-division.sfr):

```sfr
// A monthly rate worked out first would have to round before it multiplies
// the balance, and lose the half cent of 81.005. It does not compile
// (SFR-E0099); the fix is the `prorate` call that replaces both lines.
interest(balance: money, rate: decimal) -> money {
    monthly := rate / 1200d
    return mul(balance, monthly, Rounding.HalfUp)
}

main {
    echo(interest(money(24301.50d, "USD"), 4d))
}
```

```console
$ sarfar run examples/errors/decimal-division.sfr
error[SFR-E0099]: decimal division must say how it rounds: `rate / 1200d` is exact only for a divisor such as `100d` or `4d`
  --> examples/errors/decimal-division.sfr:5:16
  |
5 |     monthly := rate / 1200d
  |                ^^^^^^^^^^^^
  |
  = expected type: div(decimal, decimal, int, Rounding)
  = actual type: decimal / decimal
  = suggested fix: Write `prorate(balance, rate, 1200d, Rounding.HalfUp)` in place of `mul(balance, monthly, Rounding.HalfUp)`, and drop `monthly`: it multiplies `balance` by `rate` and divides by `1200d` exactly, then rounds once. A quotient worked out first, such as `monthly`, would have to round before the product, and lose part of a minor unit. For the quotient itself, write `div(rate, 1200d, 18, Rounding.HalfUp)`: the exact quotient rounded once to 18 places, as `/` did before v0.71; a rate or a share usually keeps fewer places.
  = docs: docs/diagnostics.md#sfr-e0099
```

The results of `div`, `mul`, `ratio`, `to_int`, and `to_fixed` are tested against 7,770 calls whose expected values come from Python's `decimal` module, and 3,156 more near the limits (`scripts/rounding_vectors.py --limits`): every intermediate is formed in 256 bits, so `SFR-E0020` means that the result does not fit. The table of what to write is in [docs/types.md](types.md).

### Constants

[`examples/constants.sfr`](../examples/constants.sfr):

```sfr
// Constants (v0.36): named values known before the program runs. Each use
// is a fresh copy, so a constant can be read anywhere and never moves.

const APP := "shop"
const VERSION := 3
const BANNER := "{APP} v{VERSION}"
const TAX_RATE := 0.08d
const FREE_SHIPPING_FROM := 50.00d
const SIZES := ["S", "M", "L"]
const ORIGIN := (0, 0)

shipping(subtotal: decimal) -> decimal {
    if subtotal >= FREE_SHIPPING_FROM {
        return 0.00d
    }
    return 4.99d
}

total(subtotal: decimal) -> decimal {
    return subtotal + round_to(subtotal * TAX_RATE, 2) + shipping(subtotal)
}

main {
    echo(BANNER)
    for size in SIZES {
        echo("size {size}")
    }
    echo(total(20.00d))
    echo(total(80.00d))
    echo(ORIGIN)
    echo(len(SIZES))
}
```

```console
$ sarfar run examples/constants.sfr
shop v3
size S
size M
size L
26.59
86.40
(0, 0)
3
```

v0.36 adds top-level constants: `const NAME := value`, or `const NAME: type := value` with the type written out, in any file of the program and in any order. A constant's value must be known before the program runs: literals, other constants, operators, interpolation, and arrays, tuples, maps, structs, and enum variants built from them, plus an element or field of those (`SIZES[0]`, `ORIGIN.0`). Every constant is computed once before `main` or a test starts, and each use is a fresh copy, so `for size in SIZES` does not move `SIZES`. A constant never changes: assigning it is `SFR-E0012` and `&mut SIZES` is `SFR-E0033`, while `mut copy := SIZES` gives a local that can. `const` inside a block is a parse error (`SFR-E0005`). A call, even of a built-in, a function, a closure, `if`, `match`, or `?` in a constant's value is `SFR-E0062`, and so is a cycle between constants:

```console
$ sarfar check examples/errors/not-constant.sfr
error[SFR-E0062]: the value of constant `COUNT` must be known before the program runs: a call runs only when the program does
  --> examples/errors/not-constant.sfr:2:16
  |
2 | const COUNT := len(NAMES)
  |                ^^^^^^^^^^
  |
  = suggested fix: Build a constant from literals, other constants, operators, and array, tuple, map, set, struct, or variant literals. Compute anything else in a function.
  = docs: docs/diagnostics.md#sfr-e0062
```

### Closures and function values

[`examples/closures.sfr`](../examples/closures.sfr):

```sfr
// Closures (v0.25): functions are values. A closure copies or moves in the
// values it uses when it is made; `map`, `filter`, and `fold` come from the
// prelude.

struct Rule {
    name: string,
    check: fn(int) -> bool
}

at_least(min: int) -> fn(int) -> bool {
    return fn(n: int) -> bool { n >= min }
}

below(max: int) -> fn(int) -> bool {
    return fn(n: int) -> bool { n < max }
}

is_even(n: int) -> bool {
    return n % 2 == 0
}

main {
    rules := [Rule(name: "adult", check: at_least(18)), Rule(name: "working age", check: below(67)), Rule(name: "even", check: is_even)]
    for age in [12, 18, 40, 71] {
        passed := filter(&rules, fn(r: Rule) -> bool { r.check(age) })
        names := map(&passed, fn(r: Rule) -> string { clone(r.name) })
        echo("{age}: {join(names, ", ")}")
    }

    prices := [120, 80, 45]
    discount := 10
    sale := map(&prices, fn(p: int) -> int { p - p * discount / 100 })
    echo(sale)
    echo(fold(&sale, 0, fn(sum: int, p: int) -> int { sum + p }))
    echo(any(&sale, fn(p: int) -> bool { p > 100 }))
}
```

```console
$ sarfar run examples/closures.sfr
12: working age, even
18: adult, working age, even
40: adult, working age, even
71: adult
[108, 72, 41]
221
true
```

`fn(int) -> bool` is a function type, and `fn(n: int) -> bool { n >= min }` a closure: here its parameter and return types are written out (since v0.45 they may be left out, below), and the body's last expression is its value (or it can `return`). A declared function such as `is_even` is a value too. Function values are copied, like `int`, and can live in arrays, maps, structs, and enums; `r.check(age)` calls the function stored in a field.

A closure captures the outer values it uses **when it is made**: `int`, `bool`, and function values are copied, anything else is moved in (`clone` it first to keep using it outside). Each call gets a fresh copy of the captures, so a closure cannot change them (`SFR-E0012`), except, since v0.62, a closure passed straight to a call (see the next section); and it can never capture a borrow, such as a `&T` parameter or a `for v in &xs` variable (`SFR-E0060`): a closure may outlive any loan, so references stay second-class. `map`, `filter`, `fold`, `any`, and `all` come from the prelude; a program that declares its own function with one of those names uses its own.

### Closures that change their captures

Since v0.62 a closure written straight as an argument of a call may change a `mut` local around it: assign it, assign a part of it, or lend it as `&mut`. The function called must only call that parameter, or pass it on to another that does. The closure then holds a `&mut` loan of the local for that one call, as `&mut total` would, and the interpreter writes the local itself. [`examples/counting.sfr`](../examples/counting.sfr):

```sfr
// Closures that change what they capture (v0.62). A closure written
// straight as an argument of a call may assign a `mut` local around it, or
// lend it as `&mut`, when the function only calls the closure. The closure
// holds a `&mut` loan of the local for that one call, so nothing else
// touches the local until the call returns. Keeping such a closure in a
// local, a field, or a result is SFR-E0088.

struct Tally {
    words: int,
    letters: int
}

impl Tally {
    add(self: &mut Tally, word: &string) -> int {
        self.words = self.words + 1
        self.letters = self.letters + len(word)
        return self.words
    }
}

// Calls `visit` on every number from `n` down to 1. It only calls `visit`,
// or passes it on to itself, so it may be given a closure that changes a
// local.
countdown(n: int, visit: fn(int) -> bool) -> int {
    if n == 0 {
        return 0
    }
    kept := if visit(n) { 1 } else { 0 }
    return kept + countdown(n - 1, visit)
}

main {
    words := ["pear", "fig", "pear", "plum", "fig", "pear"]

    // Count each word into a map, and the letters into a struct, while
    // `count` answers its own question.
    mut freq: Map[string, int] := {}
    mut tally := Tally(words: 0, letters: 0)
    long := count(&words, fn(w) {
        seen := freq.get(clone(w)).unwrap_or(0)
        freq.insert(clone(w), seen + 1)
        tally.add(&w)
        len(w) > 3
    })
    echo(freq)
    echo("{tally.words} words, {tally.letters} letters, {long} long")

    // How many comparisons does `sort_by` make?
    mut sorted := clone(words)
    mut compared := 0
    sort_by(&mut sorted, fn(a, b) {
        compared = compared + 1
        a < b
    })
    echo(sorted)
    echo("{compared} comparisons")

    // A function of the program takes one too.
    mut total := 0
    mut log: [int] := []
    even := countdown(5, fn(n) {
        total = total + n
        push(&mut log, n)
        n % 2 == 0
    })
    echo("{even} even, total {total}, visited {log}")
}
```

```console
$ sarfar run examples/counting.sfr
{"fig": 2, "pear": 3, "plum": 1}
6 words, 22 letters, 4 long
["fig", "fig", "pear", "pear", "pear", "plum"]
10 comparisons
2 even, total 15, visited [5, 4, 3, 2, 1]
```

Keeping such a closure, in a local, a field, an element, or a result, or passing it where it could be kept, such as to a function value, a trait's method, or a function that stores its parameter, is `SFR-E0088`:

```sfr
// A closure that changes a local around it holds a `&mut` loan of the
// local, so it may only be passed straight to a call: SFR-E0088 (v0.62).
// Kept in `add`, it could be called after the loan should have ended.
// Change `total` in a `for` loop instead, or pass `&mut total`.

main {
    mut total := 0
    add := fn(n: int) -> int {
        total = total + n
        total
    }
    echo(add(2))
}
```

```console
$ sarfar check examples/errors/kept-changing-closure.sfr
error[SFR-E0088]: this closure changes `total`, so it cannot be kept: it may only be passed straight to a function that only calls it
  --> examples/errors/kept-changing-closure.sfr:8:12
  |
8 |     add := fn(n: int) -> int {
  |            ^^^^^^^^^^^^^^^^^^^
  |
  = expected type: closure passed straight to a call
  = actual type: kept closure
  = suggested fix: A closure that changes `total` holds a `&mut` loan of it for one call. Change `total` in a `for` loop instead, or give the function a `&mut` parameter and pass `&mut total`.
  = docs: docs/diagnostics.md#sfr-e0088
```

No other argument of the call may use the local (`SFR-E0035`), and two closures in one call that change it are `SFR-E0089`. The rules and why they are sound are in [docs/memory-safety.md](memory-safety.md#closures-that-change-their-captures-v062).

### Closures with inferred types

[`examples/closure_inference.sfr`](../examples/closure_inference.sfr):

```sfr
// Closures with inferred signatures (v0.45): where a function type is
// expected, a closure may leave out its parameter types and its result type.

struct Order {
    id: int,
    customer: string,
    total: int
}

struct Rule {
    name: string,
    applies: fn(Order) -> bool
}

discount(percent: int) -> fn(int) -> int {
    return fn(total) { total - total * percent / 100 }
}

main {
    mut orders := [Order(id: 1, customer: "ada", total: 120), Order(id: 2, customer: "bo", total: 40), Order(id: 3, customer: "cy", total: 75)]

    // The prelude's `fn(T, T) -> bool`, `fn(T) -> U`, and `fn(A, T) -> A`.
    sort_by(&mut orders, fn(a, b) { a.total > b.total })
    echo(map(&orders, fn(o) { o.id }))
    big := filter(&orders, fn(o) { o.total >= 75 })
    echo(fold(&big, 0, fn(sum, o) { sum + o.total }))

    // A struct field of function type.
    rules := [Rule(name: "large", applies: fn(o) { o.total > 100 }), Rule(name: "small", applies: fn(o) { o.total < 50 })]
    for order in &orders {
        who := clone(order.customer)
        current := clone(order)
        matched := filter(&rules, fn(r) { r.applies(clone(current)) })
        names := map(&matched, fn(r) { clone(r.name) })
        tags := if len(names) == 0 { "none" } else { join(names, ", ") }
        echo("{who}: {tags}")
    }

    // A returned closure, a declared type, and a result from the body.
    ten_off := discount(10)
    echo(map(&orders, fn(o) { ten_off(o.total) }))
    label: fn(Order) -> string := fn(o) { "#{o.id} {o.customer}" }
    echo(label(clone(orders[0])))
    cents := fn(amount: int) { amount * 100 }
    echo(cents(3))

    // Option and Result combinators.
    found := position(&orders, fn(o) { o.customer == "bo" })
    echo(found.map(fn(i) { "bo is at {i}" }).unwrap_or("no bo"))
    echo(parse_int("12").map(fn(n) { n * 2 }).unwrap_or_else(fn(e) { 0 }))
    echo(parse_int("250").and_then(fn(n) { if n <= 100 { Result.Ok(value: n) } else { Result.Err(error: "over 100") } }))
}
```

```console
$ sarfar run examples/closure_inference.sfr
[1, 3, 2]
195
ada: large
cy: none
bo: small
[108, 68, 36]
#1 ada
300
bo is at 2
24
Result.Err(error: "over 100")
```

v0.45 lets a closure leave out its parameter types, its result type, or both, wherever a function type is expected. That covers the argument of a function, method, or function value; a `:=` with a declared type; an assignment; a `return`; a struct field; and an element of a typed array. So `sort_by(&mut orders, fn(a, b) { a.total > b.total })` takes `a` and `b` as `Order`. At a generic call such as `map` or `fold`, the type parameters come from the expected result, then from the arguments left to right. A closure that needs a type nothing has fixed yet waits for the other arguments, so `fold(&big, 0, fn(sum, o) { ... })` learns `A = int` from `0`. A result type that is left out and not expected is inferred from the body, as `cents` shows. Written types are checked exactly as before. Hover in `sarfar lsp` shows the inferred types, and go to definition, completion, references, and rename treat an inferred parameter like a written one.

When nothing gives a parameter its type, it is `SFR-E0069`:

```console
$ sarfar check bump.sfr         # bump := fn(n) { n + 1 }
error[SFR-E0069]: cannot infer the type of closure parameter `n`: no function type is expected here
  --> bump.sfr:2:16
  |
2 |     bump := fn(n) { n + 1 }
  |                ^
  |
  = suggested fix: Write the type, for example `fn(n: int)`, with the type you mean, or give the binding a function type, as in `f: fn(int) -> int := fn(x) { ... }`.
  = docs: docs/diagnostics.md#sfr-e0069
```

### Methods as values

[`examples/method_values.sfr`](../examples/method_values.sfr) (excerpt; `Person`, `Shape`, `Pair`, `total`, and the traits `Describe` and `Label` are declared above `main`) passes methods and associated functions where functions are expected:

```sfr
impl Point {
    origin() -> Point {
        return Point(x: 0, y: 0)
    }

    norm(self: &Point) -> int {
        return self.x * self.x + self.y * self.y
    }

    closer(self: &Point, other: &Point) -> bool {
        return self.norm() < other.norm()
    }

    into_pair(self: Point) -> (int, int) {
        return (self.x, self.y)
    }
}

...

main {
    // An associated function: `fn() -> Point`.
    make := Point.origin
    echo(make())

    // `map` passes each element by value, and `Point.norm` borrows its
    // argument: the method value lends each copy for the call.
    mut points := [Point(x: 3, y: 4), Point(x: 1, y: 0), make()]
    echo(map(&points, Point.norm))
    echo(count(&points, fn(p) { p.norm() > 0 }))
    sort_by(&mut points, Point.closer)
    echo(map(&points, Point.describe))

    // Called directly, the receiver comes first, borrowed as `self` is.
    norm := Point.norm
    echo(norm(&points[2]))

    // A by-value `self` takes its argument: `pair(p)` moves `p`.
    pair := Point.into_pair
    last := Point(x: 7, y: 8)
    echo(pair(last))

    people := [Person(name: "ada", age: 36), Person(name: "bo", age: 41)]
    mut sorted := clone(people)
    sort_by(&mut sorted, Person.older)
    echo(map(&sorted, fn(p) { clone(p.name) }))

    // An enum's method, passed to a generic function of ours.
    shapes := [Shape.Circle(r: 1), Shape.Square(side: 2), Shape.Empty]
    echo(total(&shapes, Shape.area))

    // A generic type's method takes its type arguments from where it goes.
    pairs := [Pair(first: 1, second: "one"), Pair(first: 2, second: "two")]
    flipped := map(&pairs, Pair.swap)
    echo(flipped[0].first)
    flip: fn(Pair[string, bool]) -> Pair[bool, string] := Pair.swap
    echo(flip(Pair(first: "yes", second: true)).first)

    // A trait method of a built-in type, through the type's name.
    nums := [1, 2, 3]
    echo(map(&nums, int.label))
}
```

```console
$ sarfar run examples/method_values.sfr
Point(x: 0, y: 0)
[25, 1, 0]
2
["(0, 0)", "(1, 0)", "(3, 4)"]
25
(7, 8)
["bo", "ada"]
7
one
true
["#1", "#2", "#3"]
```

Since v0.50, `Type.name` without a call is a function value. An associated function keeps its signature, so `Point.origin` is a `fn() -> Point`. A method takes its receiver as its first parameter, typed as `self` is, so `Point.norm` is a `fn(&Point) -> int` and `Point.into_pair` a `fn(Point) -> (int, int)` that moves its argument. This works for structs and enums, the prelude's `Option` and `Result`, trait methods through an implementing type, and the trait methods of `int`, `float`, `string`, `bool`, and `money` (`int.label`).

`map` and `sort_by` call their function with a copy of each element, while `Point.norm` borrows its receiver. A declared function or method that takes `&T`, used where `fn(T)` is expected, lends each argument for the call, so `map(&points, Point.norm)` and `sort_by(&mut points, Point.closer)` work. `Person.older` takes its receiver by value, so it is a `fn(Person, Person) -> bool` already. A `&mut T` parameter is never lent a copy, since the change would be lost. A generic function or method is a value where the expected function type fixes its type arguments, as `Pair.swap` shows. Hover shows a method value's own type, and go to definition, completion, references, and rename follow `Point.norm`.

Since v0.65 a method taken from a value, `p.norm`, is a bound method (`examples/bound_methods.sfr`). An associated function taken from a value has no receiver to bind. It is `SFR-E0073`, and the fix names it through its type:

```console
$ sarfar check examples/errors/method-from-value.sfr
error[SFR-E0073]: `p.origin` names the associated function `Point.origin` through a value
  --> examples/errors/method-from-value.sfr:17:15
   |
17 |     make := p.origin
   |               ^^^^^^
   |
   = actual type: fn() -> Point
   = suggested fix: An associated function takes no receiver, so there is nothing to bind. Name it through its type: `Point.origin`.
   = docs: docs/diagnostics.md#sfr-e0073
```

### Bound methods and variant constructors as values

Since v0.65 `p.dist` without a call is a function value with its receiver bound, and `Shape.Circle` without its fields is the function that builds the variant. [`examples/bound_methods.sfr`](../examples/bound_methods.sfr):

```sfr
// Bound methods and variant constructors as values (v0.65). `p.dist` without
// a call is a function that holds its receiver: `self: &T` holds a copy,
// `self: T` moves the receiver in, and `self: &mut T` holds a loan of it for
// the one call it is passed to. `Shape.Circle` builds the variant from its
// fields, in the order they are declared.

struct Point {
    x: int,
    y: int
}

struct Tally {
    seen: int
}

impl Point {
    dist(self: &Point, other: &Point) -> int {
        return abs(self.x - other.x) + abs(self.y - other.y)
    }

    norm(self: &Point) -> int {
        return self.x * self.x + self.y * self.y
    }

    into_pair(self: Point) -> (int, int) {
        return (self.x, self.y)
    }
}

impl Tally {
    add(self: &mut Tally, n: int) -> int {
        self.seen = self.seen + n
        return self.seen
    }
}

enum Shape {
    Circle(r: int),
    Rect(w: int, h: int)
}

impl Shape {
    area(self: &Shape) -> int {
        return match self {
            Circle(r) { 3 * r * r }
            Rect(w, h) { w * h }
        }
    }
}

// The copy the value holds goes along when it is returned.
measure_from(x: int, y: int) -> fn(&Point) -> int {
    home := Point(x: x, y: y)
    return home.dist
}

main {
    home := Point(x: 1, y: 1)
    stops := [Point(x: 4, y: 5), Point(x: 1, y: 0), Point(x: -2, y: 3)]

    // `home.dist` borrows each stop from `map`'s copy, and `home` stays.
    echo(map(&stops, home.dist))
    echo(home)

    // A bound method is a value like any other: bound, kept, called later.
    size := home.norm
    echo(size())
    far := measure_from(10, 10)
    echo(far(&home))

    // `self: &mut Tally` changes `tally` through the call it is passed to.
    mut tally := Tally(seen: 0)
    lengths := [3, 4, 5]
    echo(map(&lengths, tally.add))
    echo(tally.seen)

    // `self: Point` moves the receiver into the value.
    last := Point(x: 7, y: 8)
    pair := last.into_pair
    echo(pair())

    // Variants with fields build values; `Option.Some` takes its type from
    // where it goes.
    radii := [1, 2]
    circles := map(&radii, Shape.Circle)
    echo(circles)
    rect: fn(int, int) -> Shape := Shape.Rect
    echo(rect(2, 3).area())
    echo(map(&lengths, Option.Some))
}
```

```console
$ sarfar run examples/bound_methods.sfr
[7, 1, 5]
Point(x: 1, y: 1)
2
18
[3, 7, 12]
12
(7, 8)
[Shape.Circle(r: 1), Shape.Circle(r: 2)]
6
[Option.Some(value: 3), Option.Some(value: 4), Option.Some(value: 5)]
```

What the value holds follows the method's `self`:

- **`self: &T`**: a deep copy of the receiver, taken when the value is made. The value may be bound, returned, or stored, and later changes to the receiver do not reach it. `size := home.norm` works, and so does returning `home.dist` from `measure_from`, after `home` is gone.
- **`self: T`**: the receiver moves into the value, as a closure's capture does (`SFR-E0028` for a later use).
- **`self: &mut T`**: a `&mut` loan, under the rules of closures that change their captures (v0.62). The value is written straight as an argument for a parameter that only calls it, as `map(&lengths, tally.add)` is. Binding or keeping it is `SFR-E0088`, and two of them on one receiver in one call are `SFR-E0089`.

The receiver is a local or a field of one, so the value knows what it holds. Anything else is `SFR-E0091`:

```console
$ sarfar check examples/errors/bound-receiver.sfr
error[SFR-E0091]: `Point.origin().norm` binds the method `Point.norm` to `Point.origin()`, which is not a local or a field of one
  --> examples/errors/bound-receiver.sfr:20:16
   |
20 |     measure := Point.origin().norm
   |                ^^^^^^^^^^^^^^^^^^^
   |
   = expected type: local or field of a local
   = suggested fix: A bound method holds its receiver from when it is made, so the receiver is named by a local. Bind it first: `r := Point.origin()`, then use `r.norm`.
   = docs: docs/diagnostics.md#sfr-e0091
```

A variant's fields are taken in their declared order, and `Option.Some`, `Result.Ok`, and `Result.Err` take their type arguments from the function type expected where they are used (`SFR-E0010` where nothing fixes them). Where the enum itself is expected, `s: Shape := Shape.Circle`, the fields are still needed (`SFR-E0041`). The rules are in [docs/memory-safety.md](memory-safety.md) (rules 21 to 23) and [docs/types.md](types.md).

### Errors as values: `Option`, `Result`, and `?`

[`examples/sum.sfr`](../examples/sum.sfr):

```sfr
// Errors as values (v0.17): `parse_int` returns a `Result`, and `?` passes a
// failure up to the caller. In `main`, a failed `?` stops the program with
// the error.

total(fields: [string]) -> Result[int, string] {
    mut sum := 0
    for f in fields {
        sum = sum + parse_int(trim(f))?
    }
    return Result.Ok(value: sum)
}

main {
    echo(total(split("4, 5, 6", ",")))
    match total(split("4, five, 6", ",")) {
        Ok(value) {
            echo(value)
        }
        Err(error) {
            echo("bad input: " + error)
        }
    }
    at := find("key=value", "=").unwrap_or(-1)
    echo(at)
    n := parse_int("12")?
    echo(n * 2)
}
```

```console
$ sarfar run examples/sum.sfr
Result.Ok(value: 15)
bad input: `five` is not an integer
3
24
```

`Option` and `Result` come from the prelude. `x?` hands a failure to the caller; in `main` it stops the program with the error instead (`SFR-E0050`).

### Option and Result combinators, and `panic`

[`examples/combinators.sfr`](../examples/combinators.sfr):

```sfr
// Option and Result combinators (v0.35): read settings from "key = value"
// lines without writing a single `match`.

setting(lines: &[string], key: string) -> Option[string] {
    for line in &lines {
        parts := split(line, "=")
        if len(parts) == 2 && trim(parts[0]) == key {
            return Option.Some(value: trim(parts[1]))
        }
    }
    return Option.None
}

to_number(text: string) -> Result[int, string] {
    return parse_int(text)
}

main {
    lines := ["host = example.org", "port = 8080", "retries = many"]

    host := setting(&lines, "host").unwrap_or("localhost")
    port := setting(&lines, "port").ok_or("no port").and_then(to_number).expect("a port number")
    echo("{host}:{port}")

    retries := setting(&lines, "retries").ok_or("unset").and_then(to_number).unwrap_or_else(fn(why: string) -> int {
        echo("retries: {why}, using 3")
        3
    })
    echo(retries)

    timeout := setting(&lines, "timeout").map(fn(s: string) -> string { s + "s" }).unwrap_or("none")
    echo("timeout: {timeout}")

    secure := setting(&lines, "port").filter(fn(p: string) -> bool { p == "443" }).is_some()
    echo("secure: {secure}")
    echo(to_number("12").map(fn(n: int) -> int { n * 2 }).map_err(fn(e: string) -> int { len(e) }))
}
```

```console
$ sarfar run examples/combinators.sfr
example.org:8080
retries: `many` is not an integer, using 3
3
timeout: none
secure: false
Result.Ok(value: 24)
```

v0.35 adds methods to the prelude's `Option` (`map`, `and_then`, `filter`, `ok_or`, `unwrap_or_else`, `expect`) and `Result` (`map`, `map_err`, `and_then`, `unwrap_or_else`, `expect`), written in SARFAR. `map`, `and_then`, `filter`, `ok_or`, and `map_err` borrow the option or result and leave it usable; `unwrap_or_else` and `expect` take it, like `unwrap_or`. A program that declares its own method with one of these names on `Option` or `Result` uses its own. The built-in `panic(message)` stops the program with `SFR-E0061` (`stopped: ` and the message) and has the type its place expects, so it can end a branch of any type. `expect` stops the same way on `None` or an `Err`, and the diagnostic points at the program's own call, not into the prelude.

### Input, output, and permissions

[`examples/grep.sfr`](../examples/grep.sfr) reads a file named on the command line, or standard input:

```sfr
// Input and output (v0.18): a tiny `grep`. Reads a file named on the command
// line, or standard input, and prints the lines that contain a word.
//
//     sarfar run --allow-read examples/grep.sfr -- WORD [FILE]

lines_of(argv: &[string]) -> Result[[string], string] {
    if len(argv) >= 2 {
        text := read_file(argv[1])?
        return Result.Ok(value: split(text, "\n"))
    }
    mut lines: [string] := []
    while true {
        match read_line() {
            Some(value) {
                push(&mut lines, value)
            }
            None {
                break
            }
        }
    }
    return Result.Ok(value: lines)
}

main {
    argv := args()
    if len(argv) == 0 {
        echo("usage: grep.sfr -- WORD [FILE]")
    } else {
        word := clone(argv[0])
        mut hits := 0
        for line in lines_of(&argv)? {
            if contains(line, word) {
                hits = hits + 1
                echo("{hits}: {line}")
            }
        }
        print("matches: ")
        echo(hits)
    }
}
```

```console
$ printf 'alpha\nbeta gamma\nalphabet\n' | sarfar run examples/grep.sfr -- alpha
1: alpha
2: alphabet
matches: 2
$ sarfar run examples/grep.sfr -- echo examples/hello.sfr
error[SFR-E0050]: unhandled error: permission denied: reading `examples/hello.sfr` needs `--allow-read` (for example `sarfar run --allow-read=DIR ...`)
  --> examples/grep.sfr:32:21
   |
32 |         for line in lines_of(&argv)? {
   |                     ^^^^^^^^^^^^^^^^
   |
   = suggested fix: Handle the failure with `match` or `unwrap_or` before using the value, or move this code into a function that returns `Option` or `Result`.
   = docs: docs/diagnostics.md#sfr-e0050
$ sarfar run --allow-read=examples examples/grep.sfr -- echo examples/hello.sfr
1:     echo("Hello from {name}")
2:     echo(number + 50)
matches: 2
```

A program reads files only if the person running it says so, with `--allow-read` or `--allow-write`, optionally limited to a directory, and since v0.67 reads an environment variable only with `--allow-env` (see below). Since v0.52 a program can also declare the access it needs in its source, opt-in (see the next section). See [docs/security.md](security.md).

### Declared capabilities: `@allow`

[`examples/allow.sfr`](../examples/allow.sfr):

```sfr
// Declared capabilities (v0.52): the program says in its source what it may
// touch, and the person who runs it still grants that with a flag. It counts
// the words of the files named on the command line.
//
//     sarfar run --allow-read=examples/data examples/allow.sfr -- examples/data/notes.txt
//
// Without the flag the program does not start, and SFR-E0076 names the flag
// to pass. A wider grant, such as `--allow-read`, is narrowed to `data/`.

@allow(read: "data/")

main {
    files := args()
    for i in 0..len(files) {
        match read_file(files[i]) {
            Ok(value) {
                echo("{files[i]}: {len(words(value))} words")
            }
            Err(error) {
                echo("{files[i]}: {error}")
            }
        }
    }
}
```

```console
$ sarfar run examples/allow.sfr -- examples/data/notes.txt
error[SFR-E0076]: `@allow(read: "data/")` is not granted, so the program did not start
  --> examples/allow.sfr:10:1
   |
10 | @allow(read: "data/")
   | ^^^^^^^^^^^^^^^^^^^^^
   |
   = suggested fix: Run it with `--allow-read=examples/data`.
   = docs: docs/diagnostics.md#sfr-e0076
$ sarfar run --allow-read=examples/data examples/allow.sfr -- examples/data/notes.txt
examples/data/notes.txt: 13 words
$ sarfar run --allow-read examples/allow.sfr -- examples/data/notes.txt examples/hello.sfr
examples/data/notes.txt: 13 words
examples/hello.sfr: permission denied: reading `examples/hello.sfr` is outside the directories this program declares (`@allow(read: "data/")`)
```

Since v0.52 a program can say in its source which files it may touch. `@allow(read: "data/")`, `@allow(write: "out/")`, `@allow(read)`, and `@allow(write)` are top-level items, one capability each; a directory is relative to the program's directory. A declaration grants nothing by itself: the person who runs the program still grants access with `--allow-read` or `--allow-write`. Before anything runs, `sarfar run` and `sarfar test` compare the declarations of the file you run with the grant. A declaration the grant does not cover is `SFR-E0076`, whose fix names the flag to pass, and the program does not start. A wider grant is narrowed to the declarations, so `--allow-read` above still lets the program read only under `examples/data`.

Declarations are opt-in in v0.52: a program none of whose files declares anything is checked and run exactly as before. Once any file declares something, `sarfar check` holds every file to its declarations (`SFR-E0075`). Each call of `read_file` or `write_file` needs a declaration of its kind in its own file, the file you run must cover each imported file's declarations, and unused or redundant declarations, and directories that are absolute or contain `..`, are errors. `sarfar check` prints each declaration with the flag it needs, and `--output json` lists them as `capabilities`:

[`examples/errors/undeclared-write.sfr`](../examples/errors/undeclared-write.sfr):

```sfr
@allow(read)

main {
    text := read_file("notes.txt").unwrap_or("")
    echo(write_file("copy.txt", text))
}
```

```console
$ sarfar check examples/allow.sfr
examples/allow.sfr:10:1: @allow(read: "data/") needs --allow-read=examples/data
$ sarfar check examples/errors/undeclared-write.sfr
examples/errors/undeclared-write.sfr:1:1: @allow(read) needs --allow-read or --allow-read=DIR
error[SFR-E0075]: this file calls `write_file` without declaring `@allow(write)`
  --> examples/errors/undeclared-write.sfr:5:10
  |
5 |     echo(write_file("copy.txt", text))
  |          ^^^^^^^^^^
  |
  = suggested fix: Add `@allow(write: "dir/")` for the directory it uses, or `@allow(write)` for any directory the run grants, at the top of this file. Once a program declares capabilities, every file declares the access its own code uses.
  = docs: docs/diagnostics.md#sfr-e0075
```

Under `sarfar mcp`, the `sarfar_run` and `sarfar_test` tools apply the same rules, with a declared directory found under the call's `root`, and `SFR-E0076`'s fix names the `allow_read` or `allow_write` argument instead of the flag. The rules are in [docs/security.md](security.md).

### Environment variables: `env` and `--allow-env`

Since v0.67 `env(name)` reads an environment variable as an `Option[string]`, `None` when it is not set. Like files, the environment is denied by default. `--allow-env` grants every variable, and `--allow-env=HOME,PATH` grants the names listed. `@allow(env)` and `@allow(env: "NAME")` declare it in the source, under the rules of `@allow(read)` above. [`examples/env.sfr`](../examples/env.sfr):

```sfr
// Environment variables behind a capability (v0.67): the program declares
// the variable it reads, and the person who runs it grants that variable
// with a flag. Nothing else of the environment reaches it.
//
//     SARFAR_GREETING=hello sarfar run --allow-env=SARFAR_GREETING examples/env.sfr
//
// Without the flag the program does not start, and SFR-E0076 names the flag
// to pass. A wider grant, such as `--allow-env`, is narrowed to the one name.

@allow(env: "SARFAR_GREETING")

main {
    match env("SARFAR_GREETING") {
        Some(value) {
            echo("greeting: {value}")
        }
        None {
            echo("SARFAR_GREETING is not set")
        }
    }
}
```

```console
$ sarfar run examples/env.sfr
error[SFR-E0076]: `@allow(env: "SARFAR_GREETING")` is not granted, so the program did not start
  --> examples/env.sfr:10:1
   |
10 | @allow(env: "SARFAR_GREETING")
   | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
   |
   = suggested fix: Run it with `--allow-env=SARFAR_GREETING`.
   = docs: docs/diagnostics.md#sfr-e0076
$ SARFAR_GREETING=hello sarfar run --allow-env=SARFAR_GREETING examples/env.sfr
greeting: hello
$ sarfar run --allow-env=SARFAR_GREETING examples/env.sfr
SARFAR_GREETING is not set
$ sarfar check examples/env.sfr
examples/env.sfr:10:1: @allow(env: "SARFAR_GREETING") needs --allow-env=SARFAR_GREETING
```

A program without declarations that calls `env` without a grant stops with `SFR-E0094`, as [`home.sfr`](../scripts/readme-files/home.sfr) does. A refused file call is a `Result.Err` the program can handle, but `env` returns an `Option`, which has no room for the reason, and `None` must keep meaning "not set", so a refused `env` stops the program:

```sfr
main {
    echo(env("HOME").is_some())
}
```

```console
$ sarfar run home.sfr
error[SFR-E0094]: permission denied: reading the environment variable `HOME` needs `--allow-env`
  --> home.sfr:2:10
  |
2 |     echo(env("HOME").is_some())
  |          ^^^^^^^^^^^
  |
  = suggested fix: Run it with `--allow-env=HOME` (this variable) or `--allow-env` (every variable). The program cannot grant itself access.
  = docs: docs/diagnostics.md#sfr-e0094
```

Under `sarfar mcp`, `sarfar_run` and `sarfar_test` take `allow_env`, `true` or a list of names, and the server's own environment reaches a program only through it. Names match as the platform does: exactly on Linux and macOS, and without regard to case on Windows. See [docs/security.md](security.md).

### Maps

[`examples/wordfreq.sfr`](../examples/wordfreq.sfr):

```sfr
// Maps (v0.19): count words from standard input and print the most common.
//
//     cat README.md | sarfar run examples/wordfreq.sfr -- 5

clean(word: string) -> string {
    mut kept: [string] := []
    for c in chars(lower(word)) {
        if contains("abcdefghijklmnopqrstuvwxyz", c) {
            push(&mut kept, c)
        }
    }
    return join(kept, "")
}

main {
    argv := args()
    mut top := 5
    if len(argv) > 0 {
        top = parse_int(argv[0])?
    }
    mut counts: Map[string, int] := {}
    while true {
        match read_line() {
            Some(value) {
                for raw in split(value, " ") {
                    word := clean(raw)
                    if len(word) > 3 {
                        n := counts.get(clone(word)).unwrap_or(0)
                        counts.insert(word, n + 1)
                    }
                }
            }
            None {
                break
            }
        }
    }
    // Pick the largest count `top` times; ties go to the earlier word.
    mut shown := 0
    while shown < top && counts.len() > 0 {
        mut best := ""
        mut most := 0
        for word in counts.keys() {
            n := counts.get(clone(word)).unwrap_or(0)
            if n > most {
                best = word
                most = n
            }
        }
        echo("{most} {best}")
        counts.remove(best)
        shown = shown + 1
    }
}
```

```console
$ printf 'The quick brown fox jumps over the lazy dog.\nThe dog barks; the fox runs. Quick, quick!\n' | sarfar run examples/wordfreq.sfr -- 3
3 quick
1 barks
1 brown
```

Maps keep their keys in order, so `echo`, `keys()`, and `values()` print the same way on every run.

### Loops over maps, `sort_by`, `count`, `position`

[`examples/leaderboard.sfr`](../examples/leaderboard.sfr):

```sfr
// Collections (v0.33): loop over a map's entries, sort with a comparison,
// and count and find in arrays.

main {
    mut points: Map[string, int] := {}
    for game in ["ada:3", "lin:5", "ada:4", "bob:1", "lin:2"] {
        parts := split(game, ":")
        name := clone(parts[0])
        old := points.get(clone(name)).unwrap_or(0)
        points.insert(name, old + parse_int(parts[1])?)
    }
    mut table: [(string, int)] := []
    for name, total in &points {
        push(&mut table, (name, total))
    }
    sort_by(&mut table, fn(a: (string, int), b: (string, int)) -> bool { a.1 > b.1 })
    for i, row in &table {
        echo("{i + 1}. {row.0} {row.1}")
    }
    totals := map(&table, fn(row: (string, int)) -> int { row.1 })
    echo(count(&totals, fn(t: int) -> bool { t >= 5 }))
    echo(position(&table, fn(row: (string, int)) -> bool { row.0 == "bob" }))
}
```

```console
$ sarfar run examples/leaderboard.sfr
1. ada 7
2. lin 7
3. bob 1
2
Option.Some(value: 2)
```

`for key, value in &m` loops over a map's entries in key order, with each value borrowed; `for key in &m` gives just the keys. `sort_by` is a stable sort with a comparison function, and `count` and `position` answer questions about an array. All three are written in SARFAR, in the prelude.

### Changing map values in place

[`examples/map_update.sfr`](../examples/map_update.sfr):

```sfr
// Loops over `&mut m` (v0.51): change a map's values in place. In
// `for name, price in &mut prices`, `price` is a `&mut` loan of the entry,
// so `price = ...` writes the map itself; `name` is a read-only copy of the
// key. The loop hides `prices` from its body, so no entry can be added or
// removed while it runs.

struct Stock {
    count: int,
    sold: [int]
}

// A price increase, in percent, rounded to the cent.
raise(prices: &mut Map[string, decimal], percent: decimal) -> int {
    for name, price in &mut prices {
        price = round_to(price * (100d + percent) / 100d, 2)
    }
    return prices.len()
}

main {
    mut prices := {"coffee": 3.50d, "tea": 2.80d, "cake": 4.25d}
    echo("raised {raise(&mut prices, 10d)} prices")
    for name, price in &prices {
        echo("{name}: {price}")
    }

    // Values that are structs: write their fields, and lend them on.
    mut stock := {"apples": Stock(count: 10, sold: []), "pears": Stock(count: 4, sold: [])}
    sales := [("apples", 3), ("pears", 1), ("apples", 2)]
    for name, item in &mut stock {
        for (what, n) in &sales {
            if what == name {
                item.count = item.count - n
                push(&mut item.sold, n)
            }
        }
    }
    for name, item in &stock {
        echo("{name}: {item.count} left, sold {item.sold}")
    }

    // Adding an entry waits until the loop is over.
    prices.insert("scone", 2.95d)
    echo(prices)
}
```

```console
$ sarfar run examples/map_update.sfr
raised 3 prices
cake: 4.68
coffee: 3.85
tea: 3.08
apples: 5 left, sold [3, 2]
pears: 3 left, sold [1]
{"cake": 4.68, "coffee": 3.85, "scone": 2.95, "tea": 3.08}
```

Since v0.51, `for key, value in &mut m` changes a map's values where they are. `value` is a `&mut` loan of the entry's value, with the same rights as `v` in `for v in &mut xs`: assign it, write its fields and elements, pass `&mut value` on, call its `&mut self` methods, also through the type as in `Item.bump(&mut value)` (v0.50), or loop over it with `&mut` again. `key` is a read-only copy of the key; writing it is `SFR-E0012`. The loop runs in key order and works on a `mut` map, a `&mut` parameter, a field, or an element.

While the loop runs, the map is lent to it alone. Any other mention of the map in the body is `SFR-E0035`, so no entry can be added or removed during the loop:

```console
$ cat grow.sfr
main {
    mut prices := {"tea": 2.80d, "cake": 4.25d}
    for name, price in &mut prices {
        prices.insert("scone", price)
    }
}
$ sarfar check grow.sfr
error[SFR-E0035]: cannot use `prices` while a `for` loop borrows it with `&mut`
  --> grow.sfr:4:9
  |
4 |         prices.insert("scone", price)
  |         ^^^^^^
  |
  = actual type: mutably borrowed
  = suggested fix: Reach `prices` only through a `for` loop until that loan ends: the end of the loop, or the end of the block that declares the borrow local. Copy anything else you need before the borrow.
  = docs: docs/diagnostics.md#sfr-e0035
```

One name over `&mut m`, `for k in &mut m`, is `SFR-E0011`: one name gives the keys, which cannot be changed in place, and the fix names the value too. A tuple pattern for the value is `SFR-E0043`, and a set cannot be looped over with `&mut` (`SFR-E0011`), because changing an element could change its order.

### Sets

[`examples/sets.sfr`](../examples/sets.sfr):

```sfr
// Sets (v0.38): who can do what. A `Set` keeps each value once, in order,
// and combines with `union`, `intersection`, and `difference`.

struct Role {
    name: string,
    can: Set[string]
}

main {
    viewer := Role(name: "viewer", can: {"read"})
    editor := Role(name: "editor", can: {"read", "write", "comment"})
    admin := Role(name: "admin", can: {"delete", "write", "invite"})

    combined := editor.can.union(&admin.can)
    echo("editor + admin: {combined}")
    echo("shared: {editor.can.intersection(&admin.can)}")
    echo("only the editor: {editor.can.difference(&admin.can)}")

    mut granted: Set[string] := {}
    for role in [viewer, editor] {
        for action in &role.can {
            if granted.insert(clone(action)) {
                echo("{role.name} adds {action}")
            }
        }
    }
    echo(granted.has("delete"))
    granted.remove("comment")
    echo("{granted.len()} actions: {granted}")
}
```

```console
$ sarfar run examples/sets.sfr
editor + admin: {"comment", "delete", "invite", "read", "write"}
shared: {"write"}
only the editor: {"comment", "read"}
viewer adds read
editor adds comment
editor adds write
false
2 actions: {"read", "write"}
```

v0.38 adds `Set[T]`, a set of `int` or `string` values kept in order (numbers ascending, strings by Unicode scalar), so printing and looping give the same result every run. A literal is `{"read", "write"}`, and `{}` is an empty set where a `Set` is expected, as in `mut granted: Set[string] := {}`. `insert` and `remove` need `mut` and return whether they changed the set, `has`, `len`, and `values` read it, and `union`, `intersection`, and `difference` take a borrowed other set and return a new one. `for x in &s` loops in order. Sets move like maps, compare with `==`, and print as `{1, 2}`. A set of any other type is `SFR-E0008`:

```console
$ sarfar check prices.sfr        # prices := {1.5, 2.5}
error[SFR-E0008]: set values must be `int`, `string`, or `date`, found `float`
  --> prices.sfr:2:16
  |
2 |     prices := {1.5, 2.5}
  |                ^^^
  |
  = expected type: int, string, or date
  = actual type: float
  = suggested fix: Use `int`, `string`, or `date` values, for example ids, names, or days.
  = docs: docs/diagnostics.md#sfr-e0008
```

### Imports: programs in several files

[`examples/library/main.sfr`](../examples/library/main.sfr) imports [`books.sfr`](../examples/library/books.sfr) and [`catalog.sfr`](../examples/library/catalog.sfr):

```sfr
// Imports (v0.20): a program in three files.
//
//     sarfar run examples/library/main.sfr

import "books.sfr"
import "catalog.sfr"

main {
    mut books: [Book] := []
    push(&mut books, Book(title: "Dune", author: "Herbert", year: 1965))
    push(&mut books, Book(title: "Emma", author: "Austen", year: 1815))
    push(&mut books, Book(title: "Persuasion", author: "Austen", year: 1817))
    index := by_author(&books)
    for author in index.keys() {
        echo(author + ": " + join(index.get(clone(author)).unwrap_or([]), ", "))
    }
    echo("oldest: " + oldest(&books).unwrap_or("none"))
}
```

```console
$ sarfar run examples/library/main.sfr
Austen: Emma (1815), Persuasion (1817)
Herbert: Dune (1965)
oldest: Emma (1815)
```

Each file is loaded once, all items share one namespace (unless the file is imported with an alias, v0.53, as the next section shows), and an error in an imported file is reported with that file's name and line. An import must stay inside the directory of the file you run, or, inside a package (v0.59), inside the package's root, after resolving `..` and symbolic links; that is `SFR-E0051` otherwise. Before v0.44 a file named without a directory, as in `sarfar run main.sfr`, could import `../` files outside it.

### Namespaced imports and `pub`

[`examples/namespaces/main.sfr`](../examples/namespaces/main.sfr) imports two libraries that both declare `area`, [`geo/shapes.sfr`](../examples/namespaces/geo/shapes.sfr) and [`land.sfr`](../examples/namespaces/land.sfr), each under an alias, and declares an `area` of its own:

```sfr
// Namespaced imports (v0.53): two libraries that both declare `area`,
// each reached through its own alias, beside the program's own `area`.
//
//     sarfar run examples/namespaces/main.sfr

import "geo/shapes.sfr" as shapes
import "land.sfr" as land

// The program's own `area`: the libraries' do not clash with it.
area(rooms: [land.Plot]) -> int {
    mut sum := 0
    for room in &rooms {
        sum = sum + land.area(&room)
    }
    return sum
}

main {
    wheel := shapes.Circle(r: 2.0)
    disc := shapes.Shape.Round(c: wheel)
    parts: [shapes.Shape] := [disc, shapes.Shape.Square(side: 1.5), shapes.Shape.Empty]
    for part in &parts {
        echo("{part}: {shapes.area(&part)}")
    }
    echo("total: {shapes.total(&parts)}")
    echo("pi is about {shapes.PI}")
    // echo(shapes.round2(1.0)) would be SFR-E0077: `round2` is not `pub`.

    garden := land.Plot(width: 12, depth: 8)
    echo("garden: {garden.describe()} = {land.area(&garden)} m2")
    house := [land.Plot(width: 10, depth: 9), land.Plot(width: 4, depth: 3)]
    echo("house: {area(house)} m2")
}
```

[`land.sfr`](../examples/namespaces/land.sfr) marks with `pub` what other files may use through an alias:

```sfr
// Plots of land, measured in whole metres.

pub struct Plot {
    width: int,
    depth: int
}

pub area(p: &Plot) -> int {
    return p.width * p.depth
}

impl Plot {
    describe(self: &Plot) -> string {
        return "{self.width} m x {self.depth} m"
    }
}
```

```console
$ sarfar run examples/namespaces/main.sfr
Shape.Round(c: Circle(r: 2.0)): 12.56
Shape.Square(side: 1.5): 2.25
Shape.Empty: 0.0
total: 14.81
pi is about 3.14
garden: 12 m x 8 m = 96 m2
house: 102 m2
```

Since v0.53, `import "path" as name` keeps that file's items in a namespace of their own, reached through the alias: `shapes.area(&part)` calls a function, `shapes.Circle(r: 2.0)` builds a struct, `shapes.Shape.Square(side: 1.5)` and `shapes.Shape.Empty` build variants, `shapes.PI` reads a constant, and types are written the same way, as in `[shapes.Shape]` and `[land.Plot]`. So the two libraries and the program each have their own `area`. Inside a library a bare name means its own item first, so `shapes.total` calls the `area` of `shapes.sfr`. Since v0.74 a library imported with an alias or a list sees only its own items, the names its own imports bring, the built-ins, and the prelude, never an item of the program that imports it (`SFR-E0006` in the library), so that program cannot put a function of its own behind a name the library calls. Only items marked `pub` can be used through an alias. A `pub` struct or enum brings its fields, variants, and methods, as in `garden.describe()`. A plain `import` keeps its v0.20 meaning: its items join the program's one shared namespace, and `pub` makes no difference there. `as` and `pub` are special only in those places, so code that uses them as names keeps working. Printed values keep their declared names (`Circle(r: 2.0)`). Methods and trait implementations stay global, as in v0.20.

Using an item that is not `pub` through an alias is `SFR-E0077`, reported where it is used. [`rounding.sfr`](../scripts/readme-files/rounding.sfr) calls `round2` from `shapes.sfr`:

```sfr
// `round2` in geo/shapes.sfr is not `pub`, so it cannot be used through
// the alias.
import "examples/namespaces/geo/shapes.sfr" as shapes

main {
    echo(shapes.round2(3.14159))
}
```

```console
$ sarfar check rounding.sfr
error[SFR-E0077]: `round2` is not `pub` in `examples/namespaces/geo/shapes.sfr`, so `shapes.round2` cannot use it
  --> rounding.sfr:6:17
  |
6 |     echo(shapes.round2(3.14159))
  |                 ^^^^^^
  |
  = suggested fix: Write `pub` before a function `round2` in `examples/namespaces/geo/shapes.sfr`. Only `pub` functions, structs, enums, traits, and constants can be used through an import alias.
  = docs: docs/diagnostics.md#sfr-e0077
```

An alias that is already the name of an item, a built-in, a local, or another file's alias in the same file is `SFR-E0078`, and so is an alias used as a value on its own. Go to definition, hover, completion (after `shapes.`, the `pub` items only), references, and rename all work through aliases in `sarfar lsp`. The rules are in [docs/grammar.md](grammar.md#namespaced-imports-and-pub-v053).

### Single names and re-exports

Since v0.60 an import can list the names it uses: `import "shapes.sfr" (area, Circle)` makes the listed `pub` items names of the importing file, used bare, and `Shape as Form` renames one. A list may follow an alias or a dependency path (`"geo:shapes.sfr"`). A library re-exports names with `pub import`. [`examples/single_imports/main.sfr`](../examples/single_imports/main.sfr) lists names of [`shapes.sfr`](../examples/single_imports/shapes.sfr) and reaches two of them through [`kit.sfr`](../examples/single_imports/kit.sfr):

```sfr
// Importing single names, and re-exports (v0.60): `area`, `Shape`, and
// `Area` are names of this file, and `kit.sfr` passes on two of shapes.sfr's.
//
//     sarfar run examples/single_imports/main.sfr

import "shapes.sfr" (Shape, Area, area)
import "kit.sfr" as kit (ring)

struct Square {
    side: float
}

// A trait imported by name is implemented and used as `dyn` like any other.
impl Area for Square {
    area(self: &Square) -> float {
        return self.side * self.side
    }
}

main {
    parts: [Shape] := [Shape.Round(c: ring(1.0)), Shape.Square(side: 1.5), Shape.Empty]
    for part in &parts {
        echo("{part}: {area(&part)}")
    }
    all: [dyn Area] := [ring(2.0), Square(side: 3.0)]
    for a in &all {
        echo(a.area())
    }
    // Re-exported by kit.sfr: the same Circle and area, under its names.
    disc: kit.Circle := kit.Circle(r: 0.5)
    whole := Shape.Round(c: disc)
    echo("through the kit: {kit.shape_area(&whole)}")
}
```

```sfr
// A library that re-exports two names of `shapes.sfr` (`pub import`), so
// its users reach them through it, beside its own `ring`.

pub import "shapes.sfr" (Circle, area as shape_area)

pub ring(r: float) -> Circle {
    return Circle(r: r)
}
```

```console
$ sarfar run examples/single_imports/main.sfr
Shape.Round(c: Circle(r: 1.0)): 3.14
Shape.Square(side: 1.5): 2.25
Shape.Empty: 0.0
12.56
9.0
through the kit: 0.78
```

A file imported only with lists keeps its own namespace, as with an alias. A listed name that clashes with an item of the file, another listed name, an alias, or a built-in is `SFR-E0085`:

```sfr
import "examples/single_imports/shapes.sfr" (Circle, area)

area(c: &Circle) -> float {
    return c.r * c.r
}

main {
    c := Circle(r: 1.0)
    echo(area(&c))
}
```

```console
$ sarfar check clash.sfr
error[SFR-E0085]: `area` is already the name of a function in this file
  --> clash.sfr:1:54
  |
1 | import "examples/single_imports/shapes.sfr" (Circle, area)
  |                                                      ^^^^
  |
  = suggested fix: Import it under another name, such as `area as area_`, or import the file with an alias and write `alias.area`.
  = docs: docs/diagnostics.md#sfr-e0085
```

Since v0.64 messages and hover write a listed type, function, or trait as the importing file names it: `P` after `(Point as P)`, not `points.Point`. A name reached through an alias keeps its prefix. [`examples/listed_names/`](../examples/listed_names) holds a library, `points.sfr`, that `sarfar check` accepts alone because it has `pub` items, and a program that lists names from it:

```console
$ sarfar check examples/listed_names/points.sfr && echo "a library: no errors"
a library: no errors
$ sarfar run examples/listed_names/main.sfr
(0, 0)
(3, -4)
on the y axis, 2 steps away
```

A listed name that is not `pub` is `SFR-E0077`, as through an alias. `pub` before an import without a list, and a cycle of re-exports, are `SFR-E0086`. Go to definition, hover, completion inside the list, references, and rename work through lists and re-exports in `sarfar lsp`. The rules are in [docs/grammar.md](grammar.md#single-names-and-re-exports-v060).

### Packages: `sarfar.toml`, dependencies, and `sarfar.lock`

Since v0.59 a directory with a `sarfar.toml` at its root is a package, and it can depend on other packages on the same disk, named by a path. There is no registry and no network. In [`examples/packages/`](../examples/packages), [`app`](../examples/packages/app) depends on the library [`geo`](../examples/packages/geo) beside it:

```toml
# A package (v0.59). `sarfar run` here runs main.sfr.
[package]
name = "app"
version = "0.1.0"

[dependencies]
geo = { path = "../geo" }
```

`geo:` in an import names the dependency, and the path after it is a file of that package, relative to its root:

```sfr
// A package that depends on `geo`, the package beside it (v0.59).
//
//     cd examples/packages/app
//     sarfar run
//
// `geo:` in an import names the dependency, declared in sarfar.toml.

import "geo:shapes.sfr" as shapes
import "rooms.sfr"

main {
    plan := house()
    for room in &plan {
        echo("{room.name}: {shapes.describe(&room.shape)}")
    }
    echo("total: {total(&plan)} m2")
}
```

Inside a package, `sarfar run`, `check`, and `test` need no file: `run` runs the package's main file, `check` checks every file of the package, with a file that has no `main` checked as a library, and `test` runs every test file:

```console
$ cd examples/packages/app && sarfar run
kitchen: 12 m2
hall: 4 m2
total: 16 m2
```

When `sarfar.lock` is missing and the package has a dependency, they write it if they succeed, and say so on stderr; since v0.63 a failed check, run, or test leaves it missing, with a note. It records each dependency with its version, its path, and a SHA-256 of its `sarfar.toml` and `.sfr` files:

```console
$ cd examples/packages/app && rm sarfar.lock && sarfar check && cat sarfar.lock
note: wrote `sarfar.lock`, locking 1 dependency
# sarfar.lock: the dependencies this package was last checked with (v0.59).
# Written by `sarfar lock`, and by `sarfar check`, `run`, and `test` when it is missing and they succeed.
# A hash notices a change to a dependency's files; it is not a signature.
version = 1

[packages]
geo = { version = "0.1.0", path = "../geo", hash = "sha256:fa7aacb081bf3da3410ad0572dff9687a94e74e850819f1bfccb60a8e8a22efa" }
```

When a dependency changes, they say what changed and leave the lock as it is, and `sarfar lock` writes it again:

```console
$ cd examples/packages/app && echo 'pub const ACRE := 4047' >> ../geo/units.sfr && sarfar check && sarfar lock
note: a dependency changed since `sarfar.lock` was written: `geo`: its files changed; run `sarfar lock` to accept the change, which writes it again
updated `sarfar.lock`: 1 dependency
  `geo`: its files changed
```

The hash notices a change; it is not a signature. A dependency that `sarfar.toml` does not declare is `SFR-E0084`, as in [`examples/errors/unknown-dependency/`](../examples/errors/unknown-dependency), and a `sarfar.toml` that is not valid is `SFR-E0083`, with its line and column:

```console
$ cd examples/errors/unknown-dependency && sarfar check
note: `sarfar.lock` is missing, so the dependencies are not locked; it is written when the check passes, or by `sarfar lock`
error[SFR-E0084]: cannot import `geom:shapes.sfr`: `geom` is not a dependency of the package `broken`
  --> main.sfr:3:1
  |
3 | import "geom:shapes.sfr" as shapes
  | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
  |
  = suggested fix: `sarfar.toml` declares `geo`. Add `geom = { path = "../geom" }` under `[dependencies]` there, with the path to the package `geom`, or import from a dependency it declares.
  = docs: docs/diagnostics.md#sfr-e0084
```

A dependency's files import only files under its own root, aliases and `pub` work across packages as between files, and a dependency's `@allow` declarations must be covered by the file you run. Under `sarfar mcp`, a `root` that holds a `sarfar.toml` is a package: a dependency must be inside `root`, and the tools report a missing or stale lock but never write it. `sarfar new` makes a package:

```console
$ sarfar new demo && cat demo/sarfar.toml
created demo/main.sfr
created demo/sarfar.toml
[package]
name = "demo"
version = "0.1.0"
```

The rules are in [docs/packages.md](packages.md).

### Tests: `sarfar test`

[`examples/testing.sfr`](../examples/testing.sfr) (excerpt) keeps its tests next to the code they check:

```sfr
// Reverse Polish notation: "3 4 + 2 *" is (3 + 4) * 2.
rpn(text: string) -> Result[int, string] {
    ...
}

test "rpn adds and multiplies" {
    assert_eq(rpn("3 4 + 2 *"), Result.Ok(value: 14))
    assert_eq(rpn("5")?, 5)
}

test "rpn rejects words that are not numbers" {
    assert(rpn("3 four +").is_err())
}
```

```console
$ sarfar test examples/testing.sfr
running 3 tests
test a stack pops what was pushed last ... ok
test rpn adds and multiplies ... ok
test rpn rejects words that are not numbers ... ok

test result: ok. 3 passed; 0 failed; 0 filtered out
```

A failing test shows what it printed and why it stopped, and the other tests still run:

```console
$ sarfar test math.sfr
running 2 tests
test adds ... ok
test adds wrongly ... FAILED

failures:

---- adds wrongly ----
checking
error[SFR-E0059]: assertion failed: `add(2, 2) == 5` (left: 4, right: 5)
  --> math.sfr:11:5
   |
11 |     assert_eq(add(2, 2), 5)
   |     ^^^^^^^^^^^^^^^^^^^^^^^
   |
   = suggested fix: The program checked something that did not hold here. Fix the code under test, or the expectation if that is what is wrong.
   = docs: docs/diagnostics.md#sfr-e0059

test result: FAILED. 1 passed; 1 failed; 0 filtered out
```

A `test` body follows the rules of `main`, so `?` fails the test on an error. Each test runs in a fresh interpreter, `main` never runs under `sarfar test`, and a file of only functions and tests needs no `main`. `sarfar run` and `sarfar check` still check every test. `--filter TEXT` runs the tests whose name contains `TEXT`, `--allow-read` and `--allow-write` work as for `run`, and `--output json` gives one report with every test's output and diagnostics. `assert` and `assert_eq` work outside tests too: in `main` a failure stops the program with `SFR-E0059`. Tests in imported files run as well.

Since v0.47 a file like `math.sfr`, with `test` blocks and no `main`, is a test file: `sarfar check` accepts it, and so do the language server and the `sarfar_check` tool of `sarfar mcp`. `sarfar run` has nothing to run in it, and its error says what to use instead:

```console
$ sarfar check math.sfr && echo "no errors"
no errors
$ sarfar run math.sfr
error[SFR-E0013]: this file has no `main` block
  --> math.sfr:1:1
  |
1 | add(a: int, b: int) -> int {
  | ^
  |
  = suggested fix: This file has `test` blocks and no `main`: run its tests with `sarfar test math.sfr`, or add an entry block:
main {
    echo("hello")
}
  = docs: docs/diagnostics.md#sfr-e0013
```

Tests in an imported file do not make the importing file a test file. Since v0.64 a file with no `main` and at least one `pub` item, declared or re-exported, is a library, and `sarfar check` and the `sarfar_check` tool accept it ([`examples/listed_names/points.sfr`](../examples/listed_names/points.sfr)). A file with neither tests, `main`, nor a `pub` item is still `SFR-E0013` for `check`, and `sarfar run` reports `SFR-E0013` for any file without `main`.

### Test directories, `--skip`, `--list`, and a step limit

Since v0.40, `sarfar test` also takes a directory. It runs every `.sfr` file under it that declares a `test` block, in order of path, and reports them together. Here are three of the examples in a directory of their own; [`examples/billing`](../examples/billing) has tests that need a database:

```console
$ mkdir checks; cp examples/{approval,testing,warehouse}.sfr checks; sarfar test checks
running 7 tests in 3 files

checks/approval.sfr
test a small payment asks nobody ... ok
test a large one is made after a yes to exactly this payment ... ok
test and not after a no ... ok

checks/testing.sfr
test a stack pops what was pushed last ... ok
test rpn adds and multiplies ... ok
test rpn rejects words that are not numbers ... ok

checks/warehouse.sfr
test ten of a product cost five percent less ... ok

test result: ok. 7 passed; 0 failed; 0 filtered out
```

`--skip TEXT` leaves out the tests whose name contains `TEXT`. It may be given more than once and applies after `--filter`. `--list` prints the tests that would run, without checking or running anything:

```console
$ mkdir checks; cp examples/{approval,testing,warehouse}.sfr checks; sarfar test checks --list --skip rpn
checks/approval.sfr: a small payment asks nobody
checks/approval.sfr: a large one is made after a yes to exactly this payment
checks/approval.sfr: and not after a no
checks/testing.sfr: a stack pops what was pushed last
checks/warehouse.sfr: ten of a product cost five percent less
$ mkdir checks; cp examples/{approval,testing,warehouse}.sfr checks; sarfar test checks --skip rpn
running 5 tests in 3 files

checks/approval.sfr
test a small payment asks nobody ... ok
test a large one is made after a yes to exactly this payment ... ok
test and not after a no ... ok

checks/testing.sfr
test a stack pops what was pushed last ... ok

checks/warehouse.sfr
test ten of a product cost five percent less ... ok

test result: ok. 5 passed; 0 failed; 0 filtered out; 2 skipped
```

A test that never ends fails instead of hanging. Each test may take 50,000,000 interpreter steps, or `N` with `--timeout-steps N`. In `spin.sfr` the second loop counts the wrong way:

```sfr
test "counts down" {
    mut n := 10
    while n > 0 {
        n = n - 1
    }
    assert_eq(n, 0)
}

test "never stops" {
    mut n := 10
    while n > 0 {
        n = n + 1
    }
}
```

```console
$ sarfar test spin.sfr --timeout-steps 100000
running 2 tests
test counts down ... ok
test never stops ... FAILED

failures:

---- never stops ----
error[SFR-E0064]: stopped after 100000 interpreter steps; this loop or call may never end
  --> spin.sfr:11:11
   |
11 |     while n > 0 {
   |           ^
   |
   = suggested fix: Check that the loop's condition can become false, or that the recursion stops. If the work is only long, raise the limit: `sarfar test --timeout-steps N` (the default for a test is 50000000), or for `sarfar mcp` the `max_steps` argument (the default is 10000000).
   = docs: docs/diagnostics.md#sfr-e0064

test result: FAILED. 1 passed; 1 failed; 0 filtered out
```

Every operation is a step, in the test, in what it calls, and in the prelude. Copying a value, or building one in a built-in, also counts one step per element, field, map entry, or set value and per 1,024 bytes of text, so a loop that copies a large array on every turn cannot stay under the limit for long. The count starts afresh for every test, after the constants are computed. Only that test fails; the other tests and files still run. `sarfar run` has no limit. In a directory, hidden files are left out, links to directories are not followed, and only regular files are read. A file that does not parse or check fails as a whole. A file or directory that cannot be read is reported with `SFR-E0024` and makes the exit code 3. `--output json` gives one report with an entry per file and the totals. The step limit counts interpreter operations, not time.

### `repeat`

```sfr
main {
    repeat 3 {
        echo("Fast execution")
    }
}
```

### String interpolation

Put `{name}` inside a string literal to insert a variable's value, as in `echo("Hello from {name}")`.

### Checked arithmetic and bounds checks

Integers never wrap silently. Overflow, division by zero, and out-of-bounds indexes all stop the program with a clear diagnostic instead of undefined behavior. Floats (v0.26) are checked the same way: they never become infinite or NaN.

```console
$ sarfar run overflow.sfr        # echo(9223372036854775807 + 1)
error[SFR-E0020]: integer overflow evaluating `+`
  --> overflow.sfr:2:10
  |
2 |     echo(9223372036854775807 + 1)
  |          ^^^^^^^^^^^^^^^^^^^^^^^
  |
  = suggested fix: SARFAR integers are signed 64-bit and checked. They do not wrap. Use a smaller magnitude or split the computation.
  = docs: docs/diagnostics.md#sfr-e0020

$ sarfar run examples/errors/div-zero.sfr
error[SFR-E0019]: division by zero
  --> examples/errors/div-zero.sfr:2:10
  |
2 |     echo(1 / 0)
  |          ^^^^^
  |
  = suggested fix: Guard the right-hand side so it cannot be zero.
  = docs: docs/diagnostics.md#sfr-e0019

$ sarfar run bounds.sfr          # scores := [95, 80, 60]; echo(scores[5])
error[SFR-E0021]: index 5 is out of bounds for an array of length 3
  --> bounds.sfr:3:10
  |
3 |     echo(scores[5])
  |          ^^^^^^^^^
  |
  = suggested fix: Use an index from 0 up to the array length minus one.
  = docs: docs/diagnostics.md#sfr-e0021
```

Division truncates toward zero, and the remainder takes the sign of the dividend.

### Ownership, moves, and `clone`

Arrays, maps, sets, tuples, structs, and enum values have a single owner. Assigning one or passing it to a function **moves** it. `int`, `bool`, the other numbers, `money`, `string` (since v0.68, see below), and function values are copied. `clone(x)` makes an explicit deep copy. Using a value after it has moved is a compile-time error. See [docs/memory-safety.md](memory-safety.md).

```sfr
take(xs: [string]) -> [string] {
    return xs
}

main {
    titles := ["SARFAR"]
    owned := clone(titles)
    echo(take(owned)) // owned moves into take()
    echo(titles) // still fine: titles was cloned, not moved
}
```

```console
$ sarfar check examples/errors/use-after-move.sfr
error[SFR-E0028]: use of moved value `titles`
  --> examples/errors/use-after-move.sfr:4:10
  |
4 |     echo(titles)
  |          ^^^^^^
  |
  = expected type: [string]
  = actual type: moved
  = suggested fix: `titles` is moved on line 3. Write `clone(titles)` there in place of `titles`: a copy is moved, and `titles` stays.
  = docs: docs/diagnostics.md#sfr-e0028
```

### Strings are plain values

Since v0.68 a `string` is copied like an `int`: passing one to a function, binding it, returning it, capturing it in a closure, or binding it in a pattern leaves the original usable, and a string can be read out of a stored or borrowed array, struct, map, tuple, `Option`, or enum payload (`parts[0]`, `inv.due_date`). A string cannot be changed in place, so a second owner never sees a change made through the first. Until v0.67 strings moved, and in the accounting benchmark a third of the first attempts that did not compile failed only on a string move. What holds strings still moves as a whole: `[string]`, maps, sets, tuples, `Option[string]`, structs, and enums. [`examples/dates.sfr`](../examples/dates.sfr), which since v0.73 uses the `date` type (below) where it worked out day numbers from split strings:

```sfr
// Dates (v0.73): a built-in `date` type, so days late are one call
// instead of a day number worked out by hand from split strings. Strings
// are plain values (v0.68): the currency is copied out of a borrowed
// struct, as an `int` is. The struct and the array still move whole.

struct Invoice {
    number: int,
    due_date: date,
    currency: string
}

days_late(inv: &Invoice, paid_on: date) -> int {
    due := inv.due_date
    late := days_between(due, paid_on)
    if late < 0 {
        return 0
    }
    return late
}

main {
    currency := "EUR"
    january := Invoice(number: 1, due_date: date(2026, 1, 31), currency: currency)
    // One month after 31 January: the last day of February.
    february := Invoice(number: 2, due_date: add_months(january.due_date, 1, MonthEnd.Clamp), currency: currency)
    invoices := [january, february]
    paid_on := parse_date("2026-03-02").unwrap_or(date(2026, 1, 1))
    for inv in &invoices {
        echo("invoice {inv.number}: {days_late(&inv, paid_on)} days late")
    }
    first := invoices[0].due_date
    code := invoices[0].currency
    echo("first due {first}, paid {paid_on}, in {code}")
}
```

```console
$ sarfar run examples/dates.sfr
invoice 1: 30 days late
invoice 2: 2 days late
first due 2026-01-31, paid 2026-03-02, in EUR
```

A copy costs time and memory in proportion to the string's length, one step per 1,024 bytes under a step limit; `&text` lends a long string without a copy. See "Strings are values (v0.68)" in [docs/memory-safety.md](memory-safety.md).

### Dates

Since v0.73 `date` is a built-in type: a day of the proleptic Gregorian calendar from 0001-01-01 to 9999-12-31, copied like an `int`, compared and sorted in calendar order, a map key and a set value, and printed as ISO `2026-02-28`. `date(y, m, d)` builds one and `parse_date(s)` reads strict `YYYY-MM-DD` into a `Result`. There is no `today()`: a program stays deterministic.

- `year`, `month`, `day`, `weekday` (1 is Monday), `day_of_year`, `days_in_month`, `start_of_month`, `end_of_month`, and `is_leap_year(y)` read a date;
- `days_between(a, b)` and `add_days(d, n)` count calendar days;
- `add_months(d, n, rule)`, `add_years(d, n, rule)`, and `months_between(a, b, rule)` name a `MonthEnd`: `Clamp` takes the month's last day, `Reject` stops the program;
- `day_count(a, b, convention)` names a `DayCount`: `Actual`, `Thirty360European` (30E/360), `Thirty360BondBasis` (30/360 Bond Basis), or `Thirty360US` (SIA).

Like every built-in that takes a value first (v0.72), these can be written as methods: `d.year()`, `start.add_months(1, MonthEnd.Clamp)`. [`schedule.sfr`](../scripts/readme-files/schedule.sfr):

```sfr
// A service period, a due date a month on, and interest for the period
// under a named day count, rounded once with `prorate`.
main {
    start := date(2026, 1, 31)
    end := date(2026, 4, 30)
    due := start.add_months(1, MonthEnd.Clamp)
    echo("due {due}, weekday {due.weekday()}")
    echo(start.months_between(end, MonthEnd.Clamp))
    echo(days_between(start, end))
    days := day_count(start, end, DayCount.Thirty360European)
    echo(days)
    principal := money(25000d, "EUR")
    interest := prorate(principal, 4 * days, 36000, Rounding.HalfUp)
    echo(interest)
    echo("{end_of_month(date(2024, 2, 10))} {is_leap_year(2100)}")
}
```

```console
$ sarfar run schedule.sfr
due 2026-02-28, weekday 6
3
89
90
EUR 250.00
2024-02-29 false
```

`+`, `-`, `*`, `/`, and `%` on a date are the new `SFR-E0104`, whose fix is the call to write, and a day the calendar does not have, or a date out of range, stops the program with the new `SFR-E0103`. [`examples/errors/date-minus-date.sfr`](../examples/errors/date-minus-date.sfr):

```sfr
// A date is a day of the calendar, not a number. Subtracting two does not
// compile (SFR-E0104); the fix names the call to write.
main {
    due := date(2026, 1, 31)
    paid := date(2026, 3, 2)
    echo(paid - due)
}
```

```console
$ sarfar run examples/errors/date-minus-date.sfr
error[SFR-E0104]: `-` does not count the days between two dates
  --> examples/errors/date-minus-date.sfr:6:10
  |
6 |     echo(paid - due)
  |          ^^^^^^^^^^
  |
  = expected type: days_between(date, date)
  = actual type: date - date
  = suggested fix: Write `days_between(due, paid)`: the calendar days from `due` to `paid`, negative when `paid` is earlier. For whole months, `months_between(due, paid, MonthEnd.Clamp)`; for an interest period, `day_count(due, paid, DayCount.Actual)`.
  = docs: docs/diagnostics.md#sfr-e0104
```

The results are tested against 28,433 calls whose expected values come from Python's `datetime` and `calendar` (`scripts/date_vectors.py`). The table of what to write is in "Dates (v0.73)" in [docs/types.md](types.md).

### A return ends its path

Since v0.69 the move checker follows each path to where it ends: `return`, a call of `panic`, `break`, or `continue`. A move on a path that has left the function does not count on the paths that go on, so `if amount <= 0 { return batch }` followed by more work on `batch` is accepted, and so is a move inside a loop followed by `return`, which never reaches the next iteration (no `SFR-E0030`). Before v0.69 both were refused. [`examples/return_paths.sfr`](../examples/return_paths.sfr):

```sfr
// A return ends its path (v0.69): a value returned inside an `if` or a
// loop is still there on the paths that go on, and a move followed by
// `return` inside a loop never reaches the next iteration.

struct Batch {
    posted: [int],
    total: int
}

// Post amounts in cents until one is not positive; return what was posted.
post(amounts: [int]) -> Batch {
    mut batch := Batch(posted: [], total: 0)
    for amount in &amounts {
        if amount <= 0 {
            return batch
        }
        batch.total = batch.total + amount
        push(&mut batch.posted, amount)
    }
    return batch
}

how_many(xs: [int]) -> int {
    return len(xs)
}

// How many amounts were seen before the first one over the limit, times
// 100, or -1 when every amount fits.
first_over(amounts: [int], limit: int) -> int {
    mut seen: [int] := []
    for amount in &amounts {
        if amount > limit {
            n := how_many(seen)
            return n * 100
        }
        push(&mut seen, amount)
    }
    return -1
}

// Drop a trailing zero amount, if there is one.
trim_zeros(amounts: [int]) -> [int] {
    n := len(amounts)
    if n == 0 || amounts[n - 1] != 0 {
        return amounts
    }
    return slice(amounts, 0, n - 1)
}

main {
    a := post([1250, 300, 0, 999])
    echo("posted {a.posted}, total {a.total}")
    b := post([5, 7])
    echo("posted {b.posted}, total {b.total}")
    echo(first_over([10, 20, 300, 5], 100))
    echo(first_over([10, 20], 100))
    echo(trim_zeros([1, 2, 0]))
    echo(trim_zeros([1, 2]))
}
```

```console
$ sarfar run examples/return_paths.sfr
posted [1250, 300], total 1550
posted [5, 7], total 12
200
-1
[1, 2]
[1, 2]
```

A branch that moves a value and goes on still leaves it moved, as in [`goes_on.sfr`](../scripts/readme-files/goes_on.sfr):

```sfr
how_many(xs: [int]) -> int {
    return len(xs)
}

main {
    seen := [1, 2]
    if len(seen) > 1 {
        n := how_many(seen)
        echo(n)
    }
    echo(seen)
}
```

```console
$ sarfar run goes_on.sfr
error[SFR-E0028]: use of moved value `seen`
  --> goes_on.sfr:11:10
   |
11 |     echo(seen)
   |          ^^^^
   |
   = expected type: [int]
   = actual type: moved
   = suggested fix: `how_many` only reads `seen`, so let it be borrowed: on line 1 write `how_many(xs: &[int]) -> int`. The calls stay as they are: each lends `seen`.
   = docs: docs/diagnostics.md#sfr-e0028
```

The state after a loop now also counts the case where the loop runs zero times: a value moved before a loop and assigned in its body is moved after it (`SFR-E0028`), where v0.68 accepted it and the interpreter stopped with `SFR-E0025`. See "A return ends its path (v0.69)" in [docs/memory-safety.md](memory-safety.md).

### Borrowing

Lend a value with `&x` (read-only) or `&mut x` (read and write) instead of moving it. A function takes a borrow with a `&T` or `&mut T` parameter, and `for x in &xs` loops without consuming `xs`. Since v0.72 a place passed where a parameter is `&T` is lent without the `&`, and `for x in xs` over a borrow borrows (see "Less friction where it protects nothing" below). Reading an element such as `names[0]` never moves it.

[`examples/borrows.sfr`](../examples/borrows.sfr)

```sfr
total(xs: &[int]) -> int {
    mut sum := 0
    for x in &xs {
        sum = sum + x
    }
    return sum
}

double_first(xs: &mut [int]) -> int {
    xs[0] = xs[0] * 2
    return xs[0]
}

greet(name: &string) -> string {
    return "Hello, {name}"
}

main {
    mut nums := [3, 4]
    echo(total(&nums)) // 7
    double_first(&mut nums)
    echo(nums) // [6, 4]

    names := ["Ada", "Linus"]
    for n in &names {
        echo(greet(&n))
    }
    echo(names[0]) // reading an element does not move it
    echo(names) // names is still usable
}
```

```console
$ sarfar run examples/borrows.sfr
7
[6, 4]
Hello, Ada
Hello, Linus
Ada
["Ada", "Linus"]
```

Borrows are **second-class**: `&T` is only a parameter type, and `&x` is only a call argument or a `for` source. SARFAR has no global variables (a constant is copied fresh at each use), so a loan can never outlive the call or loop that made it, and you never write a lifetime. The checker also keeps a `&mut` loan exclusive:

```console
$ sarfar check examples/errors/borrow-conflict.sfr
error[SFR-E0035]: `xs` is lent as `&mut xs` and used again in the same call
  --> examples/errors/borrow-conflict.sfr:8:26
  |
8 |     copy_first(&mut xs, &xs)
  |                          ^^
  |
  = actual type: borrowed
  = suggested fix: A `&mut` borrow must be the only use of `xs` in a call. Copy what you need into a local first, for example `first := xs[0]`.
  = docs: docs/diagnostics.md#sfr-e0035
```

You can also lend one element, and loop with write access. [`examples/grid.sfr`](../examples/grid.sfr):

```sfr
inc(n: &mut int) -> int {
    n = n + 1
    return n
}

main {
    mut grid := [[1, 2], [3]]
    inc(&mut grid[1][0])
    echo(grid) // [[1, 2], [4]]
    for row in &mut grid {
        for c in &mut row {
            c = c * 10
        }
    }
    echo(grid) // [[10, 20], [40]]
    mut words := ["a", "b"]
    for w in &mut words {
        w = "{w}!"
    }
    echo(words)
}
```

```console
$ sarfar run examples/grid.sfr
[[1, 2], [4]]
[[10, 20], [40]]
["a!", "b!"]
```

A function can also return a borrow that points into one of its borrowed parameters. [`examples/returns.sfr`](../examples/returns.sfr):

```sfr
first(xs: &[string]) -> &string {
    return &xs[0]
}

slot(xs: &mut [int], i: int) -> &mut int {
    return &mut xs[i]
}

inc(n: &mut int) -> int {
    n = n + 1
    return n
}

main {
    names := ["ada", "linus"]
    echo(first(&names))
    mut counts := [0, 0, 0]
    inc(slot(&mut counts, 2))
    echo(counts)
}
```

`return &local` is rejected (`SFR-E0036`), because the local would be gone by the time the caller used it.

A local can keep a borrow until the end of its block, and a bare `{ ... }` block ends the loan early. [`examples/locals.sfr`](../examples/locals.sfr):

```sfr
main {
    mut grid := [[1, 2], [3, 4]]
    {
        cell := &mut grid[1][0]
        cell = cell * 10
        cell = cell + 1
        echo(cell) // 31
    } // the loan on grid ends here
    grid[0] = [0, 2]
    echo(grid)
}
```

While `cell` is live, `grid` cannot be used at all (`SFR-E0035`). Under a shared loan (`r := &xs`) the owner can still be read.

Since v0.9 a loan ends at its last use, so the block is often unnecessary:

```sfr
main {
    mut xs := [1, 2]
    r := &mut xs[0]
    r = 5
    xs[1] = 7 // fine: r is not used again
    echo(xs) // [5, 7]
}
```

A closure passed straight to a call that changes a `mut` local around it (v0.62) is the one way a closure changes a local: it holds a `&mut` loan of the local for that call, under the same rules as `&mut total` in that argument, and may not be kept (`SFR-E0088`).

Full rules: [docs/memory-safety.md](memory-safety.md#borrows).

### Less friction where it protects nothing

Since v0.72 eight shapes that AI models kept writing in the accounting benchmark are accepted, or get a fix that names what to write, because the rule that refused them prevented no mistake:

- `for x in xs` where `xs` is a borrow loops over the borrow, as `for x in &xs` does;
- a place of type `T` passed where a parameter is `&T` is lent, as if `&` were written (never `&mut`);
- a built-in can be written as a method of its first argument: `xs.push(v)`, `xs.len()`, `s.trim()`, `m.mul(rate, Rounding.HalfUp)`;
- a function declared without `-> type` returns nothing: its call is a statement, and a bare `return` leaves it;
- a final `return` or `panic` after every path has already returned is accepted;
- the arguments of a call are evaluated before a `&mut` first argument is used, so `m.insert(k, m.get(k).unwrap_or(zero) + v)` compiles;
- `len(&key)` and the other built-ins that only read take `&place`;
- `t := plan.tiers[i]` is still refused (`SFR-E0029`), and its fix now offers `&plan.tiers[i]` as well as the clone.

What can go wrong is still refused, and the rules and why they are sound are rules 24 and 25 of [docs/memory-safety.md](memory-safety.md). [`examples/friction.sfr`](../examples/friction.sfr):

```sfr
// Less friction where it protects nothing (v0.72). Each shape below was
// refused before v0.72, and none of the rules that refused it prevented a
// mistake. What can go wrong is still refused: see the end of the file.

struct Payment {
    payee: string,
    amount: money
}

struct Ledger {
    balances: Map[string, money],
    exempt: [string]
}

// A place is lent where a parameter wants `&T`, and a built-in may be
// written as a method: `certs.contains(...)` is `contains(certs, ...)`.
is_exempt(p: &Payment, certs: &[string]) -> bool {
    return certs.contains(p.payee)
}

// A function without `-> type` returns nothing. Its call is a statement,
// and a bare `return` leaves it early.
post(balances: &mut Map[string, money], p: &Payment) {
    if sign(p.amount) == 0 {
        return
    }
    zero := money(0.00d, p.amount.currency())
    // The arguments are values of their own before `insert` runs, so one
    // of them may read the map that `insert` changes.
    balances.insert(p.payee, balances.get(p.payee).unwrap_or(zero) + p.amount)
}

// `for p in payments` over a borrow loops over the borrow, and `p`, a
// borrow of each payment, is lent on to `is_exempt` and `post`.
withhold(ledger: &mut Ledger, payments: &[Payment], rate: decimal) -> [money] {
    mut withheld: [money] := []
    for p in payments {
        post(&mut ledger.balances, p)
        if is_exempt(p, ledger.exempt) {
            continue
        }
        withheld.push(p.amount.mul(rate, Rounding.HalfUp))
    }
    return withheld
}

// A final `return` after every path has already returned is accepted.
band(amount: money) -> string {
    if amount.amount() >= 1000d {
        return "large"
    } else {
        return "small"
    }
    return "none"
}

// `&key` as an argument of a built-in that only reads it.
weigh(key: &[int]) -> int {
    mut total := 0
    for i in 0..len(&key) {
        total = total + key[i] * (i + 1)
    }
    return total
}

main {
    mut payments: [Payment] := []
    payments.push(Payment(payee: "ada", amount: money(1200.00d, "EUR")))
    payments.push(Payment(payee: "bob", amount: money(80.50d, "EUR")))
    payments.push(Payment(payee: "ada", amount: money(0.00d, "EUR")))
    payments.push(Payment(payee: "bob", amount: money(19.50d, "EUR")))
    mut ledger := Ledger(balances: {}, exempt: ["ada"])
    withheld := withhold(&mut ledger, payments, 0.15d)
    echo(withheld)
    echo(ledger.balances)
    echo(payments.len())
    for p in &payments {
        echo("{p.payee.upper()} {band(p.amount)}")
    }
    mut codes := "  eur, usd ,gbp ".trim().split(",")
    codes.push("chf")
    codes.sort()
    echo(codes.len())
    key := [3, 1, 2]
    echo(weigh(key))

    // Still refused, because these can go wrong:
    //   total := post(&mut ledger.balances, payments[0])  SFR-E0101: no value
    //   withhold(ledger, payments, 0.15d)                 SFR-E0008: write `&mut ledger`
    //   p := payments[0]                                  SFR-E0029: `&payments[0]` or a clone
    //   codes.push(codes)                                 SFR-E0008, and a move next to the loan
}
```

```console
$ sarfar run examples/friction.sfr
[EUR 12.08, EUR 2.93]
{"ada": EUR 1200.00, "bob": EUR 100.00}
4
ADA large
BOB small
ADA small
BOB small
4
11
```

Using the value of a function that returns nothing is the new `SFR-E0101`, and a `return` that disagrees with its function about a value the new `SFR-E0102`. [`no_value.sfr`](../scripts/readme-files/no_value.sfr):

```sfr
log(line: string) {
    echo("log: {line}")
}

main {
    log("start")
    done := log("end")
    echo(done)
}
```

```console
$ sarfar run no_value.sfr
error[SFR-E0101]: `log` returns nothing, so this call has no value
  --> no_value.sfr:7:13
  |
7 |     done := log("end")
  |             ^^^^^^^^^^
  |
  = expected type: a value
  = actual type: nothing
  = suggested fix: A function declared without `-> type` returns nothing, so its call is a statement on a line of its own. To use a result, declare one, `log(line: string) -> int { ... }` with the type it should return in place of `int`, and `return` a value on every path.
  = docs: docs/diagnostics.md#sfr-e0101
```

### Contracts

Since v0.74 a function, a method, or a trait method can carry `requires` and `ensures` clauses between its header and its body, and a struct `invariant` clauses after its fields. They are rules a reviewer writes next to the declaration, checked on every run: `requires` at every call, `ensures` at every `return` with `result` the returned value, and an invariant whenever a value of the struct is built or a field is assigned, through `&mut` too. A rule that does not hold stops the program with the new `SFR-E0105`; nothing turns the checks off. [`examples/contracts.sfr`](../examples/contracts.sfr):

```sfr
// Contracts (v0.74): rules a person writes next to a declaration, which the
// code under it cannot break. `requires` is checked when the function is
// called, `ensures` when it returns, and `invariant` whenever a value of
// the struct is built or one of its fields is assigned. A rule that does
// not hold stops the program (SFR-E0105); nothing turns the checks off.

// 1. Parts add up. However the body splits the bill, nobody can be handed
// a list that is a cent short or a cent over.
split_bill(total: money, people: int) -> [money]
    requires people > 0
    requires sign(total) >= 0
    ensures len(result) == people
    ensures sum(result) == total
{
    return split(total, people, Leftover.Spread)
}

// 2. A journal entry balances. A line is a debit or a credit, never both,
// and an entry whose debits and credits differ cannot exist.
struct Line {
    account: string,
    debit: money,
    credit: money
    invariant sign(debit) >= 0 && sign(credit) >= 0
    invariant sign(debit) == 0 || sign(credit) == 0
}

struct Entry {
    memo: string,
    lines: [Line]
    invariant len(lines) >= 2
    invariant sum(map(&lines, fn(l) { l.debit })) == sum(map(&lines, fn(l) { l.credit }))
}

debit(account: string, amount: money) -> Line
    requires sign(amount) > 0
{
    return Line(account: account, debit: amount, credit: amount - amount)
}

credit(account: string, amount: money) -> Line
    requires sign(amount) > 0
{
    return Line(account: account, debit: amount - amount, credit: amount)
}

// A sale with VAT: one debit, two credits.
sale(gross: money, vat_percent: decimal) -> Entry
    requires sign(gross) > 0
    requires vat_percent >= 0d
    ensures len(result.lines) == 3
{
    vat := prorate(gross, vat_percent, 100d + vat_percent, Rounding.HalfUp)
    lines := [debit("receivables", gross), credit("revenue", gross - vat), credit("vat payable", vat)]
    return Entry(memo: "sale", lines: lines)
}

// 3. A schedule ends at zero. Every month pays the same, the last month
// pays what is left, and the payments add up to the loan.
struct Month {
    number: int,
    paid: money,
    balance: money
    invariant sign(paid) > 0 && sign(balance) >= 0
}

pay_down(loan: money, monthly: money) -> [Month]
    requires sign(loan) > 0 && sign(monthly) > 0
    ensures len(result) > 0
    ensures sign(result[len(result) - 1].balance) == 0
    ensures sum(map(&result, fn(m) { m.paid })) == loan
{
    mut months: [Month] := []
    mut balance := loan
    while sign(balance) > 0 {
        paid := min(monthly, balance)
        balance = balance - paid
        number := len(months) + 1
        push(&mut months, Month(number: number, paid: paid, balance: balance))
    }
    return months
}

// A contract also holds through `&mut`: the balance never goes below zero,
// whoever writes it.
struct Account {
    owner: string,
    balance: money
    invariant sign(balance) >= 0
}

withdraw(account: &mut Account, amount: money) -> money
    requires sign(amount) > 0
    requires amount <= account.balance
    ensures result == account.balance
{
    account.balance = account.balance - amount
    return account.balance
}

main {
    echo(split_bill(money(100d, "EUR"), 3))
    entry := sale(money(119d, "EUR"), 19d)
    for line in &entry.lines {
        echo("{line.account}: {line.debit} / {line.credit}")
    }
    for month in pay_down(money(1000d, "EUR"), money(300d, "EUR")) {
        echo("month {month.number}: paid {month.paid}, still owed {month.balance}")
    }
    mut account := Account(owner: "ada", balance: money(50d, "EUR"))
    echo(withdraw(&mut account, money(20d, "EUR")))
    echo(account)
}
```

```console
$ sarfar run examples/contracts.sfr
[EUR 33.34, EUR 33.33, EUR 33.33]
receivables: EUR 119.00 / EUR 0.00
revenue: EUR 0.00 / EUR 100.00
vat payable: EUR 0.00 / EUR 19.00
month 1: paid EUR 300.00, still owed EUR 700.00
month 2: paid EUR 300.00, still owed EUR 400.00
month 3: paid EUR 300.00, still owed EUR 100.00
month 4: paid EUR 100.00, still owed EUR 0.00
EUR 30.00
Account(owner: "ada", balance: EUR 30.00)
```

A body that breaks a rule stops at the `return`, before the caller gets the wrong value, and the message prints the value of every name in the rule. [`examples/errors/broken-contract.sfr`](../examples/errors/broken-contract.sfr):

```sfr
// `sarfar run` stops at the `return` with SFR-E0105: three parts of 33.33
// are a cent short of 100.00, and the `ensures` clause says they add up.
split_bill(total: money, people: int) -> [money]
    requires people > 0
    ensures len(result) == people
    ensures sum(result) == total
{
    each := div(total, people, Rounding.Down)
    mut parts: [money] := []
    for i in 0..people {
        push(&mut parts, each)
    }
    return parts
}

main {
    echo("splitting")
    echo(split_bill(money(100d, "EUR"), 3))
}
```

```console
$ sarfar run examples/errors/broken-contract.sfr
splitting
error[SFR-E0105]: contract broken: `split_bill` returned a value that does not meet `ensures sum(result) == total` (line 6): result = [EUR 33.33, EUR 33.33, EUR 33.33], total = EUR 100.00
  --> examples/errors/broken-contract.sfr:13:5
   |
13 |     return parts
   |     ^^^^^^^^^^^^
   |
   = suggested fix: Change the body of `split_bill` so that `sum(result) == total` holds for the value returned here. The rule is part of the declaration: do not change it to make the body pass.
   = docs: docs/diagnostics.md#sfr-e0105
```

A clause only reads: one that assigns, lends as `&mut`, moves a parameter or `result`, prints, or calls a function value it was handed is the new `SFR-E0106` before anything runs. Built-ins work in a clause as in a body, as methods too (`ensures result.sum() == total`, v0.72), and with dates (`invariant days_between(start, end) >= 0`, v0.73); a function without `-> type` (v0.72) may have a `requires`, and an `ensures` about its parameters that is checked wherever it ends. So that a rule means what it says, the names of the built-in and prelude functions are reserved: no file declares a `sum`, `sign`, `len`, `date`, or `map` of its own. [`own_sum.sfr`](../scripts/readme-files/own_sum.sfr):

```sfr
// Since v0.74 no file declares a function named like a built-in or a
// prelude function, so `sum` in a clause always means the built-in.
sum(xs: [money]) -> money {
    return xs[0]
}

main {
    echo(sum([money(1d, "EUR"), money(2d, "EUR")]))
}
```

```console
$ sarfar check own_sum.sfr
error[SFR-E0007]: `sum` is a built-in function, and a program cannot declare a function of that name
  --> own_sum.sfr:3:1
  |
3 | sum(xs: [money]) -> money {
  | ^^^
  |
  = suggested fix: `sum(xs: [int]) -> int` (and for other types) is built in: remove this function and call it. If yours does something else, give it a name of its own, for example `sum_of`, here and in every call. A local, a parameter, a field, or a method may be named `sum`.
  = docs: docs/diagnostics.md#sfr-e0007
```

A local, a parameter, a field, or a method may still have such a name. Contracts are checked while the program runs, not proved before it: [docs/contracts.md](contracts.md) says how to choose rules for accounting code and what a reviewer must still read besides the clause.

### The currency in the type

Since v0.75 `money[EUR]` is the type of an amount that is always in euros, and plain `money` stays an amount whose currency is known only while the program runs. The code is one of the currency table. `money(d, "EUR")` with a literal code is `money[EUR]`; `mul`, `div`, `prorate`, `round_to`, `sum`, `split`, `-`, and the others keep the code of their amount, and `convert` with a literal target has the target's. `money[EUR]` goes anywhere plain `money` goes. [`examples/currency_types.sfr`](../examples/currency_types.sfr):

```sfr
// The currency in the type (v0.75). `money[EUR]` is an amount that is always
// in euros; plain `money` is an amount whose currency is known only while the
// program runs. Declare `money[EUR]` wherever the currency is known when the
// code is written, and plain `money` for data that arrives while it runs.

// A marketplace pays its sellers in euros. The declarations say so: nothing
// under them can be handed, or hand back, an amount in another currency.
struct Sale {
    seller: string,
    gross: money[EUR]
}

struct Payout {
    seller: string,
    fee: money[EUR],
    net: money[EUR]
}

payout(sale: &Sale, fee_rate: decimal) -> Payout
    ensures result.fee + result.net == sale.gross
{
    // `mul` keeps the currency of its amount, and so does `-`: no check is
    // needed, since nothing here can be anything but euros.
    fee := mul(sale.gross, fee_rate, Rounding.HalfUp)
    return Payout(seller: sale.seller, fee: fee, net: sale.gross - fee)
}

total_net(payouts: &[Payout]) -> money[EUR] {
    mut total: money[EUR] := money(0d, "EUR")
    for p in payouts {
        total = total + p.net
    }
    return total
}

// Data from outside has no currency in its type: `parse_money` reads the code
// from the text. The amount is checked where it enters the `money[EUR]`
// field, before any arithmetic; dollars are converted first, with a rate the
// caller supplies, and any other currency is refused.
sale_from(seller: string, text: string, usd_per_eur: decimal) -> Result[Sale, string] {
    amount := parse_money(text)?
    code := currency(amount)
    if code == "EUR" {
        return Result.Ok(value: Sale(seller: seller, gross: amount))
    }
    if code == "USD" {
        euros := convert_div(amount, "EUR", usd_per_eur, Rounding.HalfUp)
        return Result.Ok(value: Sale(seller: seller, gross: euros))
    }
    return Result.Err(error: "no rate for {code}")
}

main {
    rate := 1.0850d
    mut payouts: [Payout] := []
    lines := ["ada|EUR 250.00", "grace|USD 108.50", "alan|EUR 99.99", "kurt|GBP 5.00"]
    for line in &lines {
        parts := split(line, "|")
        match sale_from(parts[0], parts[1], rate) {
            Ok(value) {
                p := payout(&value, 0.12d)
                echo("{p.seller}: fee {p.fee}, net {p.net}")
                payouts.push(p)
            }
            Err(error) {
                echo("refused: {error}")
            }
        }
    }
    echo("to pay out: {total_net(&payouts)}")

    // Amounts in several currencies are plain `money`: a list of balances.
    balances := [money(10d, "EUR"), money(1200d, "JPY"), money(7.5d, "USD")]
    for b in &balances {
        echo("{currency(b)}: {amount(b)}")
    }
}
```

```console
$ sarfar run examples/currency_types.sfr
ada: fee EUR 30.00, net EUR 220.00
grace: fee EUR 12.00, net EUR 88.00
alan: fee EUR 12.00, net EUR 87.99
refused: no rate for GBP
to pay out: EUR 395.99
EUR: 10.00
JPY: 1200
USD: 7.50
```

Two amounts whose types name different currencies in one operation, or one passed, returned, stored, or assigned where the other is wanted, are the new `SFR-E0107`, before the program runs. The fix converts with a rate you supply, written as a placeholder that is no expression, so a pasted fix cannot pick up a variable. [`examples/errors/two-currencies.sfr`](../examples/errors/two-currencies.sfr):

```sfr
// Two currencies that the types name do not compile (SFR-E0107): the fee is in dollars and the function works in euros.
payout(gross: money[EUR], fee: money[EUR]) -> money[EUR] {
    return gross - fee
}

main {
    fee := money(2.50d, "USD")
    echo(payout(money(100d, "EUR"), fee))
}
```

```console
$ sarfar run examples/errors/two-currencies.sfr
error[SFR-E0107]: wrong currency: parameter `fee` of `payout` is `money[EUR]`, found `money[USD]`
  --> examples/errors/two-currencies.sfr:8:37
  |
8 |     echo(payout(money(100d, "EUR"), fee))
  |                                     ^^^
  |
  = expected type: money[EUR]
  = actual type: money[USD]
  = suggested fix: SARFAR never converts on its own. Convert the amount with a rate you supply: `convert(fee, "EUR", <EUR for 1 USD>, Rounding.HalfUp)` multiplies by the rate (how many EUR one USD buys), and `convert_div(fee, "EUR", <USD for 1 EUR>, Rounding.HalfUp)` divides by it (how many USD one EUR costs). If parameter `fee` of `payout` is meant to hold any currency, declare it `fee: money`.
  = docs: docs/diagnostics.md#sfr-e0107
```

Plain `money` that enters a `money[EUR]` place (a parameter, a result, a field, a typed local, an element) is checked at that point while the program runs, before any arithmetic: the new `SFR-E0108`. [`examples/errors/wrong-currency.sfr`](../examples/errors/wrong-currency.sfr):

```sfr
// An amount read while the program runs enters a `money[EUR]` place in dollars: the program stops there with SFR-E0108, before any arithmetic.
payout(gross: money[EUR], fee: money[EUR]) -> money[EUR] {
    return gross - fee
}

main {
    echo(payout(money(100d, "EUR"), money(2.50d, "EUR")))
    fee := parse_money("USD 2.50")?
    echo(payout(money(100d, "EUR"), fee))
}
```

```console
$ sarfar run examples/errors/wrong-currency.sfr
EUR 97.50
error[SFR-E0108]: wrong currency: parameter `fee` of `payout` is `money[EUR]`, and this amount is in `USD`
  --> examples/errors/wrong-currency.sfr:9:37
  |
9 |     echo(payout(money(100d, "EUR"), fee))
  |                                     ^^^
  |
  = suggested fix: SARFAR never converts on its own. Convert the amount before it gets here, with a rate you supply: `convert(fee, "EUR", <EUR for 1 USD>, Rounding.HalfUp)` multiplies by the rate (how many EUR one USD buys), and `convert_div(fee, "EUR", <USD for 1 EUR>, Rounding.HalfUp)` divides by it (how many USD one EUR costs). Or refuse the record where it is read. If parameter `fee` of `payout` is meant to hold any currency, declare it `fee: money`.
  = docs: docs/diagnostics.md#sfr-e0108
```

A `&mut` loan and a function type keep the currency exactly (`SFR-E0008`). Which money type to write, and the rules, are in "The currency in the type" in [docs/types.md](types.md).

### Secret values

Since v0.76 a person marks a value as secret in a declaration, `account: secret[string]`, and no code can show it by accident: `echo`, `print`, `to_string`, interpolation, `+` with a string, `write_file`, `panic`, every built-in that reads text or numbers, ordered comparisons, and arithmetic on a value that holds a secret do not compile (`SFR-E0117`). `secret(v)` makes one, `env_secret(name)` reads an environment variable as one, `==` and `!=` compare two, `mask(s, 4)` shows `****` and the last 4 characters, and `redact(v)` shows a value with each secret in it as `<secret>`. [`examples/secrets.sfr`](../examples/secrets.sfr):

```sfr
// Secret values (v0.76). An account number is a `secret[string]`: no `echo`,
// interpolation, text built-in, comparison of order, or write can show it, so
// code that prints to debug or builds a message out of whatever is at hand
// does not compile. `mask(s, 4)` shows `****` and the last 4 characters,
// `redact(v)` shows a value with each secret in it written `<secret>`, and
// `==` finds the same account without reading either. The one way out is
// `reveal(s)`, which a file must declare with `@allow(reveal)`; this one
// does not, so it cannot disclose an account, whatever its code does.
//
// Here the accounts are written in the source to keep the example short. A
// real program reads them, from a file or with `env_secret(name)`, and wraps
// them with `secret(...)` where they are read.

struct Payment {
    customer: string,
    account: secret[string],
    amount: money[EUR]
}

struct Total {
    customer: string,
    account: secret[string],
    total: money[EUR]
}

// The payments of each customer added up, in the order the customers first
// appear.
totals(payments: &[Payment]) -> [Total] {
    mut out: [Total] := []
    for p in payments {
        mut found := false
        for i in 0..len(out) {
            if out[i].customer == p.customer {
                out[i].total = out[i].total + p.amount
                found = true
            }
        }
        if !found {
            out.push(Total(customer: p.customer, account: p.account, total: p.amount))
        }
    }
    return out
}

main {
    mut payments: [Payment] := []
    payments.push(Payment(customer: "ACME", account: secret("DE89370400440532013000"), amount: money(1200d, "EUR")))
    payments.push(Payment(customer: "Bolt", account: secret("FR7630006000011234567890189"), amount: money(80.50d, "EUR")))
    payments.push(Payment(customer: "ACME", account: secret("DE89370400440532013000"), amount: money(300d, "EUR")))
    for t in totals(&payments) {
        echo("{t.customer} {mask(t.account, 4)} {t.total}")
    }
    // The same account, found without reading it.
    echo(payments[0].account == payments[2].account)
    echo(redact(payments[1]))
}
```

```console
$ sarfar run examples/secrets.sfr
ACME ****3000 EUR 1500.00
Bolt ****0189 EUR 80.50
true
Payment(customer: "Bolt", account: <secret>, amount: EUR 80.50)
```

Showing it is a compile error whose fix names the call to write in its place, first `redact`, which runs for every value, then `mask(..., 4)` for a value of 8 characters or more, then `reveal`. [`examples/errors/secret-shown.sfr`](../examples/errors/secret-shown.sfr):

```sfr
// `echo` of a struct that holds a secret does not compile (SFR-E0117): the
// fix writes `redact(p)`, which shows the account as `<secret>`, or
// `mask(p.account, 4)` for the account alone.

struct Payment {
    customer: string,
    account: secret[string]
}

main {
    p := Payment(customer: "ACME", account: secret("DE89370400440532013000"))
    echo("paying {p.customer} on {p.account}")
    echo(p)
}
```

```console
$ sarfar run examples/errors/secret-shown.sfr
error[SFR-E0117]: interpolation would show the secret value `p.account` of type `secret[string]`
  --> examples/errors/secret-shown.sfr:12:35
   |
12 |     echo("paying {p.customer} on {p.account}")
   |                                   ^^^^^^^^^
   |
   = expected type: a value without a secret
   = actual type: secret[string]
   = suggested fix: Write `redact(p.account)` in place of `p.account`: it shows `<secret>`, for any value. For a value of 8 characters or more, write `mask(p.account, 4)` in place of `p.account`: it shows `****` and its last 4, and stops the program for a shorter one. To show the whole value, write `reveal(p.account)` in place of `p.account` and declare `@allow(reveal)` at the top of this file, where a reviewer reads it.
   = docs: docs/diagnostics.md#sfr-e0117

error[SFR-E0117]: `echo` would show `p` of type `Payment`, which holds a secret
  --> examples/errors/secret-shown.sfr:13:10
   |
13 |     echo(p)
   |          ^
   |
   = expected type: a value without a secret
   = actual type: Payment
   = suggested fix: Write `redact(p)` in place of `p`: it shows the value with each secret in it written `<secret>`, for any value. To show a secret in it whole, take that secret out with `reveal(...)` and declare `@allow(reveal)` at the top of this file, where a reviewer reads it.
   = docs: docs/diagnostics.md#sfr-e0117
```

The one way out is `reveal(s)`, and a file that calls it declares `@allow(reveal)` at its top, so a reviewer sees from the first lines of a file whether it can disclose anything (`SFR-E0118` without it). `sarfar check` lists the declaration:

```sfr
@allow(reveal)

// The one place this program sends an account in full: the line of the
// bank's transfer file. Everything else shows it masked.
struct Payment {
    customer: string,
    iban: secret[string],
    amount: money[EUR]
}

transfer_line(p: &Payment) -> string {
    return "{p.customer};{reveal(p.iban)};{p.amount}"
}

main {
    p := Payment(customer: "ACME", iban: secret("DE89370400440532013000"), amount: money(1200d, "EUR"))
    echo("paying {p.customer} on {mask(p.iban, 4)}")
    echo(transfer_line(&p))
}
```

```console
$ sarfar run transfer.sfr
paying ACME on ****3000
ACME;DE89370400440532013000;EUR 1200.00
$ sarfar check transfer.sfr
transfer.sfr:1:1: @allow(reveal) needs no grant: this file may show secret values with `reveal`
```

This stops disclosure by accident, through display and writing. It is not information-flow control: `==` answers a plain `bool`, so a program written to find a secret out by comparing it with guesses can. The rules, the table of every built-in, and what is and is not claimed are in [docs/secrets.md](secrets.md).

### Typed JSON

Since v0.77 a program reads and writes JSON, the form in which an ERP or a banking system hands it invoices, payments, and statements. A document is decoded into a declared type, never into a "JSON value": `Invoice.from_json(text)` for a struct or an enum, and `from_json(text)` for a list, a map, or a tuple, whose type is written on the place the result goes (`lines: [Line] := from_json(text)?`). Both return a `Result`. Decoding is strict and exact: an unknown field, a missing field, a key written twice, a value of another kind (`"12"` for an `int`, `1.0` for an `int`), an amount finer than a cent or in another currency than the type names, and a day the calendar does not have are an `Err` that names the place; a `decimal` and an amount are read from the digits of the document and never pass through a float; and a struct's `invariant` holds for what is decoded, or the decode is an `Err`. `to_json(v)` writes a value as one fixed line, with decimals and amounts as strings, and what it writes decodes to an equal value. [`examples/json_invoice.sfr`](../examples/json_invoice.sfr) reads an invoice from a file and writes its totals and the VAT of each rate:

```sfr
// Typed JSON (v0.77): an invoice file in, its totals and the VAT of each
// rate out, both JSON. See docs/json.md.
//
//     sarfar run --allow-read=examples/data examples/json_invoice.sfr -- examples/data/invoice.json
//
// The file is decoded straight into `Invoice`. Nothing is converted,
// defaulted, rounded, or ignored on the way: a field the type does not
// declare, an amount finer than a cent or in another currency, a day the
// calendar does not have, or a line that breaks its `invariant` makes the
// whole decode an `Err` that names the place, as examples/data/invoice-wrong.json
// shows. What is written is decoded again by `Report.from_json` to the
// same value.

@allow(read: "data/")

struct Line {
    description: string,
    quantity: decimal,
    unit_price: money[EUR],
    vat_rate: decimal
    invariant quantity > 0d
    invariant vat_rate >= 0d && vat_rate < 1d
}

struct Invoice {
    number: string,
    issued: date,
    due: Option[date],
    customer: string,
    lines: [Line],
    notes: [string] := []
    invariant len(lines) > 0
}

struct RateTotal {
    rate: decimal,
    net: money[EUR],
    vat: money[EUR]
}

struct Report {
    invoice: string,
    net: money[EUR],
    vat: money[EUR],
    gross: money[EUR],
    by_rate: [RateTotal]
    invariant net + vat == gross
}

// The net amount of each VAT rate, in the order the rates first appear.
// A line's net is its price times its quantity, rounded once to the cent.
net_by_rate(lines: &[Line]) -> [RateTotal]
    ensures len(result) <= len(lines)
{
    mut totals: [RateTotal] := []
    for line in lines {
        rate := line.vat_rate
        net := mul(line.unit_price, line.quantity, Rounding.HalfUp)
        match position(&totals, fn(t) { t.rate == rate }) {
            Some(value) {
                totals[value].net = totals[value].net + net
            }
            None {
                totals.push(RateTotal(rate: rate, net: net, vat: money(0d, "EUR")))
            }
        }
    }
    return totals
}

// The VAT of a rate is computed on the net total of that rate, rounded
// once, not line by line.
report(invoice: &Invoice) -> Report
    ensures sum(map(&result.by_rate, fn(t) { t.net }), money(0d, "EUR")) == result.net
    ensures sum(map(&result.by_rate, fn(t) { t.vat }), money(0d, "EUR")) == result.vat
{
    mut by_rate := net_by_rate(&invoice.lines)
    mut net := money(0d, "EUR")
    mut vat := money(0d, "EUR")
    for total in &mut by_rate {
        total.vat = mul(total.net, total.rate, Rounding.HalfUp)
        net = net + total.net
        vat = vat + total.vat
    }
    return Report(invoice: invoice.number, net: net, vat: vat, gross: net + vat, by_rate: by_rate)
}

// One file: the report of its invoice, or why it is no invoice.
process(path: string) -> Result[Report, string] {
    text := read_file(path)?
    invoice := Invoice.from_json(text)?
    return Result.Ok(value: report(&invoice))
}

main {
    for path in args() {
        result := process(path)
        echo(to_json(result))
        // What was written reads back as the same value.
        back: Result[Result[Report, string], string] := Result.from_json(to_json(result))
        assert_eq(back, Result.Ok(value: result))
    }
}
```

```console
$ cat examples/data/invoice.json
{
  "number": "2026-0412",
  "issued": "2026-12-15",
  "due": "2027-01-14",
  "customer": "Meyer & Söhne GmbH",
  "lines": [
    {"description": "Consulting, 12.5 hours", "quantity": "12.5", "unit_price": {"amount": "120.00", "currency": "EUR"}, "vat_rate": "0.19"},
    {"description": "Travel", "quantity": 1, "unit_price": {"amount": "84.03", "currency": "EUR"}, "vat_rate": "0.19"},
    {"description": "Handbook, printed", "quantity": 3, "unit_price": {"amount": "19.99", "currency": "EUR"}, "vat_rate": "0.07"}
  ]
}
$ sarfar run --allow-read=examples/data examples/json_invoice.sfr -- examples/data/invoice.json examples/data/invoice-wrong.json
{"Ok":{"value":{"invoice":"2026-0412","net":{"amount":"1644.00","currency":"EUR"},"vat":{"amount":"305.17","currency":"EUR"},"gross":{"amount":"1949.17","currency":"EUR"},"by_rate":[{"rate":"0.19","net":{"amount":"1584.03","currency":"EUR"},"vat":{"amount":"300.97","currency":"EUR"}},{"rate":"0.07","net":{"amount":"59.97","currency":"EUR"},"vat":{"amount":"4.20","currency":"EUR"}}]}}}
{"Err":{"error":"$.lines[0].unit_price.amount: the amount 119.999 is finer than the minor unit of EUR, which has 2 decimal places: nothing is rounded (line 6, column 75)"}}
```

The second file has a unit price of `119.999` euros. No cent holds that, and nothing is rounded: the decode is an `Err` with the path of the amount and its line and column in the file, and the program goes on to the next file. The amounts in what is written are strings, `"1644.00"`, so a reader that turns every JSON number into a binary float cannot damage them; `to_json_numbers(v)` writes them as numbers for a system that requires that.

A field declared `secret[T]` is read as a `T` and is a secret from the moment it is decoded. It can be compared and masked, a value that holds it is never written by `to_json` (`SFR-E0117`), and when the document is wrong where the secret stands, the error shows `<secret>` and nothing of the document:

```sfr
// A payment arrives as JSON. The account is declared a secret, so it is
// one from the moment it is decoded: it can be compared and masked, never
// shown or written back by accident.

struct Payment {
    customer: string,
    account: secret[string],
    amount: money[EUR]
    invariant sign(amount) > 0
}

struct Receipt {
    customer: string,
    account: string,
    amount: money[EUR]
}

main {
    for path in args() {
        match Payment.from_json(read_file(path)?) {
            Ok(value) {
                echo(redact(value))
                echo(to_json(Receipt(customer: value.customer, account: mask(value.account, 4), amount: value.amount)))
            }
            Err(error) {
                echo(error)
            }
        }
    }
}
```

```console
$ cat payment.json
{"customer": "ACME", "account": "DE89370400440532013000", "amount": {"amount": "80.50", "currency": "EUR"}}
$ sarfar run --allow-read payment.sfr -- payment.json payment-wrong.json
Payment(customer: "ACME", account: <secret>, amount: EUR 80.50)
{"customer":"ACME","account":"****3000","amount":{"amount":"80.50","currency":"EUR"}}
$.account: expected a string, found <secret>: this value is read as a secret, and nothing of it is shown (line 1, column 33)
```

A type that JSON cannot carry is refused before the program runs, and the fix writes out what to declare instead. [`examples/errors/json-not-data.sfr`](../examples/errors/json-not-data.sfr):

```sfr
// SFR-E0114 (v0.77): a type that JSON cannot carry. A `Job` holds a
// function, and a document holds data, never code, so neither `from_json`
// nor `to_json` takes the type. The fix writes out the struct to declare
// without the field. See docs/json.md.

struct Job {
    name: string,
    retries: int,
    run: fn(int) -> int
}

main {
    job := Job.from_json("\{\"name\": \"nightly\", \"retries\": 3\}")?
    echo(job.run(1))
}
```

```console
$ sarfar check examples/errors/json-not-data.sfr
error[SFR-E0114]: `Job` cannot be read from JSON: field `run` of `Job` is a function, `fn(int) -> int`
  --> examples/errors/json-not-data.sfr:13:12
   |
13 |     job := Job.from_json("\{\"name\": \"nightly\", \"retries\": 3\}")?
   |            ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
   |
   = expected type: a type made of data
   = actual type: fn(int) -> int
   = suggested fix: JSON carries data, never code. Keep the field out of the type that is read: declare `struct JobData { name: string, retries: int }`, decode that, `data := JobData.from_json(text)?`, and build the value from it, `Job(name: data.name, retries: data.retries, run: <function>)`.
   = docs: docs/diagnostics.md#sfr-e0114
```

Nothing a program declares can be named `from_json`, `to_json`, or `to_json_numbers` (`SFR-E0007`), so these calls mean the built-in wherever they are written. Every rule, the error format, what a consumer must know (an `int` is a JSON number, which a float parser damages above 2^53), and the text an AI model is given are in [docs/json.md](json.md).

### Calling a function

Since v0.78 a host system calls a rule instead of running a program: an ERP asks for the VAT of a net amount, or for a payment applied to open invoices. A person marks the function a host may call with `@entry`; nothing else can be called. `sarfar call FILE FUNCTION --args JSON` (and the MCP tool `sarfar_call`) decodes one JSON object, a key for each parameter, into the declared parameter types by the rules of typed JSON, checks the function's `requires` on the decoded values, calls it, checks its `ensures`, and prints the result with `to_json`, alone on standard output. The arguments are data, never source text, and nothing of the function runs on arguments that are wrong. [`examples/calling.sfr`](../examples/calling.sfr):

```sfr
// Rules a host system calls (docs/calling.md): an ERP passes the arguments
// as one JSON object and reads the result as JSON.
//
//   sarfar call examples/calling.sfr vat --args '{"net": {"amount": "100.00", "currency": "EUR"}, "rate": "0.19"}'
//   sarfar call examples/calling.sfr --list
//
// The arguments are decoded into the declared types before any code runs:
// an amount in dollars, half a cent, or an invoice with nothing open is
// refused (SFR-E0122), and so are arguments that break a `requires`.

struct Invoice {
    number: string,
    open: money[EUR]
    invariant sign(open) > 0
}

struct Allocation {
    number: string,
    paid: money[EUR]
}

struct Applied {
    allocations: [Allocation],
    unapplied: money[EUR]
}

// The VAT of a net amount, rounded half up to the cent.
@entry
vat(net: money[EUR], rate: decimal) -> money[EUR]
    requires rate >= 0d && rate <= 1d
    ensures sign(result) == sign(net) || sign(result) == 0
{
    return mul(net, rate, Rounding.HalfUp)
}

// A payment applied to open invoices in the order given; what is left
// over is returned as unapplied, never dropped.
@entry
apply_payment(payment: money[EUR], invoices: [Invoice]) -> Applied
    requires sign(payment) > 0
    requires len(invoices) > 0
    ensures result.unapplied + paid_total(&result.allocations) == payment
{
    mut left := payment
    mut out: [Allocation] := []
    for invoice in &invoices {
        paid := min(left, invoice.open)
        if sign(paid) > 0 {
            push(&mut out, Allocation(number: invoice.number, paid: paid))
        }
        left = left - paid
    }
    return Applied(allocations: out, unapplied: left)
}

paid_total(allocations: &[Allocation]) -> money[EUR] {
    mut total := money(0d, "EUR")
    for a in allocations {
        total = total + a.paid
    }
    return total
}

// The last four characters of an account a host passes: the account is a
// secret inside the function, so no code here can print it whole.
@entry
account_tail(account: secret[string]) -> string {
    return mask(account, 4)
}
```

A good call prints the result:

```console
$ sarfar call examples/calling.sfr vat --args '{"net": {"amount": "100.00", "currency": "EUR"}, "rate": "0.19"}'
{"amount":"19.00","currency":"EUR"}
```

An amount in another currency than the parameter's type names is refused before any code runs. The refusal is the caller's fault: `SFR-E0122`, category `call`, exit code 5. The path starts at the object, so `$.net` is the parameter `net`:

```console
$ sarfar call examples/calling.sfr vat --args '{"net": {"amount": "100.00", "currency": "USD"}, "rate": "0.19"}'
error[SFR-E0122]: the arguments of `vat` are refused: $.net.currency: expected an amount in EUR, found one in USD: nothing is converted (line 1, column 42)
  --> examples/calling.sfr:29:5
   |
29 | vat(net: money[EUR], rate: decimal) -> money[EUR]
   |     ^^^^^^^^^^^^^^^
   |
   = expected type: money[EUR]
   = suggested fix: Pass one JSON object with one key for each parameter of `vat` and nothing else, each value as `from_json` reads its type (docs/json.md): `{"net": <money[EUR]>, "rate": <decimal>}`. Nothing of `vat` ran.
   = docs: docs/diagnostics.md#sfr-e0122
```

A `requires` the arguments break is the caller's fault too, and names the rule and the values it read; an `ensures` the result breaks stays `SFR-E0105`, the program's:

```console
$ sarfar call examples/calling.sfr vat --args '{"net": {"amount": "100.00", "currency": "EUR"}, "rate": "1.5"}'
error[SFR-E0122]: the arguments of `vat` do not meet `requires rate >= 0d && rate <= 1d` (line 30): rate = 1.5
  --> examples/calling.sfr:30:5
   |
30 |     requires rate >= 0d && rate <= 1d
   |     ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
   |
   = suggested fix: Pass arguments for which `rate >= 0d && rate <= 1d` holds. The rule is part of the declaration of `vat` and is checked on every call before its body runs: nothing of `vat` ran.
   = docs: docs/diagnostics.md#sfr-e0122
```

A parameter declared `secret[string]` is decoded as a secret: the function can mask it, and no message shows it, also when the document is malformed where it stands:

```console
$ sarfar call examples/calling.sfr account_tail --args '{"account": "DE89370400440532013000"}'
"****3000"
```

```console
$ sarfar call examples/calling.sfr account_tail --args '{"account": DE89370400440532013000}'
error[SFR-E0122]: the arguments of `account_tail` are refused: $.account: expected a string, found <secret>: this value is read as a secret, and nothing of it is shown (line 1, column 13)
  --> examples/calling.sfr:67:14
   |
67 | account_tail(account: secret[string]) -> string {
   |              ^^^^^^^^^^^^^^^^^^^^^^^
   |
   = expected type: secret[string]
   = suggested fix: Pass one JSON object with one key for each parameter of `account_tail` and nothing else, each value as `from_json` reads its type (docs/json.md): `{"account": <secret[string]>}`. Nothing of `account_tail` ran.
   = docs: docs/diagnostics.md#sfr-e0122
```

`--list` (and the tool `sarfar_entries`, with JSON Schemas) says what may be called, under which rules, what a call can do outside the program, and (v0.94) what its author says of it in the `///` lines above it:

```console
$ sarfar call examples/calling.sfr --list
@entry vat(net: money[EUR], rate: decimal) -> money[EUR]
    requires rate >= 0d && rate <= 1d
    ensures sign(result) == sign(net) || sign(result) == 0
    what a call can do: nothing outside the program
    Author's note, not checked by SARFAR:
    | The VAT of a net amount, rounded half up to the cent.
@entry apply_payment(payment: money[EUR], invoices: [Invoice]) -> Applied
    requires sign(payment) > 0
    requires len(invoices) > 0
    ensures result.unapplied + paid_total(&result.allocations) == payment
    what a call can do: nothing outside the program
    Author's note, not checked by SARFAR:
    | A payment applied to open invoices in the order given; what is left
    | over is returned as unapplied, never dropped.
@entry account_tail(account: secret[string]) -> string
    what a call can do: nothing outside the program
    Author's note, not checked by SARFAR:
    | The last four characters of an account a host passes: the account is a
    | secret inside the function, so no code here can print it whole.
```

A function returning `Result` gives `{"Ok":{"value":...}}` or `{"Err":{"error":...}}`, and an `Err` exits with 4. The contract between a host and a file, the status of each outcome, and what is and is not guaranteed are in [docs/calling.md](calling.md).

### Limits, strict mode, and the audit log

Since v0.79 every way of running a program can bound it, and `--strict` always does: `--max-steps N` (`SFR-E0064`), `--max-memory BYTES` (`SFR-E0109`), `--max-output BYTES` (`SFR-E0110`), and `--max-source BYTES` (`SFR-E0046`) on `sarfar run`, `sarfar test`, and `sarfar call`, and `max_steps`, `max_memory`, `max_output`, and `max_source` on the MCP tools. These limits are a **deterministic counted model**: steps are interpreter operations, and memory is the interpreter's count of the program's values in a fixed model, never what the operating system reports. A program stops at the same operation on every machine, so a stop can be reproduced and written into a test; but the model bounds the process's real time and memory only as far as `security.md` measured it; the hard limits of a worker process, which enforce, are the next section (v0.80). A step limit stops a loop:

```console
$ sarfar run --max-steps 300 examples/leaderboard.sfr
error[SFR-E0064]: stopped after 300 interpreter steps; this loop or call may never end
  --> examples/leaderboard.sfr:13:5
   |
13 |     for name, total in &points {
   |     ^^^^^^^^^^^^^^^^^^^^^^^^^^^^
   |
   = suggested fix: Check that the loop's condition can become false, or that the recursion stops. If the work is only long, raise the limit: `sarfar run --max-steps 600` doubles it.
   = docs: docs/diagnostics.md#sfr-e0064
```

A memory limit stops the operation that would pass it, with the count and the limit:

```console
$ sarfar run --max-memory 2K examples/leaderboard.sfr
error[SFR-E0109]: the program's values would take 2482 bytes, over the memory limit of 2048 bytes
  --> examples/leaderboard.sfr:6:5
  |
6 |     for game in ["ada:3", "lin:5", "ada:4", "bob:1", "lin:2"] {
  |     ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
  |
  = suggested fix: Use less memory, or raise the limit: `sarfar run --max-memory 4096` doubles it.
  = docs: docs/diagnostics.md#sfr-e0109
```

`--strict` is for code somebody else wrote, an AI agent included. Every capability is declared in the file that uses it, `args()` and `read_line()` included, and the limits a run does not set default to 100,000,000 steps, 256 MiB of memory, 16 MiB of output, and 1 MiB of source. A program that reads a file without saying so does not start:

```console
$ sarfar run --strict examples/grep.sfr
error[SFR-E0075]: this file calls `read_file` without declaring `@allow(read)`
  --> examples/grep.sfr:8:17
  |
8 |         text := read_file(argv[1])?
  |                 ^^^^^^^^^
  |
  = suggested fix: Add `@allow(read: "dir/")` for the directory it uses, or `@allow(read)` for any directory the run grants, at the top of this file. Under `--strict` every file declares the access its own code uses.
  = docs: docs/diagnostics.md#sfr-e0075

error[SFR-E0075]: this file calls `read_line` without declaring `@allow(stdin)`
  --> examples/grep.sfr:13:15
   |
13 |         match read_line() {
   |               ^^^^^^^^^
   |
   = suggested fix: Add `@allow(stdin)`, at the top of this file. Under `--strict` every file declares the access its own code uses.
   = docs: docs/diagnostics.md#sfr-e0075

error[SFR-E0075]: this file calls `args` without declaring `@allow(args)`
  --> examples/grep.sfr:26:13
   |
26 |     argv := args()
   |             ^^^^
   |
   = suggested fix: Add `@allow(args)`, at the top of this file. Under `--strict` every file declares the access its own code uses.
   = docs: docs/diagnostics.md#sfr-e0075
```

`sarfar check --strict` lists for review what the program decides: its contracts, every rounding convention it chooses, every place money leaves exact arithmetic (a "doorway"), and the limits of a strict run:

```console
$ sarfar check --strict examples/audited_invoice.sfr
review (--strict):
examples/audited_invoice.sfr:11: struct `Line`
    examples/audited_invoice.sfr:14: invariant net >= money(0d, "EUR")
examples/audited_invoice.sfr:17: function `vat`
    examples/audited_invoice.sfr:18: requires rate >= 0d
    examples/audited_invoice.sfr:19: ensures result >= money(0d, "EUR")
examples/audited_invoice.sfr:21:27: chooses Rounding.HalfUp in vat
examples/audited_invoice.sfr:35:31: chooses Leftover.First in main
examples/audited_invoice.sfr:36:47: chooses Rounding.HalfEven in main
examples/audited_invoice.sfr:34:16: a money or decimal value leaves exact arithmetic through `interpolation` in main
examples/audited_invoice.sfr:34:27: a money or decimal value leaves exact arithmetic through `interpolation` in main
examples/audited_invoice.sfr:34:40: a money or decimal value leaves exact arithmetic through `interpolation` in main
examples/audited_invoice.sfr:38:31: a money or decimal value leaves exact arithmetic through `interpolation` in main
examples/audited_invoice.sfr:40:35: a money or decimal value leaves exact arithmetic through `interpolation` in main
5 doorways of exact arithmetic: what happens on the other side is the program's own arithmetic; ask for a reason for each
limits: --max-steps 100000000 --max-memory 268435456 --max-output 16777216 --max-source 1048576 --audit-max-records 100000 --audit-max-bytes 67108864
hard limits: --hard-memory 4563402752 --hard-seconds 160 --hard-wall-seconds 320 --hard-output 135266304
```

`--audit FILE` writes a JSON Lines log of every rounding with its exact unrounded value, every split, allocation, conversion, capability use, and contract check, written by the interpreter, out of the program's reach. `sarfar audit summarize` adds it up:

```console
$ sarfar run --strict --audit invoice.jsonl examples/audited_invoice.sfr && sarfar audit summarize invoice.jsonl
net EUR 1324.55, VAT EUR 251.66, total EUR 1576.21
a partner pays EUR 525.41
a partner pays EUR 525.40
a partner pays EUR 525.40
the first partner pays USD 569.70
audit seal: 181d659b3b915cf8c35e71991a0f8d60336571f87ff33f0fa8b57a02cd874ff3
8 records: 2 roundings (1 of them a conversion), 1 split, 0 allocations, 0 capability uses, 0 contract failures
status: finished
chain: intact, seal 181d659b3b915cf8c35e71991a0f8d60336571f87ff33f0fa8b57a02cd874ff3
roundings by rule:
  HalfEven: 1
  HalfUp: 1
rounding differences by currency (result minus exact):
  EUR: sum -0.0045 over 1 rounding; sum of sizes 0.0045
  USD: sum -0.002063 over 1 rounding; sum of sizes 0.002063
largest single difference: -0.0045 EUR at audited_invoice.sfr:21 in vat (`mul`, HalfUp)
```

A call of an `@entry` function takes the same limits, and decoding its arguments and encoding its result count against them; a limit met there is a stop of the program (exit 1), not a refusal of the caller's arguments (exit 5):

```console
$ sarfar call examples/calling.sfr vat --args '{"net": {"amount": "100.00", "currency": "EUR"}, "rate": "0.19"}' --max-steps 20
error[SFR-E0064]: stopped after 20 interpreter steps; this loop or call may never end, while checking `requires rate >= 0d && rate <= 1d` of `vat` (line 30 of the file that declares `vat`)
  --> examples/calling.sfr:29:1
   |
29 | vat(net: money[EUR], rate: decimal) -> money[EUR]
   | ^^^
   |
   = suggested fix: Check that the loop's condition can become false, or that the recursion stops. If the work is only long, raise the limit: `sarfar call --max-steps 40` doubles it.
   = docs: docs/diagnostics.md#sfr-e0064
```

The audit log of a call names the function and gives the length and SHA-256 of the arguments, and its `end` record those of the result, never their text, which may hold secrets:

```console
$ sarfar call examples/calling.sfr vat --args '{"net": {"amount": "100.00", "currency": "EUR"}, "rate": "0.19"}' --strict --audit vat.jsonl && head -1 vat.jsonl
{"amount":"19.00","currency":"EUR"}
audit seal: 4ea97f3806b0f2ff7b9f5876b644121bdeea816e4cb9a63e1a3beef0b5063d6a
{"record":"header","seq":1,"sarfar":"0.91.0","chain":"sha256-v1","files":[{"file":"calling.sfr","bytes":2072,"sha256":"4e11d7277d4e38f1447e146e94ff6958968697ae33d675219694940b1d41b8ab"}],"limits":{"max_steps":100000000,"max_memory":268435456,"max_output":16777216,"max_records":100000,"max_bytes":67108864,"max_source":1048576,"hard":{"hard_memory":4563402752,"hard_seconds":160,"hard_wall_seconds":320,"hard_output":135266304}},"strict":true,"access":{"read":null,"write":null,"env":null},"call":{"function":"vat","arguments":{"bytes":64,"sha256":"4e1867ecef693a76dade072d5bb7e0f7904d94968b3b7654a2c358a0d453f123"},"numbers":false},"hash":"851d731b78b6cc314eaed04ef3b91e9203bb5e459986bcb1cb25a280146d6664"}
```

The schema of the log and the review is [docs/audit.md](audit.md); what the limits do and do not guarantee, measured, is [docs/security.md](security.md).

### Hard limits and the worker process

The limits of the section above are counted by the interpreter, which makes a stop the same on every machine and lets a test pin it. Three reviews showed that a count is not a bound on the process: each round of fixes held for the programs it was written against, and another program still took gigabytes, or minutes in the checker. Since v0.80 a second layer holds whatever the count says. With `--strict`, or with one of four flags, a command does its work in a **worker**: `sarfar` starts itself again, the worker lowers its own limits before it reads the program, and the command you started only passes the worker's output on, watches the clock, and reports how the worker ended.

| Flag | Limit of the worker | Under `--strict`, when not given |
| --- | --- | --- |
| `--hard-memory BYTES` | memory (at least 128M) | 256 MiB + 4 × `--max-memory` + 3,072 × `--max-source`: 4,352 MiB |
| `--hard-seconds N` | CPU seconds | 60 + one per million steps: 160 for `run` and `call`, 560 for `test`, 60 for `check` |
| `--hard-wall-seconds N` | elapsed seconds | twice `--hard-seconds` |
| `--hard-output BYTES` | bytes of output passed on | 1 MiB + 8 × `--max-output`: 129 MiB |

`examples/errors/too-much-at-once.sfr` keeps a line for each of four million postings in memory where a running total would do. With memory enough it ends by itself; a worker with 128 MiB is stopped, and the command says so with one diagnostic and exit code 6:

```console
$ sarfar run --hard-memory 128M examples/errors/too-much-at-once.sfr
the fee is EUR 3.80
error[SFR-E0112]: the worker process of `sarfar run` passed the hard memory limit of 134217728 bytes and was stopped; this limit is enforced outside the interpreter's own count, and its work was not finished
  --> examples/errors/too-much-at-once.sfr:1:1
  |
  = suggested fix: Make the program and its source hold less at once: fewer or smaller values alive at the same time, less nesting, a shorter source. If it needs the memory, raise the limit: `--hard-memory 268435456`.
  = docs: docs/diagnostics.md#sfr-e0112
```


The diagnostic comes from the process that started the worker, not from the interpreter: the worker is gone, so it points at the file's first line, and nothing the worker had computed is reported. `SFR-E0112` names the limit that was passed and the flag to raise; `SFR-E0113` is a worker that died any other way (a crash inside SARFAR, a kill from outside). Under the worker's limit are the checker and the formatter too, not only the run.

`examples/errors/never-ends.sfr` is a posting loop whose balance never reaches its target. A CPU time limit of one second stops it (the wall clock is set far off here, so that the CPU limit is the one that is met on a busy machine too):

```console
$ sarfar run --hard-seconds 1 --hard-wall-seconds 60 examples/errors/never-ends.sfr
error[SFR-E0112]: the worker process of `sarfar run` used more than 1 second of CPU time, the hard limit, and the operating system stopped it; its work was not finished
  --> examples/errors/never-ends.sfr:1:1
  |
  = suggested fix: Check that every loop and every recursion ends, and that the source is not larger or more deeply nested than it needs to be. If the work is only long, raise the limit: `--hard-seconds 2`.
  = docs: docs/diagnostics.md#sfr-e0112
```


A hard limit is not where a program should end: the stop is real but not reproducible, since it depends on the machine and its load. Under `--strict` the counted limits are met first, and the same program stops at the same step everywhere:

```console
$ sarfar run --strict --max-steps 100000 examples/errors/never-ends.sfr
error[SFR-E0064]: stopped after 100000 interpreter steps; this loop or call may never end
  --> examples/errors/never-ends.sfr:18:11
   |
18 |     while balance != target {
   |           ^^^^^^^
   |
   = suggested fix: Check that the loop's condition can become false, or that the recursion stops. If the work is only long, raise the limit: `sarfar run --max-steps 200000` doubles it.
   = docs: docs/diagnostics.md#sfr-e0064
```


A worker that ends by itself gives the command its own output and exit code, byte for byte (also the 4 and 5 of `sarfar call`), and `--output json` prints either the worker's whole report or the report of the stop, never half of one.

**The audit log of a stopped run.** A worker that is killed cannot write how it ended, so the process that started it does: it cuts off a line the worker did not finish and appends one `aborted` record, which holds the reason and the diagnostic's id and nothing of the program's. `sarfar audit summarize` calls such a log incomplete and says why:

```console
$ sarfar run --hard-memory 128M --audit fees.jsonl examples/errors/too-much-at-once.sfr 2>/dev/null; tail -n 2 fees.jsonl; sarfar audit summarize fees.jsonl
the fee is EUR 3.80
{"record":"rounding","seq":2,"file":"too-much-at-once.sfr","line":13,"function":"main","builtin":"mul","rule":"HalfUp","named":true,"currency":"EUR","exact":"3.7981","result":"3.80","difference":"0.0019","hash":"363f4bc41e433498f6085bf6f179c1e9d864111c08c859d33ed61590443dfc00"}
{"record":"aborted","seq":3,"reason":"memory","diagnostic":"SFR-E0112","hash":"5c445b2949d4d711f87363b37b2f0d7df30c8ab3460a23b6da544801a66cc666"}
3 records: 1 rounding (0 of them conversions), 0 splits, 0 allocations, 0 capability uses, 0 contract failures
status: incomplete (SFR-E0112)
INCOMPLETE: the worker process passed its hard memory limit; the log ends where the run was stopped and has no totals
chain: intact, seal 5c445b2949d4d711f87363b37b2f0d7df30c8ab3460a23b6da544801a66cc666
roundings by rule:
  HalfUp: 1
rounding differences by currency (result minus exact):
  EUR: sum 0.0019 over 1 rounding; sum of sizes 0.0019
largest single difference: 0.0019 EUR at too-much-at-once.sfr:13 in main (`mul`, HalfUp)
```


**`sarfar mcp` answers after a stopped call.** The server reads no request itself: every request line goes as it came to a worker of its own, under limits that the person who starts the server sets (`sarfar mcp --hard-memory BYTES --hard-seconds N`; 4,352 MiB and 120 seconds by default) and no request can change. Here the server gives each worker 128 MiB; the second request is a program whose text doubles without end, under a counted limit set out of reach, and the third is answered as if nothing had happened:

```console
$ cat mcp-stopped.jsonl
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"readme","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"sarfar_run","arguments":{"source":"main {\n    mut ledger := \"0123456789abcdef\"\n    while true {\n        ledger = ledger + ledger\n    }\n}\n","max_memory":4294967296}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"sarfar_run","arguments":{"source":"main {\n    echo(\"still here\")\n}\n"}}}
$ sarfar mcp --hard-memory 128M < mcp-stopped.jsonl 2>/dev/null | tail -n 2
{"id":2,"jsonrpc":"2.0","result":{"content":[{"text":"{\"diagnostics\":[{\"actual_type\":null,\"category\":\"limit\",\"docs\":\"docs/diagnostics.md#sfr-e0112\",\"expected_type\":null,\"file\":\"<source>\",\"id\":\"SFR-E0112\",\"message\":\"the worker process of this request passed the hard memory limit of 134217728 bytes and was stopped; this limit is enforced outside the interpreter's own count, and its work was not finished\",\"severity\":\"error\",\"snippet\":\"\",\"span\":{\"end\":{\"column\":1,\"line\":1},\"start\":{\"column\":1,\"line\":1}},\"suggested_fix\":\"Make the program and its source hold less at once: fewer or smaller values alive at the same time, less nesting, a shorter source. If it needs the memory, ask the server's operator to raise the limit: `sarfar mcp --hard-memory 268435456`.\"}],\"exit_code\":6,\"ok\":false,\"stdout\":\"\"}","type":"text"}],"isError":true,"structuredContent":{"diagnostics":[{"actual_type":null,"category":"limit","docs":"docs/diagnostics.md#sfr-e0112","expected_type":null,"file":"<source>","id":"SFR-E0112","message":"the worker process of this request passed the hard memory limit of 134217728 bytes and was stopped; this limit is enforced outside the interpreter's own count, and its work was not finished","severity":"error","snippet":"","span":{"end":{"column":1,"line":1},"start":{"column":1,"line":1}},"suggested_fix":"Make the program and its source hold less at once: fewer or smaller values alive at the same time, less nesting, a shorter source. If it needs the memory, ask the server's operator to raise the limit: `sarfar mcp --hard-memory 268435456`."}],"exit_code":6,"ok":false,"stdout":""}}}
{"id":3,"jsonrpc":"2.0","result":{"content":[{"text":"{\"diagnostics\":[],\"exit_code\":0,\"ok\":true,\"stdout\":\"still here\\n\"}","type":"text"}],"isError":false,"structuredContent":{"diagnostics":[],"exit_code":0,"ok":true,"stdout":"still here\n"}}}
```


The stopped call is a tool result in the shape of `sarfar_run`, with `exit_code` 6 and the one diagnostic. The language server works the same way for each check and each request about a document, so a document that makes the checker run away costs one worker, not the editor's session.

What this is: a resource boundary and a crash boundary. What a worker reaches is another matter: that is decided by the capability checks and, on Linux since v0.88, by [the sandbox](#the-sandbox). On Linux the kernel enforces the memory and CPU limits; on macOS the kernel enforces CPU time and the worker's own allocator the memory limit; on Windows the allocator enforces memory and the supervisor's clock the time. The whole design, the guarantees, and what an operator adds are in [docs/security.md](security.md), "Two layers of limits".

### Fewer compile errors that protect nothing

Programs written by AI models kept failing to compile on a few shapes where no money was at risk. Since v0.81 those compile, or their error names the one line to write. The wrong program beside each is still refused. [`examples/helpers.sfr`](../examples/helpers.sfr) has them together:

```sfr
// Only reads `weights`, so it borrows them: `&[decimal]`.
spread(total: money[EUR], weights: &[decimal]) -> [money[EUR]] {
    return allocate(total, weights)
}

// `paid` is an `Option` of a copied type: read through the borrow.
open_amount(inv: &Invoice) -> money[EUR] {
    return inv.amount - inv.paid.unwrap_or(money(0d, "EUR"))
}

is_late(inv: &Invoice, today: date) -> bool {
    return match inv.due {
        Some(d) { d < today }        // the one field, `Some(value: d)`
        None { false }
    }
}

collect_late(numbers: &mut [string], invoices: &[Invoice], today: date) {
    for inv in invoices {
        if is_late(inv, today) {
            push(numbers, inv.number)    // already a `&mut` borrow
        }
    }
    sort(numbers)
}
```

```console
$ sarfar run examples/helpers.sfr
[EUR 18.75, EUR 31.25, EUR 50.00]
[EUR 1.87, EUR 3.12, EUR 5.00]
R-2: EUR 50.00 open
R-1: EUR 20.00 open
R-3: EUR 5.00 open
["R-1", "R-2"]
EUR 10.00
```

**The fix names the edit.** A list handed to a function by value moves, as always. When the function only reads it, the repair is its declaration, not a copy, and the error says so. The checker has tried that declaration, with every call of the function, before it names it:

```console
$ sarfar check examples/errors/moved-into-a-helper.sfr
error[SFR-E0028]: use of moved value `weights`
  --> examples/errors/moved-into-a-helper.sfr:8:38
  |
8 |     echo(spread(money(9.00d, "EUR"), weights))
  |                                      ^^^^^^^
  |
  = expected type: [decimal]
  = actual type: moved
  = suggested fix: `spread` only reads `weights`, so let it be borrowed: on line 1 write `spread(total: money[EUR], weights: &[decimal]) -> [money[EUR]]`. The calls stay as they are: each lends `weights`.
  = docs: docs/diagnostics.md#sfr-e0028
```

Where a borrow would not compile, the fix is the `clone` and the line it goes on. An assignment to a binding without `mut`, and `mut x = x`, name the declaration to write.

**`Some(d)` binds, it does not compare.** A name alone stands for the one field of a variant that has exactly one. A name that is taken already is refused, because the pattern would accept any value and read as a test for one, as in [`approved.sfr`](../scripts/readme-files/approved.sfr):

```console
$ sarfar check approved.sfr
error[SFR-E0043]: `approved` is a name in scope already: alone inside `Some(...)` it would bind any value, not test for the value of `approved`
  --> approved.sfr:3:14
  |
3 |         Some(approved) { "PAY" }
  |              ^^^^^^^^
  |
  = expected type: value
  = actual type: approved
  = suggested fix: To test for the value of `approved`, compare it in the arm's guard: `Some(value) if value == approved`. To bind the field under this name on purpose, hiding the other one: `Some(value: approved)`.
  = docs: docs/diagnostics.md#sfr-e0043
```

A variant with two or more fields, and a struct, still name each field. The rules are in [docs/grammar.md](grammar.md) ("A name alone for the one field") and [docs/memory-safety.md](memory-safety.md) ("Borrows passed on, and options read in place").

### An audit log that shows changes

An audit log is only worth something if a changed one can be told from the one the run wrote. Since v0.82 every record ends in a hash over the hash before it and its own bytes, so a record that is edited, removed, added, or moved breaks the chain. The run prints the last hash, the *seal*, and `sarfar audit verify` checks a log:

```console
$ sarfar run --strict --audit invoice.jsonl examples/audited_invoice.sfr > /dev/null && sarfar audit verify invoice.jsonl
audit seal: 181d659b3b915cf8c35e71991a0f8d60336571f87ff33f0fa8b57a02cd874ff3
intact and complete: the program finished
8 records hold, sha256-v1, up to the seal 181d659b3b915cf8c35e71991a0f8d60336571f87ff33f0fa8b57a02cd874ff3
note: no seal was compared: whoever can write the file can compute this chain again; `--seal HASH`, with the seal the run printed and you stored elsewhere, shows that it is that run's log
```

One cent changed in one record is found, with its line:

```console
$ sarfar run --strict --audit invoice.jsonl examples/audited_invoice.sfr > /dev/null 2>&1; sed -i 's/251.66/251.67/' invoice.jsonl; sarfar audit verify invoice.jsonl
ALTERED: line 2: its hash is not that of the hash before it and its bytes: this record was edited, or it is from another log, or the records before it were replaced
1 record hold, sha256-v1, up to the seal e57ec2b33bca75f587aa28192ca2fc08d959d71595f219c7ec3bacf07f084966
```

What a chain does not show by itself: whoever can write the whole file can compute all of it again. So store the seal somewhere the log's keeper cannot write, and give it back with `--seal HASH`; or chain with a key that only the host has (`--audit-key-file FILE`). [docs/audit.md](audit.md) has the format, exact enough to check a log without SARFAR.

**The code that ran is the code that was reviewed.** Under `--strict`, a package whose dependencies are not the ones `sarfar.lock` records is refused before anything runs (`SFR-E0123`). A person reviews the change and runs `sarfar lock`; a strict command never writes the lock itself ([docs/packages.md](packages.md)).

### A faster interpreter

v0.83 changes no program and no answer, only how long one takes. A variable now has its place decided when the program is compiled, where the interpreter used to look its name up at every use, and common groups of operations, such as `x < 10` and the jump that follows, run in one go. On the eight programs of the benchmark suite it is 4 to 14 times as fast as v0.82; against Python it is faster on two and slower on six ([docs/benchmarks.md](benchmarks.md) has every number and the file it comes from).

v0.84 went on: a loop over an array, a comparison, and a built-in that only reads no longer copy the variable first, a call costs less, and a memory limit or an audit log slows a program much less than it did. It is up to twice as fast as v0.83 on the same programs, and faster than Python on three of them.

v0.89 compiles what turns often. After 40 turns of a loop, or 40 calls of a function, its whole numbers, truth values, and floats move to registers, and one instruction does what three or four operations did. Nothing has to be asked for, and nothing else changes: an overflow, an index out of bounds, and a limit are found by the operations they always were, in the same step. Loops over numbers, calls, sorting, and closures run 3 to 4.5 times as fast as in v0.88. On the eight programs of the suite SARFAR is now faster than Python on five and level with it on three.

Limits did not move in v0.83. A step is still one operation, whether it ran alone or in a group, and memory is counted in the same fixed model, so `--max-steps` and `--max-memory` stop a program where they did, and an audit log of the same run says the same. v0.84 keeps steps too. A memory limit can stop a program a few operations earlier, because some allocations are now seen at once, and the peak in an audit log can be another number within the same margin of the true one.

### Serving entries over HTTP

Since v0.85 `sarfar serve` puts the entries of a file behind HTTP, so that a web back end, another service, or an agent can call a rule without starting a process. Nothing about the call changes: the same strict arguments, the same `requires` and `ensures`, the same limits and audit log, and the report of `sarfar call --output json` as the answer. [`examples/serving.sfr`](../examples/serving.sfr) is a small billing service; this is one of its two entries:

```sfr
// What a month costs. A plan that does not fit is an answer, not a fault:
// the client gets it as the `Err` of the result.
@entry
quote(plan: Plan, seats: int, vat: decimal) -> Result[Quote, string]
    requires seats > 0 && seats <= 10000
    requires vat >= 0d && vat <= 1d
{
    if plan == Plan.Starter && seats > 5 {
        return Result.Err(error: "the Starter plan ends at 5 seats")
    }
    net := seat_price(plan) * seats
    tax := mul(net, vat, Rounding.HalfUp)
    return Result.Ok(value: Quote(seats: seats, net: net, vat: tax, total: net + tax))
}
```

```sh
sarfar serve examples/serving.sfr
curl http://127.0.0.1:7370/call/quote -H 'Content-Type: application/json' \
     -d '{"plan": "Business", "seats": 3, "vat": "0.19"}'
```

The same in one command that can be checked: `request.py` starts the server, sends one request, prints the answer, and ends the server:

```console
$ python3 request.py examples/serving.sfr POST /call/quote '{"plan": "Business", "seats": 3, "vat": "0.19"}'
200 OK
{
  "ok": true,
  "status": "returned",
  "function": "quote",
  "result": {"Ok":{"value":{"seats":3,"net":{"amount":"44.70","currency":"EUR"},"vat":{"amount":"8.49","currency":"EUR"},"total":{"amount":"53.19","currency":"EUR"}}}},
  "stdout": "",
  "diagnostics": []
}
```

What the caller got wrong is a 422 with the diagnostic, before any of the code ran; an `Err` of the function is a 200, since it is an answer; a program that stops is a 500; and a 503 always means that nothing ran. `GET /openapi.json` describes the entries for other tools:

```console
$ python3 request.py examples/serving.sfr GET /openapi.json | tail -n +2 | python3 -c 'import json, sys; api = json.load(sys.stdin); print(api["openapi"], *api["paths"]); print(api["paths"]["/call/instalments"]["post"]["description"])'
3.1.0 /call/instalments /call/quote /entries /health /openapi.json
`instalments(total: money[EUR], count: int) -> [money[EUR]]`

`requires sign(total) > 0`

`requires count > 0 && count <= 36`

`ensures len(result) == count`

`ensures sum(result) == total`

What a call can do: nothing outside the program.

Author's note, not checked by SARFAR:
> An amount in monthly parts that add up to it, to the cent.
```

**What a client cannot do.** Call a function without the mark, or learn that there is one. Change a limit or a grant: both are the server's flags. Stop the server or see another call: each call runs in a worker process of its own under hard limits. Get code served that nobody checked: the program is loaded once, when the server starts, and a file that changes later is served by the next server.

**Who can call.** This machine, unless told otherwise. An address that others can reach needs a token, or your word that it needs none:

```console
$ sarfar serve examples/serving.sfr --listen 0.0.0.0:7370
error: `--listen 0.0.0.0:7370` can be reached from other machines, so every client could call the entries of `examples/serving.sfr`: give the token a client has to show, `--token-file FILE` (32 characters or more, such as `openssl rand -hex 32` writes), or say that none is needed with `--no-token`
note: run `sarfar --help` for usage.
```

There is no TLS: a reverse proxy adds it. Requests from web pages are refused. The routes, every status, the audit logs, and what belongs into the proxy are in [docs/serving.md](serving.md).

### Databases

Since v0.86 a program can read and change a PostgreSQL database. It says which one by a name of its own, in its first lines, and whether it changes anything. [`examples/warehouse.sfr`](../examples/warehouse.sfr) takes orders against a stock:

```sfr
@allow(db_write: "shop")

struct Product {
    id: int,
    name: string,
    price: money[EUR],
    stock: int,
    since: date,
    note: Option[string]
    invariant stock >= 0
}

products() -> Result[[Product], string] {
    return db_query("shop", "select id, name, price_amount, price_currency, stock, since, note from products order by id")
}
```

**The SQL is a literal, and the rows have a type.** Every column goes into the field of its name, exactly: a `numeric` into a `decimal` with every digit, `NULL` only into an `Option`, and the two columns `price_amount` and `price_currency` into the field `price`. What does not fit is the `Err` of the result, and it names the column. A value goes beside the SQL, never into it, so nothing that a caller sends becomes a part of a statement:

```sfr
main {
    name := "x'; drop table products; --"
    echo(db_execute("shop", "delete from products where name = '{name}'"))
}
```

```console
$ sarfar check examples/errors/sql-injection.sfr
examples/errors/sql-injection.sfr:3:1: @allow(db_write: "shop") needs --allow-db-write shop=URL
error[SFR-E0124]: the SQL of `db_execute` must be one text written out in the call, with no name, no `+`, and no `{...}`
  --> examples/errors/sql-injection.sfr:7:29
  |
7 |     echo(db_execute("shop", "delete from products where name = '{name}'"))
  |                             ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
  |
  = suggested fix: Write the statement as one literal with `$1`, `$2` where a value goes, and pass the values after it: `db_execute("shop", "select ... where id = $1", id)`. A value is then sent beside the statement and never becomes a part of it. For another statement, write another call.
  = docs: docs/diagnostics.md#sfr-e0124
```

**A transaction is kept whole or not at all.** `db_transaction` runs a function: what it changed is kept when it returns `Ok`, and taken back when it returns `Err` or the program stops in it, whatever stops it.

```sfr
return db_transaction("shop", fn() -> Result[Order, string] {
    ...
    if product.stock < quantity {
        return Result.Err(error: "only {product.stock} of `{product.name}` left")
    }
    db_execute("shop", "update products set stock = stock - $2 where id = $1", product_id, quantity)?
    ...
})
```

**The person who runs the program says where the database is**, and where its password can be read. The program is given neither:

```text
$ sarfar run examples/warehouse.sfr --allow-db-write 'shop=postgres://clerk@localhost/shop?password_file=clerk.pw'
Desk: EUR 249.00, 12 in stock
Lamp: EUR 39.95, 3 in stock
Result.Ok(value: Order(id: 1, product_id: 1, quantity: 10, total: EUR 2365.50))
Result.Err(error: "only 3 of `Lamp` left")
Result.Err(error: "there is no product 7")
2 desks left
```

Without the grant the program does not start (`SFR-E0076`). Its rule about prices is a function of its own, so its test needs no database:

```console
$ sarfar test examples/warehouse.sfr
running 1 test
test ten of a product cost five percent less ... ok

test result: ok. 1 passed; 0 failed; 0 filtered out
```

A test that does reach the database is rolled back when it ends (v0.92), and a statement longer than a line goes between `"""`. [`examples/billing`](../examples/billing) is a whole service, and [docs/service.md](service.md) goes through it.

The server is on this machine or behind a tunnel, as there is no TLS. The types, the errors, what a transaction promises, the limits, and what is left out are in [docs/databases.md](databases.md).

### Approval by a person

Since v0.87 a program can stop at a step until a person said yes to it. [`examples/approval.sfr`](../examples/approval.sfr) pays small invoices by itself and asks above a limit:

```sfr
if payment.amount > money(LIMIT, "EUR") {
    require_approval("Pay {payment.amount} to {payment.vendor}, IBAN {payment.iban}?", payment.invoice)
}
```

`require_approval` returns only after a yes. Without one the run ends there, and nothing after the call is done:

```console
$ sarfar call examples/approval.sfr pay --args-file large-payment.json; echo "exit code $?"
error[SFR-E0128]: stopped for the approval of a person: "Pay EUR 1250.00 to Nordlicht GmbH, IBAN DE02120300000000202051?": nobody has approved it yet
  --> examples/approval.sfr:25:9
   |
25 |         require_approval("Pay {payment.amount} to {payment.vendor}, IBAN {payment.iban}?", payment.invoice)
   |         ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
   |
   = suggested fix: Start it with `--approvals DIR --approval-key-file KEY`: the question goes into DIR, and a person who holds the key answers it with `sarfar approve` (docs/approvals.md).
   = docs: docs/diagnostics.md#sfr-e0128
exit code 7
```

**The person decides on facts, not on a program's word.** The question holds the text, every value in it once more by its name, the place, the hash of every source file, and the arguments of the call. With `--approvals DIR --approval-key-file KEY` it is a file in `DIR`; the person reads it with `sarfar approve`, which shows control characters and hidden marks as numbers, and answers `yes` or `no`. The program is then started again in the same way:

```console
$ head -c 32 /dev/urandom > key; PAY="sarfar call examples/approval.sfr pay --args-file large-payment.json --approvals asked --approval-key-file key"; $PAY 2>/dev/null; sarfar approve asked/*.request.json --key-file key --by ann --yes >/dev/null; $PAY; $PAY 2>/dev/null; echo "exit code $?"
{"iban":"DE02120300000000202051","amount":{"amount":"1250.00","currency":"EUR"},"reference":"R-1042"}
exit code 7
```

**The yes is for these facts, and for one time**: the last call above asks again. Another amount, another argument, or one changed letter of the program is another question. The answer is made with a key that the program cannot read, and that the one who asks for the run must not be able to read either: a server started by somebody else (`sarfar serve --approvals DIR --approval-key-file KEY`, which answers 409 until the person did) is the way to give an agent a step it cannot approve itself.

**A test says what the person answers**, and with it, word for word, what they are asked:

```console
$ sarfar test examples/approval.sfr
running 3 tests
test a small payment asks nobody ... ok
test a large one is made after a yes to exactly this payment ... ok
test and not after a no ... ok

test result: ok. 3 passed; 0 failed; 0 filtered out
```

What happens to the steps before the question, why a question belongs inside `db_transaction`, who should hold the key, and what is left out are in [docs/approvals.md](approvals.md).

### The sandbox

The capability checks are code of the interpreter, and code has mistakes. Since v0.88 there is a second wall behind them, on 64-bit Linux: when a program was read and checked, and before any of it runs, its worker process asks the kernel to refuse it whatever its grants do not need. Files outside the granted directories cannot be opened, there is no socket but to a granted database, and no other program can be started. It is on under `--strict`, for every call of `sarfar serve`, and for every program of `sarfar mcp`, and a program does not notice:

```console
$ sarfar run --strict --sandbox=required --audit hello.jsonl examples/hello.sfr 2>/dev/null; head -n 1 hello.jsonl | grep -o '"sandbox":"required"'
Hello from SARFAR
150
"sandbox":"required"
```

`--sandbox=required` runs nothing where the system does not have all of what the run needs (`SFR-E0132`), and only then does the audit log say that it had. `on`, the default under `--strict`, takes what there is, and says on standard error what is missing: an old kernel, or a container that does not allow it. On macOS and Windows there is nothing of it. A plain `sarfar run` has no sandbox unless `--sandbox=on` asks for one.

What the kernel refuses, on which version, and what it does not (it knows a database's port and not its address, it is not around the check of the program, and it does not hide that a file exists) is in [docs/security.md](security.md#the-sandbox-v088).

### Statements checked against the database

New in v0.91. The checker knows no table, so a query for a column that is not there passes `sarfar check` and fails when it runs. `sarfar db check` asks the database before. It has PostgreSQL read and describe every statement of the program, also in functions that nothing calls, and compares the answer with the program's types. Nothing of the program runs, and no statement is executed.

[`examples/errors/stale-columns.sfr`](../examples/errors/stale-columns.sfr) has mistakes about the tables of the warehouse. This is one of them:

```text
$ sarfar db check examples/errors/stale-columns.sfr --allow-db-read 'shop=postgres://clerk@localhost/shop?password_file=clerk.pw' 2>&1 | tail -9
error[SFR-E0133]: the database `shop` does not take this statement: SQLSTATE 42703: column "stok" does not exist
  --> examples/errors/stale-columns.sfr:27:46
   |
27 |     return db_query_optional("shop", "select stok from products where name = $1", name)
   |                                              ^^^^
   |
   = suggested fix: The database says: Perhaps you meant to reference the column "products.stock".
   = docs: docs/diagnostics.md#sfr-e0133
```

The others are a `decimal` field for a `bigint` column, a text sent where a date is compared, and a warning for a column that may be `NULL`. Each names the line to write, and `--structs` prints for every query the struct that takes its rows. The exit code is 0 when all fit, 1 when one does not, and 3 when the database could not be asked, which says nothing about the program. More in [docs/databases.md](databases.md#checking-the-statements-before-the-program-runs-v091).
