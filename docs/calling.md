# Calling a function (v0.78)

An ERP or a banking system does not run a program; it calls a rule: "the VAT of this net amount", "apply this payment to these invoices", "may this journal entry post". This page is the contract between such a host and a SARFAR file: the host names one function, passes its arguments as one JSON object, and gets the result back as JSON. The arguments are data from start to end, never source text: they are decoded strictly into the function's declared parameter types before any of its code runs, its `requires` clauses are checked on the decoded values, its `ensures` clauses on the result, and the result is written with `to_json` (`json.md`).

`examples/calling.sfr` holds two such rules, a VAT calculation and a payment allocation.

## The mark: `@entry`

```sfr
// The VAT of a net amount, rounded half up to the cent.
@entry
vat(net: money[EUR], rate: decimal) -> money[EUR]
    requires rate >= 0d && rate <= 1d
{
    return mul(net, rate, Rounding.HalfUp)
}
```

Only a function marked `@entry` before it can be called. The mark may stand on the function's line or before `pub` (`pub @entry f(...)`); the formatter writes it on a line of its own, then `pub`, and `@allow(...)` goes before it, never between it and its function (`SFR-E0120`, whose fix says the order). `pub` is not enough: `pub` says that another file may import the function, which is a different decision, made for other readers. The mark is a word a reviewer can search for, and nothing reaches a function by accident: an unmarked function, a method, a function of an imported file, the prelude, and a built-in are never callable (`SFR-E0121`).

| Rule | Why |
| --- | --- |
| Only a top-level function. `@entry` on a struct, an enum, a trait, an `impl` block or a method, a constant, a test, or `main` is `SFR-E0120`. | A host calls an entry by its name alone, never through a type or a trait, so what runs is the function the file declares under that name. |
| Not generic (`SFR-E0120`). | JSON does not say what type it holds. The fix writes the function to mark instead, with the types written out. |
| No `&mut T` parameter (`SFR-E0120`). A `&T` parameter is decoded as a `T` and lent to the call. | A host's JSON is not a place the function can change; the fix takes the value and returns what changed. |
| Every parameter and the result are types JSON carries (`SFR-E0114`, the rules of `json.md`). | A function, a `dyn` value, a `Map[int, V]`, a `range` cannot be decoded or written. |
| The result holds no secret (`SFR-E0117`). | JSON text is plain. The fix writes out the struct to return without the secret fields; to send a secret itself, the file declares `@allow(reveal)` and returns `reveal(...)` of it, a plain value. |
| Only the file you name. | `sarfar call lib.sfr f` calls `lib.sfr`'s entries; a file that imports `lib.sfr` does not make them its own (`SFR-E0121` says where the entry is). Two files may each have an entry `f`: the call names the file. |
| `read_input` is a built-in (v0.78). | A program that declared its own function `read_input` in v0.77 gets `SFR-E0007`: built-in names are reserved. Rename it. |
| The mark grants nothing. | The call gets the access the run grants, narrowed by the file's `@allow` declarations, exactly as for `sarfar run` (`security.md`). |

These rules are checked by `sarfar check`, `run`, `test`, the language server, and `sarfar_check`, in every file, so a library checks the same alone and imported. A file whose functions are entries needs no `main`; `sarfar check` treats it as a library, and `sarfar run` on it says to use `sarfar call`.

## The call

```console
$ sarfar call examples/calling.sfr vat --args '{"net": {"amount": "100.00", "currency": "EUR"}, "rate": "0.19"}'
{"amount":"19.00","currency":"EUR"}
```

`sarfar call FILE FUNCTION` takes the arguments with `--args JSON`, `--args-file FILE`, or `--args-stdin` (at most one; none is `{}`), and the grants of `sarfar run` (`--allow-read[=DIR]`, `--allow-write[=DIR]`, `--allow-env[=NAMES]`). `--numbers` says that this host speaks JSON numbers: decimals and amounts of the arguments may then be numbers too, not only strings, and those of the result are written as numbers (`to_json_numbers`). `--list` lists the file's entries instead of calling one, and takes no arguments and no `--numbers` (a usage error, exit 2). Under `sarfar mcp` the same call is the `sarfar_call` tool, and the list is `sarfar_entries` (`mcp.md`).

### The arguments

One JSON object with one key for each parameter, by the parameter's name, each value as `from_json` reads the parameter's type (`json.md`): an amount is `{"amount": "19.99", "currency": "EUR"}`, a decimal `"19.99"`, a date `"2026-12-15"`, a struct an object of its fields. Every rule of `json.md` holds, for every argument:

