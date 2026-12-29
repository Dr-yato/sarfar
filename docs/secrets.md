# Secret values (v0.76)

A bank's programs handle account numbers, IBANs, card numbers, tax ids, and API keys. An AI agent that writes such a program prints things to debug, builds error messages out of whatever is at hand, and writes logs, and in most languages the account number ends up in a log line, an exception message, or a tool result, and nobody sees it until an audit. SARFAR lets a person mark a value as secret in a declaration. After that, no code that does not say so in its file's first lines can show it by accident.

```sfr
struct Payment {
    customer: string,
    account: secret[string],
    amount: money[EUR]
}

main {
    p := Payment(customer: "ACME", account: secret("DE89370400440532013000"), amount: money(10d, "EUR"))
    echo(mask(p.account, 4))   // ****3000
    echo(redact(p))            // Payment(customer: "ACME", account: <secret>, amount: EUR 10.00)
    echo(p)                    // SFR-E0117: `echo` would show `p` of type `Payment`, which holds a secret
}
```

`examples/secrets.sfr` adds up payments per customer and prints each total with its account masked.

## What the claim is, and what it is not

**The claim.** A program none of whose files declares `@allow(reveal)` writes no byte of a secret's content anywhere a person or a tool reads: not its output (`echo`, `print`), not a file (`write_file`), not a diagnostic of the checker or of the interpreter, not a `sarfar test` report, not a result of the `sarfar mcp` tools, not an answer of the language server. A value that would be shown is a compile error (`SFR-E0117`) wherever the checker can see the secret in its type, and stops the program, before anything of it is written, where a type parameter or a `dyn` hides it. The program's own text, diagnostics, and reports show `<secret>` in its place. The one way out, `reveal(s)`, must be declared at the top of every file that calls it (`SFR-E0118`), so a reviewer reads the first lines of each file to know whether it can disclose anything.

**Not information-flow control.** The result of `==` and `!=` between two secrets is an ordinary `bool`, and so is everything computed from it. A program that branches on a secret learns something about it, and can print what it learned:

```sfr
main {
    pin := secret("4711")
    for guess in 0..10000 {
        if pin == secret(to_string(guess)) {
            echo("the pin is {guess}")    // compiles, and prints the pin
        }
    }
}
```

This feature stops accidental disclosure through display and writing. It does not stop a program written to find a secret out, by comparing it with guesses, by the time a comparison takes, or by whether `mask(s, keep)` stops (which tells that the value has fewer than `2 * keep` characters). Code review stays the control for that, and the declarations tell the reviewer where to look first.

**Not protection of memory.** The content is plain in the interpreter's process, in the same memory as everything else, readable by anything that can read that process: a debugger, a core dump, the host. Nothing is encrypted, hashed, or wiped. `==` is not constant time.

**Not for literals.** `secret("DE89...")` written in a source file is plain text in the file, and so in everything that shows or rewrites the file: an editor, a diff, a diagnostic's snippet line, `sarfar fmt` and the `sarfar_fmt` tool, and the language server's formatting and rename. Secrets belong in files and the environment: `env_secret(name)` reads an environment variable as a secret from the start, and a value read from a file is wrapped where it is read. A constant cannot be a secret: `const K := secret("...")` is `SFR-E0062`, since a constant is built from literals.

## The type

`secret[T]` holds a `T`. The name says what a person declares: the value is a secret. `sensitive` suggests a degree, and `private` means visibility in most languages, where SARFAR already has `pub`. `T` is any type a value can have but a borrow (`SFR-E0031`) or a secret (`secret[secret[T]]` is `SFR-E0048`); a type that only contains secrets may be wrapped, so `secret[[secret[string]]]` is accepted: a `string`, an `int`, a `decimal`, `money`, a `date`, a `bool`, a struct, a tuple, an `Option`, an array. A secret is copied when `T` is (`secret[string]`, `secret[int]`), and moved otherwise (`secret[[int]]`, `secret[Customer]`).

