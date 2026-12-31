# Typed JSON, strict and exact (v0.77)

An ERP or a banking system hands a program its data as JSON, invoices, journal lines, payments, statements, and takes the result back as JSON. In most languages that step is where money goes wrong without a word: a number passes through a binary float (`0.1 + 0.2`), a misspelt or missing field becomes a default, an unknown field is ignored, a repeated key is settled by whichever parser reads it, `19.999` is accepted for a currency with two places, and an amount in dollars is added to euros. SARFAR's rule is that a wrong program stops instead of returning wrong money. This page is the same rule for data.

- A document is decoded **into a declared type**, never into a "JSON value" that the program then picks apart. The type is written where the document is read, so a reviewer and a model read what is decoded.
- Decoding is **strict**: nothing is converted, defaulted, rounded, or ignored. Wrong data is an `Err` that names the place, never a value.
- Decoding is **exact**: a `decimal` and the amount of a `money` are taken from the digits of the document. No number of money ever passes through a float.
- What `to_json` writes is **one fixed text** for a value, and `from_json` reads it back as an equal value, for every type and value.

`examples/json_invoice.sfr` reads an invoice file and writes its totals and the VAT of each rate, both JSON.

## The three built-ins

```sfr
struct Line {
    description: string,
    net: money[EUR],
    vat_rate: decimal
    invariant sign(net) >= 0
}

struct Invoice {
    number: string,
    issued: date,
    due: Option[date],
    lines: [Line],
    notes: [string] := []
}

load(text: string) -> Result[money[EUR], string] {
    invoice := Invoice.from_json(text)?                  (* Result[Invoice, string] *)
    return Result.Ok(value: sum(map(&invoice.lines, fn(l) { l.net }), money(0d, "EUR")))
}

main {
    rates: Map[string, decimal] := from_json(read_file("rates.json")?)?
    lines: Result[[Line], string] := from_json("[]")
    echo(to_json(rates))                                  (* {"GBP":"0.83","USD":"1.0825"} *)
    echo(to_json_numbers(rates))                          (* {"GBP":0.83,"USD":1.0825} *)
}
```

| Call | Result | What it does |
| --- | --- | --- |
| `T.from_json(text)` | `Result[T, string]` | Reads `text` as one JSON document of the struct or enum `T`. The type is named in the call. A generic type takes its type arguments from the place the result goes, `page: Result[Page[Line], string] := Page.from_json(text)`. |
| `from_json(text)` | `Result[T, string]` | The same for any type, a list, a map, a tuple, an `Option`, a `money[EUR]`: `T` is the declared type of the place the result goes (see "Where `from_json` takes its type" below). Where nothing names the type, the call is `SFR-E0048`, and the fix says what to write. |
| `to_json(value)` | `string` | Writes `value` as one line of JSON. `decimal` values and the amounts of `money` are written as JSON **strings**, `"19.99"`, so a reader that turns every JSON number into a binary float cannot damage them. Also `value.to_json()`. |
| `to_json_numbers(value)` | `string` | The same with `decimal` values and amounts written as JSON **numbers**, `19.99`, every digit, for a system that requires numbers. It never writes a float for a decimal. Also `value.to_json_numbers()`. |

`from_json` returns a `Result`: handle it with `match`, or pass the error on with `?` (in `main`, `?` stops the program with the error, `SFR-E0050`). Both `to_json` built-ins read their value and leave it where it is, like `to_string`.

**The names cannot be taken.** Nothing a program declares can be named `from_json`, `to_json`, or `to_json_numbers` (`SFR-E0007`), in any file: not a function, a method, an associated function, a trait method, or a field that holds a function; not a local, a parameter, a closure's parameter, the name of a loop, or a name a pattern binds; not a constant, a struct, an enum, a trait, a type parameter, or a variant; and an import cannot bring a function or a file in under one of them. So `from_json(text)`, `to_json(v)`, `v.to_json()`, and `T.from_json(text)` are the built-in wherever they are written, and no code of the program can stand in for the rules below. This goes further than the rule for other built-ins (a local may be named `len`), because the bare `from_json(text)` is the only form for a list, a map, or a tuple: a closure in a local of that name would answer it. The names are new with these built-ins, so no program had them. The one thing that may have such a name is a field that is data: it is a key of the document. A built-in is not a function value (`SFR-E0010`, whose fix is the closure that calls it).