- An unknown key, a key written twice, and a missing key are refused, except that a parameter of type `Option[...]` may be left out or `null` (`Option.None`).
- Nothing is converted, defaulted, rounded, or ignored: an amount in another currency than `money[EUR]` names, an amount finer than its currency, `"12"` for an `int`, `1.0` for an `int`, are refused.
- A `decimal` and the amount of a `money` are JSON strings, at any depth. A number there is refused, whatever its digits, unless the call has `--numbers` (next section). An `int` past 2^53 - 1 from zero is refused in the same way.
- Every struct in an argument meets its `invariant` clauses.
- A parameter declared `secret[T]` is read as a `T` and is a secret inside the function (`secrets.md`): a host can pass an account number the code cannot print. A refusal never quotes it.
- Nesting is bounded as in `json.md` (1,000 levels), and the arguments are at most 64 MiB: more is `SFR-E0122`, exit 5, whether they come from `--args`, `--args-file` (not read when it is larger), `--args-stdin`, or `sarfar_call`. Empty arguments (`--args-stdin` with nothing on standard input) are refused like any text that is no object (`SFR-E0122`); no `--args` at all means `{}`.
- When any parameter's type holds a secret, at any depth, no refusal quotes any value of the document (v0.78 review): a document that is malformed near a secret's value, an unformatted card number `4111-1111-1111-1111` or a word where a number belongs, is reported by the kind of what was found ("expected `,` or `}`, found a number") with its line and column, and a value of the wrong kind where the type holds a secret shows `<secret>`. Keys, which name places, are still shown. The same holds for `from_json` in a program.

The arguments are decoded before any code of the function runs. Only the program's constants are computed before them, and while they are decoded, the default values of struct fields the document leaves out and the `invariant` clauses of the structs in them.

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

The path starts at the object, so `$.net` is the parameter `net`; the line and column are in the arguments. The diagnostic points at the parameter.

### A decimal is a string, not a number

*New in the release after v0.91.1, and a [breaking change](../CHANGELOG.md): until v0.91.1 a number was accepted here.* SARFAR reads every digit of a number exactly, but many programs keep a JSON number as a binary float, and one that did has changed the number before it got here: `90071992547409.93` is sent as `90071992547409.94`, and `0.1 + 0.2` as `0.30000000000000004`. Both look like any other number, and nothing can tell. So the arguments of a call take a `decimal` and the amount of a `money` only in the form `to_json` writes, a string:

```console
$ sarfar call examples/calling.sfr vat --args '{"net": {"amount": 90071992547409.94, "currency": "EUR"}, "rate": "0.19"}'
error[SFR-E0122]: the arguments of `vat` are refused: $.net.amount: expected a decimal as a string, such as "19.99", found the number 90071992547409.94: a JSON number may have lost digits in a float before it got here (line 1, column 20)
  --> examples/calling.sfr:29:5
   |
29 | vat(net: money[EUR], rate: decimal) -> money[EUR]
   |     ^^^^^^^^^^^^^^^
   |
   = expected type: money[EUR]
   = suggested fix: Send a decimal, and the amount of a `money`, as a JSON string with the digits it has at its source: `"19.99"`, `{"amount": "19.99", "currency": "EUR"}`. Quoting a number that already went through a float does not bring its digits back. For a host that writes JSON numbers and keeps every digit, whoever starts the call allows them with `--numbers` (`"numbers": true` of `sarfar_call`); the result then has numbers too. Nothing of `vat` ran.
   = docs: docs/diagnostics.md#sfr-e0122
```

- **`--numbers` takes both.** It is for a host that keeps every digit of a number (Python's `json` with `parse_float=Decimal`, Java's `BigDecimal`), and one decision for both directions: the result has numbers too. It is given by whoever starts the call: `--numbers` of `sarfar call` and `sarfar serve`, `"numbers": true` of `sarfar_call`. No request to `sarfar serve` can set it.
- **A string is no proof.** A sender that computes with floats and then writes `"90071992547409.94"` is believed. The rule stops the damage that happens where JSON is written and read, not the one before it.
- **An `int` is a number, and only as large as a float holds exactly:** from -9007199254740991 to 9007199254740991 (2^53 - 1). Past that a float does not hold every whole number, and `9007199254740993` is sent as `9007199254740992`, so a larger one is refused (`SFR-E0122`) unless the call has `--numbers`. Declare an identifier that large as a `string`. A `float` is a number, as before.
- **A result can hold a larger `int`**, which is written as a number as before. Sent back as an argument it is refused.
- **A program that parses text itself is not protected.** `from_json` reads both forms wherever a program calls it, also inside an entry ([json.md](json.md)), so a document that an entry takes as a `string` parameter is outside this rule. Take the struct as the parameter instead.

