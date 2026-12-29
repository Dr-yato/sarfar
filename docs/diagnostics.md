# SARFAR diagnostics

v0.1 reports every mistake as one [`Diagnostic`](../crates/sarfarc/src/diagnostics.rs) value. The human renderer and `sarfar --output json` are two views of that same value. Agents should parse the JSON. They should not scrape the human text.

A phase (lex, parse, or check) stops the pipeline when it reports anything, so later phases do not pile on follow-on errors. Within a phase, at most 100 diagnostics are kept.

The human view draws a gutter of one width down each diagnostic (v0.63): the width of the line number it shows, so the `|` and `=` lines line up under the `|` of the source line, at any line number. Before v0.63 the lines after the caret were always three spaces in, one more than a diagnostic on lines 1 to 9 has:

```text
error[SFR-E0006]: undefined name `nope`
  --> broken.sfr:2:10
  |
2 |     echo(nope)
  |          ^^^^
  |
  = suggested fix: Bind `nope` before using it, for example `nope := ...`.
  = docs: docs/diagnostics.md#sfr-e0006
```

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Success. `run` produced program output. `check` found nothing. `fmt --check` was already canonical. |
| 1 | One or more diagnostics, a failed test under `sarfar test`, or `fmt --check` would rewrite the file. |
| 2 | Usage error, or a command that is not implemented in v0.24 (`build`). Since v0.80 also a `--hard-memory` below 128M, a `--hard-*` value that is not a size or a whole number of seconds above 0, and `__worker`, the argument `sarfar` starts its own worker processes with, given by hand with limits that are not the command's own. Since v0.47 also an argument that is not valid UTF-8 where no path is expected: a command, an option or its value (`--filter`, `--skip`, `--output`, `--timeout-steps`, and since v0.79 `--max-steps`, `--max-memory`, `--max-output`, `--audit`, `--audit-max-records`, and `--audit-max-bytes`), or a program argument after `--`. Since v0.59 also `run`, `check`, or `test` without a file outside a package, as before, and `sarfar lock` outside a package or with an argument. |
| 3 | `sarfar db check` (v0.91): a statement was not checked because the database could not be asked (`SFR-E0137`), whatever else was found. Elsewhere: the CLI could not read or write a path (`SFR-E0024`), or could not write its standard output for another reason than a closed pipe, a full disk for example (v0.80), or `sarfar new` found an existing directory. Since v0.47 also a path argument that is not valid UTF-8. |
| 4 | `sarfar call` (v0.78): the function returned the `Err` of its `Result`. The result is printed; it is an answer, not a fault. `sarfar audit verify` (v0.82): the log's hash chain holds, and the log is incomplete (`audit.md`). |
| 5 | `sarfar call`: the call was refused for what the caller passed, `SFR-E0121` or `SFR-E0122`. Nothing of the function ran. |
| 6 | The worker process that did the command's work was stopped by a hard limit (`SFR-E0112`) or ended abnormally (`SFR-E0113`), v0.80. Only a command that has a worker gives it: one with `--strict` or a `--hard-*` flag. Nothing the worker had found is reported. A command with a worker that ended by itself gives the worker's own code, 0 to 5, 7, or 8. |
| 7 | `run` and `call` (v0.87): the program stopped at a step that a person has to approve, and nobody did yet (`SFR-E0128`). What came before the step was done. |
| 8 | `run` and `call` (v0.87): the program stopped at a step that a person denied (`SFR-E0129`). |
| 141 | The reader of the command's output closed the pipe (`sarfar check ... | head`, v0.79); with a worker (v0.80) the worker is stopped first. |

## JSON shape

`sarfar check <file> --output json` and `sarfar run <file> --output json` print one object on stdout:

```json
{
  "ok": false,
  "stdout": "",
  "diagnostics": [
    {
      "id": "SFR-E0006",
      "severity": "error",
      "category": "name",
      "message": "undefined name `nope`",
      "file": "broken.sfr",
      "span": {
        "start": { "line": 2, "column": 10 },
        "end": { "line": 2, "column": 14 }
      },
      "snippet": "    echo(nope)",
      "expected_type": null,
      "actual_type": null,
      "suggested_fix": "Bind `nope` before using it, for example `nope := ...`.",
      "docs": "docs/diagnostics.md#sfr-e0006"
    }
  ]
}
```

| Field | Meaning |
| --- | --- |
| `ok` | `true` only when `diagnostics` is empty. |
| `stdout` | Program output. Empty for `check`, and empty for `run` when the program never started. On a runtime error, bytes already written by `echo` are kept. |
| `id` | Stable code from the registry below. |
| `severity` | `error` or `warning`. Only `sarfar db check` gives warnings (v0.91): `SFR-E0135`, and one case of `SFR-E0137`. A warning does not change `ok` or the exit code. |
| `category` | `lex`, `parse`, `name`, `type`, `assignment`, `structure`, `runtime`, `io`, `ownership`, (v0.52) `capability`, (v0.59) `package`, (v0.74) `contract`, (v0.76) `secret`, (v0.78) `call`: a call of an entry refused for what the caller passed, (v0.79) `limit` and `audit`, (v0.80) `internal` (`SFR-E0113` only: the worker process ended abnormally), (v0.86) `database`, or (v0.87) `approval`. |
| `message` | One sentence a person or an agent can show. |
| `file` | Path as passed to the CLI, or the `path` argument of a `sarfar mcp` tool (`<source>` without one). An imported file's resolved path. |
| `span` | 1-based line and column. `end` is exclusive. Columns count Unicode scalar values; a tab is one column. Lines end at `\n`, `\r\n`, or a lone `\r`, as the lexer reads them (v0.47 fixed snippets, the formatter, and the language server for lone `\r`). |
| `snippet` | The source line that contains `span.start`, without its line break. |
| `expected_type` | A type such as `int` or `[string]`, or a short expectation such as `int or string`. `null` when the diagnostic is not about types. |
| `actual_type` | The type that was found, or a short description. `null` when it does not apply. |
| `missing_case` | Since v0.64, only for `SFR-E0044` on a tuple: one value no arm matches, written as a pattern, such as `(false, _)`. Left out of the JSON otherwise. |
| `suggested_fix` | A concrete edit, or `null`. |
| `docs` | Repository-relative link to the registry entry. |

`expected_type` and `actual_type` are always present in the JSON. They are JSON `null` when they do not apply.

Human output prints `expected_type` as `= expected type:` and `actual_type` as `= actual type:`. When `missing_case` is set (v0.64), it prints `= missing case:` in place of `= actual type:`: the missing case is a value, not a type. The JSON still has the same text in `actual_type`, as in v0.37 to v0.63, so tools that read it keep working; new tools should read `missing_case`.

Messages, `expected_type`, and `actual_type` name an item an import list brings into a file (v0.60) by the name that file uses (v0.64): `Named`, or `P` after `(Point as P)`, not the file's prefix (`inner.Point`). Items reached through an alias, and items of a file imported only by name that the file did not list, keep the prefix, as in v0.53. A diagnostic in another file uses that file's names.

Since v0.52 the report also has `capabilities` when the file that was checked or run declares file access with `@allow(...)`, or since v0.67 environment variables (see `security.md`). It is left out when there are none, so a program without declarations reports exactly what it did before. It is listed even when the program does not check, as long as it parses. Each entry is one declaration of the file you check or run, in source order:

```json
"capabilities": [
  {
    "kind": "read",
    "dir": "data/",
    "path": "examples/data",
    "file": "examples/allow.sfr",
    "span": { "start": { "line": 10, "column": 1 }, "end": { "line": 10, "column": 22 } }
  }
]
```

| Field | Meaning |
| --- | --- |
| `kind` | `read` (`read_file`), `write` (`write_file`), (v0.67) `env` (`env`, and since v0.76 `env_secret`), or (v0.76) `reveal` (`reveal`), which no run grants: `dir`, `path`, and `name` are `null` or left out for it. |
| `dir` | The directory as written, or `null` for a bare declaration such as `@allow(read)`, which takes whatever directories the run grants. Always `null` for `env`. |
| `path` | The directory a grant must cover: `dir` inside the program's directory, written from where the command runs, so `--allow-read=` followed by `path` grants it. For `sarfar mcp` it is written relative to `root` (v0.54), as `allow_read` directories are, never as the absolute path `root` resolves to. `null` for a bare declaration, and for a program given to `sarfar mcp` without `root`. Always `null` for `env`. |
| `name` | Only for `@allow(env: "NAME")` (v0.67): the variable's name, which `--allow-env=` (or `allow_env`) must list. Left out for a bare `@allow(env)` and for `read` and `write`, whose entries are what they were before v0.67. |
| `file`, `span` | Where the declaration is. |

`sarfar check` without `--output json` prints the same list on stdout, one line per declaration with the flag that grants it, such as `examples/allow.sfr:10:1: @allow(read: "data/") needs --allow-read=examples/data` or `examples/env.sfr:10:1: @allow(env: "SARFAR_GREETING") needs --allow-env=SARFAR_GREETING`. `@allow(reveal)` (v0.76) is printed as `examples/secrets.sfr:9:1: @allow(reveal) needs no grant: this file may show secret values with `reveal``.

Since v0.82 the report of `sarfar run --audit FILE` has `audit_seal`, the hash of the log's last record (`audit.md`, "The hash chain"), and so has that of `sarfar call`. It is left out when no log was begun.

Since v0.59 the report also has `lock` when `sarfar check` or `sarfar run` worked on a whole package (no file named) and its `sarfar.lock` was not current: `{"status": "written", ...}` when the command wrote a missing lock, `{"status": "missing", ...}` when it is missing and the command did not write it, because it failed (v0.63), `{"status": "stale", ...}` when a dependency changed since it was written, which the command leaves as it is (see `packages.md`). A package with no dependency has nothing to lock, so it never has one (v0.63). It has the lock's `file`, as the command shows paths, and a `message`, which human output prints on stderr as a `note:` line. It is left out when the lock is current and when a file was named, so such a report is what it was before. The `sarfar mcp` tools give it as `"missing"` or `"stale"`, and never write the lock. A stale lock is a note, not a diagnostic: the command runs, and `ok` and the exit code do not change.

## Registry

<a id="sfr-e0001"></a>
### SFR-E0001 — unexpected character

Category `lex`. The character is not part of the v0.1 grammar. Outside strings, source is ASCII.

<a id="sfr-e0002"></a>
### SFR-E0002 — unterminated string

Category `lex`. A `"` was not closed before the end of the line, or a `{` interpolation was not closed. A string between `"` stays on its line; use `\n` for a newline, or, since v0.92, write a text of several lines between `"""` (`SFR-E0138`), which is this error when the second `"""` is missing.

<a id="sfr-e0003"></a>
### SFR-E0003 — invalid string escape

Category `lex`. The escape is not one of `\n`, `\t`, `\r`, `\\`, `\"`, `\{`, `\}`.

<a id="sfr-e0004"></a>
### SFR-E0004 — number literal out of range

Category `lex`. Integers are signed 64-bit. The positive magnitude `9223372036854775808` is accepted only as the operand of unary minus, which is `i64::MIN`. Anything larger is rejected while lexing or parsing. A `float` literal (v0.26) too large to be finite, such as `1e400`, is rejected the same way, and so is a `decimal` literal (v0.30) with more than 18 places or about 38 digits.

<a id="sfr-e0005"></a>
### SFR-E0005 — syntax error