Two secret types are the same only when their `T`s are, with no currency widening inside: a `secret[money]` does not go where a `secret[money[EUR]]` is wanted, nor the other way (`SFR-E0008`). `secret(m)` where a `secret[money[EUR]]` is expected checks the currency of a plain `m` as it enters, as any place in euros does (`SFR-E0108`).

`secret` is a built-in type name: no struct, enum, trait, or type parameter may be called `secret` (`SFR-E0007`), and an `impl` for it does not exist (`impl secret` and `impl Show for secret` do not compile), so no method and no trait implementation can be added to a secret type.

A value enters with one call:

| Call | Result | |
| --- | --- | --- |
| `secret(v)` | `secret[T]` | `v` wrapped. Takes `v` as a call of a function does: a value that is not copied is moved. |
| `env_secret(name)` | `Option[secret[string]]` | `env(name)` (v0.67) whose value is a secret from the start, so this call never gives the program plain text. It does not stop `env(name)` on the same variable, under the same grant, from returning the value plain: a grant is of a variable, not of a way to read it (a grant for secret reading only is not built). A reviewer searches for `env(` as well as `reveal(`. The same rules as `env`: `--allow-env` (or `allow_env` for `sarfar mcp`), `@allow(env...)` once a program declares capabilities, `SFR-E0094` when it is not granted, `SFR-E0047` for a name no platform has. |

## What can be done with a secret

Move it, copy it as `T` allows, store it in a struct field, an array, a map's value, an `Option`, a tuple, or an enum's payload, pass it, return it, capture it in a closure, give it to generic code (`Option.Some(value: s)`, `unwrap_or`, `map`), `clone` it, bind it with a pattern (a name, `_`, `name @`, a field of a struct pattern), and build a struct with `..base`. Each of these keeps the type `secret[T]`, so what was secret stays secret.

`==` and `!=` compare two secrets of the same type, and `contains(xs, s)` and `assert_eq(a, b)` compare like `==`; so do values that hold secrets, such as two `Payment`s. The result is a plain `bool`; see the claim above.

Three calls show a secret, each named, so a reviewer can search for every place:

- **`mask(s, keep)`** for a `secret[string]` or a `secret[int]`: `****` followed by the last `keep` characters, `mask(iban, 4)` is `****3000`. The `****` is always four, so the result does not tell the length. `keep` must be 0 or more and at most half of the value's characters: a literal below 0 is `SFR-E0119` before the run, and a value with fewer than `2 * keep` characters stops the program with `SFR-E0119`, which shows neither the value nor its length and whose fix is `redact(...)` of the value as written. A `secret[int]` is masked by its digits: a minus sign is neither shown nor counted, so `mask(secret(-1234567), 3)` is `****567` and `mask(secret(-123), 2)` stops. Characters are Unicode scalar values, as `len` counts them, not what a reader sees as one letter: a flag is two scalars and an accented letter may be a letter and a combining mark, so `mask(secret("🇩🇪🇩🇪🇩🇪🇩🇪"), 3)` is `****` followed by half a flag and a whole one, and `mask(secret("cafe\u{301}"), 2)` keeps `e` and its accent. `s.mask(4)` is `mask(s, 4)`. A secret of another type is not masked (`SFR-E0008`, whose fix is `redact`).
- **`redact(v)`** for any value: `v` as `echo` prints it, with every secret in it, at any depth, written `<secret>`. This is the explicit way to print the rest of a value that holds a secret.
- **`reveal(s)`**: the `T` inside, the one way out. Every file that calls it declares `@allow(reveal)` (below).

## What cannot be done: the table