### The rules: `requires` and `ensures`

The function's `requires` clauses are checked on the decoded arguments, as for any call, and before its body runs. One that does not hold is the **caller's** fault, `SFR-E0122`, which names the rule and the value of every parameter it reads (`<secret>` for a secret), and points at the rule:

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

A `requires` clause that itself stops on the arguments, a division by zero in it or two currencies meeting in plain `money` parameters (`SFR-E0070`), is reported as the program's fault, with its own id: the rule could not be evaluated. Declare amounts `money[EUR]` (any code) so that a wrong currency is refused at decode as the caller's, and write clauses that are defined for every value (`requires d != 0` before `n / d > 1`). An `ensures` clause is checked on the value inside `Ok`; when a function that returns a `Result` returns an `Err`, its `ensures` are not checked, as everywhere since v0.74.

An `ensures` clause the result does not meet is the **program's** fault, `SFR-E0105`, as everywhere (`contracts.md`); so is a `requires` of a function the entry calls, which the entry called wrongly, and so is any other stop while the body runs. The value that breaks the rule is never returned.

### The result

The result is written with `to_json` (`--numbers`: `to_json_numbers`), one line, alone on standard output:

```console
$ sarfar call examples/calling.sfr apply_payment --args '{"payment": {"amount": "100.00", "currency": "EUR"}, "invoices": [{"number": "A-1", "open": {"amount": "30.00", "currency": "EUR"}}, {"number": "A-2", "open": {"amount": "50.00", "currency": "EUR"}}]}'
{"allocations":[{"number":"A-1","paid":{"amount":"30.00","currency":"EUR"}},{"number":"A-2","paid":{"amount":"50.00","currency":"EUR"}}],"unapplied":{"amount":"20.00","currency":"EUR"}}
```

- A function that returns nothing gives `null`.
- A function that returns `Result[T, E]` gives `to_json` of the `Result`, `{"Ok":{"value":...}}` or `{"Err":{"error":...}}`, the shape `json.md` gives every `Result`. An `Err` is an answer of the rule, not a fault: no diagnostic, exit code 4.
- What the program writes with `echo` or `print` goes to standard error in human output, and to `stdout` in the JSON report, so standard output holds the result alone.
- With `--output json` the report is `{ok, status, function, result, stdout, diagnostics}` (and `capabilities` when the file declares any). `result` is the exact text `to_json` wrote, embedded as JSON: byte for byte what standard output shows, fields in declared order, every digit of every number; `null` when the call did not return. `sarfar_call` embeds it the same way.

### Status and exit codes

| `status` | Exit code | Meaning | Whose fault |
| --- | --- | --- | --- |
| `returned` | 0 | The function returned; for a `Result`, an `Ok`. | |
| `returned_err` | 4 | It returned the `Err` of its `Result`. `ok` is still `true`. | Nobody's: the rule's answer |
| `refused` | 5 | `SFR-E0121` (not an entry) or `SFR-E0122` (arguments, or a `requires` they break). Nothing of the function ran. | The caller's |
| `failed` | 1 | The program stopped while the call ran: a broken `ensures`, a run-time error, a step, memory, or output limit, also one met while the arguments were decoded or the result encoded (v0.79). | The program's |
| `needs_approval` | 7 | The call stopped at a step that a person has to approve, and nobody did yet (`SFR-E0128`, v0.87). What came before the step was done. The same call goes on once it is approved (`approvals.md`). | Nobody's |
| `denied` | 8 | The same, and a person said no (`SFR-E0129`). | Nobody's |
| `does_not_check` | 1 | The file does not check; nothing ran. | The program's |
| `does_not_start` | 1 | It checked, and an `@allow` declaration was not granted (`SFR-E0076`). | The run's grant |
| `cannot_be_read` | 3 | The file, the `--args-file`, or standard input could not be read, or is not UTF-8 (`SFR-E0024`). The report has the same shape. | The run's |
| `stopped` | 6 | The call had a worker process (`--strict`, a `--hard-*` flag, or `sarfar_call`, v0.80), and the worker passed a hard limit or ended abnormally: `SFR-E0112` or `SFR-E0113`, written by the process that started the worker. `result` is `null` and `stdout` empty: nothing the worker had computed is reported. | The limits', or SARFAR's own |

Exit code 2 is a usage error and 3 a file that cannot be read (`SFR-E0024`), as for every command. Diagnostics have category `call` for `SFR-E0121` and `SFR-E0122`, so a host can tell the two faults apart in the JSON as well.

### Finding what can be called