Category `parse`. The tokens are not a sentence of `docs/grammar.md`. The message names the token that was found and the token that was expected. Semicolons, trailing commas, and two statements on one line are this error. Since v0.53, so is `pub` before something that cannot be `pub`: `main`, a test, an `impl`, an `import`, a struct field, or a method in an `impl` or a trait, which are visible wherever their type is. Since v0.72 a function may be declared without `-> type`, `log(n: int) { ... }`, and then returns nothing; anything else between `)` and `{` is this error, whose message is ``expected `->` and a return type, or `{` `` and whose fix shows both forms. A function type, `fn(int) -> int`, always names its result. Since v0.74 also a contract clause in the wrong place or without a condition: `requires` or `ensures` with nothing after it (``expected a condition after `requires` ``), `invariant` between a function's return type and its body (it belongs to a struct; the fix names `requires` and `ensures`), and a field after a struct's first `invariant` (``expected `invariant` or `}` after a struct's invariants``): the fields come first. Since v0.79 also a name of more than 255 bytes (`sarfarc::MAX_NAME_BYTES`), of a variable, function, type, field, variant, or anything else: ``the name `vxxxxxxxxxxxxxxx...` is 256 bytes long, over the limit of 255``, quoting its first 16 characters; the fix asks for a shorter name. Every use of a name hashes or copies it while the program runs, so its length is not the program's to choose.

Since v0.81 `mut x = 1` and `x: int = 1` are one error each, at the `=`, whose fix is the statement as it should be: `mut x := 1`. That is the fix only for a name that is new. Where this block or one around it declares `x`, the fix is the assignment, `x = x + 1`, with the declaration to write when it has no `mut` yet: a `:=` in the inner block would compile, add to a second `x`, and leave the outer one as it was. `mut x = x` in the block of the declaration means a late `mut`: the fix is the declaration with it. In an inner block it could mean the outer `x` or a copy, so the fix gives both edits, the copy as `mut x2 := clone(x)`. A parameter gets `mut x := x` as the first line of the body, and a name that a pattern or a loop binds a copy with a name of its own. A pattern inside a variant without its field's name, `Some(3)`, `Some((a, b))`, `Some(Some(x))`, `Some(n @ 1..=9)`, is one error too, with the pattern to write: `Some(value: 3)`.

<a id="sfr-e0006"></a>
### SFR-E0006 — undefined name

Category `name`. The name is not a local binding or a top-level function. Since v0.92 a call of such a name says what there is in its place: a function whose name is nearly the same, the program's own before others, or what does the work of `println`, `append`, `today`, and a few more that other languages have. Since v0.53 this is also a name after an import alias that the aliased file does not declare, `shapes.volume` (the suggestion lists the names the alias can reach), and a bare name for an item of a file imported only with an alias: such items are reached as `alias.name`. Since v0.60 it is also a name in an import list, `import "geo/shapes.sfr" (volume)`, that the file does not declare and does not re-export; the diagnostic points at the name in the list, and the suggestion lists the file's `pub` names. A name the file only re-exports in a cycle is `SFR-E0086`. Since v0.74 `result` in a `requires` clause, or in an `invariant`, is this error: it is the value a function returns, which only `ensures` can name, and the fix is the clause as an `ensures`. So is a local of the body named in a clause: a clause sees the parameters (and `result`), or the struct's fields, and nothing else. Since v0.74 also a bare name, in a file imported with an alias or a list, that only the importing program declares (or a file that program imports): ``undefined name `valid` in this file``. Such a file sees its own items, the names its import lists bring, the files it imports plainly itself, the built-ins, and the prelude; until v0.73 it also saw the rest of the program's shared namespace, so the importing program could put a function of its own behind a name the library calls. The fix is to declare the item in that file or to import the file that declares it there. For a type the same is `SFR-E0039`, ``unknown type `Helper` in this file``.

<a id="sfr-e0007"></a>
### SFR-E0007 — duplicate definition

Category `name`. The same name is declared twice in one scope, or two functions share a name. An inner block may shadow an outer name; that is not this error. A `match` arm's pattern binds each name once (v0.31), counting `name @` bindings (v0.42), so `x @ Some(value: x)` is this error; so is a name bound twice in one alternative of an or-pattern. Since v0.66 a field named twice in one struct or variant pattern, `Point(x, x: a)`, is this error too, in `match`, `for`, and `:=`. Declaring a struct, enum, trait, or constant named `Map`, (v0.38) `Set`, (v0.46) `money`, or (v0.73) `date`, which are built-in types, is also this error. So is declaring a struct or an enum named `Option`, `Result`, (v0.70) `Rounding` or `Leftover`, or (v0.73) `MonthEnd` or `DayCount`, the prelude's types. Since v0.70 a type parameter cannot be named `money`, `Rounding`, or `Leftover` either (`twice[money](x: money)`), nor since v0.73 `date`, `MonthEnd`, or `DayCount`: values of those types are copied, and the ownership checker knows them by name. A local, a parameter, or a field named `date`, `year`, `month`, or `day` is not this error; since v0.74 a function of the program with one of those names is (see below). Constants (v0.36) share the namespace of functions, structs, enums, and traits, so `const go := 1` beside a function `go`, or two constants named `A`, is this error. A file imported only with an alias (v0.53) has a namespace of its own: two such files, or such a file and the program, may each declare `area`, but two items of one name in one file are still this error, and so is such a file declaring `Map`, `Set`, or `money`. The message names an item of such a file with its alias, `shapes.area`. Since v0.74 a parameter named `result` in a function that has an `ensures` clause is this error (``the parameter `result` would hide the returned value, which `ensures` calls `result` ``); the fix is to rename the parameter. Without an `ensures`, `result` is an ordinary name. Since v0.74 the names of the built-in functions and of the prelude's functions are reserved for them: a function of the program with such a name, in any file (the main program, an imported file, a library behind an alias, a package), is this error, `` `sum` is a built-in function, and a program cannot declare a function of that name `` or `` `all` is a function of the prelude, ... ``. Before v0.74 the program's function took the name, so the code under a contract could change what `sum`, `sign`, `len`, or `all` mean in the clause that checks it. The fix gives the built-in's signature (`` `sum(xs: [int]) -> int` (and for other types) is built in: remove this function and call it``) and a free name, `sum_of`. The function's calls are still checked against it, so the error stands alone; nothing runs. A local, a parameter, a field, or a method may have such a name, and a struct, enum, trait, or constant that has one still takes it, which makes a call of the name an error (`SFR-E0010`), never another function. Since v0.74 a method of an `impl` on `Option` or `Result` named like one the prelude gives the type is this error too (`` `Option` already has the method `is_some`, from the prelude, and a program cannot replace it ``); before v0.74 it replaced the prelude's method everywhere in the program. A method with a new name is still the program's to add. Since v0.77 the three JSON built-ins, `from_json`, `to_json`, and `to_json_numbers`, are reserved further than any other name: nothing a program declares can have one of them, in any file. A method or an associated function of any `impl`, a method a trait declares, and a field of a struct that holds a function (`` `to_json` is a built-in function of JSON, and `Invoice` cannot declare a method of that name ``); a local, a parameter, a closure's parameter, the name of a loop, and a name a pattern binds (``... and a local, a parameter, or a name a pattern or a loop binds cannot have that name``); a constant, a struct, an enum, a trait, a type parameter, and a variant; and an import list or an alias cannot bring a function or a file in under one (`SFR-E0085`, `SFR-E0078`). `from_json(text)`, `to_json(v)`, `value.to_json()`, and `Type.from_json(text)` are the built-in wherever they are written, so a reviewer who reads them knows what runs. The rule covers locals because the bare `from_json(text)` is the only form for a list, a map, or a tuple, and a closure in a local of that name would answer it (found by the second review of v0.77). The fix names a free name, `to_json_of` for a method, `from_json_value` for anything else. A field that is data may have such a name: it is a key of the document.

<a id="sfr-e0008"></a>
### SFR-E0008 — type mismatch

Category `type`. `expected_type` and `actual_type` are set. Arithmetic wants `int`. `if` and `&&` / `||` / `!` want `bool`. `==` and `!=` want two equal types. `<`, `<=`, `>`, `>=` want two `int`s or two `string`s.

Since v0.75 two types that differ only in a currency (`money[EUR]`, `money`) are this error in the two places where one cannot stand for the other and no check could make it so. A `&mut` loan: ``expected `&mut [money]`, found `&mut [money[EUR]]` ``, since what the callee writes the owner reads; the fix names the two declarations that agree, the local with the type the loan wants (`mut xs: [money] := ...`) or the parameter with the local's (`&mut [money[EUR]]`). And a function value that would need a check inside it: ``expected `fn(money) -> money`, found `fn(money[EUR]) -> money[EUR]` ``; the fix is the closure of the wanted type that calls the function, `fn(a: money) -> money { eur_only(a) }`, in whose body the argument and the result are checked as they pass (`SFR-E0108`). Everywhere else such a pair is accepted, checked at run time, or `SFR-E0107`; see "The currency in the type" in `types.md`.

Since v0.71, `mul(d, m, r)` with the rate first has the fix `mul(m, d, r)`, and `div` or `mul` with places whose first number is an `int` or a `float`, `div(3, d, 2, r)` or `div(1.5, 2.5, 2, r)`, is one diagnostic whose fix writes the numbers as decimals, `div(3d, d, 2, r)` and `div(1.5d, 2.5d, 2, r)`. A number divided by money, `2d / m`, has a fix that says a number cannot be divided by money and names `ratio(a, b, 18, Rounding.HalfUp)` for two amounts; it used to suggest `div(m, 2d, ...)`, which is `m / 2`. And a file that declares its own `enum Rounding` or `enum Leftover` (allowed in a library imported with an alias) cannot name the prelude's inside it, so a money built-in called there with the file's own `Rounding.HalfUp` is this error with the message ``... this file's own enum `Rounding` hides the prelude's `Rounding` `` and a fix that says to rename the file's enum, such as to `RoundingMode`.

Since v0.37 this also covers a tuple pattern, in a `match` arm, after `field:`, in `for (a, b) in ...`, or in `(a, b) := ...`, for a value that is not a tuple of exactly that many elements (`expected_type` is then `(_, _)` with one `_` per element), and `for (k, v) in &m` over a map, whose keys are not tuples (the fix suggests `for k, v in &m`).

Since v0.56 it also covers trait objects. A value converts to `dyn Trait` only where that type is expected, and only when its type implements every trait named after `dyn`; otherwise this error suggests `impl Trait for Type { ... }`. `&Circle` converts to `&dyn Shape`, but `&mut Circle` does not convert to `&mut dyn Shape` (the callee could store a value of another type through it), and an array or map of `Circle` does not convert to one of `dyn Shape`: write each element where the `dyn` element type is expected. An array literal without a type whose elements have different types that share a trait, `xs := [Circle(r: 1), Square(side: 2)]`, gets a fix suggesting `xs: [dyn Shape] := [...]`. `==`, `!=`, `contains`, and `assert_eq` on a value that holds a `dyn` anywhere (a `dyn Shape`, a `[dyn Shape]`, an `Option[dyn Shape]`) are this error too, as are ordering and map keys or set values of such a type, as for any type they do not support.

Since v0.50 it also covers a function or method named as a value (`Counter.bump`, `reset`) that takes a parameter as `&mut T` where the expected function type takes it by value, `T`, as in `map(&counters, Counter.bump)`: the function would change a copy, and the change would be lost. The message names the `&mut` parameter; `expected_type` is the expected function type, with `_` for a part not known yet, and `actual_type` the function's own type. A generic function or method named where a function type of another arity is expected is this code too.

Since v0.46 it also covers `money` used with an operator it does not have: a number added to money, `money * money`, `money / x`, and `money % x`. Since v0.70 the fix names the function to call with the operands as written: for `m / 3`, `div(m, 3, Rounding.HalfUp)`, which says how the quotient rounds; for `a / b` with two amounts, `ratio(a, b, 18, Rounding.HalfUp)` (since v0.71 with its places and rounding); for `money * money`, `prorate`, `ratio`, or `mul`; for `%`, `split` and `allocate`, which hand out every minor unit. (`money * decimal` is `SFR-E0097`.) A value of another type where a money built-in takes a `Rounding` or a `Leftover` is this error, with the variants in its fix, and so are weights of `allocate` that are not `[int]`, `[decimal]`, or `[money]`. Since v0.74 `sum` of anything but an `[int]`, a `[decimal]`, or a `[money]` is this error, and so is a second argument, the zero the sum starts from, of another type than the elements. Since v0.74 the fix for a value passed in a contract clause to a function that takes `&mut` does not say to lend it, which `SFR-E0106` refuses: it says that a clause cannot call such a function.

Since v0.72 a place of type `T` (a local, a parameter, or a constant, with any fields and indexes) passed where a parameter is `&T` is not this error: it is lent, as if `&` had been written, and checked as that borrow is. Still this error, with the borrow to write in its fix: a value passed where the parameter is `&mut T` (the fix is `&mut name`; a change to the caller's value is always written), a value without a name passed where a borrow is expected (bind it first, then pass `&name`), and `return param` in a function that returns a borrow (`return &param`).

Since v0.73 it also covers a `date` beside a value of another type, with a fix that converts: a `date` where a `string` is wanted names `to_string(d)`, a `string` where a `date` is wanted names `parse_date(s)`, and `d == "2026-01-01"` names `to_string(d) == "2026-01-01"`. A `date` argument of a date built-in that is not a `date` says so (`` `add_days` expects a `date`, found `string` ``), and a value of another type where a `MonthEnd` or `DayCount` goes lists the variants. `+`, `-`, `*`, `/`, and `%` on a date are `SFR-E0104`, and `date` keys and set values are allowed. A `match` on a `date` is `SFR-E0043`, as for `money`: compare dates with `==` and `<` in an `if`. An ordered comparison of a `date` with a `string` or a number names `parse_date(s)` or `date(year, month, day)`, and writes the comparison with `date(2026, 1, 1)` when the text is a date literal.

Since v0.81 a `&mut` borrow is passed to `push`, `pop`, `sort`, `reverse`, and `sort_by` by its name alone, so `push(rows, v)` with `rows: &mut [T]` is no longer this error. For an owned array the fix is the whole call, ``Lend the array mutably: `push(&mut xs, 1)`.``, and names the declaration too when the array is not `mut`, or is lent for reading only; for a name that a `match` arm binds, which is a copy, it is a `mut` copy made at the start of the arm and the call on that. After an error in a pattern the names it binds have no known type, and an operator on one of them reports nothing.

<a id="sfr-e0009"></a>
### SFR-E0009 — wrong number of arguments

Category `type`. The call does not pass one argument per parameter. Type fields are `null`; the message carries the counts. Since v0.45 also a closure that leaves out a type but does not have one parameter per parameter of the function type expected where it is written, such as `fn(a, b) { a }` passed to `map`, whose function takes one; the message names the expected type. Since v0.70 `round_to`, `money`, and `split` have a longer form that ends in a `Rounding` or a `Leftover`, and the message gives both counts, `` `money` expects 2 or 3 argument(s), found 1 ``; a third argument to `split` of a string is this error. A money built-in called without only that last argument is `SFR-E0098`. Since v0.71 `div` and `mul` take 2 to 4 arguments (four for two decimals, three for money, and `div(m, by, places, r)` or `mul(m, by, places, r)` of money is this error, whose fix drops the places), `ratio` 2 to 4, `to_int` 1 or 2, and `to_fixed` 2 or 3. Since v0.72 a built-in written as a method, `xs.push()`, counts its arguments after the receiver: `` `push` expects 1 argument(s) after the receiver, found 0 ``, with the method form and its parameters in the fix. Since v0.74 `sum` takes 1 or 2 arguments, and the message gives both counts.

<a id="sfr-e0010"></a>
### SFR-E0010 — not a function

Category `type`. The callee is not a function: a value of a type other than a function type, such as `x(1)` for `x := 1`. Since v0.25 a declared function is a value of its `fn(...) -> ...` type, but a built-in is not: `f := len` is this error. Its fix is a closure that calls the built-in, with the built-in's own parameter and result types, so that pasted in place of the name it type-checks (v0.54): `f := read_file` suggests `fn(path: string) -> Result[string, string] { read_file(path) }`, and `sort` suggests `fn(xs: &mut [int]) -> int { sort(&mut xs) }`. Where the expected function type is known, from an annotation or from what a generic call knows of its parameter, it picks the built-in's form: `map(&rows, len)` over `[[int]]` suggests `fn(xs: [int]) -> int { len(xs) }`, and `f: fn(float) -> float := abs` suggests `fn(x: float) -> float { abs(x) }`. An expected type the built-in cannot have is ignored, and the closure shows the built-in's first form. Since v0.71 an expected function type with as many parameters as a built-in's longer form gets that form: `f: fn(money, int, Rounding) -> money := round_to` suggests `fn(m: money, places: int, r: Rounding) -> money { round_to(m, places, r) }`, and likewise `split` with a `Leftover`, `money` with a `Rounding`, `div` and `mul` of two decimals, `ratio`, `to_int`, and `to_fixed`. Until v0.70 the closure was the shorter form's, which did not compile where it was pasted. A generic function type with four parameters, `fn(T, T, int, Rounding) -> U`, gets the four-parameter form of `div` and `mul`, the one of two decimals. Since v0.50 a generic function, or a method or associated function of a generic type (`Pair.swap`, `Option.is_some`), is a value only where the expected function type fixes every type parameter, as in `map(&pairs, Pair.swap)` or `f: fn(int) -> int := same`; where nothing fixes them, as in `f := same` for `same[T]`, or the expected type leaves one open, it is this error, and the message names them (`actual_type` is `generic function`, `generic method`, or `generic associated function`). A function or method with trait bounds is never a value (`actual_type` is `function with bounds`): it is copied per type before the program runs. Wrap such a function in a closure instead. Calling a constant (v0.36), `X(2)` for `const X := 1`, is this error too, and so is calling a built-in whose name a constant took, `max(1, 2)` beside `const max := 10`. `actual_type` describes what was found. Since v0.65 it also covers a generic enum's variant named as a function where nothing fixes its type parameters (`f := Option.Some`), and a bound method of a generic method whose own type parameters nothing fixes (`f := o.map` for `map[U]`); a function type where it is named fixes them.

<a id="sfr-e0011"></a>
### SFR-E0011 — value is not an array

Category `type`. Indexing or `for` was applied to a non-array. `expected_type` is `array` and `actual_type` is the value's type. An index that is not `int` is `SFR-E0008`, not this code. A `for` loop over `&mut s` for a set (v0.38) is also this error: a value changed in place could break the set's order, so the fix is to build a new set from `&s`. Over a map, `for key, value in &mut m` changes the values in place since v0.51, but one name over `&mut m`, `for key in &mut m`, is still this error: one name gives the keys, which cannot change. `expected_type` is then `two names` and `actual_type` `one name`, and the fix spells out `for key, value in &mut m`, or `&m` to read the keys. (In v0.33 to v0.50 every loop over `&mut m` was this error.) Since v0.58 a loop over a `range` value with two names, `for i, x in r`, is this error (a range has no index: its numbers are the index; `expected_type` `one name`, `actual_type` `two names`), as `for i, x in 0..3` written out is `SFR-E0005`; so is `for i in &mut r`, which could change nothing.

<a id="sfr-e0012"></a>
### SFR-E0012 — assignment to an immutable binding

Category `assignment`. `=` updates a binding that was not declared with `mut`. Bindings use `:=`. Assignment uses `=`. The names a `for` loop binds are immutable, including the key of `for key, value in &mut m` (v0.51), which is a copy: only the value is a `&mut` loan. A loop variable cannot be declared `mut`, so since v0.54 the fix for one does not say to: when the loop goes over an array, or a map's values, in a place that `&mut` can lend (a name, a field, or an element), it says to loop with `&mut` (`for x in &mut xs`, `for k, v in &mut m`; for a part of a tuple pattern, `for p in &mut ps` and `p.1 = ...`), and to declare the owner `mut` first when it is not; otherwise, and always for a range's counter, a position, a key, or a set's value, it says to copy the value into a `mut` local with a name that is free, `mut x2 := x`, and change that. After `SFR-E0043` for a tuple pattern in a loop over `&mut`, writing one of its names is not reported again. Inside a closure (v0.25), a captured binding that was not declared `mut` cannot be assigned, and the fix says to declare it `mut` where it is declared. Since v0.62 a closure may change a `mut` local around it, when the closure is passed straight to a call (see `SFR-E0088`). A constant (v0.36), or an element or field of one, can never be assigned: copy it into a local with `mut copy := NAME` and change that. Since v0.58 so are the fields of a range, `r.start = 1`, even in a `mut` binding: a range does not change in place, and the fix assigns a new one, `r = 1..r.end`.

Since v0.81 the fix names the line and the declaration to write on it, `` on line 2 write `mut amt: money[EUR] := money(0d, "EUR")` ``. A parameter is never `mut`: `mut n := n` as the first line of the body gives the function a value of its own, and for a type that moves the fix also says how to change the caller's (`&mut`). A name that a `match` arm or a closure's parameters bind is copied into a `mut` local with a free name, at the start of the block that binds it, so that a loop inside does not copy it again on every round.

<a id="sfr-e0013"></a>
### SFR-E0013 — missing main

Category `structure`. The file parsed, and it has no `main { ... }` block.

Since v0.47 a file that declares `test` blocks itself and has no `main` is a test file: `sarfar check`, the language server, and the `sarfar_check` tool of `sarfar mcp` accept it, and `sarfar test` runs it. Tests in a file it imports do not make it one. `sarfar run` (and the `sarfar_run` tool) still reports this error for a test file, with a fix that says to run it with `sarfar test FILE` (in `sarfar mcp`, the `sarfar_test` tool).

Since v0.54 the language server also treats a file with no `main` that declares a function, struct, enum, trait, `impl` block, or constant as a library, which another file imports, and does not report this error for it; the file is checked as before. Items of a file it imports do not count, and neither do `import` lines, `@allow` declarations, or comments, so an empty file still gets the error in the editor.

Since v0.64 `sarfar check` and the `sarfar_check` tool treat a file with no `main` that has a `pub` item as a library too, and do not report this error for it: a `pub` function, struct, enum, trait, or constant it declares, or a name it re-exports with `pub import`. `pub` says the file is meant to be imported, so it needs no `main` to be checked. A file whose items are all private is still this error under `check`: nothing can import them, so it is more likely a program whose `main` is missing. (The editor keeps its wider v0.54 rule, since a library being written may have no `pub` item yet.) `sarfar run` and the `sarfar_run` tool always report this error for a file with no `main`, library or not: running needs an entry block. Inside a package, `sarfar check` with no file named checks every file as before (v0.59).

Since v0.59 `sarfar check` without a file, inside a package, checks every file of the package as a file of it, and a file with no `main` is a library there, so it does not get this error, whatever it holds (see `packages.md`). `sarfar check FILE` keeps it for a file you name, as before, also inside a package: the named file is the program.

<a id="sfr-e0014"></a>
### SFR-E0014 — duplicate main

Category `structure`. More than one `main` block appears in the file.

<a id="sfr-e0015"></a>
### SFR-E0015 — function may not return

Category `structure`. Some path through the function reaches the closing `}` without `return`. For a closure (v0.25), the body neither ends in an expression, its value, nor returns on every path. `repeat` and `for` are not treated as always returning, because they may run zero times. A function declared without `-> type` (v0.72) returns nothing and may end without `return`; it is never this error.

<a id="sfr-e0016"></a>
### SFR-E0016 — return outside a function

Category `structure`. `return` was written in `main`. `main` does not return a value. Since v0.74 also a `return` in a block inside a contract clause: a clause is a condition, and never returns for its function.

<a id="sfr-e0017"></a>
### SFR-E0017 — unreachable statement

Category `structure`. A statement follows a statement that always returns, such as `return` or an `if` / `else` that returns on every path, or follows `break` or `continue`. Since v0.72 one kind of statement is accepted there without a diagnostic: a `return ...` or a `panic(...)` written after every path has already returned or panicked, such as a final `return 0` after an `if` / `else` that returns in both branches. It can never run, it is still type-checked (a `return "x"` in a function that returns `int` is `SFR-E0008`), and the move checker does not count what it names. Any other statement there is this error, and so is any statement, a `return` included, after `break` or `continue`.

<a id="sfr-e0018"></a>
### SFR-E0018 — empty array has no element type

Category `type`. `[]` needs a type on the binding (`xs: [int] := []`) or at least one element. `expected_type` is `[element]`.

<a id="sfr-e0019"></a>
### SFR-E0019 — division or remainder by zero

Category `runtime`. `check` accepts the program. `run` reports this when the right operand is zero, for `int`s and, since v0.26, for `float`s (`1.0 / 0.0` is this error, not infinity), and since v0.30 for `decimal`s. The message says whether it was division or remainder. Since v0.70 also `div(m, by, r)` with a `by` of zero, `prorate(m, part, whole, r)` with a `whole` of zero, and `ratio(a, b)` with a `b` of zero. Since v0.71 also `div(a, b, places, r)` of two decimals with a `b` of zero; a literal zero divisor of `/`, `x / 0d`, is `SFR-E0099` before the program runs, and `/` by a divisor known only at run time does not compile.

<a id="sfr-e0020"></a>
### SFR-E0020 — integer or float overflow

Category `runtime`. A checked `i64` operation did not fit, including `i64::MIN / -1` and negating `i64::MIN`. SARFAR does not wrap. Since v0.26 this is also a `float` operation whose result is too large to be finite (`1e308 * 10.0`, `pow(10.0, 400.0)`), and `to_int(x)` for an `x` outside `int`. Since v0.30 also a `decimal` result that does not fit (about 38 digits). A `decimal` result that fits but needs more than 18 places is `SFR-E0100` (v0.71), not this error. Since v0.46 also a `money` result that does not fit (about 38 digits of minor units), including `money(amount, code)` for a huge amount. Since v0.70 `mul`, `div`, `prorate`, `convert`, and `convert_div` form the exact product before they round it once. Since v0.71 that product, and every intermediate of decimal `+`, `-`, `*`, `/`, `%`, `mul`, `div`, `ratio`, and `allocate`, is formed in 256 bits, so this error means the result itself does not fit: two 18-place numbers of 20 digits each multiply, `100000000000000000000d / 0.000000000000000001d` is `10^38`, and an amount of `10^30` converts at a rate of 18 places. Negating the smallest `decimal` says `decimal overflow` (v0.71), not integer overflow. Since v0.58 also `len(r)` of a range with more numbers than the largest `int`, such as `len(-9223372036854775808..=9223372036854775807)`, which has 2^64; counting through such a range, `contains`, and `step` never overflow.

<a id="sfr-e0021"></a>
### SFR-E0021 — index out of bounds

Category `runtime`. The index is negative or greater than or equal to the array length. v0.1 does not support negative indexes from the end.

<a id="sfr-e0022"></a>
### SFR-E0022 — negative repeat count

Category `runtime`. `repeat` evaluated to an `int` less than zero. The body is not entered. Zero is allowed and runs the body no times.

<a id="sfr-e0023"></a>
### SFR-E0023 — recursion limit exceeded

Category `runtime`. The interpreter refuses to nest more calls than its heap-frame cap. The default is 100000 (`SARFAR_RECURSION_LIMIT` overrides it with a positive integer). `main` does not count. The cap is not a language rule and it is not a host-stack limit: call frames live on the heap.

<a id="sfr-e0024"></a>
### SFR-E0024 — cannot read source file

Category `io`. The CLI could not read the path as UTF-8. The process exits 3. Under `sarfar test <dir>` (v0.40) it is also reported for a directory under it that cannot be listed and for a test file whose path is not valid UTF-8; the other files still run. Since v0.79 also for an audit log that `sarfar run --audit FILE` cannot create (``cannot write the audit log `FILE`: ..., so the program did not start``), or whose path is a symbolic link (``...: it is a symbolic link, ...``; the log never follows one): the program does not run, and the fix asks for a file in a directory that exists and may be written. `sarfar audit summarize FILE` reports a log it cannot read the same way.

Since v0.59 `sarfar run` without a file, inside a package, reports it for a package with no main file (`main.sfr`, or the `main` its `sarfar.toml` names), such as a library package, with a fix that says how to name one.

Since v0.47 a path given on the command line that is not valid UTF-8 is this error too, never a crash: the file or directory of `run`, `check`, `test`, or `fmt`, or the `DIR` of `--allow-read=DIR` or `--allow-write=DIR`. The message shows the path with `U+FFFD` for the bytes that are not UTF-8, as in ``cannot read `caf�.sfr`: the path is not valid UTF-8``; JSON output (`--output json`) is the usual report. Nothing is read. Any other argument that is not UTF-8 is a usage error (exit 2).

<a id="sfr-e0025"></a>
### SFR-E0025 — interpreter invariant failed

Category `runtime`. The interpreter hit a state the checker should have rejected. Treat it as a bug in `sarfarc`.

<a id="sfr-e0026"></a>
### SFR-E0026 — if condition is not bool

Category `type`. An `if` or `while` condition, or a `match` guard (v0.27), was not `bool`. `expected_type` is `bool` and `actual_type` is the type that was found. `!`, `&&`, and `||` still report a non-bool operand as `SFR-E0008`. Since v0.74 also a contract clause that is not a `bool`: ``a `requires` clause must be a `bool`, found `int` ``, and the same for `ensures` and `invariant`. The fix shows a condition on the value as written: `requires n + 1 > 0` for an `int`, `sign(m) > 0` for `money`, `len(xs) > 0` for an array or a string, `.is_some()` and `.is_ok()` for an `Option` and a `Result`.

<a id="sfr-e0027"></a>
### SFR-E0027 — repeat count is not int

Category `type`. A `repeat` count was not `int`. `expected_type` is `int` and `actual_type` is the type that was found. A count that is an `int` less than zero is the runtime error `SFR-E0022`, not this code.

<a id="sfr-e0028"></a>
### SFR-E0028 — use of a moved value

Category `ownership`. A value that moves (an array, map, set, tuple, struct, enum value, or `dyn` value) was moved, then used again. `expected_type` is the type of the binding and `actual_type` is `moved`. Values of a copied type (`int`, `float`, `decimal`, `money`, `bool`, `string`, `range`, and function values) are copied, so they do not produce this error; `string` is copied since v0.68, and was moved before. The program does not start. Since v0.69 only a move on a path that reaches the use counts: a move in a branch that ends in `return` or `panic` does not, so `if flag { return out }` followed by `return out` is fine, while a branch that moves and goes on still makes the value moved after it. A move before `break` leaves the value moved after the loop, and so does one before a loop that may run zero times, even if the loop body assigns the value again.

Since v0.81 the fix names one edit. When the value was moved into a parameter of a function in the same file that could be a borrow, it is that function's declaration: `` `spread` only reads `wt`, so let it be borrowed: on line 1 write `spread(total: money[EUR], weights: &[decimal]) -> [money[EUR]]`. The calls stay as they are: each lends `wt`. `` It is offered only after the changed program was checked: the error is gone and there is no new one, at any call. Otherwise it is the `clone` and its place, `` `a` is moved on line 5. Write `clone(a)` there in place of `a` ```, on each line when several branches move it, and for a closure a copy made before it. When such a function calls another one that has to be declared the same way, the fix gives both declarations. It never names a line of another file. See "Borrows passed on, and options read in place" in `memory-safety.md`.

<a id="sfr-e0029"></a>
### SFR-E0029 — non-copy element moved out of an array

Category `ownership`. Indexing a stored array, or reading a field of a stored struct, tried to move an element or field that is not of a copied type, such as a `[T]` or a struct. `expected_type` is `a copied type` (`int or bool` until v0.67) and `actual_type` is the element type. Copy the element with `clone(name[...])`. Since v0.72 the fix also offers a borrow where one compiles: for `t := plan.tiers[i]` (a local without `mut` or a type) it is `t := &plan.tiers[i]`, which reads the part in place while `plan` stays unchanged, or `t := clone(plan.tiers[i])`; for the source of a loop, `for t in plan.tiers`, it is `for t in &plan.tiers` or `for t in clone(plan.tiers)`. Anywhere else (a `mut` local, an argument passed by value, an element of a new array, a returned value) only the `clone` is offered. A `string` element or field is copied out since v0.68 (`s := parts[0]`, `d := inv.due_date`), so it does not produce this error. Indexing a temporary array may still move the element out. An index that is not `int` stays `SFR-E0008`.

Since v0.81 `unwrap_or`, `unwrap_or_else`, and `expect` on a field or an element that is an `Option` or a `Result`, and `ok` on a `Result`, are not this error when everything inside is of a copied type: `l.paid.unwrap_or(zero)` with `paid: Option[money[EUR]]` reads a copy. `Option[[int]]` still is.

<a id="sfr-e0030"></a>
### SFR-E0030 — move of an outer value inside a loop

Category `ownership`. An array, struct, or other value that moves, declared outside `repeat`, `for`, or `while` was moved inside that loop (a `string` is copied since v0.68), on a path that reaches the loop's next iteration: the end of the body, `continue`, or the `while` condition, which runs again every time. The next iteration would see a moved value, so this is rejected even when the loop runs once. Since v0.69 a move followed, on every path, by `return` or `panic` before the loop can go round again is not this error (`if bad { return out }`, `n := total(seen)` then `return n`), and neither is a move followed by `break` out of that loop, which leaves the value moved after the loop (`SFR-E0028` on a later use); a value declared outside an outer loop is still this error when the `break` only leaves an inner one. `expected_type` is the type of the binding and `actual_type` is `moved inside a loop`. Copy it with `clone`, move it once before the loop, or `return` right after the move. The diagnostic is listed in source order among the others.

Since v0.81 the fix is one edit: the declaration of the function that takes the value, when a borrow would do (see `SFR-E0028`), or `clone(items)` in place of `items` where the diagnostic points, also in a struct literal, `Payment(items: clone(items))`.

<a id="sfr-e0031"></a>
### SFR-E0031 — reference type outside a parameter

Category `type`. A borrow type `&T` or `&mut T` was written somewhere other than the whole type of a function parameter: on a local binding (`x: &int := ...`), or inside another type (`[&int]`, `-> [&int]`). Since v0.6 a function may return `&T` or `&mut T` as its whole return type, and since v0.7 a local may hold one. A `mut` borrow local (`mut r := &x`) is also this code: a borrow local cannot be re-pointed. `expected_type` is `parameter type` and `actual_type` is the type that was written. Borrows are second-class in v0.4 so that a loan can never outlive the call that made it. Use the owned type, or `clone` the value. A function value never returns a borrow (v0.25), so naming a function or method that returns one as a value, `f := Bag.first` for `first(self: &Bag) -> &int` (v0.50), is this code too.

<a id="sfr-e0032"></a>
### SFR-E0032 — borrow in the wrong place

Category `ownership`. `&expr` or `&mut expr` appeared somewhere other than directly as a function argument or as the source of a `for` loop, or the borrowed expression is not a place: a name, or a name followed by indexes such as `xs[i]` or `grid[r][c]` (`&(1 + 2)`, `&f()`, and `&[1, 2][0]` are this code). Since v0.72 a built-in that only reads its arguments (`len`, `contains`, `slice`, `join`, `to_string`, the string and number built-ins) takes `&place` for any of them and reads the place, so `for i in 0..len(&key)` is accepted wherever a call may be written; `&mut place` there is this error, whose fix is the whole call without the borrow, `contains(xs, 1)` for `contains(&mut xs, 1)`, and so is `&place` where the value would be kept, as the second argument of `push`. Since v0.72 this is also the receiver of a built-in written as a method that changes it, `make().push(1)`, when it is not a place: the fix binds it, `mut tmp := make()`, then `tmp.push(1)`. A written `&mut` of a value without a name says the same, `mut tmp := ...` and `&mut tmp`. Pass `&name` straight into the call, bind a temporary to a name first, or use `clone`. Since v0.58 a field of a range, `&r.start` or `&mut r.end`, is not a place either: copy the number into a local and lend that, or assign a new range to `r`.

<a id="sfr-e0033"></a>
### SFR-E0033 — borrow does not allow mutation

Category `ownership`. Either `&mut x` borrowed a binding that is not `mut` (or a parameter that is only `&T`), or code assigned through a shared borrow (`s = ...` or `s[i] = ...` where `s: &T`). `expected_type` is the borrow that would allow it (`&mut` or `mut binding`) and `actual_type` is what was found. Declare the owner with `mut`, or take the parameter as `&mut T` and pass `&mut x`. For the element of a loop over `&xs` or `&m` (v0.54), the fix says to loop with `&mut` instead, `for x in &mut xs`. A constant (v0.36) is lent only as `&`: `&mut NAME`, or calling a `self: &mut` method on it, is this error. Since v0.72 so is a built-in that changes its first argument written as a method, `xs.push(v)`, `xs.pop()`, `xs.sort()`, or `xs.reverse()`, on a receiver that is not `mut` or is a `&T`: the receiver is lent as `&mut`, as to a `self: &mut T` method. When the receiver, or the place of a written `&mut`, is a loop variable, the fix is the one an assignment to it gets (v0.54): `for row in &mut grid` over a value that can be lent as `&mut`, a copy in a `mut` local (`mut row2 := row`) for the variable of a loop that owns its elements, which cannot be declared `mut`, and `mut row2 := clone(row)` where the loop is over a `&T` parameter.

Since v0.81 the fix for a value that is not declared `mut` names the line and the declaration to write, as for `SFR-E0012`.

<a id="sfr-e0034"></a>
### SFR-E0034 — move out of a borrow

Category `ownership`. An array, struct, or other value that moves, and that is only borrowed, was moved: passed by value, bound with `:=`, returned, or (until v0.71) looped over with `for v in p`. Since v0.37 that includes a borrowed tuple taken apart with `(a, b) := p`, and until v0.71 a borrowed array looped over with `for (a, b) in p`. Since v0.72 `for v in p`, where `p` is a borrow or a place inside one (`for line in inv.lines` with `inv: &Invoice`), is not this error: the loop borrows `p`, exactly as `for v in &p` does, so `v` is a borrow of each element and moving `v` out is this error. The same applies to the loop variable of `for v in &xs`, and of `for v in &mut xs` and the value of `for key, value in &mut m` (v0.51). `expected_type` is the owned type and `actual_type` is the borrow type. Use `clone(p)` for an owned copy. Since v0.72 the fix offers a borrow only where one can be written: `t := &p` for `t := p`, and `for v in &p` for a loop over a capture that the closure around it changes (the closure holds it as a `&mut` loan, v0.62, which the loop cannot move); for an argument taken by value, an element, or a returned value, only the `clone`. Values of a copied type read through a borrow, `int`, `bool`, and `string` (v0.68) among them, are copies and do not produce this error. Since v0.27 this is also a move inside a `match` guard, which may only read.

Since v0.81 `o.unwrap_or(0)` with `o: &Option[int]` is not this error (see `SFR-E0029`).

<a id="sfr-e0035"></a>
### SFR-E0035 — conflicting use of a borrowed value

Category `ownership`. A borrow overlapped another use of the same binding:

- One call passed `&mut x` and also mentioned `x` in another argument, including `&x`, a second `&mut x`, a move, or a read such as `x[0]`. Since v0.72 there is one exception, for the `&mut` loan that is the call's first argument or the receiver of its method: a later argument may read `x` into a value of its own, as in `m.insert(k, m.get(k).unwrap_or(zero) + v)`, `xs.push(xs.len())`, and `push(&mut xs, xs[0])`. Every argument is evaluated before the callee runs, so the read is over before the `&mut` loan is used. A read is a plain read, which copies, or a shared loan made inside a nested call that returns an owned value. Still this code next to the `&mut` loan: a move, a second `&mut`, a borrow that is itself passed to the call (`f(&mut x, &x)`), a borrow a nested call returns (`f(&mut xs, first(&xs))`), a closure that changes `x`, and any mention when the `&mut` loan is not the first argument. Since v0.72 the arguments of a built-in that only reads them are checked against each other too: `xs.contains(xs.pop())` and `contains(xs, pop(&mut xs))` read the array before the later argument changes it, and were accepted until v0.71. The fix names what to write, chosen so that it compiles: an argument that changes or reads `x` is evaluated first in a statement of its own, quoted as it is written (`changed := xs.pop()`, `value := len(xs)`), then passed by name; where the other argument moves `x` or passes on a borrow of it, `before := clone(x)`; for two borrows of an array of numbers side by side, `first := xs[0]`.
- One call passed `&x` and also moved `x` in another argument.
- A statement inside one argument of a call assigned `x`, or assigned into it (`xs = [1]` or `p.items = []` in a branch of an `if` used as a value), while another argument of that call holds a `&x` or `&mut x` loan that is still alive (v0.72). The loan was made for the value as it was, perhaps for one element of it. Until v0.71 `inc(&mut xs[5], if c { xs = [1] 0 } else { 1 })` was accepted and stopped the interpreter with `SFR-E0025`. Assign in a statement of its own before the call.
- The body of `for v in &xs` assigned to `xs`, assigned into `xs[i]`, or passed `&mut xs`.
- The body of `for v in &mut xs` mentioned `xs` at all. Reach the elements through `v`. Likewise the body of `for key, value in &mut m` (v0.51) mentioned `m`: reach the values through `value`, and `insert` or `remove` after the loop.
- One call passed a closure that changes `x` (v0.62), which lends `x` to the closure as `&mut x`, and also mentioned `x` in another argument: `&x`, a read, a move, or a capture by another closure. The message says the closure changes it. Two closures that both change `x` are `SFR-E0089`.
- While a borrow local `r := &xs` is live, `xs` was assigned, assigned into, lent as `&mut`, or moved. While `r := &mut xs` is live, `xs` was mentioned at all. The loan ends after the last statement that uses `r` (or a borrow made from `r`), and at the latest with the block that declares `r`.

An element loan (`&xs[i]`, `&mut xs[i]`) counts as a loan of all of `xs`, so `f(&mut xs[0], &xs[1])` is this code even though the elements differ.

`actual_type` is `borrowed` or `borrowed by a loop`. Copy what you need into a local before the call, make the call in two steps, or loop over `clone(xs)` when the body must change `xs`. A name that shadows `xs` inside the loop is a different binding and is not affected.

<a id="sfr-e0036"></a>
### SFR-E0036 — returned borrow does not point into a parameter

Category `ownership`. A function that returns `&T` or `&mut T` returned a borrow that is not rooted in one of its borrowed parameters: `return &local`, `return &loop_variable`, or a call such as `return first(&local)` whose borrowed argument is a local. When the function returns, its locals are dropped, so such a borrow would dangle. Return `&param` or `&param[i]` where `param` is a `&` or `&mut` parameter (a `&mut` result needs a `&mut` parameter), or return an owned value instead.

<a id="sfr-e0037"></a>
### SFR-E0037 — pop from an empty array

Category `runtime`. `pop(&mut xs)` ran when `xs` had no elements. Output written before the error is kept. Check `len(xs) > 0` first.

<a id="sfr-e0038"></a>
### SFR-E0038 — `break` or `continue` outside a loop

Category `structure`. `break` or `continue` appeared where no `while`, `for`, or `repeat` encloses it, including directly in a function body. To leave a function early, use `return`. It is also reported when a `break` or `continue` sits in a branch of an `if` or `match` used as a value (v0.22), even inside a loop, because the branch cannot leave the half-built value behind; a loop written inside the branch may use them.

<a id="sfr-e0039"></a>
### SFR-E0039 — unknown type

Category `name`. A type position (a parameter, a return type, a local's annotation, or a struct field) names something that is neither a built-in type nor a declared `struct`. The type is treated as unknown from then on, so it does not cascade into type mismatches. Declare the struct, or fix the spelling. A trait written where a type is expected, `x: &Describe`, is this error, and since v0.56 its fix suggests `&dyn Describe` or a bound `[T: Describe]`. Since v0.58 `impl Trait for range` and `impl range { ... }` are this error too: `range` is a built-in type, but it implements no trait and has no methods of its own, so the fix keeps the range in a struct, which can, or passes it to a function.

<a id="sfr-e0040"></a>
### SFR-E0040 — no such field

Category `type`. `value.field` read or assigned a field the struct does not declare, `value.name(...)` or `Type.name(...)` called a method or associated function the type does not have (v0.14), or used `.` on a value that is not a struct (`int`, `string`, `bool`, an array, or an enum value, whose fields are read with `match`). `Enum.Variant` naming a variant the enum does not have is also this code. So is calling a method on a type parameter that none of its bounds declares (v0.23), or one that two of its bounds both declare, and `t.2` on a tuple of two elements (v0.32). Since v0.50 `Type.name` without a call, naming a method or associated function that the struct or built-in type does not have (`Point.nope`, `int.nope`), is this code too. Since v0.56 so is a method called on a `dyn` value that none of its traits declares (inherent methods of the concrete type are not reachable through the `dyn`), one that two of the traits after `dyn` both declare, and a field read on a `dyn` value, which has none; the suggestion lists the traits' methods. So is a method called through a trait, `Shape.area(&s)`, whose fix calls it on the value, `s.area()`, which on a `dyn` runs the method of the value's own type, or through a type that implements the trait, and `Shape.nope` naming a method the trait does not declare, whose fix lists the trait's methods. Since v0.58 so is a field of a range other than `start`, `end`, and `step`, and a method called on a range that is not a built-in taking a range (`r.size()`), whose fix names the built-in functions that take a range, `len(r)`. Since v0.72 `value.name(args)` is not this error when the value's type declares no method `name` and `name` is a built-in function whose first parameter accepts the value: it is the call `name(value, args)`, so `xs.push(v)`, `xs.len()`, `s.trim()`, `s.split(",")`, `m.amount()`, and `r.len()` are accepted (see `grammar.md`). Still this code: a built-in whose first parameter does not accept the value (`n.push(1)`, `xs.trim()`), the built-ins that have no method form (`print`, `panic`, `assert`, `assert_eq`, `read_file`, `write_file`, `env`, and since v0.76 `secret`, `reveal`, `redact`, and `env_secret`), and a name the program declares as a function or type, which is then not the built-in anywhere. When `name` is a function the program or the prelude declares that takes the value first and that many more arguments, the fix is the plain call as it would be written, `total(xs, 2)` for `xs.total(2)` (`total(&mut xs, 2)` when its first parameter is `&mut`). Otherwise the fix shows the function's declaration and offers no call, and when the function has a built-in's name, such as a program's own `len(s: string)`, it says that this function took the built-in's place. The suggestion lists the struct's fields. `actual_type` is the field name, or the value's type when it is not a struct.

Since v0.73 a `date` has no fields: `d.year` or `d.weekday`, a date built-in read as a field, is this error, and the fix names the call both ways, `d.year()` (a built-in written as a method, v0.72) and `year(d)`.

<a id="sfr-e0041"></a>
### SFR-E0041 — invalid struct literal

Category `type`. A struct literal must name every declared field exactly once: `Point(x: 1, y: 2)`. This code covers a missing field, a field given twice, a field the struct does not have, positional arguments to a struct (`Point(1, 2)`, `Point()`), and named arguments to a function (`add(a: 1, b: 2)`). A field value of the wrong type is `SFR-E0008`. Since v0.41 a field with a default value may be left out, and so may every field when the literal ends with `..base`. This code then also covers a default that is not a constant expression, by the rule for a constant's value (`SFR-E0062`): a call (`panic(...)` too), a function, a closure, `if`, `match`, `?`, or a name that is not a constant, including as `..base`, reported at the first such part; a default for a field whose type depends on a type parameter, a struct literal inside a default that leaves out fields, and `..base` on an enum variant.

`Enum.Variant` without a call, for a variant that has fields, where a value that is not a function is expected (`s: Shape := Shape.Circle`), is this code: the fields are needed. Since v0.65, where a function type or nothing in particular is expected, the variant is the function that builds it, taking its fields in their declared order (`map(&radii, Shape.Circle)`), so this is no longer an error there; before v0.65 it was, with the closure `fn(r) { Shape.Circle(r: r) }` as the fix.

<a id="sfr-e0042"></a>
### SFR-E0042 — struct contains itself

Category `structure`. A struct holds itself through its fields, directly (`struct A { a: A }`) or through other structs (`A { b: B }`, `B { a: A }`), so no value of it could ever be built. Holding it inside an array is fine, because an array may be empty: `struct Tree { value: int, kids: [Tree] }`.

<a id="sfr-e0043"></a>
### SFR-E0043 — invalid `match` arm

Category `type`. This covers a `match` on a value that is not an enum, struct, `int`, `string`, `bool`, or tuple (v0.27 added `int`, `string`, and `bool`, v0.37 tuples, v0.66 structs), an arm naming a variant the enum does not have, two arms for one variant (or for one literal value) when the first has no guard, an arm binding a field the variant does not have, and an `else` arm that is not last or appears twice. Since v0.31 it also covers a nested pattern that does not fit its field (an unknown variant, a variant of another enum, a struct pattern with another name, or a literal for a field that is not an `int`, `string`, or `bool`), and an arm for a variant after an arm that matches all of that variant. Since v0.27 it also covers a literal arm on an enum, fields on an arm of an `int` / `string` / `bool` match, a pattern that is not a single literal (`1 + 1`, an interpolated string), and an arm that can never run because an earlier name arm without a guard matches every value. Since v0.37 it also covers a tuple arm in a `match` that is not on a tuple, a literal or variant arm in a `match` on a tuple, an arm or `else` after an unguarded tuple arm that matches every tuple, a literal, variant, or struct pattern inside the pattern of `for (a, b) in ...` or `(a, b) := ...` (until v0.66, when struct patterns became allowed there and literals and variants of enums with several became `SFR-E0092`), and a tuple pattern in a `for` loop over `&mut`, including the value of `for key, (a, b) in &mut m` (v0.51); since v0.54 a body that writes one of that pattern's names gets no `SFR-E0012` besides. Since v0.42 it also covers range patterns that do not fit: a range on anything but an `int` (a `string` or `bool` subject, a field of another type, or a variant position on an enum), a bound that is not an `int` literal (`1..="z"`, `1.5..=2.5`), and a range that matches no value (`5..=1`, `5..5`, `..-9223372036854775808`). In a `match` on an `int`, `string`, or `bool`, it covers a literal or range alternative whose every value earlier unguarded patterns of the `match`, or earlier alternatives of the same arm, already match (`1 | 1`, `5` after `1..=9`, `2..=8` after `1..=5 | 6..=9`); on an enum, a variant alternative after a pattern that matches all of that variant (`Circle | Circle(r: 1)`); and on a tuple, an arm after one with an alternative that matches every tuple (`_ | (1, 2)`). Ranges that only overlap are fine. The pattern of `for (a, b) in ...` or `(a, b) := ...` takes no or-pattern or `name @` binding either: those stay in `match` (a range there was this error until v0.66 and is `SFR-E0092` since). Since v0.66 it also covers, in a `match` on a struct, an arm that names another struct or a variant (the fix names the subject's struct), a literal or range arm, and an arm after one that matches every value; in `for` and `:=`, a struct or variant pattern for a value of another type, and a field the struct or variant does not have; and a struct pattern in a loop over `&mut`, as for a tuple pattern. A tuple arm and a single value cannot be alternatives of one arm (`(1, 2) | 3`). Bind a field as `Variant(field)`, or rename it as `Variant(field: name)`.

Since v0.81 a name alone, or `_`, stands for the one field of a variant that has exactly one: `Some(d)` is `Some(value: d)`. What is still this error there is a name that would bind every value and reads as something else: a name that a local, a parameter, or a constant in scope has already (`Some(approved)`; the fix gives the test, `Some(value) if value == approved`, and the binding on purpose, `Some(value: approved)`), a variant with fields, a variant of another enum, a name that starts with a capital letter, a name one letter away from a variant of the field's enum, or one letter away from the field's own name in an arm that uses that name for something outside. Each fix is the pattern to write (`grammar.md`, "A name alone for the one field"). `Some(d: x)` and, for a pair, `Some(a, b)` get `Some(value: x)` and `Some(value: (a, b))`. The names of a refused pattern have no known type, so the arm's body reports nothing about them, and a `match` with a wrong pattern is not also reported as not covering its values (`SFR-E0044`).

<a id="sfr-e0044"></a>
### SFR-E0044 — `match` does not cover every variant

Category `structure`. A `match` without an `else` arm must have an arm for every variant of the enum. `actual_type` lists the missing variants. Add those arms, or end the `match` with `else { ... }`. An arm with a guard (v0.27) covers nothing, since it may not run. Nested patterns (v0.31) cover what they match: arms whose patterns only match some values of a variant leave the rest uncovered. A `match` on an `int` or `string` needs `else` or a name arm without a guard; on a `bool`, unguarded `true` and `false` arms also cover every value. A `match` on a tuple (v0.37), or since v0.66 on a struct, needs `else`, a name arm without a guard, or unguarded tuple (struct) arms that together cover every value, where a struct pattern whose fields all match anything, such as `Point()` or `Point(x, y)`, covers the struct; `missing_case` (v0.64; shown as `= missing case:`) is then one value no arm matches, written as a pattern, such as `(false, _)` or, for a struct, `Point(x: 1)` with the fields that may be anything left out, with an `int` or `string` that no arm lists shown as one, such as `(1, 1)`; `actual_type` holds the same text, as it did alone from v0.37 to v0.63. For an enum, `actual_type` lists the missing variants, as before. Since v0.37 arms may also cover an enum variant together through several fields. An or-pattern (v0.42) covers what each of its alternatives covers, at the top of an arm or nested, so `None | Some(value)` covers an `Option`, `true | false` a `bool`, and `(true, _) | (_, true)` with `(false, false)` a `(bool, bool)`. Literals and ranges (v0.42) never cover every `int`, even when together they span all of them (`..0 | 0 | 1..`): add `else` or a name arm. In a tuple, the missing `int` shown is the smallest from 0 up that no literal or range takes, or else the largest below 0, or `_` when they take every `int`.

<a id="sfr-e0045"></a>
### SFR-E0045 — invalid `self` parameter

Category `structure`. In an `impl T` block, a parameter named `self` must be the first one and have type `T`, `&T`, or `&mut T`. `self: &T` lends the receiver for reading, `self: &mut T` lends it for writing, and `self: T` moves it into the method. A function without `self` is an associated function, called `T.name(...)`. In a `trait` (v0.23), every method must take `self` first, typed `Self`, `&Self`, or `&mut Self`, because a call is resolved from its receiver; a trait has no associated functions.
<a id="sfr-e0046"></a>
### SFR-E0046 — nested too deeply, or too large

Category `parse`. Since v0.79 also a source file of more than 999,999 lines (`sarfarc::sources::MAX_LINES`), whatever reads it (`run`, `check`, `test`, `fmt`, an import, an editor's buffer, the `source` of a `sarfar mcp` tool): the lexer stops at the limit, so every line of a program keeps a number below the prelude's, by which the compiler tells the two apart. Expressions, blocks, `else if` chains, operator chains (`1 + 1 + ...`), postfix chains (`a.b().c[0]...`), string interpolations, or (since v0.37) patterns, or (since v0.79) types (`[[[int]]]`, `Option[Option[...]]`, `&&int`, `fn(fn(...) -> int) -> int`) are nested more than 1000 levels deep. The lexer or parser stops at the limit and reports this once, so no later pass sees a tree that deep and the compiler never runs out of stack. Split the code, for example by binding parts of an expression to locals. The limit is `sarfarc::MAX_NESTING`.

Since v0.79 also a program too large to check in bounded time and memory:

- **A type of more than 4,096 parts** (`sarfarc::MAX_TYPE_PARTS`), each name, list, tuple, function, and type argument one: ``the type of this expression has more than 4096 parts``. Types are trees, and one line can make a type twice as large as the last, `t1 := (t0, t0)`; twenty such lines made the checker build a type of a million parts and take gigabytes. The cap holds wherever a type is built or inferred: a tuple, a call of a generic function or a generic struct or enum (`Option`, `Result`, your own), a map, an array, a closure, or a function type; a substitution whose result would pass it is not made. A literal nested as deep as `MAX_NESTING` allows fits. The fix declares a struct, whose name is one part however much it holds. When the types of all the expressions of a program pass 1,000,000 parts together (`sarfarc::MAX_PROGRAM_TYPE_PARTS`), it is reported once more, and the check stops building types. So a check takes time and memory in proportion to the source times that cap, and `sarfar_check`, `sarfar_run`, and `sarfar_test` under `sarfar mcp` return this diagnostic instead of the server running out of memory.
- **More source than a check or run takes**: ``the program's source is more than 1048576 bytes, its imports included (1048600 bytes read or about to be)``. Under `--strict` (and `"strict": true`) the program and every file it imports may have at most 1 MiB together; without it, 16 MiB (`sarfarc::sources::DEFAULT_SOURCE`, since the third review of v0.79; there was no limit before); `--max-source BYTES` (`"max_source"` under `sarfar mcp`) sets either. The size is tested before the source is lexed, and an import's size is read from the file system before the file is read, so a source over the limit is never parsed, whatever else is wrong in it (the second review tested it after parsing: 8 MiB of `{}` lines took 2.36 GB before the limit was reported). The fix names the flag with the next power of two.
- **A `match` too large to check that it covers every value**: ``this `match` is too large to check that it covers every value: it would take more than 1000000 steps``. Checking that the arms of a `match` cover every value splits the values into cases, and arms on a tuple can double the cases at each element: 31 arms on a tuple of 30 `bool`s, 3.9 KB of source, never finished checking (third review). The check counts its work and stops at 1,000,000 steps (`MAX_PATTERN_WORK` in `types/patterns.rs`); the fix is to match on fewer values at once, nesting one `match` in another, or to end with an `else` arm, which covers every value without the split.
- **A file `sarfar fmt` would make too large**: ``formatted, this file would be more than … bytes, four times its … bytes and 16 MiB besides``. Formatting indents each line by its depth, so a file of blocks nested 900 deep grows by thousands of times (the third review formatted 1 MiB into 3.1 GB). `sarfar fmt` and `sarfar_fmt` stop at four times the source and 16 MiB besides, and take at most 16 MiB of source; the fix is to nest less, moving inner blocks into functions.

<a id="sfr-e0047"></a>
### SFR-E0047 — invalid argument to a built-in

Category `runtime`. A built-in received a value it cannot use: an empty separator for `split`, an empty search string for `replace`, or a negative exponent for `pow` on `int`s. Since v0.26 also `sqrt` of a negative `float`, `pow` on floats whose result is not a number (a negative base with a fractional exponent), and `to_fixed` with fewer than 0 or more than 17 decimals. Since v0.30 also `round_to` with fewer than 0 or more than 18 places. Since v0.34 also `pad_start` or `pad_end` with a fill that is not exactly one character or a width above 1,000,000, `repeated` with a negative count or a result over 1,000,000 characters, `char_code` of a string that is not one character, and `from_char_code` of a number that is not a Unicode character's code. Since v0.46 also `allocate` with no ratios, a negative ratio, or only zeros, `split` of money into fewer than 1 or more than 1,000,000 parts, and `convert` with a rate that is not above zero. Since v0.70 the same for `allocate` with `decimal` or `money` weights, `convert_div` with a rate that is not above zero, and `round_to(m, places, r)` of `money` with fewer than 0 places or more than the currency has. Since v0.58 also `step(r, n)` with an `n` of 0 known only when the program runs (a literal `0` is `SFR-E0082` before it runs), and `to_array(r)` of a range with more than 1,000,000 numbers, whose fix is to loop over the range. Since v0.71 also `div(a, b, places, r)`, `mul(a, b, places, r)`, and `ratio(a, b, places, r)` with fewer than 0 or more than 18 places known only when the program runs. Since v0.61 also `to_fixed` of a `decimal` with fewer than 0 or more than 18 places, `to_base` and `parse_int_base` with a base outside 2 to 36 (each a literal is `SFR-E0087` before the program runs, as is `to_fixed` of a `float` with a literal outside 0 to 17), `pad_center` with a fill that is not exactly one character or a width above 1,000,000, and `group_digits` with a result over 1,000,000 characters. Since v0.71 also `div(a, b, places, r)` of two decimals and `ratio(a, b, places, r)` with fewer than 0 or more than 18 places. Since v0.67 also `env(name)` with a name no platform allows: empty, or with `=` or a NUL character in it, checked before the grant, so it says nothing about the environment. Output written before the error is kept. To split a string into characters, use `chars(s)`. Since v0.74 also `sum(xs)` of an empty `[money]`, which has no currency to give its result; the fix is the two-argument form with the argument as written, `sum(parts, money(0d, "EUR"))`, which starts from a zero that carries the currency. An empty `[int]` or `[decimal]` adds up to zero. Since v0.77 also `to_json` or `to_json_numbers` of a value whose arrays and objects would nest more than 1000 levels deep: `from_json` reads no deeper, and what is written can always be read back. Since v0.78 also `read_line()` at a line of standard input that is not UTF-8 text: before, it ended the input there without a word, so the lines after it were lost and the program went on with what it had read; now it stops, and the fix names `read_input()`, which returns an `Err` the program can handle.

<a id="sfr-e0048"></a>
### SFR-E0048 — type arguments cannot be inferred or do not fit

Category `type`. A use of a generic function, struct, or enum leaves a type parameter undetermined, for example `x := Option.None` or `xs := empty()` with `empty[T]() -> [T]`. Or a type is written with the wrong number of type arguments, for example `Box` or `Box[int, int]` for `struct Box[T]`, or `Set[int, int]` (v0.38). An empty `{}` with no expected type, for a map or a set, is also this error. Add an annotation that fixes the type (`x: Option[int] := Option.None`), or write every type argument. Since v0.75 `money` takes one currency code in brackets, `money[EUR]`: two, `money[EUR, USD]`, are this error, whose fix says to name one currency or to write plain `money`; a code the table does not have is `SFR-E0071`. Since v0.77 `from_json(text)` takes the type it decodes into from the place its result goes, as `Option.None` takes its type argument: where nothing names it (`x := from_json(text)`, a `match` on the call, an argument of a generic function), the message is `` `from_json` does not say what type it decodes into ``, and the fix gives the three ways to say it, `` `<Type>.from_json(text)` `` for a struct or an enum, `` `decoded: Result[<type>, string] := from_json(text)` ``, and `` `decoded: <type> := from_json(text)?` ``, each with the argument as written and the type as a placeholder that is no SARFAR, since only the program knows it. A place whose type is not a `Result` (`x: Invoice := from_json(text)`) says so, and its fix is the call with `?`. The bare form never decodes a `Result` itself: `return from_json(t)?` in a function that returns `Result[A, string]`, or `r: Result[A, string] := from_json(t)?`, would read a `Result[A, string]` out of the document, so that a plain `{"x": 1}` is refused and `{"Err": {"error": "..."}}` chooses the error; the message is `` `from_json` here would decode a `Result[A, string]` out of the document, not a `A` ``, and the fix names the three things that can be meant: `` `return from_json(t)` `` without `?`, `` `decoded: A := from_json(t)?` ``, and, for a document that itself holds a `Result`, `` `Result.from_json(t)` ``. `Page.from_json(text)` for a generic `struct Page[T]` without a place that names `T` is the usual message, with the binding to write.

<a id="sfr-e0049"></a>
### SFR-E0049 — `?` cannot pass its failure on

Category `type`. `x?` was used on something that is not an `Option` or a `Result`. Or it was used inside a function whose return type cannot carry the failure: `?` on an `Option` needs the function to return an `Option`, and `?` on a `Result[T, E]` needs it to return a `Result[..., E]` with the same error type. In `main`, `?` is always allowed; see `SFR-E0050`.

<a id="sfr-e0050"></a>
### SFR-E0050 — unhandled `None` or error

Category `runtime`. A `?` in `main` met `None` or `Err(e)`, so the program stopped. The message includes the error value, such as the `permission denied` error of a `read_file` without a grant, which names the grant to ask for: `--allow-read` under the CLI, the `allow_read` argument of the tool call under `sarfar mcp` (v0.47). Output written before it is kept. Handle the failure with `match` or `unwrap_or`, or move the code into a function that returns `Option` or `Result`.

<a id="sfr-e0051"></a>
### SFR-E0051 — import problem

Category `structure`. An `import "path"` could not be used. The file may not exist or not be a readable text file; paths are relative to the importing file's directory. It may resolve outside the directory of the file you run, which is not allowed. The imported file may contain a `main` block, which only the file you run may have. The program may span more than 999 files, or a file may have a million lines or more. Source given to `sarfar mcp` as text (v0.44) has no directory of its own: its imports are resolved against the call's `root` and must stay inside it, and without a `root` every import is refused, with the message ``cannot import `lib.sfr`: this program has no directory to import from``, and nothing is read. The diagnostic points at the `import` line. An `import` inside a block is a syntax error (`SFR-E0005`), because imports are top-level items. In the language server (v0.47) a file open in the editor is imported from its text, saved or not, so a new file that is open but was never saved is not this error; `sarfar run`, `check`, and `test`, and `sarfar mcp`, read the disk only. An aliased import, `import "path" as name` (v0.53), is loaded and confined the same way, and from the editor's text too; problems with the alias itself are `SFR-E0078`.

Inside a package (v0.59) the directory imports must stay in is the package's root, the directory of its `sarfar.toml`, and a file of a dependency must stay in the dependency's root: `import "../app/x.sfr"` in a file of the dependency `geo`, or `import "geo:../app/x.sfr"`, is this error, ``it is outside the package `geo` `` or ``outside the dependency `geo` ``. So is a file that is not there inside a dependency that is, `geo:nope.sfr`, and `geo:` with no file after it. A dependency that cannot be found is `SFR-E0084`.

<a id="sfr-e0052"></a>
### SFR-E0052 — no value from an `if` or `match` branch

Category `type`. An `if` or `match` used as a value (`x := if c { 1 } else { 2 }`) has a branch that produces no value. Each branch is a block whose last statement must be an expression, and that expression is the branch's value. This is reported for an `if` without an `else`, for a branch that is empty or ends in a statement such as `echo(...)` or an assignment, and when every branch leaves with `return`, so nothing is left to give the expression a type. A branch that ends in `return` is fine as long as another branch yields a value. Add the missing `else`, or end the branch with the value it should produce. If you meant a statement, start the line with `if` or `match` instead of binding or passing it. `break` and `continue` cannot leave an `if` or `match` used as a value (`SFR-E0038`).

<a id="sfr-e0053"></a>
### SFR-E0053 — unknown trait

Category `name`. A name used as a trait is not one. This covers `impl Nope for T` and a bound `[T: Nope]` when no `trait Nope { ... }` is declared, and a bound that names a struct, an enum, or a function instead of a trait. Since v0.56 it also covers a name after `dyn` that is not a trait: an undeclared name (`dyn Nope`), a struct or enum (`dyn Circle`), a type parameter, or a built-in type (`dyn int`); the fix lists the traits that can follow `dyn`. Declare the trait, or fix the spelling. A trait is not a type, so `x: &Describe` is `SFR-E0039`, whose fix since v0.56 suggests `&dyn Describe`.

<a id="sfr-e0054"></a>
### SFR-E0054 — `impl` is missing a trait method

Category `structure`. `impl Trait for Type` must define every method the trait declares without a default body (since v0.29 a method with a body may be left out). The message names the missing method and the suggestion gives its signature with `Self` replaced by the type. The diagnostic points at the trait's name in the `impl` line.

<a id="sfr-e0055"></a>
### SFR-E0055 — `impl` has a method the trait does not declare

Category `structure`. A function in `impl Trait for Type` that the trait does not declare, including an associated function without `self`. Move it into a plain `impl Type { ... }` block, or add it to the trait.

<a id="sfr-e0056"></a>
### SFR-E0056 — `impl` method does not match the trait's signature

Category `structure`. A method in `impl Trait for Type` has a different number of parameters, a different parameter type, or a different return type from the trait's declaration once `Self` is replaced by the type. Taking `self` differently counts: `self: &T` in the impl where the trait says `self: &mut Self`. A method in a trait impl also cannot declare type parameters of its own. `expected_type` and `actual_type` hold the two types, and the suggestion gives the signature to write.

<a id="sfr-e0057"></a>
### SFR-E0057 — type does not implement the required trait

Category `type`. A call to a function with a bound, such as `show[T: Describe]`, was inferred to use a type that does not implement the trait. Only structs and enums can implement a trait, so `int`, `string`, `bool`, arrays, and maps always fail. A type parameter of the caller satisfies a bound only when the caller declares the same bound on it: `outer[U](x: &U)` cannot call `show(x)` for `show[T: Describe]`. `expected_type` is the trait and `actual_type` is the type. Add `impl Trait for Type { ... }`, or call the function with another type.

<a id="sfr-e0058"></a>
### SFR-E0058 — too many specialised copies, or a type argument that is too large

Category `structure`. Traits are resolved before the program runs by making one copy of a bounded function for each list of types it is called with (see `docs/types.md`). A bounded function that calls itself with a type built from its own, each time larger (`grow(&Nest(inner: [clone(x)]))`), would need endlessly many. The checker stops and reports this once, at the call that went over, when the program needs more than 256 copies in all (very many function and type pairs also count) or a type argument of more than 64 parts (`Two[Two[...], Two[...]]` that doubles each time). Pass the same type on, or stop the recursion.

<a id="sfr-e0059"></a>
### SFR-E0059 — assertion failed

Category `runtime`. `assert(cond)` found `cond` false, or `assert_eq(left, right)` found two different values (v0.24). The message quotes the checked expression as the formatter prints it, and `assert_eq` adds both values, with strings in quotes so `1` and `"1"` look different: ``assertion failed: `add(2, 2) == 5` (left: 4, right: 5)``. In `main` the program stops, keeping the output written so far. Under `sarfar test` only the test that failed stops; it is reported with its output and this diagnostic, and the other tests still run. Fix the code under test, or the expectation if that is what is wrong.

<a id="sfr-e0060"></a>
### SFR-E0060 — a closure cannot capture a borrow

Category `ownership`. A closure (`fn(...) -> ... { ... }`, v0.25) uses a name from outside it that holds a borrow: a `&T` or `&mut T` parameter (including `self: &T` in a method), a borrow local such as `r := &xs`, or the variable of a `for v in &xs` loop. A closure is a value that can be stored, returned, and called later, after the loan has ended, so it cannot keep one. Copy what the closure needs into an owned local before making it, for example `by := self.by` or `copy := clone(xs)`, and use that local inside. A borrow of a copied type, such as the variable of `for name in &names` over strings (v0.68), is copied with `copy := name`, and the fix says so. `expected_type` is `owned value` and `actual_type` is the borrow's type. The diagnostic points at the closure. Since v0.65 it also covers a bound method (`p.into_pair`, `c.bump`) whose receiver's local is a borrow and whose `self` is `T` or `&mut T`: the value would move out of, or hold, what the borrow lends. A method with `self: &T` copies its receiver, so `p.norm` for `p: &Point` is fine. The message names the bound method, and the fix calls it where it is needed. Since v0.74, inside a contract clause, where no local can be declared, the fix is a declared function that takes `&x` and makes the check, called in the clause with `&x`.

<a id="sfr-e0061"></a>
### SFR-E0061 — the program stopped itself

Category `runtime`. `panic(message)` ran, or `expect(message)` (v0.35) found `None` or an `Err`. The message is `stopped: ` followed by the message, and for a `Result` also `: ` and the error. When the stop happens inside the prelude, as for `expect`, the diagnostic points at the program's own call, not into the prelude. Under `sarfar test` only that test stops. Handle the case instead, with `match`, `unwrap_or`, or `?`, if it can really happen.

<a id="sfr-e0062"></a>
### SFR-E0062 — a constant's value is not known before the program runs

Category `structure`. A `const` (v0.36) has a value that is not a constant expression, or constants depend on each other in a cycle. A constant's value may use literals, other constants, unary and binary operators, string interpolation, and arrays, tuples, maps, sets (v0.38), struct literals, and enum variants built from them, plus an element or field of those. A call (including a built-in such as `len`), a function named as a value (or, since v0.50, a method, `Point.norm`), a closure, `if`, `match`, `?`, and any name that is not a constant are reported here, at the first such part, with the reason in the message. A cycle, such as `const A := B + 1` and `const B := A * 2`, or `const A := A`, is reported at the constant where the cycle closes. Since v0.41 a struct literal in a constant may end with `..base`, which must be a constant expression too, and the defaults it leaves out count as part of the value, so `const X := C()` where `C`'s field has the default `X.n` is a cycle. A default value that is not a constant expression is `SFR-E0041`, not this code. Compute such values in a function instead, and pass them where they are needed. Since v0.74 also a constant whose value is a struct with an invariant that reads the constant itself, directly, through another constant, or through a declared function the invariant calls (the clauses of that function included): ``constant `A` depends on itself: the invariant of `P`, checked while `A` is built, reads `A` ``. An invariant runs when the value is built, before the constant exists. Without such a cycle the constants an invariant reads are computed first, wherever they are declared.

<a id="sfr-e0064"></a>
### SFR-E0064 — step limit reached

Category `runtime`. A program or a test took more interpreter steps than it may (v0.40), almost always because a loop never ends or a recursion never stops. Every operation the interpreter runs is one step: in `main` or the test itself, in the functions and closures it calls, and in the prelude (`map`, `sort_by`, and the rest). Copying a value, and a built-in that builds one, also count its size: one step for every element, field, map entry, or set value (v0.38) inside it and for every 1,024 bytes of text, so `split` and `allocate` (v0.46) count one per part; `sort` and `reverse` count one per element, and a set's `union`, `intersection`, and `difference` one per value of both sets they read, on top of the set they build. Moving a value, lending it, and reading one element do not. Since the third review of v0.79 a built-in that parses, tests, or searches a text (`parse_int`, `parse_money`, `is_digit`, `upper`, `find`, and the rest `security.md` lists) also counts one step per 256 bytes of each text it is given, a use of a loan one per 16 steps of its path and per 1,024 bytes of each map key in it, and `read_file` and `write_file` four per part of the path, all before the work. Only a caller that sets a limit gets one. `sarfar test` gives each test 50,000,000 steps, or `N` with `--timeout-steps N`. `sarfar mcp` (v0.44) gives `sarfar_run`, and each test of `sarfar_test`, 10,000,000 steps, or the call's `max_steps`. Each test counts from zero once the constants have been computed (which since v0.79 are held to the same limit). `sarfar run` has no step limit unless `--max-steps N` (v0.79) or `--strict` (100,000,000) sets one; a library caller can set one with `RunOptions::max_steps`. Under `sarfar run` the fix names that flag with the limit doubled, `sarfar run --max-steps 2000`; a test and `sarfar mcp` keep the advice of v0.44, `sarfar test --timeout-steps N` or the `max_steps` argument. Since v0.79 the limit is checked after every operation: once it is spent no further operation runs, loop or not (before, only a loop going round again or a call stopped a run, so straight-line code was never cut off), and a built-in whose work grows with its data is charged before it does the work and stopped before it starts if that passes the limit (`security.md` lists the costs). The message gives the limit: `stopped after 50000000 interpreter steps; this loop or call may never end` when the stop is inside a loop or a call, `stopped after 1000 interpreter steps, the limit, in the middle of this work` in straight-line code of `main` or a test. The diagnostic points at that loop (its condition, or the `for` or `repeat` statement), at that call, or at the operation itself; when it happens inside the prelude, at the program's own call of the prelude function. Output written before the stop is kept. Only that test fails: the other tests, and the other files of a directory run, still run. Since v0.77 a call of `from_json`, `to_json`, or `to_json_numbers` counts one step for every 64 bytes of its text and one for every value it builds or writes, before the work is done, and a call that takes the run past its limit stops at that call: `` stopped after 10000 interpreter steps; this call reads or writes more JSON than the steps left allow ``. Make sure the loop's condition can become false and the recursion reaches its base case; if the work is only long, raise the limit.

<a id="sfr-e0065"></a>
### SFR-E0065 — the alternatives of an or-pattern bind different names

Category `name`. The alternatives of an or-pattern (`a | b`, v0.42) do not all bind the same names, or bind one name at different types. The arm's body and guard run after whichever alternative matched, so each name it uses must be bound by every alternative, to a value of one type. `Some(value: x) | None` is this error, because `None` binds no `x`; so is `1 | n` on an `int`, and `Circle(r: x) | Label(text: x)` when `r` is an `int` and `text` a `string`, which sets `expected_type` to the type in the first alternative and `actual_type` to the other. Alternatives of tuple patterns (v0.37) follow the same rule: `(x, 0) | (0, x)` is fine, and `(x, 0) | (0, y)` is this error. The diagnostic points at the alternative that lacks the name, or at the name that differs. Bind the name in every alternative, or split the or-pattern into separate arms. A name bound twice inside one alternative, as in `x @ Some(value: x)`, is `SFR-E0007`.

<a id="sfr-e0069"></a>
### SFR-E0069 — a closure's parameter type cannot be inferred

Category `type`. A closure leaves out the type of a parameter (`fn(x) { x * 2 }`, v0.45), but nothing gives it. A left-out type comes from the function type the closure is expected to have: the parameter type of the function or method it is passed to, the declared type of a `:=` or of the variable it is assigned to, the return type of the function it is returned from, the type of the struct field it fills, or the element type of a typed array. This error means there is none, as for `f := fn(x) { x }`, `echo(fn(x) { x })`, or a closure called where it is written, or that the expected type names a type parameter that nothing fixes, as for `consume(fn(x) { 1 })` with `consume[T](f: fn(T) -> int)`, where no other argument says what `T` is. The diagnostic points at the first such parameter and names every one. Write the parameter's type, `fn(x: int) { ... }`, or give the closure an expected type, `f: fn(int) -> int := fn(x) { ... }`. `expected_type` is the expected type as far as it is known, such as `fn(T) -> int`, or `null` when there is none; `actual_type` is `null`. A result type alone may be left out anywhere: `fn(x: int) { x * 2 }` takes the type of its body. A closure with the wrong number of parameters is `SFR-E0009`, and a written type that differs from the expected one is `SFR-E0008`. When another argument of the same call already failed, as `&tags.values()` does with `SFR-E0032`, the closure is not reported: that error explains it.

<a id="sfr-e0070"></a>
### SFR-E0070 — money in two currencies

Category `runtime`. Two `money` values (v0.46) in different currencies met where one currency is needed: `+`, `-`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `min`, `max`, `sort`, `contains`, or `assert_eq`, and since v0.70 the two amounts of `ratio(a, b)`, the `part` and `whole` of `prorate`, and the weights of `allocate` when they are `money`. The currency of plain `money` is part of the value, not of its type, so `check` accepts the program and `run` stops here; output written before the error is kept. Since v0.75 a type may name its currency, `money[EUR]`: two amounts whose types name different currencies are refused before the program runs (`SFR-E0107`), and this error is what remains when at least one side is plain `money`. The message names the operation and both codes, such as `` `+` needs money in one currency, found `USD` and `EUR` ``. SARFAR never converts on its own: convert one side first with `convert(m, "USD", rate, Rounding.HalfUp)` and a rate the program supplies, or keep amounts in different currencies apart. `==` on arrays, tuples, structs, and maps compares parts first to last and stops at the first that differs, so it reports this only when no earlier part differs.

<a id="sfr-e0071"></a>
### SFR-E0071 — not a valid amount of money

Category `runtime`. `money(amount, code)`, `convert(m, to, rate, r)` (v0.46), or `convert_div(m, to, rate, r)` (v0.70) was given a currency code that is not in the fixed currency table of `docs/grammar.md` (codes are upper case, so `"usd"` is this error, with `"USD"` as the fix), or `money` was given an amount finer than the currency's minor unit, such as `money(19.999d, "USD")` or `money(0.5d, "JPY")`. Money never rounds on its own. Say how to round the amount with a third argument (v0.70), `money(x, "USD", Rounding.HalfUp)`, which rounds it to the currency's minor unit and still stops for an unknown code. For a code or an amount that comes from outside the program, use `parse_money`, which returns a `Result` instead of stopping. Since v0.75 a type that names a currency the table does not have, `money[EUX]` or `money[eur]`, is this error too, reported before the program runs: the fix names the codes one letter away, or the same letters in upper case (`` `money[EUR]` ``), and what follows `money` in brackets is always one currency code, never a type (`money[int]` is this error, and two codes, `money[EUR, USD]`, are `SFR-E0048`).

<a id="sfr-e0073"></a>
### SFR-E0073 — a function taken from a value without a call

Category `type`. `value.name` without a call names something of the value's type that cannot be bound to the value. Since v0.65 a method can: `p.norm` is a bound method (see `types.md`), and before v0.65 it was this error. What is left:

- an associated function, which takes no receiver: `p.origin` for `p: Point`. The fix names it through its type, `Point.origin`;
- a built-in method of a map or set (`m.get`), where the fix calls it or wraps the call in a closure, or, for a method that changes the map or set, only calls it;
- a trait's method named through the trait (v0.56), `Shape.area`, which names no code: each implementing type has its own. The fix names it through such a type, `Circle.area`, or, when the trait can follow `dyn` and the method does not take `&mut self`, writes the closure for any `dyn Shape`, its parameter types left to the function type expected there or, where none is, written out: `fn(shape: &dyn Shape) { shape.area() }`.

A struct field of that name is read as a field, as before. `actual_type` is the function's type with the receiver's type arguments, or `null` for a map or set method; `expected_type` is `null`.

<a id="sfr-e0075"></a>
### SFR-E0075 — `@allow` declarations do not match the code

Category `capability`. Reported by `check`, and so before `run` or `test` starts, for a program that declares file access with `@allow(...)` (v0.52), or environment variables (v0.67), in any of its files, and for every program under `--strict` (v0.79); a program with no declaration at all is not checked this way without `--strict`. Type and ownership errors come first: this check runs once the program has none. The rules are in `security.md`. The cases:

- **A call without a declaration.** A call of `read_file` needs `@allow(read)` or `@allow(read: "dir")` in the same file, `write_file` needs `@allow(write...)`, and (v0.67) `env` needs `@allow(env)` or `@allow(env: "NAME")`. Every call counts, whether or not the program can reach it: in `main`, a test, a function, a method, a default trait method, or a closure. The diagnostic points at the name of the built-in. A function you declare yourself named `read_file` (or `env`) is not the built-in and needs nothing.
- **An import's declaration the file you run does not cover.** A declaration in an imported file must be covered by one of the same kind in the file you run: an imported `@allow(read)` by any `@allow(read...)`, and an imported `@allow(read: "cache/")` by `@allow(read)` or a directory that contains `cache/`; an imported `@allow(env: "HOME")` by `@allow(env)` or `@allow(env: "HOME")`, and an imported `@allow(env)` by any `@allow(env...)`. The diagnostic points at the imported file's declaration and names the file you run.
- **An unused declaration.** A declaration that nothing needs: no call of its kind in its file, and, in the file you run, no imported declaration that it covers. The fix is to remove it. It is an error, not a warning: no pass emits warnings, and a declaration the program does not use would make every run ask for access (`SFR-E0076`) it never needs.
- **A redundant declaration.** Two declarations of one kind in one file where one already allows everything the other does: the same directory twice (`"data"` and `"./data/"`), a directory inside another (`"data/cache"` beside `"data"`), or anything beside a bare `@allow(read)`; the same variable twice, or a name beside `@allow(env)`. Variable names are compared as written here, on every platform. The diagnostic points at the one that adds nothing.
- **A directory that leaves the program.** The directory is relative to the program's directory and may not leave it: an absolute path (`"/etc"`), a `..` (`"../"`, `"a/../b"`), or an empty string is this error, pointing at the string. Write `"."` for the program's directory itself.
- **Under `--strict`** (v0.79), every call of `read_file`, `write_file`, `env`, `args`, and `read_line` needs a declaration in its own file, whether or not the program declares anything else: `args()` needs `@allow(args)` and `read_line()` `@allow(stdin)`, which take no directory or name (`@allow(args: "x")` is this error; write `@allow(args)`). The fix names the declaration and says it is `--strict` that asks for it. Without `--strict` neither needs a declaration, and one that no call needs is unused, as any.
- **A database** (v0.86). `db_query`, `db_query_one`, `db_query_optional`, `db_execute`, and `db_transaction` need `@allow(db_read: "NAME")` or `@allow(db_write: "NAME")` with the name they use, in the same file, whatever else the program declares and with or without `--strict`. `db_execute`, and a query whose SQL begins with `insert`, `update`, `delete`, or `merge`, need `db_write`, which includes reading. `@allow(db_read)` without a name, or with one that is not a letter followed by letters, digits, and `_`, is this error, and so are both declarations for one name. An imported file's `db_read` is covered by either, its `db_write` by `db_write` only.
- **A name no platform allows** (v0.67). The name in `@allow(env: "...")` may not be empty, or hold `=` or a NUL character. It is a name, not a path: `/` and `..` mean nothing in it.

A malformed declaration, such as `@allow(net)`, `@allow(read, write)`, or `@allow(read: data)`, is a syntax error (`SFR-E0005`), and so is an `@allow` inside a block.

<a id="sfr-e0076"></a>
### SFR-E0076 — a declared capability is not granted

Category `capability`. Reported by `run`, `test`, and the `sarfar_run` and `sarfar_test` tools of `sarfar mcp` (v0.52), before the program or any test starts: nothing has run, `stdout` is empty, and no constant has been computed. The program declares file access in the file you run that the run does not grant. Every declaration that is not met is reported, each at its declaration, and when several grants are missing the fix lists them all. The fix speaks the language of whoever runs the program, as a refused `read_file` does since v0.47: `sarfar run` and `sarfar test` name the flag (`--allow-read=examples/data`), and the `sarfar mcp` tools name the tool argument (`"allow_read": ["examples/data"]`), never both.

- `@allow(read: "data/")` needs a grant that covers the directory: `--allow-read` without a directory, or `--allow-read=DIR` for `DIR` the directory itself or one that contains it (for `sarfar mcp`, `allow_read: true` or a list with such a directory). The fix names the grant, such as `--allow-read=examples/data`, or `"allow_read": ["examples/data"]` under `sarfar mcp`. The directory is the file's as you typed it, joined with the platform's separator, so on Windows it is `--allow-read=examples\data`, and under `sarfar mcp` a JSON string, `"allow_read": ["C:\\work\\data"]` (v0.55). A grant of only a part of the directory is not enough.
- `@allow(read)` needs some `--allow-read` grant; any will do.
- `@allow(env: "HOME")` (v0.67) needs `--allow-env`, or `--allow-env=...` with `HOME` in its list (for `sarfar mcp`, `allow_env: true` or a list with `HOME`); on Windows the name matches without regard to case, as Windows looks variables up. `@allow(env)` needs some `--allow-env` grant. When several names are missing, the fix lists them in one flag, `--allow-env=HOME,LANG`.
- `@allow(db_read: "shop")` (v0.86) needs `--allow-db-read shop=postgres://USER@HOST/DATABASE` or `--allow-db-write` with the same, and `@allow(db_write: "shop")` needs `--allow-db-write`. The fix writes the flag with the name and leaves the user and the database to fill in. No tool of `sarfar mcp` grants one: the fix there names the `sarfar run` flag. Under `sarfar test` a database that is not granted does not keep the file from starting: only the tests that reach it fail (`SFR-E0126`).
- The directory must exist, be a directory, and stay inside the program's directory after symbolic links are resolved; otherwise the message says which.
- A program given to `sarfar mcp` as text has a directory only through `root`, so a declared directory without `root` is this error. A bare declaration does not need one.
- Under `sarfar mcp` (v0.54), directories in the message and the fix are written relative to `root`, `"allow_read": ["data"]`, never as the path `root` resolves to on the server's disk, and a relative directory in `allow_read` or `allow_write` is relative to `root`, as are the program's own relative paths in `read_file` and `write_file`, so the fix works when it is pasted. A declared directory that leads out of `root` through a link is refused without saying where it leads. The CLI keeps the paths it shows, relative to where the command runs.
- `sarfar test <dir>` (v0.54) labels such a file `does not start`, not `does not check`: it checked, and no test ran. Its report's `status` is `does_not_start` (see "`sarfar test` report").

Failing before the start is deliberate: a program stopped halfway may already have written some of its files, and the declarations are known before anything runs. A grant wider than the declarations is not an error; it is narrowed to them (see `security.md`).

<a id="sfr-e0077"></a>
### SFR-E0077 — item is not `pub`

Category `name`. A name reached through an import alias (v0.53), as `shapes.helper` after `import "geo/shapes.sfr" as shapes`, names an item of that file that is not marked `pub`. Only `pub` functions, structs, enums, traits, and constants can be used through an alias, in an expression, a type (`c: shapes.Circle`), an `impl` header (`impl shapes.Area for Square`), or a bound (`[T: shapes.Area]`). A `pub` struct brings all its fields, an enum all its variants, and a type all its methods: those have no `pub` of their own. Write `pub` before the item's declaration, `pub helper() -> int { ... }`, or use another item. The diagnostic points at the item's name after the alias, in the importing file. A plain `import "file.sfr"` (v0.20) ignores `pub`: its items join the program's shared namespace as before. A name the file does not declare at all is `SFR-E0006`, whose suggestion lists the file's `pub` items. A trait that is not `pub` after `dyn`, as in `h: dyn geo.Hidden := Dot(n: 1)`, is this error alone (v0.63): the type is in error, so the value is not checked against it, and no `SFR-E0008` follows whose fix would write `impl geo.Hidden for Dot`.

Since v0.60 the same holds for a name in an import list, `import "geo/shapes.sfr" (helper)`, and for a re-export, `pub import "inner.sfr" (helper)`: the diagnostic points at the name in the list, in the file that imports it. A plain import still ignores `pub`, so a file imported both ways must make the listed items `pub`.

<a id="sfr-e0078"></a>
### SFR-E0078 — import alias clashes or stands alone

Category `name`. An import alias (v0.53), `import "path" as name`, is only a prefix for the items of that file, so it must not mean anything else in the file that declares it. This error covers an alias that is already the name of an item the file sees (a function, struct, enum, trait, or constant of the program's shared namespace or of the prelude, or, in a file only imported with an alias, one of its own), of a built-in function or type (`len`, `Map`), or `self` / `Self`; one alias given to two different files in one file (the same file twice under one alias is fine); a local, a parameter, a closure parameter, a loop variable, or a name a pattern binds with the alias's name, anywhere in that file; and the alias used alone, as a value, `x := shapes`. The diagnostic points at the alias in the `import` line, or at the local, or at the use. Import the file under another name, `import "geo/shapes.sfr" as geo`, or rename the local. Aliases of other files do not count: each file has its own.

<a id="sfr-e0079"></a>
### SFR-E0079 — trait cannot be used as `dyn`

Category `type`. `dyn Trait` (v0.56) names a trait whose methods cannot all be called on a value whose type is only known when the program runs. Every method of the trait, its default methods included, must take `self` first, as `self: Self`, `self: &Self`, or `self: &mut Self`, and must not mention `Self` anywhere else: not in another parameter (`same(self: &Self, other: &Self)`, which would need the other value to have the same concrete type) and not in its result (`copy(self: &Self) -> Self`, whose result type would be unknown). The diagnostic points at the `dyn` type as written, `dyn Same` inside `xs: [dyn Same] := []` (v0.63; before, a local's pointed at its name), or, in a file the checked file imports, at the parameter, field, or local whose type it is; it names the trait and the first such method, and suggests a bound, `[T: Trait]`, which knows the concrete type, or taking `&dyn Trait` instead of `Self` in that method. `actual_type` is the method's signature as written. A name after `dyn` that is not a trait is `SFR-E0053`; one reached through an import alias that the file does not have is `SFR-E0006`, and one it does not make `pub` is `SFR-E0077`, as for any name.

<a id="sfr-e0080"></a>
### SFR-E0080 — `match` on a `dyn` value

Category `type`. A `match` on a `dyn` value (v0.56), or a pattern that would look inside one: a variant, struct, literal, range, or tuple pattern where the value is a `dyn`, for example in a field of a variant whose type is `dyn Shape`. A `dyn` value's concrete type is only known when the program runs, and SARFAR has no downcasting, so no pattern can ask which type it is. A name or `_` can still bind it. Call a method of the trait instead, or, when the set of types is closed, use an enum with one variant per type, which `match` checks for exhaustiveness: the suggested fix says so. `actual_type` is the `dyn` type.

<a id="sfr-e0082"></a>
### SFR-E0082 — an open range or a step of 0 used as a value

Category `type`. Reported before the program runs (v0.58), for a range that cannot be a value:

- **An open range where a value goes.** A range without a start or an end, `..5`, `..=5`, `10..`, or `10..=` with nothing after it, is a range pattern of `match` (v0.42) and nothing else. As a value, a `for` source, a call argument, or anywhere else an expression goes, a range has both ends. The diagnostic points at the range, and the fix writes it with both ends (`0..5`, `10..n`) or as a `match` arm (`10.. { ... }`). A struct literal's `..base` (v0.41), `Settings(debug: true, ..base)`, is not a range and is unchanged, as are range patterns. Since the parser reports it, nothing else in the file is checked.
- **A step of a literal 0.** `step(r, 0)`, or `-0`, would never reach the end of `r`. The diagnostic points at the `0`, `expected_type` is `a step other than 0`, and the fix shows a positive step, which counts up, `step(0..10, 2)`, and a negative one, which counts down, `step(10..=0, -1)`. A step of 0 known only when the program runs, as in `step(r, n)` with `n` 0, stops it with `SFR-E0047` instead, with the same fix, keeping the output written before.

A step that points away from the end, as in `step(0..10, -1)` or `step(10..0, 2)`, is not an error: the range is empty, like `5..2`. A range that has more numbers than an `int` holds is not one either; only `len` of it is (`SFR-E0020`).

<a id="sfr-e0083"></a>
### SFR-E0083 — invalid `sarfar.toml`

Category `package`. A package's manifest, `sarfar.toml` (v0.59), is not one SARFAR reads. The diagnostic points at the line and column in the manifest, and its `file` is the manifest. It covers TOML that is malformed or outside the small part of TOML a manifest uses (an unclosed string or table header, a key given twice, dotted or quoted keys, arrays, booleans, multi-line strings, `[[tables]]`): the first such problem stops the reading. It also covers what the manifest does not take, every problem reported: a table other than `[package]` and `[dependencies]`; a key in `[package]` other than `name`, `version`, and `main`; a missing `[package]`, `name`, or `version`; a `name` that is not a letter followed by letters, digits, `_`, and `-`; a `version` that is not `x.y.z`; a `main` that is not a `.sfr` file inside the package; and a dependency that is not `name = { path = "DIR" }` with nothing else: a version from a registry (`geo = "1.0"`), `git`, `version`, or any other key, a name of one character (so that `x:` in an import is never a Windows drive), or an empty `path`. There is no registry and no network, and the fix says so. A dependency's own manifest is read the same way, and its problems point at it. Every command that reads the package reports it, and nothing is checked or run. See `packages.md` for the format.

<a id="sfr-e0084"></a>
### SFR-E0084 — dependency problem

Category `package`. A dependency (v0.59) cannot be found or used. At an `import`: `name:` is not a dependency of the importing file's package (`import "geom:shapes.sfr"` when `sarfar.toml` declares `geo`), and the fix lists the dependencies the package declares and shows the line to add; or the importing file is not in a package at all, and the fix says to create a `sarfar.toml` (outside a package, an existing file whose name holds a colon is still imported by its path, as before v0.59). At a line of a manifest: the dependency's `path` does not exist, is not a directory, holds no `sarfar.toml`, is the package itself, or is a package with another name (the dependency's key is the name of the package it points at); two different directories of one program are packages of the same name; or, under `sarfar mcp`, the dependency is outside the call's `root`, which the server never reads past, with a fix that says to put it inside the package, such as `vendor/geo`, or to use the command line. Messages under `sarfar mcp` name the manifest relative to `root`. A file missing inside a dependency that exists is `SFR-E0051`, as for any import, and a dependency's own malformed manifest is `SFR-E0083`. Nothing is checked or run. See `examples/errors/unknown-dependency/` and `packages.md`.

<a id="sfr-e0085"></a>
### SFR-E0085 — imported name clashes

Category `name`. A name an import list brings into a file (v0.60), `import "geo/shapes.sfr" (area)` or `(area as shape_area)`, must mean only that item there. This error covers a listed name, or the name after its `as`, that is already the name of an item the file declares itself; of another item an import list of the file brings in (the same item listed twice, by one import or two, is fine); of an import alias of the file; of a built-in function or type (`len`, `Map`), or `self` / `Self`; and, in a file of the program's shared namespace (the file you run, and any file imported without an alias or a list), of an item of that namespace or of the prelude declared in another file. A file imported only with an alias or a list has a namespace of its own, so there an imported name hides the shared namespace's, as the file's own items do. A local of the name is not a clash: it hides the imported name in its scope. The diagnostic points at the name in the list, and the fix imports it under another name, `area as area_`, or suggests an alias. A prelude item is named as the prelude's: `import "lib.sfr" (hex)` in the program's file is ``"`hex` is already the name of a function of the prelude"`` (v0.61, whose prelude added `hex`, `oct`, and `bin`); `hex as lib_hex` and an alias work beside the prelude's `hex`, and a plain import or the program's own `hex` replaces it in the whole program. Since v0.64 a listed name that clashes with a built-in function or an item of the prelude, `(count as len)` or `(count)`, is this error alone: the file's uses of that name are not checked, neither as the built-in nor as the import, so `len(3)` does not add an `SFR-E0008` or `SFR-E0009` that only follows from the clash. A local of the name is still a local. Other clashes are unchanged: after a clash with the file's own item, the name means that item.

<a id="sfr-e0086"></a>
### SFR-E0086 — re-export problem

Category `name`. A re-export (v0.60), `pub import "inner.sfr" (area)`, makes the listed names `pub` items of the importing file, so a file that imports it with an alias or a list reaches them (`lib.area`). This error covers `pub` before an import without a list, `pub import "inner.sfr"` or `pub import "inner.sfr" as inner`: a whole file or an alias is not re-exported, only listed names, and the fix shows the list to write. It also covers a name re-exported in a cycle, `a.sfr` re-exporting `x` from `b.sfr` and `b.sfr` re-exporting it from `a.sfr`, where no file declares it: each re-export of the cycle is reported, at its name. Re-exporting an item that is not `pub` is `SFR-E0077`, and one the file does not declare `SFR-E0006`.

<a id="sfr-e0087"></a>
### SFR-E0087 — a literal number of places or base out of range

Category `type`. Reported before the program runs (v0.61), for a formatting built-in given a literal it cannot use: `to_fixed(x, places)` with `places` below 0, or above 17 for a `float` (`to_fixed(1.5, 18)`) or above 18 for a `decimal` (`to_fixed(1.5d, 19)`), and `to_base(n, base)` or `parse_int_base(s, base)` with a `base` outside 2 to 36 (`to_base(n, 1)`). Since v0.71 also a literal number of places outside 0 to 18 for `div(a, b, places, r)` and `mul(a, b, places, r)` of two decimals, `ratio(a, b, places, r)`, and `round_to(d, places)` or `round_to(d, places, r)` of a `decimal` (`div(d, d, 19, r)`), which stopped only at run time before. A literal is a number as written, or `-` before one. The diagnostic points at the literal, `expected_type` names the range (`places from 0 to 17`, `base from 2 to 36`), `actual_type` is the value, and the fix says what to pass. The same value known only when the program runs stops it with `SFR-E0047`, with the same message and fix, keeping the output written before.

<a id="sfr-e0088"></a>
### SFR-E0088 — a closure that changes a capture is kept

Category `ownership`. A closure changes a `mut` local of the code around it (v0.62): it assigns it (`total = total + x`), assigns a part of it (`counts[i] = ...`, `p.x = ...`), or lends it as `&mut` (`push(&mut seen, x)`), and the closure is not where such a closure may be. Such a closure holds a `&mut` loan of the local, so it may only be written straight as an argument of a call of a declared function whose parameter there only calls it, as the prelude's `map`, `filter`, `fold`, `any`, `all`, `count`, `position`, `sort_by`, and the `Option` and `Result` combinators do. The loan then ends when that call returns. This error is the closure anywhere else:

- bound to a local (`add := fn(x) { ... }` with `total = total + x` in its body), returned, put in a struct, an array, a map, or a tuple, or called where it is written (`fn() { ... }()`);
- passed to a function value (`apply(fn(x) { ... })` for a local `apply`), or to a method called through a bound or on a `dyn`, whose code is not known;
- passed to a declared function whose parameter may keep it: the function binds it (`g := f`), returns it, stores it, captures it in a closure, passes it to a function value or to itself as an argument, or passes it on to another function that may keep it. A parameter whose type is a type parameter, `x: T`, may always keep it.

The diagnostic points at the closure and names the first local it changes. `expected_type` is `closure passed straight to a call` and `actual_type` is `kept closure`. The fix is to change the local in a `for` loop, which needs no closure, or to give the function a `&mut` parameter and pass `&mut total`, which is a loan the checker already confines to the call. A closure that only reads its captures, and one that changes only its own locals, may be kept as before. Since v0.65 a bound method whose `self` is `&mut`, `c.bump`, is such a closure: it changes `c`, so `f := c.bump` is this error, as is returning it or storing it, while `times(3, c.bump)` is fine. The message then names the bound method ("the bound method `c.bump` changes `c`"), and the fix calls it where it is needed, `c.bump()`. See `memory-safety.md` for why the rule is what makes the loan safe, and `examples/errors/kept-changing-closure.sfr`.

<a id="sfr-e0089"></a>
### SFR-E0089 — two closures in one call change the same local

Category `ownership`. Two closures passed to one call both change the same local (v0.62), as in `both(fn(x) { ... }, fn(x) { ... })` where the body of each assigns `n`. Each closure holds a `&mut` loan of `n` for the call, and two `&mut` loans of one value cannot exist at once: the function could call them in any order, or one inside the other. The diagnostic points at the second closure. Let one closure make both changes, or make two calls. Two closures that change different locals are fine, and so is one closure next to another that changes nothing; a closure that changes `n` next to any other mention of `n` in the same call is `SFR-E0035`.

<a id="sfr-e0091"></a>
### SFR-E0091 — a bound method whose receiver is not a local

Category `type`. A bound method (v0.65), `recv.name` without a call where `name` is a method, has a receiver that is not a local or a field of one: a call (`Point.origin().norm`, `clone(p).norm`), an element (`points[0].norm`), or any other expression. A bound method holds its receiver from when it is made, as a copy, a move, or a `&mut` loan of a local, depending on `self`, so the receiver must be named by a local: `p.norm`, `game.player.norm`. The fix binds the receiver to a local first, `r := Point.origin()` and then `r.norm`; for an element, `r := clone(points[0])`, since a struct is not moved out of its array. `expected_type` is `local or field of a local`, and the diagnostic points at the whole `recv.name`.

<a id="sfr-e0092"></a>
### SFR-E0092 — a pattern in `for` or `:=` that does not match every value

Category `type`. The pattern of `:=` or of a `for` loop takes every value apart, so it must match every value it can be given (v0.66). This error is a part of such a pattern that would not: a literal (`Point(x: 0, y) := p`, `(a, 0) := t`), a range (`for Point(x: 1..=9) in ps`), or a variant of an enum that has other variants (`Some(value) := o`, `Labeled(shape: Circle(r)) := l`), at the top or nested inside a struct, variant, or tuple pattern. The diagnostic points at that part; `expected_type` is `a pattern that matches every value` and `actual_type` is the part as written. For a literal or a range, the fix is to bind a name there and compare it with `if`, or to use `match` with an arm for the pattern and one for the other values; for a variant, it is a `match` with an arm for that variant and one for each other variant (named in the fix), or `else`. A struct pattern, and the pattern of a variant of an enum with that one variant (`M(value) := meters` for `enum Meters { M(value: int) }`), match every value when their fields do, so they are fine. Until v0.66 literals and ranges in the tuple patterns of `for` and `:=`, and variant patterns inside them, were `SFR-E0043`. An or-pattern or a `name @` binding there is still `SFR-E0043`, since it binds copies, which `match` does.

Since v0.81 also `Box(None) := b` for a variant `Box` with one field: a name alone there that is a variant without fields tests for it.

<a id="sfr-e0094"></a>
### SFR-E0094 — an environment variable is not granted

Category `capability`. Reported by `run`, `test`, and the `sarfar_run` and `sarfar_test` tools of `sarfar mcp` (v0.67) when the program calls `env(name)` and the run does not let it read that variable. It stops the program, or the test, at the call; output written before it is kept, and the variable's value is never read. The message and the fix use the words of whoever runs the program, as a refused `read_file` does:

- No grant: `permission denied: reading the environment variable `HOME` needs `--allow-env``, with the fix `--allow-env=HOME` (this variable) or `--allow-env` (every variable). Under `sarfar mcp` it names the call's `allow_env` argument instead, `"allow_env": ["HOME"]`: the server's own environment is never passed on without it.
- A list grant without the name, `--allow-env=LANG`: the message lists the names the grant covers, and the fix is the list with this one added, `--allow-env=LANG,HOME`, or under `sarfar mcp` `"allow_env": ["LANG", "HOME"]`.
- A program that declares `@allow(env: "NAME")` gets only the names it declares, whatever was granted: the message lists its declarations, and the fix is to declare this one too. (A declared name that is not granted stops the program before it starts, `SFR-E0076`.)

A refused file call is a `Result.Err` the program can handle; a refused `env` stops the program because `env` returns an `Option`, which has no room for a reason, and `None` must keep meaning "not set". A name that is not a variable name at all, such as `""` or `"A=B"`, is `SFR-E0047` instead. Names match as the platform matches them: exactly on Linux and macOS, without regard to case on Windows, so `--allow-env=Path` grants `env("PATH")` there. See `security.md`.

<a id="sfr-e0097"></a>
### SFR-E0097 — money times a decimal without a rounding

Category `type`. `money * decimal`, or `decimal * money` (v0.70). The product usually has more places than the currency, so it must be rounded, and an operator has no place to say how. Until v0.69 `*` rounded half to even without saying so, which is not the commercial rounding most tickets ask for. The message is ``money times a `decimal` must say how it rounds``, and the fix is the same product as a call with the operands as written: for `net * 0.19d`, `mul(net, 0.19d, Rounding.HalfUp)`. `Rounding.HalfUp` rounds a tie away from zero, the commercial rule; `Rounding.HalfEven` is what `*` did; the fix names the other five. `actual_type` is `money and decimal` or `decimal and money`, and `expected_type` is `mul(money, decimal, Rounding)`. The checker goes on with the product as `money`, so other mistakes in the same expression are reported in the same run. `money * int` is exact and is not this error. `money / x`, `money % x`, and `money * money` are `SFR-E0008`, whose fixes name `div`, `ratio`, `prorate`, `split`, and `allocate`. Decimal `/` that would have to round is `SFR-E0099` (v0.71), whose fix names `prorate` and `div`.

Since v0.71 a chain of decimal factors on one amount, `m * 0.5d * 2d` or `0.5d * m * 2d`, is one diagnostic for the whole chain, whose fix multiplies the factors first: `mul(m, 0.5d * 2d, Rounding.HalfUp)`. Until v0.70 the second `*` was a second `SFR-E0097`, whose fix, `mul(m * 0.5d, 2d, Rounding.HalfUp)`, was itself this error.

<a id="sfr-e0098"></a>
### SFR-E0098 — a money built-in without its rounding or left-over rule

Category `type`. A call of a money built-in leaves out the last argument, the one that says how it rounds or where left-over minor units go (v0.70): `mul(m, d)`, `div(m, d)`, `prorate(m, part, whole)`, `convert(m, to, rate)`, `convert_div(m, to, rate)`, `round_to(m, places)` for `money`, or `split(m, n)` for `money`. Nothing rounds silently, so each of these must name a `Rounding` (`HalfUp`, `HalfEven`, `HalfDown`, `Up`, `Down`, `Floor`, `Ceiling`), and `split` a `Leftover` (`Spread`, `First`, `Last`). The diagnostic points at the call, and the fix is the call as written with the argument added: `convert(m, "USD", rate, Rounding.HalfUp)`, `split(total, 3, Leftover.Spread)`. It says what each choice does, and which one the call meant before v0.70: `Rounding.HalfEven` for `convert`, `Leftover.Spread` for `split`. `expected_type` is `Rounding` or `Leftover`. The arguments that are there are still checked, and the call has its type, so other mistakes are reported in the same run. A call with any other number of arguments is `SFR-E0009`, and an argument of another type where the `Rounding` or `Leftover` goes is `SFR-E0008`, with the variants in its fix. `round_to(d, places)` for a `decimal`, `money(d, code)`, and `split(s, sep)` for a string have no such argument and are not this error.

Since v0.71 also `ratio(a, b)`, and `div(a, b)` and `mul(a, b)` of two decimals, which take a number of places and a `Rounding`: `ratio(a, b, places, r)`, `div(a, b, places, r)`, and `mul(a, b, places, r)`. A call with two arguments, or with three where the third is the places (an `int`) or the `Rounding`, is this error, with the call completed as its fix: `ratio(a, b)` becomes `ratio(a, b, 18, Rounding.HalfUp)`, `div(a, b, 2)` becomes `div(a, b, 2, Rounding.HalfUp)`, and `div(a, b, Rounding.Down)` becomes `div(a, b, 18, Rounding.Down)`. 18 places, rounded half away from zero, is what `ratio(a, b)` and decimal `/` kept before v0.71, so the fix gives the same results; the fix says that a rate or a share usually keeps fewer places. `expected_type` is `int, Rounding`. `div` or `mul` of `money` with four arguments is `SFR-E0009`, whose fix drops the places: money is rounded to its own minor unit.

Since v0.73 also a date built-in without its calendar rule: `add_months(d, n)`, `add_years(d, n)`, and `months_between(a, b)` without a `MonthEnd`, and `day_count(a, b)` without a `DayCount`. Adding a month to 31 January gives 28 February under one reading and no date at all under the other, and the 30/360 conventions count the same period as different numbers of days, so the call must say which. The message is `` `add_months` must say what happens when the day does not exist in the month it lands on `` or `` `day_count` must name its day-count convention ``; the fix is the call as written with `MonthEnd.Clamp` or `DayCount.Actual` added, and it names the other choices (`MonthEnd.Reject`, `DayCount.Thirty360European`, `DayCount.Thirty360BondBasis`, `DayCount.Thirty360US`) and what each does. `expected_type` is `MonthEnd` or `DayCount`. In a file reached through an import alias that declares its own enum `MonthEnd` or `DayCount` (or `Rounding`, `Leftover`), `MonthEnd.Clamp` there names the file's own variant, so the fix says that the file's enum hides the built-in one and to rename it, e.g. `MonthEndRule`, before writing the call; the same holds for `SFR-E0008` when such a variant is passed. A bare `Clamp` or `Thirty360US` is `SFR-E0006`, with `MonthEnd.Clamp` or `DayCount.Thirty360US` as its fix.

<a id="sfr-e0099"></a>
### SFR-E0099 — decimal division that would have to round

Category `type`. `a / b` of two decimals (v0.71) where the checker cannot see that the quotient is exact. Only a divisor written as a decimal literal, `-` before one, or a constant whose value is one, that is not zero and whose digits, read as a whole number, have no prime factor but 2 and 5, keeps `/`: `100d`, `1000d`, `4d`, `8d`, `0.5d`, `2.5d`, `0.25d`, `1.6d`, `const PERCENT := 100d`. Dividing by such a number always gives a quotient that ends. Every other divisor, `3d`, `1200d`, `0.3d`, `365d`, a variable, a call, or a sum, may give one that does not, and until v0.70 `/` rounded it to 18 places without saying so. That lost money in the accounting benchmark: `monthly := rate / 1200d` followed by `mul(balance, monthly, Rounding.HalfUp)` gave `81.00` where the exact `81.005` rounds to `81.01`.

The message is ``decimal division must say how it rounds: `rate / 1200d` is exact only for a divisor such as `100d` or `4d` ``, with the division as written. `expected_type` is `div(decimal, decimal, int, Rounding)` and `actual_type` is `decimal / decimal`. The fix is built from the operands as written and names both replacements:

- When the quotient goes on to multiply money, `prorate(m, a, b, r)`, which multiplies first and divides exactly, then rounds once. Where the checker sees that, the fix is the rewritten call: for `mul(balance, rate / 1200d, Rounding.HalfUp)` it is `prorate(balance, rate, 1200d, Rounding.HalfUp)`, keeping the `mul`'s own rounding. For an immutable local that is only the quotient and is read once, by such a `mul`, the fix is the same call in place of the `mul`, but only where it provably means the same: every operand is a literal, a constant, or an immutable binding that is not a `&mut` loan (through fields and operators, with no call but `amount`, `currency`, and `to_decimal`), each name still means the same binding at the `mul` (not shadowed), and the `mul` is in no loop or closure the local is outside of. Otherwise, as for `mut rate` changed between the two, an operand that calls a function, or a `mul` in a loop, the fix is the generic one.
- In `money(x, code, r)` the fix replaces the `money(...)` call: `money(amount(m) * a / b, currency(m), r)` becomes `prorate(m, a, b, r)`, `money(amount(m) / b, currency(m), r)` becomes `div(m, b, r)`, and with a code written as a literal, `money(amount(m) * a / b, "USD", r)` becomes `money(div(amount(m) * a, b, 2, r), "USD")`, the quotient rounded once to the currency's places.
- Elsewhere the fix starts with `prorate(<amount of money>, a, b, Rounding.HalfUp)` "if this quotient is going to multiply an amount of money": the placeholder is not a name, so the call cannot compile, pasted as it is, against some variable `m` and compute something else.
- Then `div(a, b, 18, Rounding.HalfUp)`, the exact quotient rounded once to 18 places, which is what `/` gave before v0.71, with a note that a rate or a share usually keeps fewer places.

A chain of decimal factors and divisors is one diagnostic, at the whole chain: `a / b / c`, `a / b / 100d`, `a / b * c`, `c * a / b`, and `a / b * (c / d)`. The fix divides the product of the factors by the product of the divisors, so it rounds once: `div(a, b * c, 18, r)`, `prorate(m, a, b * c, r)` in a `mul`, `div(a * c, b, 18, r)`. Until the review of v0.71 each `/` was reported on its own, and the two fixes pasted together rounded twice (`mul(m, a / b / c, Rounding.Up)` with USD 3.00, 2, 3, 2 gave USD 1.01, where the exact answer is USD 1.00). A `/` in a divisor, `a / (b / c)`, stays one operand: rewriting it as `a * c / b` would not stop on a zero `c`. When the fix puts operands in another order than the source evaluates them and one of them calls a function, it says to bind the calls to locals first. The message quotes the expression as written, with its parentheses (`(a + b) / (c - d)`), and inside an imported file it names the items as that file does, as the fix does.

A literal zero divisor, `x / 0d`, is this error too, with the message ``decimal division by zero: `x / 0d` has no quotient``, `expected_type` `a divisor other than zero`, and a fix that names `div(x, divisor, 18, Rounding.HalfUp)` for a divisor known only when the program runs. The rule applies everywhere a decimal is divided, constants included (`const THIRD := 1d / 3d` is this error). `int / int` is not this error: it truncates toward zero, as always.

<a id="sfr-e0100"></a>
### SFR-E0100 — a decimal result needs more than 18 places

Category `runtime` (v0.71). A `decimal` keeps at most 18 places after the point, and SARFAR never drops one on its own. Two operations can form an exact result with more: `*`, whose places add up (`0.0000000001d * 0.0000000003d` has 20), and `/` by a divisor the checker accepted (`SFR-E0099`), whose quotient ends but may end too late (`0.000000000000000001d / 4d` is `0.00000000000000000025`). Until v0.70 both rounded to 18 places, half away from zero, without a word; now the program stops at the operation, keeping the output written before it. A product whose places past the 18th are all zeros is exact and kept: `0.5000000000d * 0.5000000000d` is `0.250000000000000000`.

The message is ``the exact product of `*` needs more than 18 places after the point`` or ``the exact quotient of `/` needs more than 18 places after the point``. The fix is written with the operands as the source has them: for `a * b`, `mul(a, b, 18, Rounding.HalfUp)`, the exact product rounded once to 18 places or fewer, or `mul(m, rate, Rounding.HalfUp)` for money, which rounds the exact product once to the minor unit; for `a / b`, `div(a, b, 18, Rounding.HalfUp)`. This closes a double rounding a review of v0.70 found: `money(amount(m) * rate, currency(m), Rounding.Floor)` with `m` EUR 0.01 and `rate` `0.999999999999999999d` gave EUR 0.01, since `*` rounded the product up to `0.01` before the named `Floor`; the exact answer is EUR 0.00, which `mul(m, rate, Rounding.Floor)` gives, and the `*` now stops. A result too large for a `decimal` is `SFR-E0020`, as before. A constant whose value is decimal arithmetic the checker can work out (literals, other constants, `+`, `-`, `*`, and `/` by an exact divisor) is checked before the program runs: `const X := 0.0000000001d * 0.0000000003d` is this error from `sarfar check`, whose fix gives the value rounded to 18 places as a literal, since a constant cannot call `mul`.

<a id="sfr-e0101"></a>
### SFR-E0101 — the value of a function that returns nothing

Category `type`. A function declared without `-> type` (v0.72) returns nothing, and its call was used as a value: bound with `:=`, passed as an argument, used in an operator, an interpolation, an array, an `echo`, or a `return`, or written as the value of a branch or of a closure's body. Such a call is a statement on a line of its own. The message is ``` `post` returns nothing, so this call has no value ```, and the fix shows the declaration to change when the function is one the program declares, with its type parameters and bounds: `post(acct: int, delta: money) -> int { ... }` or `note[T: Show](x: &T) -> int { ... }`, with the type it should return in place of `int`, and a `return` of a value on every path. The same id reports such a function named as a value, `f := post` or `map(&xs, post)`: a function value always has a result, so the fix is to call the function in a `for` loop, or to declare a result. `expected_type` is `a value` (or `a function with a result`) and `actual_type` is `nothing`. A built-in never returns nothing: `push` returns the new length, and its call may be used as a value or dropped.

Since v0.74 also `result` in an `ensures` clause of such a function, which has no value for `result` to name: `` `log_total` returns nothing, so its `ensures` has no `result` to name ``, at the `result`. The fix is to declare the result, `-> type`, and return it on every path, or to write the `ensures` about the parameters, which is checked whenever the function ends.

<a id="sfr-e0102"></a>
### SFR-E0102 — `return` and its function disagree about a value

Category `type`. Two mistakes, both about v0.72's functions without `-> type`. `return value` in a function declared without `->`: the function returns nothing, so the fix is the declaration with the result written, such as `log(n: int) -> int { ... }` with the type of the returned value, or a bare `return`. And a bare `return` where a value is needed: in a function declared with `-> type` (the fix is `return <value>` with a value of that type), or in a closure, which always has a value. `expected_type` is the declared result type, or `nothing`; `actual_type` is the type of the returned value, or `nothing`. A bare `return` in `main` is `SFR-E0016`, as any `return` there is, and a function with `-> type` that reaches its end without `return` is still `SFR-E0015`.

<a id="sfr-e0103"></a>
### SFR-E0103 — not a date

Category `runtime`. A `date` would be a day the calendar does not have, or one outside 0001-01-01 to 9999-12-31 (v0.73). The program stops at the call; output written before it is kept. It covers:

- `date(year, month, day)` with a day the month does not have (`` 2026-02-30 is not a date: February 2026 has 28 days ``; the fix writes the month's last day, `date(2026, 2, 28)`, or `end_of_month(date(2026, 2, 1))`, and points at `parse_date` for input), a day below 1, a month outside 1 to 12, or a year outside 1 to 9999. When all three arguments are literal numbers, `sarfar check` reports it before the program runs.
- `add_months(d, n, MonthEnd.Reject)` and `add_years(d, n, MonthEnd.Reject)` landing on a day the month lacks: `` `add_months` with `MonthEnd.Reject` stopped: 2026-02-31 is not a date: February 2026 has 28 days ``. The fix is to write `MonthEnd.Clamp` in place of `MonthEnd.Reject`, and says which date that gives.
- Any call whose result would be before 0001-01-01 or after 9999-12-31: `add_days`, `add_months`, `add_years`, with any `n`, even the largest `int`. Nothing wraps.
- `is_leap_year(y)` for a year outside 1 to 9999.
- `day_count(a, b, convention)` with `b` before `a`: an interest period runs from its start to its end, and a 30/360 count of a reversed period is not the negated count of the period, so it stops instead of guessing. The fix is to pass the earlier date first, or `days_between(a, b)` for a signed count.

Text from outside the program goes through `parse_date(s)`, which returns a `Result[date, string]` instead of stopping.

<a id="sfr-e0104"></a>
### SFR-E0104 — arithmetic on a date with an operator

Category `type`. `+`, `-`, `*`, `/`, or `%` with a `date` on the left, whatever is on the right, or with an `int`, `float`, or `decimal` on the left and a `date` on the right (v0.73). Other operands on the left of a date keep their own error: `m - d` with a `money` `m` is `SFR-E0008` (``-` takes two `money` values``), and so is `"a" + d` (a `string` is expected). The span is the whole operation, with the parentheses of an operand, so the fix can replace it as written. A date is a day of the calendar, not a number of days, and the meaning of date arithmetic is a convention the call should name. The fix is the call with the operands as written:

| Written | Fix |
| --- | --- |
| `paid - due` (two dates) | `days_between(due, paid)`, the days from `due` to `paid`; also `months_between` and `day_count` |
| `due + 30`, `30 + due` | `add_days(due, 30)`; for months or years, `add_months(due, n, MonthEnd.Clamp)` and `add_years` |
| `due - 7`, `due - n`, `due - (n + 1)` | `add_days(due, -7)`, `add_days(due, -n)`, `add_days(due, -(n + 1))` |
| `due + paid` | `days_between(due, paid)` |
| `due % 7` | `weekday(due)`, `day(due)`, or `day_of_year(due)` |
| `due * 2`, `due / 2`, `n - due` | the calls that move a date or count days |

`expected_type` is the call's signature, such as `add_days(date, int)` or `days_between(date, date)`, and `actual_type` the operation, such as `date - int`. The checker goes on with the type the call would have (a `date` for `due + 30`, an `int` for `paid - due`), so other mistakes are reported in the same run. `-d` alone is `SFR-E0008`.

<a id="sfr-e0105"></a>
### SFR-E0105 — a contract does not hold

Category `contract`. A `requires`, `ensures`, or `invariant` clause (v0.74) was false when the program checked it, so the program stops: the value that breaks the rule is never returned, stored, or printed. It is not a value a program can catch, and nothing turns the check off. The diagnostic points at the code that broke the rule, not at the rule: the call for a `requires` (``this call of `payment_plan` does not meet `requires instalments > 0` ``), the `return` for an `ensures` (`` `payment_plan` returned a value that does not meet `ensures sum(result) == total` ``), or, for a function without a result (v0.72), the bare `return` or the closing `}` of its body where it ended (`` `record` ended without meeting `ensures len(xs) > 0` ``), the struct literal for an invariant (``this `Line` does not meet `invariant debit == 0 || credit == 0` ``), and the assignment for an invariant checked after a field was assigned (``after this assignment the `Account` does not meet `invariant balance >= 0` ``). After the clause the message gives the line the rule is declared on, `(line 4)`, or `(line 4 of the file that declares `Line`)` when that is another file (for an inherited clause, the trait's file); `, which it inherits from `Payable`` for a clause an `impl` method inherits from its trait, named as the trait is declared, whatever alias or listed name the program reaches it by; and then the value of every parameter, field, or `result` the clause names, as `echo` would print it inside a value: `result = [EUR 33.33, EUR 33.33, EUR 33.33], total = EUR 100.00`. A value longer than 240 characters is cut and ends in `...`. A call made inside the prelude, such as `map(&xs, f)` with a declared function `f`, is reported at the program's own call. The fix says which side is wrong and that the rule stays: for a `requires`, call the function only with arguments for which the condition holds; for an `ensures`, change the body so that it holds for the value returned at this `return`; for an invariant, build the value only from fields for which it holds, or, after an assignment, change fields that only hold together in one step, `account = Account(field: value, ..account)` (`..clone(account)` through a `&mut` borrow). Output written before the stop is kept. Any other stop while a clause is being checked (a division by zero in the condition, an index out of bounds, a step limit) keeps its own id and says where it happened: `division by zero, while checking `requires total / n > 0` of `rate` (line 2)`; a contract broken inside the check of another names both. See `contracts.md`, `examples/contracts.sfr`, `examples/errors/broken-contract.sfr`, and the five benchmark programs in `examples/contracts/`.

<a id="sfr-e0106"></a>
### SFR-E0106 — a contract that is not allowed

Category `contract`. A clause that would change something, or code that would get around a contract (v0.74), found before the program runs. A clause is checked on every call, so it may only read:

- ``a contract only reads: `requires` cannot move `xs` ``: the clause passes a parameter, a field, or `result` by value, which would take it away from the body or the caller. The fix is to lend it, `&xs`, to a function whose parameter is a borrow, or to read a part of it (`len(xs)`, `xs[0]`, a field). A closure in a clause that uses such a value takes it (``cannot move `result` into a closure``); the fix is a declared function that takes `&result`, called in the clause.
- ``a contract only reads: `requires` cannot lend `xs` as `&mut` ``: the clause calls something that takes `&mut` (`push`, `sort`, a method with `self: &mut`). The fix is a function that takes `&xs`.
- ``a contract only reads: `ensures` cannot assign to `n` ``: an assignment in a block inside the clause writes through a `&mut` parameter.
- ``a contract cannot do input or output: `requires` calls `print` ``: the clause calls `print`, `read_line`, `read_file`, `write_file`, `env`, `env_secret` (v0.76), or `args`, or contains `echo`. A declared function the clause calls or names is followed through its own calls, and the message gives the way: `` `ensures` calls `checked`, which reaches `echo` through `noisy` ``. A call through a trait counts every `impl` of the method. The fix is to remove the call; a broken clause already prints the values it names (`SFR-E0105`).
- ``a contract cannot use the function value `f` ``: the clause calls or passes on a function value it was given, in a parameter, a field, or an element. It may be a closure that changes a local of its caller or that prints, and the checker cannot read it where the rule is written. The fix is to name a declared function, or to state the rule about plain values. A closure written in the clause, and a declared function named in it, are fine.
- ``a contract cannot run a function value it cannot read: `requires` calls `callhook`, which calls `h.f` ``: a declared function the clause reaches calls a function value that is not one of its own parameters (one read out of a field or an element, a local, or a parameter its body binds again), so what runs is whatever the data holds. A function that calls only its own function parameters, as `map`, `all`, and `fold` do, is fine, since a clause can pass it only a closure written in the clause or a declared function. The fix is to compare plain values, or to pass the function as an argument and name a declared function in the clause.
- `` `impl Payable for Invoice` cannot add a `requires` to `pay` ``: a caller that only knows the trait could not know to meet it. The fix is to move the clause to the method in the trait, or to check the condition in the body and return an error. An `impl` may add `ensures` clauses.
- ``the parameter `sum` of `Invoice.pay` must be named `amount`, as in `Payable`, whose contract names it``: an `impl` method inherits the clauses of its trait method, which are written with the trait's parameter names. The fix is the rename.
- ``cannot lend `entry.lines` as `&mut`: `Entry` has an invariant, which is checked when a field is assigned, not when a loan changes one``: a `&mut` borrow of a field of a struct that has an invariant, or of anything inside such a field (`&mut entry.lines`, `&mut entry.lines[0]`, `for line in &mut entry.lines`, a method with `self: &mut` called on a field). A change through that loan would be checked by nobody. The fix is to change a copy and assign the field whole, `entry.lines = <new value>`, or to build a new value, `entry = Entry(lines: <new value>, ..entry)`; both check the invariant. The whole struct may be lent (`&mut entry`), since every write through that loan is a field assignment.

Every one of these is reported by `check`, `run`, and `test`, and nothing runs. A clause that is not a `bool` is `SFR-E0026`, a parameter named `result` in a function with an `ensures` is `SFR-E0007`, and `result` outside an `ensures` is `SFR-E0006`. See `contracts.md` and `examples/errors/contract-changes-state.sfr`.

<a id="sfr-e0107"></a>
### SFR-E0107 — two currencies that the types name

Category `type`. Two amounts whose types name different currencies (`money[EUR]` and `money[USD]`, v0.75) meet, found before the program runs. There are two shapes:

- An operation that needs one currency: `+`, `-`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `min`, `max`, `contains`, `assert_eq`, the two amounts of `ratio`, the `part` and `whole` of `prorate`, and `sum(xs, zero)`. The message names the operation and both codes, `` `+` mixes two currencies: `EUR` and `USD` ``, and `expected_type` and `actual_type` are the two types. The fix is the whole operation with the second amount converted, written both ways a rate can be quoted: `` `eur + convert(usd, "EUR", <EUR for 1 USD>, Rounding.HalfUp)` `` multiplies by the rate, and `` `eur + convert_div(usd, "EUR", <USD for 1 EUR>, Rounding.HalfUp)` `` divides by it.
- A value that goes to a place of another currency: an argument, a returned value, a field of a struct literal, a local with a written type, an assignment, an element pushed or assigned, a map's value. The message names the place and both types, ``wrong currency: parameter `fee` of `payout` is `money[EUR]`, found `money[USD]` ``. The same holds part by part for a value that holds amounts, such as a `[money[USD]]` passed where a `[money[EUR]]` is wanted. The fix is the conversion of the value, and, when the place is one the program declares, what to write there if it is meant to hold any currency: `` `fee: money` ``.

The rate in a fix is written `<EUR for 1 USD>`, which is no expression: SARFAR has no exchange rates, and a fix pasted without one does not compile, so it cannot pick up a variable called `rate` that means something else. When only one side names its currency, or neither does, nothing is known before the program runs: the operation is checked then (`SFR-E0070`), and a value that enters a place with a currency is checked at that point (`SFR-E0108`). An array literal or the branches of an `if` or a `match` in two currencies are not this error: they are plain `money`. A `&mut` loan and a function value that would need a check inside them are `SFR-E0008`. See "The currency in the type" in `types.md`, `examples/currency_types.sfr`, and `examples/errors/two-currencies.sfr`.

<a id="sfr-e0108"></a>
### SFR-E0108 — an amount in the wrong currency for its place

Category `runtime`. An amount whose currency is known only while the program runs, plain `money`, entered a place whose type names a currency, `money[EUR]` (v0.75), and was in another. The check happens where the value enters the place, before anything is computed with it: when an argument is passed, a value is returned, a struct is built, a local with a written type is bound, a variable, a field, or an element is assigned, an element is pushed, or a map's value is inserted. A value that holds amounts (an array, a map, an `Option`, a tuple, a struct) is checked part by part at that point, which costs one look at each amount in it. The program stops, as for `SFR-E0070`; the value is never stored, returned, or printed, and output written before the stop is kept. It is not a value a program can catch.

The message names the place, its type, and the currency found: ``wrong currency: parameter `fee` of `payout` is `money[EUR]`, and this amount is in `USD` ``; for a part of a larger value it says which, from the amount outwards, ``and element 2 of `lines` is in `USD` `` (``the value at "rent" of `m` ``, ``field `net` of element 0 of `lines` ``). The diagnostic points at the expression whose value was checked. For the value itself the fix is the conversion of that amount, both ways a rate can be quoted, `` `convert(raw, "EUR", <EUR for 1 USD>, Rounding.HalfUp)` `` and `` `convert_div(raw, "EUR", <USD for 1 EUR>, Rounding.HalfUp)` ``, with the rate as a placeholder the program must fill in, or refusing the record where it is read (`parse_money` returns a `Result`, and `currency(m)` is the code). For a part of a larger value the fix names no call, since a part cannot always be written and converting one element would not make the list fit: every amount must be converted where it is read or made, before it gets here. When the place is one the program declares, the fix also says what to write if it is meant to hold any currency: `` `fee: money` `` for a parameter, a field, or a local, `` `-> money` `` for a result. (A `mut` local declared without a type is plain `money` already; only one written `money[EUR]` is such a place.) Two types that both name a currency and differ are `SFR-E0107`, before the program runs. See "The currency in the type" in `types.md` and `examples/errors/wrong-currency.sfr`.

<a id="sfr-e0109"></a>
### SFR-E0109 — memory limit reached

Category `limit`. The program's values would take more memory than the run allows (v0.79): `--max-memory BYTES` of `sarfar run` and `sarfar test` (each test on its own), `--strict` (256 MiB), the `max_memory` argument of `sarfar mcp` (256 MiB by default), or `RunOptions::max_memory`. Memory is counted by the interpreter in a fixed model of the program's values, never read from the operating system, so a program stops at the same operation on every machine; `security.md` states the model. The message gives the count and the limit, ``the program's values would take 100342 bytes building the result of `repeated`, over the memory limit of 65536 bytes``, and names the built-in when one would have built the value that crossed the line: `repeated`, `chars`, `replace`, `join`, `split` of a text, `lines`, `words`, the `pad_` built-ins, `to_array`, `read_file`, and `read_line` are counted with their arguments before they build, so the result is never made, and `read_line` reads no more of a line than the limit (v0.79). So is the text `echo`, `print`, `to_string`, and interpolation make of a value: ``... building the result of `to_string` ...``, ``... building the text of an interpolation ...``. The diagnostic points at that call, or at the operation after which the count passed the limit, in the program's own code. Output written before the stop is kept. The fix names the flag with the limit doubled, `sarfar run --max-memory 131072` (`sarfar test --max-memory ...` for a test, `"max_memory": 131072` under `sarfar mcp`); use less memory, or raise it.

<a id="sfr-e0110"></a>
### SFR-E0110 — output limit reached

Category `limit`. An `echo`, `print`, or `write_file` would bring the program's output past what the run allows (v0.79): `--max-output BYTES` of `sarfar run` and `sarfar test` (each test on its own), `--strict` (16 MiB), the `max_output` argument of `sarfar mcp` (16 MiB by default), or `RunOptions::max_output`. The bytes of all three count together; a `write_file` counts when its path is granted, with 1,024 bytes besides its text for the file (v0.79). The text of `echo` and `print` is sized before it is built, so a value too large to print is never turned into text. The write is not made, not even in part, and the output before it is kept: `` `echo` would bring the program's output to 9 bytes, over the output cap of 6 bytes; nothing of it was written ``. The fix names the flag with the cap doubled, `sarfar run --max-output 12` (`"max_output": 12` under `sarfar mcp`).

<a id="sfr-e0111"></a>
### SFR-E0111 — the audit log cannot go on

Category `audit`. A run that writes an audit log (`sarfar run --audit FILE`, or `"audit": true` on `sarfar_run`, v0.79) stopped because its log would no longer be complete: a record could not be written to the file (the disk is full, or the file went away), or, under `--strict`, the log reached its cap of event records, `--audit-max-records N` (100,000 by default), or of their bytes, `--audit-max-bytes BYTES` (64 MiB by default, v0.79). Since the second review of v0.79 the pass counts written after the run (`contract_passed`) count against both caps too: a strict run whose counts do not fit gets this error after it finished, ``the audit log reached its cap of 2048 bytes of event records while writing how often each contract clause held, so it is not whole``, pointing at the start of the file. Without `--strict` a full log gets one `truncated` record and the run goes on. The diagnostic points at the event that could not be recorded; the fix raises the cap that was reached, `--audit-max-records 200000` or `--audit-max-bytes 134217728` (`audit_max_records` or `audit_max_bytes` under `sarfar mcp`), or names another file. Before stopping, the log gets its `truncated` record and counts the event in `end`'s `dropped`. A log that cannot be created before the run is `SFR-E0024`, and the program does not start. See `audit.md`.

<a id="sfr-e0112"></a>
### SFR-E0112 — a hard limit stopped the worker process

Category `limit`, v0.80. Reported by the process that started a worker, never by the interpreter (`security.md`, "Two layers of limits"). Under `--strict`, with a `--hard-*` flag, for every request to `sarfar mcp`, every call of `sarfar serve` (v0.85), and every check and request of the language server, the work on the program's text is done by a worker process, and this is how a worker ends that passed one of its hard limits:

| Limit | Flag | What stops the worker | `reason` in the audit log |
| --- | --- | --- | --- |
| memory | `--hard-memory BYTES` | An allocation that would pass the limit ends the worker at once: its allocator counts every byte, and on 64-bit Linux the kernel also refuses address space past the limit (`RLIMIT_AS`). | `memory` |
| CPU time | `--hard-seconds N` | The kernel (`RLIMIT_CPU`) on 64-bit Linux and macOS; elsewhere the starting process, after `N` seconds of elapsed time. | `cpu_time` |
| elapsed time | `--hard-wall-seconds N` | The starting process stops the worker at the limit. | `wall_clock` |
| output | `--hard-output BYTES` | The starting process passes on `BYTES` of standard output, and as many of standard error, then stops the worker. Under `sarfar mcp`: a reply larger than `--max-result`. | `output` |

The message says which limit and its value, ``the worker process of `sarfar run` used more than 5 seconds of CPU time, the hard limit, and the operating system stopped it; its work was not finished``, and the fix names the flag with the limit doubled, `--hard-seconds 10` (under `sarfar mcp`, `sarfar serve`, and `sarfar lsp` the server's flag, `sarfar mcp --hard-memory 9126805504`, which only the person who starts the server can change). It points at the first line of the file the command was given: the worker is gone, so there is no place in the program to point at. Exit code 6. With `--output json` the command prints its own report shape with this one diagnostic (`sarfar test`: `status` `stopped`; `sarfar call`: `status` `stopped`, `result` `null`); under `sarfar mcp` the tool's result has its usual fields, empty, and this diagnostic. Nothing the worker had found is reported, and what it had already written to standard output in human mode stays written. These limits are not deterministic: the same program may stop at another point, or not at all, on another machine or under another load; the counted limits (`SFR-E0064`, `SFR-E0109`, `SFR-E0110`) are the deterministic ones, and a strict run has both.

<a id="sfr-e0113"></a>
### SFR-E0113 — the worker process ended abnormally

Category `internal`, v0.80. Reported by the process that started a worker when the worker ended in a way that is neither an exit code of the command nor a hard limit (`SFR-E0112`): a signal (`SIGSEGV`, `SIGABRT` after a stack overflow inside the parser, the checker, or the interpreter, `SIGKILL` from the system's out-of-memory killer or from outside), a panic inside SARFAR (exit code 101), any other exit code no command gives, a reply that is not whole, or a worker that could not be started at all. ``the worker process of `sarfar check` ended abnormally (signal 6, SIGABRT, an abort: a stack overflow or a failed assertion inside SARFAR); its work was not finished``. It is not a finding about the program's result: nothing the worker computed is reported, the starting process (`sarfar run --strict`, the `sarfar mcp` server, the language server) goes on, and the fix says to run it again and, if it ends the same way, to reduce nesting and recursion depth and report the bug. For a call of `sarfar serve` it says, since v0.90, to look first at what the call has changed: the worker may have done the work before it ended. Exit code 6; the audit log of such a run ends with an `aborted` record whose `reason` is `crashed` or `not_started` (`audit.md`). A call of `sarfar serve` that still ran when the server was asked to end and its time was over is stopped and gets this diagnostic too, ``the server was asked to end while the call of `f` ran, so its worker process was stopped``, with `reason` `server_ended` (v0.85). Under `sarfar mcp` a request that is no tool call (`ping`, `tools/list`) and whose worker ended this way, or passed a limit, is answered with the JSON-RPC error `-32603`, whose `data` holds the id (`mcp.md`).

<a id="sfr-e0114"></a>
### SFR-E0114 — a type that JSON cannot carry

Category `type`. A call of `from_json`, `to_json`, or `to_json_numbers` (v0.77, `json.md`) reads or writes a type that holds something a JSON document cannot carry, found before the program runs. The type is the one the call names (`Button.from_json(text)`), the declared type of the place the result goes (`xs: Result[[Button], string] := from_json(text)`), or the type of the value written, and every part of it is looked at through the declarations of its structs and enums, a type that holds itself included. The message names the type, the field the part is in, and the part: `` `Button` cannot be read from JSON: field `on_press` of `Button` is a function, `fn(int) -> int` ``, or `` `Canvas` cannot be written as JSON: field `shapes` of `Canvas`, a `[dyn Area]`, holds a trait object, `dyn Area` ``. `actual_type` is the part. What cannot be carried, and the fix for each:

- **A function** (`fn(int) -> int`): JSON carries data, never code. For a field of a plain struct the fix writes the struct to declare without it, the call, and the literal that builds the value: `` declare `struct ButtonData { label: string, size: int }`, decode that, `data := ButtonData.from_json(text)?`, and build the value from it, `Button(label: data.label, size: data.size, on_press: <function>)` ``. The struct of the fix keeps the defaults of the fields (`count: int := 3`) and the invariants that do not name the removed field, on lines of their own as an invariant must be; one that names it is left out, and the fix says which. A field that is not copied is cloned in the literal (`tags: clone(data.tags)`), so the fix compiles as written. `<function>` is no expression, so it does not compile until the function is written.
- **A trait object** (`dyn Area`): a document does not say which type it holds. The fix is an enum with one variant for each type.
- **A type parameter** (`T`, and `Self` in a trait's default method): generic code does not know the type. The fix is to decode in the caller, where the type is written out, and pass the value in, or, to encode, to take a `write: fn(T) -> string` parameter and pass `fn(v) { to_json(v) }`. `value.to_json()` on a type parameter or on a `dyn` value is this error too, not `SFR-E0040`, since no trait can declare the method.
- **A map whose keys are not `string` or `date`** (`Map[int, string]`): the keys of a JSON object are strings, and nothing is converted. The fix names the two types to declare, `` `Map[string, string]` `` or `` `[(int, string)]` ``.
- **An `Option` straight inside an `Option`**: JSON has one `null`. The fix names the type, `` `Option[int]` ``.
- **A `range`**: carry the two ends, `(int, int)`.

A call of `from_json` whose type nothing names is `SFR-E0048`; a method or a function of the program named like one of the three built-ins is `SFR-E0007`. See `json.md`.

<a id="sfr-e0117"></a>
### SFR-E0117 — a secret value would be shown or read

Category `secret`. A value whose type holds a `secret[T]` (v0.76) reaches a place that would turn its content into text, a number, an order, or a `bool` other than equality. "Holds" means the type itself, an element of an array, a key or value of a map, a value of a set, a part of a tuple, the value of an `Option` or a `Result`, and a field or variant payload of a struct or enum, through its declaration, at any depth. Before the run, the checker reports it at the value:

- shown: `echo`, `print`, `to_string`, interpolation (`"{acct}"`), `+` with a `string`, the message of `panic`, and the text of `write_file`. The message is `` `echo` would show the secret value `p.account` of type `secret[string]` ``, or for a value that holds one, `` `echo` would show `p` of type `Payment`, which holds a secret ``. The fix writes the replacement in place of the expression, three ways in this order: `redact(p.account)`, which runs for every value and shows `<secret>`; for a `secret[string]` or a `secret[int]` of 8 characters or more, `mask(p.account, 4)`, which shows `****` and the last 4 characters (and stops the program, `SFR-E0119`, for a shorter value); and `reveal(p.account)` with `@allow(reveal)` for a file that must show the whole value.
- read: every other built-in that reads its argument (`len`, `chars`, `split`, `find`, `contains` of a string, `upper`, `trim`, `pad_start`, `group_digits`, `abs`, `min`, `max`, `sum`, `sort`, `join`, and the rest: the table in `secrets.md`), the operators `+`, `-`, `*`, `/`, `%`, unary `-`, `<`, `<=`, `>`, `>=`, a field (`s.name` on a `secret[Customer]`), an index, and a secret used where its plain type is wanted (`x: string := acct`, an argument, a pattern). The message is `` `len` would read the secret value `acct` of type `secret[string]` ``, and the fix is `reveal(acct)` in place of `acct` with `@allow(reveal)` at the top of the file, or doing the check on the plain value before `secret(...)` wraps it.
- compared with a plain value: `acct == "DE89..."`. The fix wraps the plain side, `` `acct == secret("DE89...")` ``: two secrets of one type compare with `==` and `!=`, and the result is a plain `bool`.
- a map key or a set value of a type that holds a secret: a map keeps its keys in order and lists them, so the order would show. The fix keys the map by a plain id and keeps the secret in the value.

While the program runs, the same id stops a program in which a value that holds a secret reaches `echo`, `print`, `to_string`, interpolation, an ordered comparison or arithmetic, or `sort` through a type parameter or a `dyn`, where the checker cannot see the secret (`show[T](x: T) { echo(x) }` called with a secret). The message is `` `echo` would show a secret value: the value holds a `secret[...]` ``, no byte of the value is written, and output written before the stop is kept. See `secrets.md`.

Since v0.77 also `to_json(v)` and `to_json_numbers(v)` of a value whose type holds a secret, in the function form and the method form: `` `to_json` would write `p` of type `Payment`, which holds a secret ``. JSON text is plain, so a secret is never written into it. For a struct whose own fields are the secrets the fix writes out the struct to declare without them, with its defaults and the invariants that read no secret, and the call, `` write `to_json(PaymentData(customer: p.customer, amount: p.amount))` in place of `to_json(p)` ``; for a secret itself it is `` `to_json(reveal(s))` `` with `@allow(reveal)`; for anything else it says to encode a type that holds no secret. Decoding into a `secret[T]` is not this error: `from_json` reads the value as a `T` and wraps it, and a decode's `Err` shows `<secret>` for whatever was found there (`json.md`, "Secret values").

<a id="sfr-e0118"></a>
### SFR-E0118 — `reveal` without `@allow(reveal)`

Category `capability`. `reveal(s)` (v0.76) is the one way a secret value leaves its type. A file *discloses* when it calls `reveal`, or imports, directly or through other files, a file that calls it; every file that discloses declares `@allow(reveal)` at its top level, whatever else the program declares, and no other file may; no run grants it, and it grants nothing. So a file checks the same alone and imported. The checker reports, before the run:

- a call of `reveal` in a file without the declaration: `` this file calls `reveal` without declaring `@allow(reveal)` ``, whose fix is the line `@allow(reveal)`;
- an `import` of a file that discloses, in a file without the declaration: ``this file imports `lib.sfr`, which may show secret values with `reveal`, without declaring `@allow(reveal)` ``, with the same fix;
- an `@allow(reveal)` in a file that does not disclose;
- a second `@allow(reveal)` in one file.

`@allow(reveal: "x")` is `SFR-E0005`: the declaration names nothing. See `secrets.md`.

<a id="sfr-e0119"></a>
### SFR-E0119 — `mask` would show too much of a secret

Category `secret`. `mask(s, keep)` (v0.76) writes `****` and the last `keep` characters of a `secret[string]` or a `secret[int]`. `keep` must be 0 or more and at most half of the value's characters, so a mask never shows most of a secret. A `secret[int]` is masked by its digits, its sign neither shown nor counted. A literal `keep` below 0 is reported before the run; a value too short for its `keep` stops the program when `mask` runs, with a message that does not show the value or its length. Both fixes name `redact(...)` of the value as written first, which shows `<secret>` for any value; the one before the run names `mask(s, 4)` second, for values of 8 characters or more. See `secrets.md`.

<a id="sfr-e0120"></a>
### SFR-E0120 — an `@entry` mark that is not allowed

Category `structure`. `@entry` (v0.78, `calling.md`) marks a top-level function that a host may call with JSON arguments (`sarfar call`, the `sarfar_call` tool). Found before the program runs, in every file, so a library checks the same alone and imported:

- `@entry` before anything but a top-level function: a struct, an enum, a trait, an `impl` block, a constant, a test, `main`, or a method inside an `impl` (``"`@entry` marks a top-level function, not a method"``). A host calls an entry by its name alone, never through a type or a trait. The fix removes the mark and names the function to write instead, one that calls the method.
- a generic function (``"`@entry` cannot mark the generic function `first`"``): JSON does not say what type it holds. The fix writes the function to mark instead, with each type parameter a hole to fill: `` `first_entry(xs: [<type>]) -> int { return first(xs) }` ``.
- a `&mut T` parameter (``"the entry `bump` cannot take `n: &mut int`"``): a host's JSON is not a place the function can change. The fix takes the value, `n: int`, and returns what changed. A `&T` parameter is fine: the argument is decoded as a `T` and lent to the call.
- `@entry` written twice on one function.

A parameter or a result whose type JSON cannot carry is `SFR-E0114` at the parameter or the function's name, and a result whose type holds a secret is `SFR-E0117`, whose fix writes out the struct to return without the secret fields.

<a id="sfr-e0121"></a>
### SFR-E0121 — the function called is not an entry

Category `call`. `sarfar call FILE NAME` or `sarfar_call` named a function that is not marked `@entry` in the file named: a function without the mark (``"`helper` is not marked `@entry`, so a host cannot call it"``), an entry of a file the named file imports (a call reaches only the entries of the file it names), or no function at all. Nothing runs. The fix lists the entries of the file with their signatures, so the caller can name one; whether a function may be called is decided in its file, by the person who writes `@entry`. Exit code 5, `status` `refused`: the caller's mistake, not the program's. `sarfar serve` answers a call of any name that is no entry with ``this server has no entry `f` `` and HTTP status 404, the same words whether the file has such a function or not, and does not start for a file without an entry, ``this file has no entry, so there is nothing to serve`` (exit code 1, v0.85).

<a id="sfr-e0122"></a>
### SFR-E0122 — the arguments of a call are refused

Category `call`. The arguments of a call of an entry (v0.78) are refused before any of the function's code runs: the caller's mistake, not the program's. Exit code 5, `status` `refused`. Two cases:

- The arguments do not decode. They are one JSON object with one key for each parameter, each value read into the parameter's type by the rules of `json.md`: an unknown, missing, or repeated key (``"$: unknown argument "x": `vat` takes "net", "rate""``), a value of another kind, an amount in another currency than the type names, an amount finer than its currency, a struct that breaks its `invariant`. The message is the decode's error, with the path from `$.` and the parameter's name (``"$.net.currency: expected an amount in EUR, found one in USD"``), the line and column in the arguments, and nothing of a value read as a secret (`<secret>`). The diagnostic points at the parameter, and `expected_type` is its type. The fix writes out the object to pass: `` `{"net": <money[EUR]>, "rate": <decimal>}` ``. A parameter of type `Option[...]` may be left out.
- The arguments decode, and a `requires` clause of the function does not hold for them (``"the arguments of `vat` do not meet `requires rate >= 0d` (line 4): rate = -1"``, with `<secret>` for a secret). The diagnostic points at the clause. This is not `SFR-E0105`: there the program broke a rule, here the caller did. A broken `ensures` of the entry, or any `requires` of a function the entry calls, is still `SFR-E0105`, the program's fault.

Also arguments of more than 64 MiB, by every route (`--args`, `--args-file`, which is then not read, `--args-stdin`, `sarfar_call`). When any parameter's type holds a secret, the message quotes no value of the document (v0.78): it names the kind of what was found, and `<secret>` where the type holds a secret.

<a id="sfr-e0123"></a>
### SFR-E0123 — dependencies that are not locked, under `--strict`

Category `package`, v0.82. With `--strict` (`"strict": true` under `sarfar mcp`) `run`, `call`, `test`, and `check` take only the dependencies `sarfar.lock` records (`packages.md`). Nothing runs, and it is the only diagnostic of the file: what else may be wrong with code nobody locked is not said. Three cases:

- the package has dependencies and no `sarfar.lock`;
- a dependency does not match it: its version, its path, or a file changed, a dependency was added or removed, or the lock is not in its format. The message says what changed, as the note without `--strict` does;
- the program imports a file of a dependency that the lock does not cover: one in a hidden directory, one that is not `.sfr`, or one of a package inside the dependency.

It points at the package's `sarfar.toml`. The fix is a person's to make: review the dependencies as they are now, then run `sarfar lock` in the package's directory, which records them; or restore the dependency as it was. An agent that only runs `sarfar lock` accepts a change nobody has read. Exit code 1. Without `--strict` the first two are a note, and the program runs.

<a id="sfr-e0124"></a>
### SFR-E0124 — the call of a database is not written out

Category `database`, v0.86, before the program runs. The name of the database and the SQL of `db_query`, `db_query_one`, `db_query_optional`, and `db_execute`, and the name in `db_transaction`, are part of the program's text, where the checker and a reader see them (`databases.md`). The cases:

- the name is not a string literal, or no name (a letter, then letters, digits, and `_`): `` `db_execute` takes the name of a database as a text written out ``;
- the SQL is not a string literal: a variable, `+`, or an interpolation. Nothing a program computes gets into the text of a statement, so nothing a caller sends does. The fix puts a value behind the statement, `db_execute("shop", "delete from orders where id = $1", id)`, and a choice between two statements is an `if` with both written out;
- the SQL holds nothing, or more than one statement;
- the statement begins with a word a program does not send. The words are `select`, `values`, `table`, `insert`, `update`, `delete`, `merge`, and `with`. Transactions are `db_transaction`; tables are made by the people who run the database, not by the program;
- `db_execute` is given a `select`, `values`, or `table`, which changes nothing: the fix names `db_query`;
- the parameters do not match the values: `$1` to `$n` stand in the SQL without a gap, and `n` values follow it. A `$1` inside a quoted text, a quoted name, or a comment is text and no parameter.

<a id="sfr-e0125"></a>
### SFR-E0125 — a type no database value has

Category `database`, v0.86, before the program runs. Either a value that goes to the database, or the type its rows are read into, has no counterpart there (`databases.md`, "Types"):

- a value after the SQL is an `int`, `decimal`, `string`, `date`, `bool`, `float`, or an `Option` of one. A `money` is two values: the fix writes `amount(m), currency(m)` and two parameters. An array, a map, or a struct has no form of its own: send its parts;
- a row is read into a struct whose fields are such types, `money`, or `money[EUR]`, plain, in an `Option`, or in a `secret`; or into one such value, which cannot be `money`, since an amount and its currency are two columns;
- two fields would read one column: a field `price: money` reads `price_amount` and `price_currency`, so no other field has these names.

A `secret` after the SQL is `SFR-E0117`. A result whose type nothing names is `SFR-E0048`. That the columns of the query match the fields is known only by the database: `sarfar db check` asks it (`SFR-E0134`), and in a run a mismatch is an `Err` that names the column, its type, and the type wanted.

<a id="sfr-e0126"></a>
### SFR-E0126 — a test reached a database that is not granted

Category `capability`, v0.86. `sarfar test` (and `sarfar_test`) runs the tests of a file that declares a database also without a grant of it, so the rules that take their data as arguments are tested anywhere. The test that reaches a call of the database stops at it with this error, and the others run. Grant a database that is there for tests, `sarfar test shop.sfr --allow-db-write shop=postgres://USER@localhost/shop_test`: each test has a session of its own, and since v0.92 all it does there is rolled back when it ends. `run`, `call`, and `serve` do not start without the grant (`SFR-E0076`).

<a id="sfr-e0127"></a>
### SFR-E0127 — a transaction inside a transaction

Category `database`, v0.86, while the program runs. `db_transaction` was called while the function of another one was running, also when the two name different databases. The message gives the line of the open one. The program stops, and the open transaction is rolled back. PostgreSQL has no transaction inside another, and one that seemed to be would be kept or taken back with the outer one whatever its own function returned. Move the statements into a function that both callers use, and begin the transaction in the outermost.

<a id="sfr-e0128"></a>
### SFR-E0128 — the run stopped for the approval of a person

Category `approval`, v0.87, while the program runs. It called `require_approval`, and no person said yes to exactly this ([approvals.md](approvals.md)). Nothing after the call has run; what came before it was done, and the message counts the files written, the transactions committed, and the approvals used up so far. A transaction that was open is rolled back. Exit code 7, `status` `needs_approval` of a call, HTTP status 409 under `sarfar serve`. The report's `approval` holds the `digest` and, as exact text, the `request`. The message says why there is no yes:

- nobody has answered yet, or the run has no `--approvals DIR`: the fix names the flags, or the command for the person;
- the yes held until a time that is over;
- the yes was good for one time, and a run has used it;
- there is an answer that counts for nothing: it was not made with the key of this run, was changed since, answers another request, or was given later than this machine's clock says it is.

In all of them the person answers with `sarfar approve`, and the program is started again in the same way. A program that then asks for something else, because a value has changed, stops with this error again.

In a test it means that the test does not say what the answer is, or says it for another question: write `expect_approved("...")` or `expect_denied("...")` with the text the person would read, before the call.

<a id="sfr-e0129"></a>
### SFR-E0129 — a person said no

Category `approval`, v0.87, while the program runs. A person denied the step the program is at, with `sarfar approve --deny`. The message has the text that was asked, who answered, and the reason if they gave one. Nothing after the call has run. Exit code 8, `status` `denied` of a call, HTTP status 403 under `sarfar serve`. The no holds until its time is over or the person answers otherwise. Change what the reason names, and do not ask the same again.

<a id="sfr-e0130"></a>
### SFR-E0130 — a request for approval that nobody could decide on

Category `approval`, v0.87. Before the program runs:

- the text of `require_approval` is not a literal. A reviewer reads in the source what a person will be asked, so the text is written out in the call, with the values in it;
- a value, in the text or after it, is not a name or a field of one (`total`, `payment.vendor`). The request lists every value under its name, so a call, a sum, or an element of a list is bound to a name first;
- `expect_approved` or `expect_denied` stands outside a `test` block. In a program only a person answers.

While it runs: the text has more than 500 characters, or the whole request more than 64 KiB. Ask about a total and what stands out, not about every row.

<a id="sfr-e0132"></a>
### SFR-E0132 — the sandbox that is required is not there

Category `capability`, v0.88, before the program starts. The command was given `--sandbox=required`, and this system cannot keep the program to its grants in every way this run would need: the message says what is missing. On macOS, Windows, and a processor other than x86-64 and ARM64 all of it is. On Linux it is a part the kernel is too old for, one that was switched off (Landlock has to be in the list `/sys/kernel/security/lsm`), or one that a container refuses. Nothing of the program ran, and no audit log was begun (but where the kernel said it had a part and then refused it: that log ends with this id); `sarfar serve` and `sarfar mcp` do not start. Run it where the kernel has it, or take what there is with `--sandbox=on`, which says what is missing and runs. What the sandbox keeps from a program is in `security.md`, "The sandbox".

<a id="sfr-e0133"></a>
### SFR-E0133 — the database does not take the statement

Category `database`, v0.91, from `sarfar db check` ([databases.md](databases.md), "Checking the statements before the program runs"). The database was given the statement to read, not to run, and refused it. The message has the `SQLSTATE` and the server's words:

- a name that is not there (`42703` a column, `42P01` a table, `42883` a function), or a syntax error (`42601`). The place is the word in the SQL, inside the literal, and the end of the literal where the statement stops too early. The fix is the server's own proposal where it has one, `Perhaps you meant to reference the column "products.stock".`;
- a value of another type than the statement takes. The place is the value, `expected_type` is the type to pass, and the message names the type of the database. The fix is to pass that type or to convert in the SQL, `$1::date`. A type that no value of SARFAR is sent as, such as an enum of the database or `uuid`, takes a `string` and the conversion, `$1::order_status`. Only a value that is refused by itself is reported: an `int` that is compared with a `numeric` is none. An `int` is sent as `bigint`, which a function of integers does not take: the fix is `$1::integer`.

When a value is wrong, the rows of the statement are checked as well, as they are once it is put right.

<a id="sfr-e0134"></a>
### SFR-E0134 — the rows of the statement do not fit

Category `database`, v0.91, from `sarfar db check`. The database described the rows of the statement, and the program would get an `Err` for them, in the words of the message. One diagnostic for each problem, up to 20 for a statement, at the literal of the SQL:

- a column is of a type its field does not read. `expected_type` is the field's, `actual_type` the column's. The fix is the field to declare, `stock: int`, with an `Option` where the table allows `NULL`, or the conversion in the query, `made_at::date as made_at`;
- a field has no column, a column has no field, or two columns have one name;
- the type is one value, and the query gives another number of columns: the fix is a struct for them;
- a query returns no rows, such as an `insert` without `returning`, or `db_execute` gets a statement that returns some.

<a id="sfr-e0135"></a>
### SFR-E0135 — a column that may be NULL is read into no `Option`

Category `database`, v0.91, from `sarfar db check`, and a **warning**: `ok` can be `true` with it. The column comes from a table that allows `NULL` in it, and the field, or the one value, is not an `Option`: one row with `NULL` would be an `Err` for the whole query. Whether the query can return such a row the catalogue does not say, so it may be nothing: a `where` can leave those rows out. Declare an `Option`, or leave them out. For `money` whose table allows `NULL` in only one of its two columns an `Option[money]` is no repair, and is warned of too: declare the two columns as fields of their own. That there is no warning proves nothing: of a value the query computes, a column of a view, and the far side of an outer join the catalogue does not say it.

<a id="sfr-e0136"></a>
### SFR-E0136 — a statement writes in a file that only reads

Category `database`, v0.91, from `sarfar db check`. The file declares `@allow(db_read: "shop")`, and the database, while it read the statement, locked a table to change it (`with x as (insert ...) select ...`), or to lock rows of it (`for update`). In a program that declares only `db_read` every transaction is `READ ONLY`, and the statement fails with `SQLSTATE 25006`. In an imported file, where the file you run declares `db_write`, it would run, and the declaration tells a reader something wrong. Declare `db_write`, or leave the change out. What a function changes that the statement calls is not known. A statement that begins with `insert`, `update`, `delete`, or `merge` is `SFR-E0075` without a database.

<a id="sfr-e0137"></a>
### SFR-E0137 — the database could not be asked

Category `database`, v0.91, from `sarfar db check`, which then ends with exit code 3. There was no connection, the server refused the user, did not answer in time (`--db-seconds`), or does not speak the protocol; or it could not read one statement now, for want of memory for example. The message says how many statements were not checked; those before it were, and their findings hold. It says nothing about the program. Of what the server says when a session does not start only the `SQLSTATE` is shown: its text names the user and the database. As a warning: the statements were checked, and the catalogue refused to answer, so nothing is said of `NULL` and of what the statements change.

<a id="sfr-e0138"></a>
### SFR-E0138 — a text over several lines begins on the line of its quotes

Category `lex`, v0.92. A text between `"""` begins on the line after them, so that all its lines are indented alike and none of that indentation is part of the text (`grammar.md`, "Texts over several lines"). End the line after the first `"""`. A text of one line is written `"..."`.

<a id="sfr-e0139"></a>
### SFR-E0139 — nothing uses this value

Category `type`, v0.92. Until v0.91 the value of a statement was dropped without a word, and two of those are mistakes that change what a program does:

- **A `Result` that nothing looks at.** `db_execute("shop", "update ...")` or `pay(order)` as a statement goes on after an `Err` as after an `Ok`. Pass the error on, `pay(order)?`, or `match` on it. Where an `Err` does not matter, say so by giving it a name: `ignored := pay(order)`. A call that returns anything else may stand alone, as before: `pop(&mut xs)`.
- **A value that does nothing**: a number, a name, a comparison, or an operator, whose operands were not told to anybody. `x == 4` for `x = 4`; `n + 1` for `return n + 1`; and the second line of `total := net` and `- discount`, which is a statement of its own because the end of a line ends one. Put an expression of several lines in `(...)`.

The last line of a closure's body, and of an `if` or a `match` that is a value, is that value, and is not meant.

<a id="sfr-e0145"></a>
### SFR-E0145 — a doc comment is not told as it is written

Category `structure`, v0.94, always a warning, from `sarfar check`, the `sarfar_check` tool, and the language server: `ok` is true and the exit code 0, since a program means the same without its comments. It is given for a program that checks, and never by `run`, `call`, `test`, or `serve`. Three things are said with it. A `///` documents nothing, because it stands after code, before an empty line, or before something that takes no doc comment (`main`, `test`, `impl`, `import`, `@allow`, a clause, a statement, a parameter): nobody is told it, and `sarfar fmt` writes it as `//`. Move it to lines of its own directly above the declaration, or write `//`. A doc comment has more than 2,000 characters: the rest is cut where it is told. Or it holds a character that a reader does not see, which is told as its number, `\u{200b}`. See [grammar.md](grammar.md#doc-comments).

## `sarfar db check` report

`sarfar db check <file> --output json` prints one object: `ok`, `diagnostics` in the shape above, `capabilities` as `sarfar check` lists them, and `statements`, one entry for every statement of the program in the order of the source, empty when the program does not check. `status` is `fits`, `does_not_fit`, or `not_checked`. `values` has the SARFAR type of each value; `columns` is `null` for a statement without rows, and in a column `may_be_null` is there only when its table allows `NULL`; `changes` names the tables the statement changes or locks rows of; `row` is a struct that takes the rows. `values`, `changes`, and `row` are left out when there is nothing to say. A report lists at most 20,000 columns and 100 diagnostics.

```json
{
  "ok": false,
  "diagnostics": ["..."],
  "statements": [
    {
      "database": "shop",
      "builtin": "db_query",
      "sql": "select id, stock, note from products where stock = 0",
      "file": "examples/errors/stale-columns.sfr",
      "span": { "start": { "line": 17, "column": 29 }, "end": { "line": 17, "column": 83 } },
      "function": "empty_shelves",
      "status": "does_not_fit",
      "columns": [
        { "name": "id", "type": "bigint" },
        { "name": "stock", "type": "bigint" },
        { "name": "note", "type": "text", "may_be_null": true }
      ],
      "row": "struct Shelf {\n    id: int,\n    stock: int,\n    note: Option[string]\n}"
    }
  ]
}
```

## `sarfar test` report

`sarfar test <file> --output json` prints one object: the static diagnostics (when there are any, no test ran) and one entry per test that ran, in program order. Each entry carries the test's own output and, when it failed, the run-time diagnostic that stopped it, in the shape above.

```json
{
  "ok": false,
  "status": "ran",
  "diagnostics": [],
  "tests": [
    { "name": "adds", "ok": true, "stdout": "", "diagnostics": [] },
    { "name": "adds wrongly", "ok": false, "stdout": "checking\n", "diagnostics": [ { "id": "SFR-E0059", "...": "..." } ] }
  ],
  "passed": 1,
  "failed": 1,
  "filtered_out": 0
}
```

Since v0.40 the report also counts `skipped`, the tests left out with `--skip`; a report without the field reads as `0`.

Since v0.54 the report has `status`: `ran` when the program checked and started (its tests may still fail), `does_not_check` after a static diagnostic, `does_not_start` when the program checked but a capability it declares was not granted (`SFR-E0076`), and `cannot_be_read` for a file of a directory that could not be read. No test ran unless it is `ran`. A report without the field reads as `ran`. Since v0.80 also `stopped`: the command had a worker process (`--strict` or a `--hard-*` flag), and the worker passed a hard limit or ended abnormally (`SFR-E0112`, `SFR-E0113`, in `diagnostics`). The report then has no tests, also not those that had finished: it is written by the process that started the worker, which never saw them. For a directory or a package the suite report has one entry, the directory, with that report.

The exit code is 0 when every test that ran passed, 1 when a test failed or the program did not check, 2 for a usage error, 3 when the file could not be read, and 6 when the command's worker process was stopped (v0.80).

`sarfar test <dir> --output json` (v0.40) prints one object for the whole directory: one entry per file, each with the file's path and its report in the shape above, and the totals over all files. A file that did not check, did not start (`SFR-E0076`, v0.54), or a file or directory that could not be read (`SFR-E0024`, also for a test file whose path is not valid UTF-8), has its diagnostics in its report and counts in `files_failed`; `files_not_started` (v0.54) counts the files that did not start. Human output prints each file's `status` under its name when it is not `ran` (`does not check`, `does not start`, `cannot be read`), lists the files that did not check, then those that did not start, with their diagnostics, and ends the totals line with `; 1 file did not check` and `; 1 file did not start` as they apply.

```json
{
  "ok": false,
  "files": [
    { "file": "tests/a.sfr", "report": { "ok": true, "status": "ran", "diagnostics": [], "tests": ["..."], "passed": 1, "failed": 0, "filtered_out": 0, "skipped": 0 } },
    { "file": "tests/sub/b.sfr", "report": { "ok": false, "...": "..." } }
  ],
  "passed": 2,
  "failed": 1,
  "filtered_out": 0,
  "skipped": 0,
  "files_failed": 0,
  "files_not_started": 0
}
```

The exit code for a directory is 0 when every file checked and every test passed, 3 when a file could not be read, and 1 otherwise.

`sarfar test` without a file or directory, inside a package (v0.59), gives the report of a directory for the package's root, with the files of the package (not those of a package inside it) named from the current directory, and the `lock` field described above when the lock was written or is stale. The `sarfar_test` tool of `sarfar mcp` gives `lock` in its one-file report, as `missing` or `stale`.

`--list --output json` (v0.40) prints `{"tests": [...], "diagnostics": [...]}` for a file and `{"files": [{"file": ..., "tests": [...], "diagnostics": [...]}]}` for a directory: the names of the tests that would run, in order. A file that does not parse lists no tests and carries its parse diagnostics; the other files of a directory are still listed. The exit code is 0 when every file parsed, 3 when a file could not be read, and 1 otherwise.