A value *holds* a secret when its type is `secret[T]` or contains one: an element of an array, a key or value of a map, a value of a set, a part of a tuple, the value of an `Option` or `Result`, a field or variant payload of a struct or enum through its declaration, at any depth. Every place below is checked with such a value, and refused with `SFR-E0117` and the replacement to write. "Shown" places get, first, `redact(v)` in place of the value, which runs for every value and shows nothing of a secret; then, for a `secret[string]` or `secret[int]` of 8 characters or more, `mask(s, 4)`; and last `reveal` for a file that must show it whole; "read" places get `reveal(s)` in place of the value and `@allow(reveal)` at the top of the file, or the advice to do the work on the plain value before `secret(...)` wraps it. The data-driven test `every_built_in_and_operator_on_a_secret_is_accepted_or_refused_as_the_table_says` in `crates/sarfarc/tests/secrets.rs` has one row per built-in and operator, checks that every built-in has one, and pastes each fix back until the program checks.

| Place | Result |
| --- | --- |
| `echo(v)`, `print(v)`, `to_string(v)`, `"{v}"`, `"text" + v`, `panic(v)`, the text of `write_file(path, v)` | shown: `SFR-E0117` |
| `len(s)`, `contains(s, part)`, `slice(s, a, b)`, `split`, `join` of secrets, `trim`, `trim_start`, `trim_end`, `chars`, `lines`, `words`, `upper`, `lower`, `starts_with`, `ends_with`, `strip_prefix`, `strip_suffix`, `find`, `last_find`, `replace`, `repeated`, `pad_start`, `pad_end`, `pad_center`, `char_code`, `from_char_code`, `is_digit`, `is_alpha`, `is_space`, `parse_int`, `parse_int_base`, `parse_float`, `parse_decimal`, `parse_money`, `parse_date`, `to_base`, `group_digits`, `to_fixed` | read: `SFR-E0117` |
| `abs`, `min`, `max`, `pow`, `sign`, `sum` of secrets, `to_int`, `to_float`, `to_decimal`, `floor`, `ceil`, `round`, `sqrt`, `round_to` | read: `SFR-E0117` |
| `money`, `amount`, `currency`, `mul`, `div`, `prorate`, `ratio`, `convert`, `convert_div`, `allocate`, `split` of money | read: `SFR-E0117` |
| `date`, `year`, `month`, `day`, `weekday`, `day_of_year`, `days_in_month`, `is_leap_year`, `start_of_month`, `end_of_month`, `days_between`, `add_days`, `add_months`, `add_years`, `months_between`, `day_count` | read: `SFR-E0117` |
| `step`, `to_array`, `a..b` with a secret end | read: `SFR-E0117` |
| `sort(&mut xs)` of secrets | `SFR-E0117`: secrets have no order; the fix sorts the records by a plain field with `sort_by` |
| `read_file(s)`, `write_file(s, text)`, `env(s)`, `env_secret(s)` with a secret name or path | read: `SFR-E0117` |
| `assert(b)` with a `secret[bool]`, `if b`, `while b`, `!b`, `b && c`, `b \|\| c` | read: `SFR-E0117` |
| `+`, `-`, `*`, `/`, `%`, unary `-` | read: `SFR-E0117` |
| `<`, `<=`, `>`, `>=` | read: `SFR-E0117` (an order tells about the content) |
| `==`, `!=` between a secret and a plain value | `SFR-E0117`, fix: `s == secret(v)` |
| `s.field`, `s[i]`, `for x in s`, a literal or range pattern on a secret, `match s` | read: `SFR-E0117` |
| a secret where its plain type is wanted: `x: string := s`, an argument, a returned value, a field | read: `SFR-E0117` |
| a plain value where a secret is wanted | `SFR-E0008`, fix: `secret(v)` |
| a map key or a set value that holds a secret (`Map[secret[string], int]`) | `SFR-E0117`: a map keeps its keys in order and lists them; the fix keys it by a plain id |
| `s.len()` and every method form but `s.mask(n)` | read: `SFR-E0117`; `s.reveal()` is `SFR-E0040`, whose fix is the call `reveal(s)` |
| `==`, `!=`, `contains(xs, s)`, `assert_eq(a, b)` of two secrets of one type | accepted |
| `len(xs)`, `push`, `pop`, `slice`, `reverse` of an array of secrets (`len(m)` of a map is `SFR-E0008` with or without secrets in it: a map's size is `m.len()`); a map's `insert`, `get`, `has`, `remove`, `len`, `keys`, `values` with secret values | accepted: they read the array or the map, not the secrets |
| `args()`, `read_line()`, `read_input()` (v0.78), a set's `len`, `values`, `union`, `intersection`, `difference` | accepted: they take no secret (a set never holds one) |
| `to_json(v)`, `to_json_numbers(v)` (v0.77), also as `v.to_json()` | shown: `SFR-E0117`. JSON text is plain, so a secret is never written into it. For a struct with secret fields the fix writes out the struct without them; for a secret itself it is `to_json(reveal(s))` |
| `from_json(s)` with a secret as the text | read: `SFR-E0117` |
| a value after the SQL of `db_query`, `db_query_one`, `db_query_optional`, `db_execute` (v0.86) | read: `SFR-E0117`: what goes into a database is stored there and read by others. A column read into a field declared `secret[T]` is a secret on arrival, as with `from_json` |
| a value of `require_approval`, in its text or after it, and the text of `expect_approved` and `expect_denied` (v0.87) | shown: `SFR-E0117`: a person reads the request, and it is kept in a file |
| `from_json(text)` and `T.from_json(text)` into a type that holds a `secret[T]` | accepted: the value in the document is read as a `T` and is a secret on arrival (see "JSON" below) |
| `mask`, `redact` | accepted |
| `reveal` | accepted in a file that declares `@allow(reveal)`, else `SFR-E0118` |
| `secret(s)` of a secret | `SFR-E0048` |

Every built-in gives the same answer in its function form and its method form (`len(s)` and `s.len()`, `join(xs, ",")` and `xs.join(",")`): a value that holds secrets has the method forms its type would have without them, and both are refused for the same reason. A rule that would refuse the value without its secrets too (`len(m)` of a map, `x: int := s` of a `secret[string]`) reports that, `SFR-E0008`, not `SFR-E0117`. When an operator or a call reads two secrets, `x < secret(3)` or `min(x, secret(2))`, one diagnostic names the whole expression and its fix takes every secret out, `reveal(x) < reveal(secret(3))`, so one paste is enough. A secret string is not indexed or looped over even when plain; its fix is `chars(reveal(x))`.

## While the program runs

A type parameter and a `dyn` hide a value's type from the checker: `show[T](x: T) { echo(x) }` compiles, since most `T`s can be shown, and so does `echo(d)` for a `d: dyn Named`. So every way the interpreter writes a value as text for the program, `echo`, `print`, `to_string`, and interpolation, looks at the value itself, and a value that holds a secret anywhere stops the program with `SFR-E0117` before anything of it is written; output written before is kept. So do an ordered comparison, arithmetic, and `sort` of an array that holds a secret, which the checker refuses everywhere a program can write them. A default trait method that calls `to_string(self)` is the same case.

Everything else the interpreter renders writes a secret as `<secret>`: the values of a broken contract (`SFR-E0105`: `account = <secret>`), a failed `assert_eq` (`left: <secret>, right: <secret>`), an unhandled `Err` (`unhandled error: <secret>`), `expect` on an `Err` that holds one (`no account: <secret>`; the prelude's `expect` writes the error with `redact`), and `redact` itself. There is one central place that renders values (`interpreter/value.rs`), and it has no way to write a secret's content.

The tools add nothing of their own: the `sarfar mcp` tools return the program's output and these diagnostics, and the language server's hover, completion, and signature help show types (`secret[string]`), never values.

**The canary.** `crates/sarfarc/tests/data/secrets/` holds programs that each read one secret with `env_secret("SARFAR_CANARY")` and do what the compiler allows with it: show it masked and redacted, pass it to generic code and a `dyn` that would show it, break a contract and an assertion about it, return it in an `Err`, `expect` it, mask too much of it. The value is never in a source file. The tests run that corpus through every route, the library's `check`, `run`, and `test`, the CLI's `check`, `run`, and `test` in human and JSON output, the `sarfar mcp` tools `sarfar_check`, `sarfar_run`, `sarfar_test`, `sarfar_symbols`, and `sarfar_type_at`, and the language server's diagnostics and hover, with a unique value in the variable, and assert that no byte of anything they return holds it (`tests/support/canary.rs`). One program of the corpus calls `reveal`, and the same scan must find the value in its output, which shows that the scan would see a leak.

## JSON (v0.77)

A document is where a secret usually comes from: the account number is in the payment a bank's system sends. `from_json` (`json.md`) reads a field declared `secret[T]` as a `T` and wraps it, so the value is a secret from the moment it exists, and nothing in between holds it plain but the text itself.

```sfr
struct Payment {
    customer: string,
    account: secret[string],
    amount: money[EUR]
}

main {
    text := read_file("payment.json")?
    p := Payment.from_json(text)?
    echo(redact(p))            // Payment(customer: "ACME", account: <secret>, amount: EUR 80.50)
    echo(mask(p.account, 4))   // ****3000
    echo(to_json(p))           // SFR-E0117: `to_json` would write `p` of type `Payment`, which holds a secret
}
```

- **Reading.** Every rule of `json.md` holds for the value inside a secret: its kind, its exactness, a `money[EUR]`'s currency. When the document is wrong there, the `Err` names the place and what was expected and shows nothing of the document: `` $.account: expected a string, found <secret>: this value is read as a secret, and nothing of it is shown (line 1, column 33) ``. No piece of the value, no key or path inside it, and the position is where the secret's value starts. An error elsewhere in the document quotes what it quotes for any document, which is never the content of a field declared secret. An `invariant` of the struct still runs on the decoded value, and one that does not hold is the `Err` with the clause as written, `` this `Payment` does not meet `invariant account != secret("")` ``, never with a value.
- **Writing.** `to_json` and `to_json_numbers` of a value whose type holds a secret are `SFR-E0117` before the run, in the function form and the method form, at any depth (a list of payments, a tuple, an `Option`). For a struct whose own fields are the secrets, the fix writes out the struct to declare without them, with its defaults and the invariants that read no secret, and the call that builds it: `` `to_json(PaymentData(customer: p.customer, amount: p.amount))` ``. To send a secret itself, the file declares `@allow(reveal)` and encodes a struct whose field holds `reveal(p.account)`. A type parameter and a `dyn` are not written at all (`SFR-E0114`), so no secret reaches the writer behind one; the interpreter looks at the value all the same and stops with `SFR-E0117` if one did.
- **The text is not a secret.** The document a program reads is a plain `string` until it is decoded: a program that echoes the text it read shows what is in it, as it would for any file. Decode first and keep the value; and a decode `Err` that a program prints shows at most 24 characters of the document in one piece, none of them from a secret field.

The canary corpus has three programs for this (`json_decode.sfr`, `json_invariant.sfr`, `json_tests.sfr`): each builds a document that holds the canary, decodes it into secret fields of the right and of the wrong type, breaks an invariant and a contract about it, and prints every result and every error, through every route.

## Calls of entries (v0.78)

A host passes an account number to a rule as an argument of a call (`calling.md`). A parameter declared `secret[T]`, or a struct with such a field, is decoded as `from_json` decodes it: read as a `T` and a secret from the moment it exists, so the function can mask it, compare it, and pass it on, but not print it.

- A refusal of the arguments (`SFR-E0122`) names the place of the secret and what was expected, and shows `<secret>` for what stood there; a `requires` the arguments break shows `<secret>` for the value of a secret parameter.
- An entry whose result type holds a secret does not compile (`SFR-E0117`, at the function's name), in any position: a field, an element, an `Option`, either side of a `Result`. The fix writes out the struct to return without the secret fields; a file that must send a secret declares `@allow(reveal)` and returns `reveal(...)` of it, a plain value. What a call writes is `to_json` of the result, whose net in the interpreter refuses a value that holds a secret all the same.
- The canary corpus has `entry_calls.sfr`, whose `// call:` lines pass the canary as a secret argument in every shape (decoded, in the wrong shape, breaking an invariant and a `requires`, through an `ensures` and an `Err`), and the tests make each call through the library, `sarfar call` in human and JSON output, and the `sarfar_call` tool, and assert that no byte of what comes back holds it.

## `@allow(reveal)`

```sfr
@allow(reveal)

// The one place this program sends the account in full: the bank's
// transfer file, which a reviewer has approved.
transfer_line(p: &Payment) -> string {
    return "{p.customer};{reveal(p.account)};{p.amount}"
}
```

- **Always required.** A file that calls `reveal` declares `@allow(reveal)` at its top level, whatever else the program declares (`SFR-E0118`). `reveal` is new in v0.76, so no older program calls it without one. The fix is the line itself.
- **Every file that discloses.** A file *discloses* when it calls `reveal`, or imports, directly or through other files, a file that calls it. Every file that discloses declares `@allow(reveal)`, and only those: a file without it that imports one that discloses is `SFR-E0118` at that `import`. The rule looks only at a file and what it imports, so a file checks the same when it is run and when another file imports it, and the file you run declares it exactly when the program can disclose. An aliased import (v0.53), a list of names (v0.60), and a re-export are imports like any other.
- **No unused or repeated declaration.** `@allow(reveal)` in a file that does not disclose is `SFR-E0118`, and so is a second one in one file. `@allow(reveal: "x")` is `SFR-E0005`.
- **No grant, no widening.** No run grants it, and it grants nothing: `sarfar check` lists it as `@allow(reveal) needs no grant`, and `capabilities` in the JSON has an entry of `kind` `reveal` for every file of the program that declares it, each with its path (below the program's directory, or `root` for `sarfar mcp`) and line, so the whole program's disclosures are in one list. A program whose only declaration is `@allow(reveal)` is still checked for files and the environment as one that declares nothing (v0.52's opt-in).
- **Found by name, lexically.** Every call counts, in `main`, a function, a method, a default trait method, a closure, a test, or a contract clause. `reveal` has no method form and is not a value (`f := reveal` is `SFR-E0010`, whose closure calls `reveal` and so needs the declaration), and no program may declare a function, struct, enum, trait, or constant named `reveal`, `secret`, `mask`, `redact`, or `env_secret` (`SFR-E0007`) or bring one in under that name with an import list (`SFR-E0085`). A local, a parameter, a field, or a method of a type of the program may still have such a name, as for every built-in (`c.reveal()` on a struct with a method `reveal` is that method, and is not counted); on a secret, `s.reveal()` is `SFR-E0040`, whose fix is the call `reveal(s)`; a local closure called `reveal` is a closure, which needs no declaration and discloses nothing, since its body cannot take a secret out without the built-in, whose call is counted.

## How a reviewer uses it

1. Read the first lines of the file you run: `@allow(reveal)` there says the program may disclose secrets; its absence says it cannot, whatever the rest of the code does.
2. Read `capabilities` of `sarfar check --output json` (or the `@allow(reveal) needs no grant` lines of `sarfar check`): every file of the program that may disclose, with its line. Search for `reveal(` in those files. Each call is a decision to show a secret whole; what happens to the result is ordinary code.
3. Search for `mask(`: each is a deliberate, partial disclosure of the end of a value. Search for `env(`: a variable read with it is plain, even one the program elsewhere reads with `env_secret`.
4. Read the declarations: a field that should be `secret[string]` and is a plain `string` is not protected. Which data is secret is the person's decision, not the code's.

## What is left out

Encryption, hashing, key management, information-flow control, constant-time comparison, secrets as map keys or set values, `mask` of anything but a `string` or an `int`, a method form of `reveal`, a `secret` constant, a grant of an environment variable for `env_secret` only, and an audit of `reveal` calls while the program runs (the audit log is planned; see `roadmap.md`).