**Where `from_json` takes its type.** The bare form takes `T` from the type that is declared for the place its result goes, and from nothing else:

| Place | Example |
| --- | --- |
| a local with a written type | `xs: Result[[Line], string] := from_json(text)` |
| the same through `?` | `xs: [Line] := from_json(text)?` |
| a `return`, by the function's result type | `return from_json(text)` in `load(text: string) -> Result[Invoice, string]` |
| an argument, by the parameter's type | `show(from_json(text))` for `show(r: Result[Rates, string])` |
| a field of a struct literal, by the field's type | `Reply(body: from_json(text))` |
| an assignment to a `mut` local, a field, or an element that has such a type | `latest = from_json(text)` |
| a branch of an `if` or a `match` that is itself in such a place | `r: Result[A, string] := if ok { from_json(a) } else { from_json(b) }` |
| the body of a closure whose result type is written or given | `fn(t: string) -> Result[A, string] { from_json(t) }` |

A value written before it can also fix the type, and one written after it never does: a later element of an array literal takes the type of the first (`[known, from_json(text)]`), and a later argument of a generic function the type an earlier argument fixed (`pick(known, from_json(text))` for `pick[T](a: T, b: T)`). The other order is `SFR-E0048` (`[from_json(text), known]`, `pick(from_json(text), known)`), and so are the first branch of an `if` or `match` whose type nothing declares, and either side of `==`. A type that comes from a sibling is one a reader has to look for: write it on a binding instead.

**A `Result` is never the type the bare form decodes.** In a function that returns `Result[Invoice, string]`, `return from_json(text)?` would ask the document for a `Result[Invoice, string]`: a plain invoice would be an `Err`, and a document `{"Err": {"error": "..."}}` would choose the error the function returns. So a bare `from_json` whose type would be a `Result` is `SFR-E0048`, and its fix names what was meant: `return from_json(text)`, which returns the decode's own `Result`, or `decoded: Invoice := from_json(text)?`. A `Result` inside a declared type (a field, an element) is an enum like any other, and a document that is itself a `Result` is decoded by naming it, `Result.from_json(text)`.

## How each type is written and read

One shape for each type, in both directions.

| SARFAR type | JSON | Reading refuses |
| --- | --- | --- |
| `int` | a number without a point or an exponent, `-42` | `1.0`, `1e3`, a string, a number outside 64 bits |
| `float` | a number, `1.5`, `1e300` | a string, a number too large for a float (`1e999`), a number that is not zero and too small for one (`1e-400` would become 0) |
| `decimal` | written as a string, `"19.99"` (`to_json`), or a number, `19.99` (`to_json_numbers`); `from_json` reads either, the arguments of a call only the string (below) | more than 18 places after the point, more digits than a `decimal` holds, any other string |
| `money` | an object with exactly `amount` (as a `decimal`) and `currency` (the ISO 4217 code), `{"amount":"19.99","currency":"EUR"}` | any other key, a missing key, a code that is not in the table, an amount finer than the currency's minor unit (`19.999` EUR, `0.5` JPY), a bare number |
| `money[EUR]` | the same | all of the above, and any currency but `EUR` |
| `date` | a string, exactly `YYYY-MM-DD` | any other form, a day the calendar does not have |
| `string` | a string | anything that is not a string |
| `bool` | `true` or `false` | `1`, `"true"` |
| `[T]` | an array | |
| `Set[T]` | an array, written in the set's order | an element that is in the array twice |
| `(A, B, ...)` | an array with exactly that many elements | another length |
| `Map[string, V]`, `Map[date, V]` | an object, written in the order of its keys | a key written twice; for `Map[date, V]`, a key that is not a date |
| `Option[T]` | `null` for `None`, else the value | |
| a struct | an object with its fields as keys, written in declared order | an unknown key, a key written twice, a missing field (see below) |
| an enum | a variant without fields is the string of its name, `"Draft"`; a variant with fields is an object with one key, its name, and the object of its fields, `{"Posted":{"on":"2026-12-15"}}` | an unknown name, a variant in the other shape, more than one key |

