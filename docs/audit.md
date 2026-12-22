# Audit log and review (v0.79)

An accountant who reads a program somebody else wrote, an AI agent included, wants two things the source alone does not give: what the program decides before it runs, and what it did when it ran. `sarfar check --strict` lists the first; `sarfar run --audit FILE` records the second, one JSON line per money-relevant event, written by the interpreter, never by the program. `sarfar audit summarize FILE` adds a log up.

## Worked example

`examples/audited_invoice.sfr` totals an invoice of two lines, adds 19% VAT, splits the total between three partners, and converts the first share to US dollars:

```console
$ sarfar run --strict --audit invoice.jsonl examples/audited_invoice.sfr
net EUR 1324.55, VAT EUR 251.66, total EUR 1576.21
a partner pays EUR 525.41
a partner pays EUR 525.40
a partner pays EUR 525.40
the first partner pays USD 569.70
```

`invoice.jsonl` holds one record per line (shown here as written; the hash is of the file's text, and `sarfar` is the version that wrote it):

```json
{"record":"header","seq":1,"sarfar":"0.80.0","files":[{"file":"audited_invoice.sfr","sha256":"fffb8afa45a122da43ab152b5336ce3f87e7e20e02acffba472ba1576798d037"}],"limits":{"max_steps":100000000,"max_memory":268435456,"max_output":16777216,"max_records":100000,"max_bytes":67108864},"strict":true}
{"record":"rounding","seq":2,"file":"audited_invoice.sfr","line":21,"function":"vat","builtin":"mul","rule":"HalfUp","named":true,"currency":"EUR","exact":"251.6645","result":"251.66","difference":"-0.0045"}
{"record":"split","seq":3,"file":"audited_invoice.sfr","line":35,"function":"main","currency":"EUR","amount":"1576.21","parts":3,"rule":"First","result":["525.41","525.40","525.40"]}
{"record":"conversion","seq":4,"file":"audited_invoice.sfr","line":36,"function":"main","builtin":"convert","rule":"HalfEven","from":"EUR","to":"USD","amount":"525.41","rate":"1.0843","exact":"569.702063","result":"569.70","difference":"-0.002063"}
{"record":"contract_passed","seq":5,"kind":"invariant","owner":"Line","clause":"invariant net >= money(0d, \"EUR\")","file":"audited_invoice.sfr","line":14,"passed":2}
{"record":"contract_passed","seq":6,"kind":"requires","owner":"vat","clause":"requires rate >= 0d","file":"audited_invoice.sfr","line":18,"passed":1}
{"record":"contract_passed","seq":7,"kind":"ensures","owner":"vat","clause":"ensures result >= money(0d, \"EUR\")","file":"audited_invoice.sfr","line":19,"passed":1}
{"record":"end","seq":8,"status":"finished","diagnostic":null,"steps":183,"steps_over":0,"memory_peak":4753,"records":8,"dropped":0}
```

Read it as an auditor would: 1,324.55 × 0.19 is exactly 251.6645, which `mul` rounded half up to 251.66, 0.0045 less; the 1,576.21 total did not divide by three, and `Leftover.First` gave the left-over cent to the first partner; 525.41 × 1.0843 is exactly 569.702063, rounded half to even to 569.70. Every contract held, the invariant of `Line` twice (once per line built).

```console
$ sarfar audit summarize invoice.jsonl
8 records: 2 roundings (1 of them a conversion), 1 split, 0 allocations, 0 capability uses, 0 contract failures
status: finished
roundings by rule:
  HalfEven: 1
  HalfUp: 1
rounding differences by currency (result minus exact):
  EUR: sum -0.0045 over 1 rounding; sum of sizes 0.0045
  USD: sum -0.002063 over 1 rounding; sum of sizes 0.002063
largest single difference: -0.0045 EUR at audited_invoice.sfr:21 in vat (`mul`, HalfUp)
```

`--output json` prints the same summary as one object: `records`, `roundings`, `conversions`, `splits`, `allocations`, `capabilities`, `contract_failures`, `by_rule` (`[{rule, roundings}]`, by name), `by_currency` (`[{currency, roundings, sum_of_differences, sum_of_sizes, exact}]`, by code, with `null` last for roundings of a `decimal`, an `int`, a float, or a text), `largest` (`{difference, currency, file, line, function, builtin, rule}` of the rounding with the largest difference by size, the first of equal ones; `null` without roundings), `status` (`finished`, `stopped`, or `incomplete` for a log with no `end` record), `diagnostic`, `dropped`, and `unmeasured` (roundings whose difference is `unknown`, counted but not added). A difference that is a decimal is added exactly; one that is a fraction whose decimal does not end (`-1/300`) is added cut toward zero at 40 places, and its currency's `exact` is then `false` and the human output says `not exact`: each sum is within `roundings` × 10⁻⁴⁰ of the exact one. Sums are kept as scaled integers (v0.79; adding the fractions exactly made the denominators grow with every record), and since the third review a difference's places past the 40th are cut as it is read, so each record takes bounded time: 99,005 records, one of them with a difference of 1,075 digits, add up in 0.5 s (38 s before; release build, Linux x86-64), and a number of more than 4,096 characters is an error, not a sum. A currency's `roundings` counts its unmeasured roundings too (the `null` row left them out before). A line that is not a record is an error that names the line, and exits 1; so, since the third review, is a log that is not one as `sarfar` writes it: a first record that is not the `header`, a second `header`, a record after `end`, or a `seq` that is not one more than the record before, so a log with a record removed, added, or moved is refused rather than summed.

Before running it, the review lists what the program decides:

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

The five doorways are the amounts the invoice prints: each leaves exact arithmetic as text, and nothing turns it back into money, which is the reason a reviewer accepts for them.

## The log

`sarfar run --audit FILE` creates `FILE` (replacing one that is there, unless it is a source file of the program: `--audit prog.sfr prog.sfr` is `SFR-E0024`, since the third review), writes the header, then runs the program; `"audit": true` on the `sarfar_run` tool of `sarfar mcp` returns the same records in the result as `audit`, and writes no file. Records are JSON objects, one per line, with UTF-8 text and `\n` line ends, written one whole line at a time as the events happen, so a run that is killed leaves whole records behind. Every record has `record`, its kind, and `seq`, its place in the log from 1. Fields come in the order below.

Places: `file` is the file relative to the directory of the file run (for `sarfar mcp`, the `root` imports come from), the file run by its name alone, with `/` between directories and `..` for a file above it (v0.79): no host path above the program appears in a log. `line` is its line, and `function` the code the event happened in: a function's name, `Type.method`, `main`, `test "name"`, `constants`, a struct's name for its invariant, or `<closure>`. An event inside the prelude, such as a `split` that `map` reaches, is placed at the program's own call, as diagnostics are.

Numbers are strings, so nothing is lost to JSON's floating point: an amount or a result as `echo` writes its number, with the currency's places (`"251.66"`), and an exact value as a decimal when it has one (`"251.6645"`, and every float has one: `0.1` is `"0.1000000000000000055511151231257827021181583404541015625"`), else as a fraction in lowest terms (`"10/3"`, `"-1/300"`).

Texts the program chose longer than 256 bytes (a capability's `target`, a contract's `clause`, `function` when a test's name is long, and the `exact` of an unmeasured `parse_float`) keep their first 256 bytes, and a field of their own beside them, named after the text with `_cut` (`target_cut`, `clause_cut`, `function_cut`, `exact_cut`), holds `{bytes, sha256}`: the length of the whole and its SHA-256. Lists (`split`'s and `allocate`'s `result`, `allocate`'s `weights`) longer than 64 entries keep 64, and `result_cut` or `weights_cut` holds `{entries, sha256}`: how many there were and the SHA-256 of all of them joined by `\n`. A `_cut` field is there only when something was cut. Since the second review of v0.79 the cut is a field of its own, never text inside the value, so no text of the program can look like a cut: a path that ends in `... [8388608 bytes, sha256 ...]` is recorded as written, without a `target_cut`. So a record stays small whatever the program does, and a reader who holds the value can still check it. Under a step limit the hashing costs a step per 16 bytes hashed.

| `record` | Fields | When |
| --- | --- | --- |
| `header` | `sarfar` (the version), `files` (`[{file, sha256}]`, each source file of the program in load order with the SHA-256 of its text), `limits` (`{max_steps, max_memory, max_output, max_records, max_bytes}`, `null` for none), `strict`, and for a call of an `@entry` function (`sarfar call`, `sarfar_call`) `call`: `{function, arguments: {bytes, sha256}}`, the function's name and the length and SHA-256 of the arguments' text, never the arguments | First, before the program starts. |
| `rounding` | `file`, `line`, `function`, `builtin`, `rule`, `named`, `currency`, `exact`, `result`, `difference` | Every call of `money(d, code, r)`, `mul`, `div`, `prorate`, `ratio`, `round_to`, `to_int`, and `to_fixed`, of money and of decimals. `exact` is the value before rounding, `result` after, `difference` is `result - exact`. `named` is `false` for the forms without a `Rounding` argument, whose rule is fixed: `round_to(d, places)` and `to_fixed(d, places)` round `HalfUp`, `to_int(d)` drops the fraction, `Down`. `currency` is the result's, `null` for a `decimal`, an `int`, or a text (`ratio` of two amounts is a `decimal`). A call that keeps every digit is recorded too, with a difference of `0`. Since v0.79 also every step outside money and decimals that drops part of a number, when it does: `int / int` with a remainder (`builtin` `/`, rule `Down`), `floor` (`Floor`), `ceil` (`Ceiling`), `round` (`HalfUp`), `to_int` of a float (`Down`), `to_fixed` of a float (`HalfUp`), and `to_float` and `parse_float` when the float is not the exact value (`NearestFloat`); all with `named` `false` and `currency` `null`. `parse_float` of a text over 1,024 bytes, or with an exponent beyond 2,000, has the text (cut as below) as `exact` and `unknown` as `difference`. Since the second review of v0.79 also a float written as a text the program can go on with, when the text is not the float's exact value: an interpolation (`builtin` `interpolation`) or `to_string`, rule `ShortestText` (the shortest text that reads back as the same float): `y := 0.615` then `"{y}"` gives `exact` `0.61499999999999999111821580299874767661094665527343750`, `result` `0.615`. A text that goes straight to `echo` or `print` (`echo("{y}")`, `echo(y)`) is output, not recorded. Only a float itself is recorded, not one inside a list, a tuple, or a struct that is written as a text. Float literals and float arithmetic (`0.1 + 0.2`) are not recorded: a literal is already the nearest float to what is written, a binary approximation. |
| `conversion` | `file`, `line`, `function`, `builtin` (`convert` or `convert_div`), `rule`, `from`, `to`, `amount`, `rate`, `exact`, `result`, `difference` | Every currency conversion. `exact` is `amount × rate`, or `amount ÷ rate` for `convert_div`. |
| `split` | `file`, `line`, `function`, `currency`, `amount`, `parts`, `rule` (the `Leftover`), `result` (the parts) | Every `split` of money. |
| `allocate` | `file`, `line`, `function`, `currency`, `amount`, `weights`, `rule` (`largest remainder`), `result` | Every `allocate`. |
| `capability` | `file`, `line`, `function`, `kind` (`read`, `write`, `env`, `args`, `stdin`), `target`, `target_cut` (when cut), `allowed` | Every call of `read_file`, `write_file`, `env`, `args`, and `read_line`. `target` is the path as the program wrote it, or the variable's name; `null` for `args` and `stdin`. Never a file's contents or a variable's value. `allowed` is whether the grant let the call go ahead: `false` for a refused path, a path that could not be resolved, the audit log itself, and a refused `env`, which then stops the program. |
| `contract_failed` | `file`, `line`, `function`, `kind` (`requires`, `ensures`, `invariant`), `owner`, `clause`, `clause_cut` (when cut), `clause_file`, `clause_line` | A clause that did not hold, which stops the program (`SFR-E0105`). `line` is where the diagnostic points: the call, the `return`, or the struct literal. |
| `secret` | `file`, `line`, `function`, `builtin` (`reveal` or `mask`) | Every call of `reveal`, which takes a secret value out of its `secret[T]`, and of `mask`, which shows a part of one (`secrets.md`). Never the value, nor any part of it: no record of the log holds a secret's content, and a value that holds one is never written into a record. |
| `truncated` | `reason` (`records` or `bytes`), `max_records`, `max_bytes` | Once, when a cap on event records is reached. |
| `contract_passed` | `kind`, `owner`, `clause`, `clause_cut` (when cut), `file`, `line`, `passed` | After the events, one per clause that held at least once, in the order of the source: how many times it held. They are event records under the caps since the second review of v0.79. |
| `aborted` | `reason` (`memory`, `cpu_time`, `wall_clock`, `output`, `crashed`, `output_closed`, `lost`, or `not_started`), `diagnostic` (`SFR-E0112` or `SFR-E0113`) | Last, in place of `end` or after it, when the run's worker process was stopped by a hard limit or ended abnormally (v0.80). Written by the process that started the worker, never by the interpreter: the worker is gone and cannot write how it ended. `seq` is one more than the last whole record's. It says how the run ended and holds nothing of the program's: no value, no path, no text. |
| `end` | `status` (`finished` or `stopped`), `diagnostic` (the id that stopped the program, or `null`), `steps` (never above the step limit), `steps_over` (what the operation that met the step limit would have charged past it, `0` when the run did not stop there; v0.79, second review), `memory_peak`, `records` (lines in the log, this one included), `dropped` (event records past the cap), and for a call that returned `result`: `{bytes, sha256}` of the result's JSON text, never the result | Last. |

**A run that is stopped from outside (v0.80).** With a worker process (under `--strict`, or with a `--hard-*` flag; `security.md`, "Two layers of limits"), a run that passes a hard limit is killed where it stands, so its log has the records up to that moment and no totals: no `contract_passed` counts and no `end`. The process that started the worker then cuts off a last line the worker did not finish, so every line is a whole record, and appends one `aborted` record, the whole of it `{"record":"aborted","seq":3,"reason":"memory","diagnostic":"SFR-E0112"}` for a log of two records whose worker passed its memory limit. It ends only a log this run began: it looks at the file before the worker starts, and a file that is as it was afterwards (the worker was stopped before it opened its log, or refused the file because it is a source file of the program) is left alone, so a record of this run is never added to an older log; when nothing was there, the record is the whole log. Only a regular file is written to, never through a symbolic link.

`sarfar audit summarize` reports such a log as incomplete, with the reason: `status: incomplete (SFR-E0112)` and `INCOMPLETE: the worker process passed its hard memory limit; the log ends where the run was stopped and has no totals` (in JSON, `"status": "incomplete"`, `"diagnostic": "SFR-E0112"`, `"reason": "memory"`); its sums are of the records that are there. A log is incomplete in this sense whenever it has an `aborted` record, also after an `end` (a worker that died after its run had ended). The record is the last of its log: a record after it, or one with a `seq` that is not the next, makes the log malformed, as for any record (third review). A log with neither `end` nor `aborted` was cut some other way (the machine went down, or the whole process tree was killed): `status` is `incomplete` and there is no `reason`. Under `sarfar mcp`, where the log is returned and not written, a call whose worker was stopped returns `"audit"` with the one `aborted` record: the worker's records went with it. A stop by a hard limit is not reproducible, so neither is such a log; a log that ends with `end` is.

`memory_peak` is the largest count of the program's values the interpreter measured, in the model of `security.md`: never above the true peak, and at most an eighth of it (or 1 KiB) below.

**The caps.** At most `--audit-max-records N` event records (`rounding` to `contract_failed`), 100,000 by default, and at most `--audit-max-bytes BYTES` of them as the file holds them, 64 MiB by default (`audit_max_records` and `audit_max_bytes` under `sarfar mcp`, where the records the result returns count as a file would hold them); the header, `truncated`, and `end` do not count. The pass counts (`contract_passed`) count since the second review of v0.79: a clause with a literal of 300,000 bytes once wrote a log of 302 KB under a cap of 2 KiB. Its record now keeps 256 bytes of the clause, and one that does not fit is dropped and counted like any other; under `--strict` that is `SFR-E0111` after the run. Past either, one `truncated` record is written, later events are only counted in `end`'s `dropped` (pass counts included: nothing but `end` follows `truncated`), and the run goes on: a log with `dropped` above 0 is incomplete, and `sarfar audit summarize` says so. Under `--strict` the program stops instead, with `SFR-E0111`, at the first event the log could not take; that event is counted in `dropped` after a `truncated` record too, so even a strict log says what it lost, a contract failure that stopped the program at the cap included; under `sarfar mcp` the result returns the records written up to the stop, `truncated`, and `end` (third review: it returned an empty `audit`).

**Failures.** A log that cannot be created, or whose path is a symbolic link (refused, never followed; a link made between the check and the open is not caught), is `SFR-E0024`, and the program does not start. A record that cannot be written later stops the program with `SFR-E0111`, and the part of it that was written is cut off the file again, where the file allows that, so the log ends with a whole line. A program that stops with a diagnostic still gets its pass counts and `end` record, with `status` `stopped`.

**Deterministic.** No record holds a time, a process id, or a host path (files are named relative to the program), so the same program, inputs, and flags give the same bytes, on every run and every machine.

**Out of the program's reach.** The program cannot read or write the log: `read_file` and `write_file` of its path, through `..`, a symbolic link, a hard link (on Unix), or another case of its name (on Windows and macOS), return a `Result.Err` that says it is the audit log, whatever the grants, and the attempt is recorded with `allowed` `false`.

**Not signed.** Whoever can write `FILE` can change it after the run. To make a change detectable, chain the records as you store them: append to each line the SHA-256 of the previous stored line (the header's predecessor being empty), so editing or removing one record breaks every hash after it; or sign the whole file. SARFAR does neither yet.

**What is in it is partly the program's choice.** No record holds a file's contents or a variable's value, but a capability's `target` is the path the program wrote, so a program that wants to can put a value it was granted into a path, and so into the log, 256 bytes of it per record. Read a log as data the program could shape.

What a record does not show: a wrong amount computed without rounding (adding the wrong lines), a value read from a file and used, or anything a test does: only `sarfar run` and `sarfar_run` write a log.

## The review

`sarfar check --strict --output json`, and the `sarfar_check` tool with `"strict": true`, check the program as a strict run would (every capability declared, `security.md`) and, when it checks, add a `review` object:

```json
"review": {
  "strict": true,
  "capabilities": [],
  "contracts": [
    { "kind": "struct", "name": "Line", "file": "examples/audited_invoice.sfr", "line": 11,
      "clauses": [ { "kind": "invariant", "text": "invariant net >= money(0d, \"EUR\")", "line": 14 } ] },
    { "kind": "function", "name": "vat", "file": "examples/audited_invoice.sfr", "line": 17,
      "clauses": [ { "kind": "requires", "text": "requires rate >= 0d", "line": 18 },
                   { "kind": "ensures", "text": "ensures result >= money(0d, \"EUR\")", "line": 19 } ] }
  ],
  "entries": [],
  "choices": [
    { "enum": "Rounding", "variant": "HalfUp", "file": "examples/audited_invoice.sfr", "line": 21, "column": 27, "function": "vat", "named": true },
    { "enum": "Leftover", "variant": "First", "file": "examples/audited_invoice.sfr", "line": 35, "column": 31, "function": "main", "named": true },
    { "enum": "Rounding", "variant": "HalfEven", "file": "examples/audited_invoice.sfr", "line": 36, "column": 47, "function": "main", "named": true }
  ],
  "unwraps": [],
  "doorways": [
    { "direction": "leaves", "builtin": "interpolation", "value": "money or decimal", "file": "examples/audited_invoice.sfr", "line": 34, "column": 16, "function": "main" },
    ...
  ],
  "limits": { "max_steps": 100000000, "max_memory": 268435456, "max_output": 16777216, "max_source": 1048576, "audit_max_records": 100000, "audit_max_bytes": 67108864, "hard": { "hard_memory": 4563402752, "hard_seconds": 160, "hard_wall_seconds": 320, "hard_output": 135266304 } }
}
```

| Field | Meaning |
| --- | --- |
| `strict` | Always `true`. |
| `capabilities` | The `@allow(...)` declarations of the file you check, and `@allow(reveal)` of every file of the program, as `capabilities` lists them (`diagnostics.md`), with `kind` `args` and `stdin` too. |
| `contracts` | Every function, method (`Type.method`), trait method, and struct with a `requires`, `ensures`, or `invariant`, in source order: `kind` (`function`, `method`, `trait method`, `struct`), `name`, `file`, `line`, and `clauses` (`[{kind, text, line}]`, the clause as the formatter writes it). |
| `entries` | Every `@entry` function of the file you check (v0.79), the program's doors, in source order: `name`, `file`, `line`, `parameters` (`[{name, type}]`, the types a caller's JSON arguments are decoded into, as written), `result` (its type as written, `null` for none), `clauses` (its `requires` and `ensures`, as for `contracts`). The human output gives each as `entry `vat(net: money[EUR], rate: decimal) -> money[EUR]`: a caller's JSON arguments enter here`, with its clauses under it. |
| `choices` | Every place the program's own files choose a variant of `Rounding`, `Leftover`, `MonthEnd`, or `DayCount`, in source order: `enum`, `variant`, `file`, `line`, `column`, and `function`, named as in the log (`const NAME` for a constant). A variant stored in a variable or a constant is listed where it is written. `named` is `false` for a call that rounds by the fixed rule of a form that names none (v0.79): `round_to(d, places)` and `to_fixed(d, places)` (`Rounding.HalfUp`) and `to_int(d)` (`Rounding.Down`), listed at the call. |
| `unwraps` | Every call of `amount`, the method form `m.amount()` included, where money becomes a plain `decimal` that no currency rule protects: `builtin` (`amount`), `file`, `line`, `column`, `function`. |
| `doorways` | Every conversion between exact money or decimal and another representation, and every operation that drops part of a number without naming a rounding (v0.79), in source order: `direction`, `builtin`, `value` (second review), `file`, `line`, `column`, `function`. `leaves`: a value becomes a text, a float, or an int, through `amount`, `to_string`, `group_digits`, an interpolation (`builtin` `interpolation`, at the interpolated expression), `to_fixed`, `to_float`, or `to_int`; `value` says what it carries: `money or decimal` for a `money` or `decimal`, or a value whose type holds one anywhere (a list, a map, a tuple, a field of a struct, an `Option`: `"{[m]}"`, `to_string((d, 0))`, `"{Line(net: m, rate: d)}"`, `"{Option.Some(value: d)}"`; since the third review also a field declared `money` and a generic struct's or enum's argument passed on to another, `struct H[T] { g: G[T] }`), `any` for a value of a type parameter or a `dyn` type, which may hold money (`show[T](x: T) -> string { return "{x}" }` is listed in `show`, whatever calls it), and `float` for a float made into a text the program goes on with (an interpolation or `to_string` whose text is not written straight out by `echo` or `print`, and, since the third review, `to_fixed` of a float). `enters`: money or a decimal is made from what is not a literal, through `money` of anything but a written decimal, `parse_money`, `parse_decimal`, or `to_decimal`; and, since the third review, with `value` `int`, an int the program computed enters money arithmetic: `money * int` and `int * money` (`builtin` `*`), and `mul`, `div`, `prorate`, and `allocate` given an int (the third review truncated 19% VAT to the cent through `to_string` of a struct, `parse_int`, and `money * int`, and the review listed nothing). Typed JSON (`json.md`): `from_json` (`enters`) and `to_json` and `to_json_numbers` (`leaves`), with `value` `json, exact`: a conversion between text and typed values that is exact both ways (digits are read and written as they are, and an amount finer than its currency's minor unit is refused, never rounded), listed so that a reviewer sees every place data comes in or goes out as text. `drops` (second review): `%` of two decimals anywhere (`d - d % 0.01d` truncates to the cent), and `%` or `/` of two ints in a declaration that also computes with money (`value` `decimal` or `int`). Between a `leaves` and an `enters` the program computes on its own terms: the audit log records the lossy steps it can see there, but the arithmetic is the program's. A reviewer should ask for a reason for every doorway, and refuse a program that has one without. |
| `limits` | The limits a strict run with the same flags would apply: those given (`--max-steps`, `--max-memory`, `--max-output`, `--max-source` of `sarfar check`), else the strict defaults; under `sarfar mcp`, the server's defaults. `max_source` since the second review of v0.79. Since v0.80 also `hard`, the hard limits of the worker process of such a run, `{hard_memory, hard_seconds, hard_wall_seconds, hard_output}` (`security.md`, "Two layers of limits"): those given with `--hard-*`, else derived from the counted ones; under `sarfar mcp`, the server's. The human output prints them on a line of their own, `hard limits: --hard-memory 4563402752 --hard-seconds 160 --hard-wall-seconds 320 --hard-output 135266304`. The library alone, which starts no worker, leaves `hard` out. |

The human output of `sarfar check --strict` prints the same struct, one line per entry. A program that does not check has no review; its diagnostics say why.

**What the review cannot show.** The review lists every conversion between exact money or decimal and another representation, and every rounding or truncation the program does not name. It cannot show that the program's own logic is right: a program can always compute a number its own way. The second review of v0.79 computed 19% VAT truncated to the cent with nothing but `money * int`, comparisons of amounts, and `x - x % 100` on ints, a binary search for the number of cents; the first version of the review listed nothing for it. It now lists the `%` and `/` of ints in that function, because the function computes with money; but a program can compute a wrong amount even without them, by adding the wrong lines. The tool for that is a contract written by the reviewer, not by the program's author: one line,

```
vat(net: money) -> money
    ensures result == mul(net, 0.19d, Rounding.HalfUp)
{
    ...
}
```

stops that program on its first amount whose truncation and rounding differ (EUR 10.50: 1.995, truncated to 1.99, rounded to 2.00; `SFR-E0105`), whatever its body does (`crates/sarfarc/tests/review079b.rs`). A reviewer who receives code from an agent states, in `ensures` clauses, what each money function must return, and lets the program run only with them.

## Editors

The language server does not check in strict mode: an editor shows what `sarfar check` shows. Hover over `@allow(args)` and `@allow(stdin)` says what they declare and that only `--strict` requires them, and completion offers them inside `@allow(`.