```console
$ sarfar call examples/calling.sfr --list
@entry vat(net: money[EUR], rate: decimal) -> money[EUR]
    requires rate >= 0d && rate <= 1d
    ensures sign(result) == sign(net) || sign(result) == 0
@entry apply_payment(payment: money[EUR], invoices: [Invoice]) -> Applied
    requires sign(payment) > 0
    requires len(invoices) > 0
    ensures result.unapplied + paid_total(&result.allocations) == payment
@entry account_tail(account: secret[string]) -> string
```

With `--output json`, and from the `sarfar_entries` tool, each entry has its `signature`, its `parameters` (`name`, `type`, `required`, `lent`, and a JSON Schema of the value), its `result` (`type` and schema, `null` for nothing), `returns_result`, and its `contracts` as text. The schemas are made from the same table the decoder reads by, and every definition under `$defs` is keyed by the whole type as the program writes it (`Page[int]` apart from `Page[string]`, `a.P` apart from `b.P`), escaped for a JSON pointer. An `int` has the bounds of 64 bits in a result and those of 2^53 - 1 in a parameter, a `float` those of a finite double, a decimal and an amount are a `string` with a `pattern` of a JSON number, a `date` a `pattern` of `YYYY-MM-DD`, a currency the codes of the table (`enum`) or the one a type names (`const`), and every struct `additionalProperties: false`; a field with a default or of an `Option` type is not `required`. A schema is necessary, not sufficient: it cannot express `1.0` for an int, the places of an amount's currency, invariants or `requires`, and the decoder is the authority. The schemas of `--list` and `sarfar_entries` are those of a call without `--numbers`; `sarfar serve --numbers` publishes its own, where a decimal is a string or a number in the arguments and a number in the result. A test runs a table of candidate documents through both and asserts that the schema never refuses what the decoder accepts; the `contracts` list the rules a schema cannot say.

A function a host may not call is answered with the list:

```console
$ sarfar call examples/calling.sfr paid_total --args '{}'
error[SFR-E0121]: `paid_total` is not marked `@entry`, so a host cannot call it
  --> examples/calling.sfr:56:1
   |
56 | paid_total(allocations: &[Allocation]) -> money[EUR] {
   | ^^^^^^^^^^
   |
   = suggested fix: Call one of the entries of this file: `vat(net: money[EUR], rate: decimal) -> money[EUR]`, `apply_payment(payment: money[EUR], invoices: [Invoice]) -> Applied`, `account_tail(account: secret[string]) -> string`. Whether a host may call `paid_total` is decided in its file: the person who owns it writes `@entry` on the line before it.
   = docs: docs/diagnostics.md#sfr-e0121
```

## What is guaranteed

- **Data never becomes code.** The code the compiler writes for a call names the function, its parameters, and their types, taken from the file's declarations; the host's text reaches it only while it runs, as a value, through a built-in no program can name. Text that would be code if it were pasted into a source file is a string like any other.
- **Nothing runs on arguments that are wrong.** An argument is decoded completely, every struct in it checked, and every `requires` holds, before the first statement of the function runs.
- **Deterministic.** The same file, function, and arguments give byte-identical output: a call reads nothing but its arguments, unless the run grants a file or a variable. Struct fields are written in declared order and maps in their keys' order.
- **The limits of a run apply (v0.79).** `sarfar call` takes `--max-steps`, `--max-memory`, `--max-output`, `--max-source`, `--strict`, and `--audit FILE` as `sarfar run` does, with the same defaults under `--strict`, and `sarfar_call` takes `max_steps` (10,000,000 by default), `max_memory` (256 MiB), `max_output`, `max_source`, `strict`, and `audit` as `sarfar_run` does. The arguments' text, their decode, and the result's encode count against them as `from_json` and `to_json` count (`json.md`). Recursion keeps its cap.
- **A limit met while the arguments are taken in or decoded is a stop, not a refusal.** It is `failed`, exit code 1, with `SFR-E0064` or `SFR-E0109` at the function, never `refused` (exit 5): the same arguments may pass under a larger limit, and the limit belongs to whoever runs the program, who may not be the caller. A refusal (`SFR-E0122`) says the arguments are wrong for the function's types or its `requires` whatever the limits.
- **The audit log of a call** (`--audit FILE`, `"audit": true`) has a `call` field in its header with the function's name and the length and SHA-256 of the arguments' text, and a `result` field in its `end` record with the length and SHA-256 of the result's text, never the arguments or the result themselves, which may hold secrets (`audit.md`). Its seal is the last line of standard error (`audit_seal` with `--output json` and in the result of `sarfar_call`), after what the function wrote there with `echo` (v0.82).
- **A secret argument stays secret** (`secrets.md`): nothing of it is in a refusal, a broken rule, the program's output, or the result.