The prelude's enums follow the rule for enums: `Rounding.HalfUp` is `"HalfUp"`, and a `Result[int, string]` is `{"Ok":{"value":1}}` or `{"Err":{"error":"..."}}`. `Option` alone is written as `null` or the value.

## The strict rules

Each rule has a test in `crates/sarfarc/src/json/tests.rs` (on text) and in `crates/sarfarc/tests/json.rs` (through programs).

| Rule | What happens |
| --- | --- |
| A field the type does not declare | `Err`. Nothing is ignored. |
| A field the document leaves out | `Err`, unless the field's type is `Option[...]`, which is then `Option.None`, or the struct declares a default for it (v0.41), which it then gets: a fresh copy, as for a struct literal. A default comes first when a field has both. A default is computed only when some decoded struct leaves its field out, once a call; a document that gives every field computes none. |
| `null` | `Option.None` where the type is an `Option`. Anywhere else, a field with a default included, `Err`. |
| A key written twice in one object | `Err`, also when the two are spelt differently (`"a"` and `"\u0061"`). No parser's "first wins" or "last wins". |
| A value of another kind | `Err`. `"12"` is not an `int`, `1` is not `true`, `12` is not a `string`, `19.99` is not a `money`. |
| `int` | A number without a point or an exponent, within 64 bits. `1.0` and `1e3` are `Err`. `-0` is `0`. |
| `decimal` | The digits of the number, exactly, with the places as written: `19.990` has three places. A string is read by the same grammar as a JSON number, so `"19.99"` and `19.99` are the same value and `" 19.99"`, `"+1"`, `"1,5"`, and `"NaN"` are `Err`. More than 18 places, or more digits than a `decimal` holds, is `Err`, never a rounding. |
| An exponent | `int`: `Err`. `float`: as written, and a number that is not zero never becomes zero (`1e-400` is `Err`). `decimal` and amounts: the point is moved, exactly: `1e-2` is `0.01`, `1.50e1` is `15.0`, `1.5e3` is `1500`. The result must still be a `decimal`: `1e-19` and `1e39` are `Err`. The places are counted as written, zeros included, so `1.0e-18` has 19 places and is `Err`, though `1e-18` is not. No float is involved. |
| `money` | `amount` exact as for `decimal`, and no finer than the currency's minor unit: `19.999` EUR and `0.5` JPY are `Err`, never rounded; `5` EUR is `EUR 5.00`. What counts is the value, not how many digits are written: `19.990` EUR is `EUR 19.99`, since its last place is zero. `currency` is a code of SARFAR's table (`grammar.md`), in capitals; anything else is `Err`. Into `money[EUR]`, another currency is `Err`: nothing is converted. |
| `date` | A string of exactly `YYYY-MM-DD` that names a real day from 0001-01-01 to 9999-12-31 (`0000-01-01` is `Err`). `2026-02-30`, `2026-1-5`, `15.12.2026`, and `2026-12-15T00:00:00Z` are `Err`. |
| `Set[T]` | An element that is in the array twice is `Err`. |
| A tuple | An array of another length is `Err`. |
| An invariant of a struct (v0.74) | Checked on every decoded struct before the program sees the value, the innermost first. One that does not hold is the `Err` of the decode (see "Contracts"). |
| The JSON itself | RFC 8259, read strictly. Text after the document, a comment, a trailing comma, `NaN`, `Infinity`, a leading `+`, a leading zero (`01`), `.5`, `1.`, single quotes, a control character inside a string that is not escaped, an escape JSON does not have (`\x41`), half of a surrogate pair (`\ud83d` alone), and a byte order mark are all `Err`. Whitespace is space, tab, line feed, and carriage return. |
| Text that is not UTF-8 | Never reaches `from_json`: a SARFAR `string` is UTF-8, and `read_file` returns an `Err` for a file that is not. |
| Depth | Arrays and objects nest at most 1000 levels (`sarfarc::MAX_NESTING`, as for source code); a deeper document is `Err`, however deep it is, and never a stack overflow. An amount is one level and a variant with fields two. |
| Size | Work and memory grow in proportion to the text. A number of more than 1000 characters is `Err` before its digits are looked at. A repeated key or element is found without comparing it with all the others. Under a step limit (`sarfar test`, `sarfar mcp`) a decode or an encode costs one step for every 64 bytes of text and one for every value, counted before the work is done: a call that takes the run past its limit stops there with `SFR-E0064`, which points at the call. |

**The error.** The `Err` holds one line: the path of the part that is wrong, what was expected there and what was found, and the line and column in the text.

```text
$.lines[2].net.amount: the amount 19.999 is finer than the minor unit of EUR, which has 2 decimal places: nothing is rounded (line 7, column 44)
$.lines[0]: unknown field "discount": `Line` has "description", "net", "vat_rate" (line 5, column 85)
$.issued: expected a date string such as "2026-12-15" (YYYY-MM-DD, a day the calendar has), found the string "15.12.2026" (line 3, column 13)
$.lines[1]: this `Line` does not meet `invariant sign(net) >= 0`
```

The path starts at `$`; a field or a key that reads as a name is `.name`, any other key `["a key"]`, an element `[2]`, and the fields of a variant are under its name, `$.status.Posted.on`. A string that was found is shown as it reads, its escapes decoded (`"\u0031\u0032"` where an `int` belongs is `found the string "12"`); one that is no string is shown as far as it is one, with `…` where it was cut. The message is bounded: it quotes at most 24 characters of the document in one piece, lists at most 8 names, and keeps both ends of a path longer than 96 characters. It shows as `?` every control character and every format character a reader does not see and that can change how a line reads: the bidirectional marks and overrides (U+202E and its kind), zero-width characters, line and paragraph separators, tags, and the byte order mark, which is named in words where it is what was found. Nothing of a value that is read as a secret is shown (see "Secret values"), and since v0.78, when the type holds a secret anywhere, no value of the document is quoted at all. Only the first thing wrong is reported.

## What is written

`to_json` and `to_json_numbers` write one line without any whitespace:

- the fields of a struct in declared order, every one of them, an `Option.None` as `null` and a field that has its default like any other;
- a map in the order of its keys and a set in its own order, which is how SARFAR keeps them;
- an `int` as its digits; a `float` as the shortest digits that read back as the same float (`0.30000000000000004`, `1e300`); a `decimal` with every place it has (`0.190`); an amount with the places of its currency (`5.00`, `500` for JPY);
- a string with `"` and `\` escaped, control characters as `\b`, `\f`, `\n`, `\r`, `\t`, or `\u00xx`, and every other character as it is.

**Round trip.** For every value `v` of a type `T` that JSON carries, `T.from_json(to_json(v))` is `Ok(v)`, and so is `T.from_json(to_json_numbers(v))`: equal under `==`, a `decimal` with the same places, an amount in the same currency. A property test runs this over 3,000 generated types and 60,000 values, and a fuzz run feeds the decoder 120,000 random and damaged documents: it never panics, and whatever it still reads is written and read back as itself.

A value nested deeper than `from_json` reads is not written: the program stops with `SFR-E0047`, so that what `to_json` writes can always be read back.

## Types JSON cannot carry (`SFR-E0114`)

Found before the program runs, for the type a call reads or writes. The message names the field: `` `Button` cannot be read from JSON: field `on_press` of `Button` is a function, `fn(int) -> int` ``.

| Type | Why | What to write |
| --- | --- | --- |
| a function, `fn(int) -> int` | JSON carries data, never code | A struct without the field. For a field of a plain struct the fix writes it out: `struct ButtonData { label: string, size: int }`, with the defaults of its fields and the invariants that do not name the removed one, `ButtonData.from_json(text)?`, and the literal that builds the `Button` from it, which clones what is not copied. |
| a trait object, `dyn Shape` | A document does not say which type it holds, and a `dyn` value does not show its fields | An enum with one variant for each type |
| a type parameter, `T` | Generic code does not know the type, and `from_json` needs the type itself | Decode in the caller, where the type is written out, and pass the value; to encode, take a `fn(T) -> string` |
| `Map[int, V]` | The keys of a JSON object are strings, and nothing is converted | `Map[string, V]`, or `[(int, V)]` |
| `Option[Option[T]]` | JSON has one `null` | `Option[T]` |
| `range` | It is not data of a document | `(int, int)` |

## Secret values

A field declared `secret[T]` (v0.76, `secrets.md`) is read from the document as a `T` and wrapped, so an account number is a secret from the moment it exists:

```text
Payment(customer: "ACME", account: <secret>, amount: EUR 80.50)
$.account: expected a string, found <secret>: this value is read as a secret, and nothing of it is shown (line 1, column 33)
```

- Every rule holds for the value inside the secret. When the document is wrong there, the `Err` names the place of the secret and what was expected, and shows nothing of the document at that place: no piece of the value, no key and no path inside it.
- An `invariant` of a struct with secret fields runs on the decoded value like any other, and one that does not hold is the `Err`, with the clause as written and no value.
- A value whose type holds a secret is never written: `to_json(v)` and `to_json_numbers(v)` are `SFR-E0117` before the run, in both forms, at any depth. The fix writes out the struct to declare without the secret fields, or, to send the secret itself, `reveal` in a file that declares `@allow(reveal)`.
- The text of the document is a plain `string`. Decode it and keep the value; a program that echoes the text shows what is in it.

## What a reviewer and a consumer must know

What the rules above do not protect, said plainly.

- **An `int` is always a JSON number.** `to_json` protects `decimal` values and amounts by writing them as strings; it does not do that for an `int`. A consumer that parses every JSON number as a binary float (JavaScript's `JSON.parse`, among others) damages an `int` above 2^53: `9007199254740993` arrives as `9007199254740992`. For an identifier or a count that large, declare the field `string` or `decimal`. In the other direction, the arguments of a call take an `int` only up to 2^53 - 1 from zero, unless the call has `--numbers` (new in the release after v0.91.1; `calling.md`).
- **`to_json_numbers` writes decimals as numbers of up to 39 digits**, which is what it is for. A consumer that parses them as floats rounds them: `0.1` arrives as `0.1000000000000000055…`, and an amount of 17 digits loses its last ones. Use it only for a system that reads JSON numbers exactly, and `to_json` otherwise.
- **`from_json` cannot tell whether a number was damaged before it got here.** It reads `19.99` and `"19.99"` alike, so that `T.from_json(to_json_numbers(v))` gives `v` back. A sender that kept the number as a binary float has already changed it: `90071992547409.93` arrives as `90071992547409.94`, `0.1 + 0.2` as `0.30000000000000004`, and both are read as they stand. The arguments of a call take only strings there (new in the release after v0.91.1; `calling.md`, "A decimal is a string, not a number"); a program that parses text itself has no such protection. Take the document as the parameter of an `@entry` function, or agree on strings with the sender.
- **Trailing zeros of an amount are not a finer amount.** `"19.990"` is `EUR 19.99` and `"1.5000"` is `EUR 1.50`: what is refused is an amount whose value is not a whole number of minor units. A `decimal` keeps its places as written (`19.990` has three), and `==` compares the numbers.
- **Places are counted as written.** `1.0e-18` is refused, because it is written with 19 places, though it equals `1e-18`, which is read.
- **A float that is not zero does not become zero**, and one too large is refused, but between the two a float is a float: `0.1` is the nearest double, as everywhere. Money is not a `float`.
- **Keys and set elements are compared as written, code point by code point.** Two keys that differ only in Unicode normalisation (`"é"` as one character and as `e` with a combining accent) are two keys, and both are accepted; nothing is normalised.
- **A map's order is its keys' order, a struct's is its declaration.** The order of the keys in a document that is read does not matter, and is not kept.
- **Where `from_json` takes its type depends on where it stands**, as the table above says: a value written before it in an array literal or a generic call can fix the type, one written after it cannot. Name the type in the call, or on a binding, wherever a reader could doubt it.
- **The decoder reads text, not bytes.** A file that is not UTF-8 is refused by `read_file` before any decoding, and since v0.78 so is standard input: `read_input()` returns an `Err` for it, and `read_line()` stops the program at a line that is not UTF-8 (`SFR-E0047`). Until v0.78 `read_line` ended the input there without saying so.
- **A rule a host calls is an entry.** Since v0.78 a host passes a document as the arguments of an `@entry` function (`calling.md`), decoded by these rules into the parameters' types before the function runs; `sarfar_run` takes `input` and `args` for a program with `main`.

## Contracts

A struct's `invariant` (v0.74) holds for every decoded value. The clauses run on each decoded struct before the program can see the value, in the order a literal would check them: the innermost struct first, in document order, then the structs around it. A struct that came from a field's default was checked when the default was built.

A clause that does not hold makes the decode an **`Err`**, which names the path of the struct and the clause; the value is dropped and never exists for the program. It is not the stop of `SFR-E0105`. A broken contract stops the program because the program built a wrong value, and that is a mistake in its code. Here the program built nothing: it was handed wrong data, and wrong data is what `from_json` returns an `Err` for, as for a wrong currency or an unknown field. A program that reads a thousand invoices must be able to refuse the one that is wrong and say which, and one that wants to stop writes `?` or `.expect(...)`. If the decode stopped the program instead, the way to keep running would be to decode into a second struct without the rule and check by hand, which is exactly the code a rule in the declaration is there to replace.

A clause that itself stops, a division by zero in an invariant, stops the program as it does for a literal: the rule could not be evaluated, and that is a fault of the rule. `requires` and `ensures` of the function that calls `from_json` hold as for any code, and a clause may call `from_json` and `to_json` itself: they only compute.

## Safety of the decoder

The parser is written by hand in `crates/sarfarc/src/json.rs`, with no dependency. It reads the text once, straight into the type, keeps a count of its depth, and never panics on any input.

- `scripts/json_vectors.py` compares it with Python's `json` module, used with `parse_float` and `parse_int` that keep each number as written, a `parse_constant` that refuses `NaN` and `Infinity`, and an `object_pairs_hook` that keeps repeated keys; the rules of this page are written a second time in Python on top of it, with `decimal` and `datetime`, without SARFAR's code. `crates/sarfarc/tests/data/json-vectors.txt` holds 4,432 documents for 16 types with what Python says of each, and `cargo test` replays them. `python3 scripts/json_vectors.py --run target/release/sarfar --count N` compares any number more.
- Where Python is not strict the script refuses the document itself: it reads `\ud83d` on its own, half of a surrogate pair. Documents deeper than a few levels and numbers longer than 1000 characters are left out of the comparison: Python's limits there are its own.

## Reading and writing the text

`from_json` takes a `string` and `to_json` gives one; where the text comes from is the program's, under the capabilities it declares (`security.md`).

- **A file.** `read_file(path)` (`@allow(read: "data/")`, `--allow-read=DIR`) returns the whole text, or an `Err` when the file cannot be read or is not UTF-8. `sarfar mcp`'s `sarfar_run` reads files the same way, under `root` with `allow_read`.
- **Standard input.** `read_input()` (v0.78) returns all of standard input that is left as one `Result[string, string]`, whose `Err` says where the input is not UTF-8: `doc := read_input()?` then `Invoice.from_json(doc)?`. `read_line()` gives one line at a time without its line ending; since v0.78 a line that is not UTF-8 stops the program (`SFR-E0047`) instead of ending the input without a word. `sarfar mcp`'s `sarfar_run` takes the input as its `input` argument (v0.78); `sarfar_test` gives a program none.
- **Arguments of a call.** An `@entry` function (v0.78, `calling.md`) gets its arguments decoded from one JSON object by these rules, before it runs, except that a `decimal` and an amount must be strings unless the call has `--numbers`, and its result is written with `to_json`.
- **Writing.** `echo(to_json(v))` writes the line to standard output; `write_file(path, to_json(v))` to a file (`--allow-write`).

## For an AI model: the JSON card

This is the text a model writing SARFAR is given, in the style of the language card.

````text
## JSON: read into a type, write from a value
```sfr
struct Line {
    description: string,
    net: money[EUR],
    vat_rate: decimal
}