## What is not guaranteed

- **A call is one call.** There is no session and no state between calls, and no transaction across several calls: a host that calls `post` twice posts twice.
- **`sarfar call` is a process.** A host starts one for each call, talks to `sarfar mcp` over stdio, or, since v0.85, sends requests to `sarfar serve`, which answers each with the report of `sarfar call --output json` ([serving.md](serving.md)). In all three a call is the one described here.
- **Two layers of limits (v0.80, `security.md`).** The limits above are counted: a step is not a unit of time, and memory is counted in a fixed model, which makes a stop the same on every machine. Under `--strict`, with a `--hard-*` flag (`--hard-memory`, `--hard-seconds`, `--hard-wall-seconds`, `--hard-output`, as for `sarfar run`), and always for `sarfar_call`, the call is also done by a worker process under hard limits on memory, CPU time, and elapsed time, which hold whatever the count says: the worker's exit code (0, 1, 3, 4, 5) and its output are the call's, byte for byte, and a worker that passes a hard limit or dies is status `stopped`, exit code 6, with `SFR-E0112` or `SFR-E0113`. Without `--strict` and without such a flag, `sarfar call` has no worker.
- **The arguments do not go on the worker's command line (v0.80).** With a worker, `--args JSON` reaches it through a pipe (the worker is started with `--args-stdin`), so the arguments are not shown to other processes of the machine by the worker and are not limited by the length a command line may have; a file of arguments is read by the worker, and standard input is inherited. The command line the host itself wrote is the host's: pass arguments that hold a secret with `--args-file` or `--args-stdin`. A system's limit on a command line (about 32 KB on Windows, 128 KB for one argument on Linux) is one more reason to.
- **A request to `sarfar mcp` nests at most 128 levels**, the limit of its JSON-RPC reader; a deeper one is answered with `-32700` and the request's id. Arguments that nest deeper go as a string (`"arguments": "{...}"`), read by SARFAR's reader up to 1,000 levels. A key written twice anywhere in a request is refused (`-32600`, with the id), for every tool: no reader settles it.
- **The program's own text, and `sarfar_run`'s `input` and `args`, are bounded only by the size of the request.**
- **A plain `string` parameter is not a secret**, however it is used: declare `secret[string]` for what must not be shown.

## For an AI model: the calling card

This is the text a model writing SARFAR, or an integration calling it, is given, in the style of the language card.

```text
## Calling a function: @entry

    @entry
    vat(net: money[EUR], rate: decimal) -> money[EUR]
        requires rate >= 0d && rate <= 1d
    {
        return mul(net, rate, Rounding.HalfUp)
    }

- `@entry` on the line before a top-level function marks one a host may call; nothing else can be called. Not on a method, a struct, or `main`; not on a generic function or one with a `&mut` parameter (`SFR-E0120`). Parameters and the result are types JSON carries; the result holds no `secret[...]`.
- Call it: `sarfar call file.sfr vat --args '{"net": {"amount": "100.00", "currency": "EUR"}, "rate": "0.19"}'` prints `{"amount":"19.00","currency":"EUR"}`. List the entries: `sarfar call file.sfr --list`. Under MCP: `sarfar_call` with `function` and `arguments`, `sarfar_entries`.
- The arguments are one object with a key per parameter, decoded like `from_json` (an amount `{"amount": "19.99", "currency": "EUR"}`, a decimal `"19.99"`, always strings: a JSON number there is refused unless the call has `--numbers`; a date `"2026-12-15"`); an unknown, missing, or repeated key, a wrong currency, or a broken invariant is refused (`SFR-E0122`, exit 5). An `Option` parameter may be left out.
- `requires` the arguments break: `SFR-E0122`, the caller's fault. `ensures` the result breaks: `SFR-E0105`, the program's fault.
- A `Result` comes back as `{"Ok":{"value":...}}` or `{"Err":{"error":...}}`; an `Err` exits 4. Nothing to return: `null`.
- A file of entries needs no `main`. A `secret[T]` parameter is read as a `T` and stays secret.
```

## What v0.78 leaves out

An HTTP server (`sarfar serve` came in v0.85, [serving.md](serving.md)), sessions with state between calls, several calls in one transaction, async, and a schema language beyond what the types say. A sandbox around a call: v0.80 bounds its time and memory with a worker process (`security.md`, "Two layers of limits"), which is a resource and crash boundary and confines nothing else. Renaming a parameter for JSON: the keys are the parameter names. Calling a method or a function of an imported file by name. Positional arguments.