struct Invoice {
    number: string,
    issued: date,
    due: Option[date],          // may be left out or null
    lines: [Line],
    notes: [string] := []       // may be left out: the default
}

main {
    text := read_file("invoice.json")?
    invoice := Invoice.from_json(text)?           // Result[Invoice, string]; `?` stops on bad data
    rates: Map[string, decimal] := from_json("\{\"USD\": \"1.0825\"\}")?
    lines: Result[[Line], string] := from_json("[]")
    echo(to_json(invoice))                        // one line of JSON
}
```
- `T.from_json(text)` decodes into the struct or enum `T`. For a list, a map, a tuple, or an `Option`, write the type on the binding: `xs: [Line] := from_json(text)?` or `xs: Result[[Line], string] := from_json(text)`. Both return a `Result[T, string]`; the error says where the document is wrong, such as `$.lines[2].net.amount: ... (line 7, column 44)`.
- Decoding is strict. An unknown field, a missing field, a repeated key, `null` for a field that is not an `Option`, or a value of another kind is an `Err`: `"12"` is not an `int`, `1.0` is not an `int`, `1` is not `true`. Only an `Option` field or a field with a default may be left out.
- `decimal`: a JSON number or a string of one (`19.99` or `"19.99"`), read exactly, never through a float; in the arguments of a call only the string. `money`: an object `{"amount": "19.99", "currency": "EUR"}`; an amount finer than the currency allows, an unknown code, or, for `money[EUR]`, another currency is an `Err`. `date`: a string `"2026-12-15"`. `[T]`, `Set[T]`, and tuples are arrays; structs and `Map[string, V]` are objects; `Option.None` is `null`.
- An enum: a variant without fields is its name as a string, `"Draft"`; a variant with fields is `{"Posted": {"on": "2026-12-15"}}`.
- A struct's `invariant` is checked on what is decoded: a value that breaks it is an `Err`, not a value. A field declared `secret[T]` is read as a `T` and is a secret afterwards; a value that holds a secret cannot be written with `to_json`.
- `to_json(v)` or `v.to_json()` writes one line, fields in declared order, decimals and amounts as strings (`"19.99"`); `to_json_numbers(v)` writes them as numbers (`19.99`). `T.from_json(to_json(v))` gives `v` back.
- A string literal that holds JSON escapes `"`, `{`, and `}`: `"\{\"n\": 1\}"`.
- In a function that returns `Result[T, string]`, write `return from_json(text)` (no `?`) to return the decode's result, or `value: T := from_json(text)?` to go on with the value. `return from_json(text)?` does not compile.
- `from_json`, `to_json`, and `to_json_numbers` are built in: nothing in a program may have one of those names, not a function, a method, a local, a parameter, or a constant (a field that is data may). A type that holds a function or a `dyn` value, a `Map` whose keys are not `string` or `date`, and a type parameter cannot be decoded or encoded.
````

## What v0.77 leaves out

A dynamic "JSON value" type, on purpose. A pretty-printed form, streaming, JSON Schema, CSV, XML, and the network. Renaming a field for JSON (`net_amount` in SARFAR, `netAmount` in the document): the keys are the field names. Other shapes for `money`, for enums, or for dates with a time. Writing a secret in any masked form. (A built-in that reads all of standard input, `read_input`, and an input argument for `sarfar_run` arrived in a later version, with `@entry`.) Completion of `from_json` after a type's name and of `to_json` after a struct value: an editor completes the three names where a name is typed, and after the dot of an array, a string, or a number.
