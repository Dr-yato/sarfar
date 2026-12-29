# Audit log and review (v0.79)

An accountant who reads a program somebody else wrote, an AI agent included, wants two things the source alone does not give: what the program decides before it runs, and what it did when it ran. `sarfar check --strict` lists the first; `sarfar run --audit FILE` records the second, one JSON line per money-relevant event, written by the interpreter, never by the program. `sarfar audit summarize FILE` adds a log up, and `sarfar audit verify FILE` tells whether it is the one the run wrote (v0.82).

## Worked example

`examples/audited_invoice.sfr` totals an invoice of two lines, adds 19% VAT, splits the total between three partners, and converts the first share to US dollars:

```console
$ sarfar run --strict --audit invoice.jsonl examples/audited_invoice.sfr
net EUR 1324.55, VAT EUR 251.66, total EUR 1576.21
a partner pays EUR 525.41
a partner pays EUR 525.40
a partner pays EUR 525.40
the first partner pays USD 569.70
audit seal: 2fdcdb75f9e9521527da447fae2938e2c2cc8c06ffa676eaf20ab5d1202f40fd
```

The last line, on standard error, is the log's *seal*, the hash of its last record: store it away from the log ("The hash chain", below).

`invoice.jsonl` holds one record per line (shown here as written; `sha256` is of the file's text, and `sarfar` is the version that wrote it):

```json
{"record":"header","seq":1,"sarfar":"0.80.0","chain":"sha256-v1","files":[{"file":"audited_invoice.sfr","bytes":1255,"sha256":"75284902bdd68c4ba1d5d08a344c2b7be84f965f1c4cd7c2761becfb114ebb11"}],"limits":{"max_steps":100000000,"max_memory":268435456,"max_output":16777216,"max_records":100000,"max_bytes":67108864,"max_source":1048576,"hard":{"hard_memory":4563402752,"hard_seconds":160,"hard_wall_seconds":320,"hard_output":135266304}},"strict":true,"access":{"read":null,"write":null,"env":null},"hash":"fb3475a777b21d4ea217cd8ab2e5f0d211eff65ea50fe63c401a0a78547aec3d"}
{"record":"rounding","seq":2,"file":"audited_invoice.sfr","line":21,"function":"vat","builtin":"mul","rule":"HalfUp","named":true,"currency":"EUR","exact":"251.6645","result":"251.66","difference":"-0.0045","hash":"4e55676538c65c71833babfa5ee0ef02cbda64c9465dd8922042f92cd8befe77"}
{"record":"split","seq":3,"file":"audited_invoice.sfr","line":35,"function":"main","currency":"EUR","amount":"1576.21","parts":3,"rule":"First","result":["525.41","525.40","525.40"],"hash":"a995d367f10753803992b0e48d2525790dbb98d0a440db0ccd50e1b33f9309f6"}
{"record":"conversion","seq":4,"file":"audited_invoice.sfr","line":36,"function":"main","builtin":"convert","rule":"HalfEven","from":"EUR","to":"USD","amount":"525.41","rate":"1.0843","exact":"569.702063","result":"569.70","difference":"-0.002063","hash":"2ce2046f60079fda719c722d2c6af34610cec8dde0356c75d0beb70fbd1ab539"}
{"record":"contract_passed","seq":5,"kind":"invariant","owner":"Line","clause":"invariant net >= money(0d, \"EUR\")","file":"audited_invoice.sfr","line":14,"passed":2,"hash":"3a3cb18c0d9a19dc4ea37c76c03bdff9958434859c026682ec3a1861892938b9"}
{"record":"contract_passed","seq":6,"kind":"requires","owner":"vat","clause":"requires rate >= 0d","file":"audited_invoice.sfr","line":18,"passed":1,"hash":"635cc8fe831be9a2eda529314540ae7df4d223c1f864d9e706b8d5655bc2b825"}
{"record":"contract_passed","seq":7,"kind":"ensures","owner":"vat","clause":"ensures result >= money(0d, \"EUR\")","file":"audited_invoice.sfr","line":19,"passed":1,"hash":"8e4c8a4b6f933798ee834c3fa34c25003ee893261b84c4ecff6473daacbe4f79"}
{"record":"end","seq":8,"status":"finished","diagnostic":null,"steps":183,"steps_over":0,"memory_peak":4313,"records":8,"dropped":0,"hash":"2fdcdb75f9e9521527da447fae2938e2c2cc8c06ffa676eaf20ab5d1202f40fd"}
```

Read it as an auditor would: 1,324.55 × 0.19 is exactly 251.6645, which `mul` rounded half up to 251.66, 0.0045 less; the 1,576.21 total did not divide by three, and `Leftover.First` gave the left-over cent to the first partner; 525.41 × 1.0843 is exactly 569.702063, rounded half to even to 569.70. Every contract held, the invariant of `Line` twice (once per line built).

```console
$ sarfar audit summarize invoice.jsonl
8 records: 2 roundings (1 of them a conversion), 1 split, 0 allocations, 0 capability uses, 0 contract failures
status: finished
chain: intact, seal 2fdcdb75f9e9521527da447fae2938e2c2cc8c06ffa676eaf20ab5d1202f40fd
roundings by rule:
  HalfEven: 1
  HalfUp: 1
rounding differences by currency (result minus exact):
  EUR: sum -0.0045 over 1 rounding; sum of sizes 0.0045
  USD: sum -0.002063 over 1 rounding; sum of sizes 0.002063
largest single difference: -0.0045 EUR at audited_invoice.sfr:21 in vat (`mul`, HalfUp)
```

`--output json` prints the same summary as one object: `records`, `roundings`, `conversions`, `splits`, `allocations`, `capabilities`, `contract_failures`, `by_rule` (`[{rule, roundings}]`, by name), `by_currency` (`[{currency, roundings, sum_of_differences, sum_of_sizes, exact}]`, by code, with `null` last for roundings of a `decimal`, an `int`, a float, or a text), `largest` (`{difference, currency, file, line, function, builtin, rule}` of the rounding with the largest difference by size, the first of equal ones; `null` without roundings), `status` (`finished`, `stopped`, or `incomplete` for a log with no `end` record), `diagnostic`, `dropped`, `unmeasured` (roundings whose difference is `unknown`, counted but not added), and, since v0.82, `chain` (`intact`, `not_chained`, or `not_checked`) and `seal` (the hash the chain ends in, `null` when it was not checked). The chain is checked while the log is summed, a line at a time: a log that was altered is an error that names the line, exit 1, and is never summed. A log whose chain needs a key that was not given (`--audit-key-file FILE`) is summed and says `chain: NOT CHECKED`. A difference that is a decimal is added exactly; one that is a fraction whose decimal does not end (`-1/300`) is added cut toward zero at 40 places, and its currency's `exact` is then `false` and the human output says `not exact`: each sum is within `roundings` × 10⁻⁴⁰ of the exact one. Sums are kept as scaled integers (v0.79; adding the fractions exactly made the denominators grow with every record), and since the third review a difference's places past the 40th are cut as it is read, so each record takes bounded time: 99,005 records, one of them with a difference of 1,075 digits, add up in 0.5 s (38 s before; release build, Linux x86-64), and a number of more than 4,096 characters is an error, not a sum. A currency's `roundings` counts its unmeasured roundings too (the `null` row left them out before). A line that is not a record is an error that names the line, and exits 1; so, since the third review, is a log that is not one as `sarfar` writes it: a first record that is not the `header`, a second `header`, a record after `end`, or a `seq` that is not one more than the record before, so a log with a record removed, added, or moved is refused rather than summed.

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

`sarfar run --audit FILE` creates `FILE` (replacing one that is there, unless it is a source file of the program: `--audit prog.sfr prog.sfr` is `SFR-E0024`, since the third review), writes the header, then runs the program; `"audit": true` on the `sarfar_run` tool of `sarfar mcp` returns the same records in the result as `audit`, and writes no file. Records are JSON objects, one per line, with UTF-8 text and `\n` line ends, written one whole line at a time as the events happen, so a run that is killed leaves whole records behind. Every record has `record`, its kind, `seq`, its place in the log from 1, and as its last field `hash` (v0.82; "The hash chain", below). Fields come in the order below.

Places: `file` is the file relative to the directory of the file run (for `sarfar mcp`, the `root` imports come from), the file run by its name alone, with `/` between directories and `..` for a file above it (v0.79): no host path above the program appears in a log. `line` is its line, and `function` the code the event happened in: a function's name, `Type.method`, `main`, `test "name"`, `constants`, a struct's name for its invariant, or `<closure>`. An event inside the prelude, such as a `split` that `map` reaches, is placed at the program's own call, as diagnostics are.

Numbers are strings, so nothing is lost to JSON's floating point: an amount or a result as `echo` writes its number, with the currency's places (`"251.66"`), and an exact value as a decimal when it has one (`"251.6645"`, and every float has one: `0.1` is `"0.1000000000000000055511151231257827021181583404541015625"`), else as a fraction in lowest terms (`"10/3"`, `"-1/300"`).

Texts the program chose longer than 256 bytes (a capability's `target`, a contract's `clause`, `function` when a test's name is long, and the `exact` of an unmeasured `parse_float`) keep their first 256 bytes, and a field of their own beside them, named after the text with `_cut` (`target_cut`, `clause_cut`, `function_cut`, `exact_cut`), holds `{bytes, sha256}`: the length of the whole and its SHA-256. Lists (`split`'s and `allocate`'s `result`, `allocate`'s `weights`) longer than 64 entries keep 64, and `result_cut` or `weights_cut` holds `{entries, sha256}`: how many there were and the SHA-256 of all of them joined by `\n`. A `_cut` field is there only when something was cut. Since the second review of v0.79 the cut is a field of its own, never text inside the value, so no text of the program can look like a cut: a path that ends in `... [8388608 bytes, sha256 ...]` is recorded as written, without a `target_cut`. So a record stays small whatever the program does, and a reader who holds the value can still check it. Under a step limit the hashing costs a step per 16 bytes hashed.

| `record` | Fields | When |
| --- | --- | --- |
| `header` | `sarfar` (the version), `chain` (`sha256-v1`, or `hmac-sha256-v1` with a key), `files` (`[{file, bytes, sha256}]`, each source file of the program, its imports and those from packages included, in load order, with the length and the SHA-256 of its text as it was run), `limits` (`{max_steps, max_memory, max_output, max_records, max_bytes, max_source}`, `null` for none, and with a worker process `hard`: `{hard_memory, hard_seconds, hard_wall_seconds, hard_output}`), `strict`, `access` (`{read, write, env}`, and since v0.86 `databases` when there are any, `[{name, access}]` with `access` `read` or `write`, by the names the program uses and never with an address: what the program could reach: the grants, narrowed to what it declares; `null` for nothing, `"*"` for all, or a list of directories, named as files are, or of variables), and for a call of an `@entry` function (`sarfar call`, `sarfar_call`) `call`: `{function, arguments: {bytes, sha256}, numbers}`, the function's name, the length and SHA-256 of the arguments' text, never the arguments, and whether `--numbers` was given; for a call of `sarfar serve` also `id`, the server's id of the call, which the log's file name has too, and `request`, the client's own name for its request (`X-Request-Id`), when it gave a short plain one: the client's word, which nobody checked (v0.85); and `sandbox`, `"required"`, when the run was started with `--sandbox=required` and so had all of the sandbox (v0.88, `security.md`), else absent: without `required`, what a run had of it depends on the machine, which a log does not. `chain`, `bytes`, `max_source`, `hard`, `access`, and `numbers` are new in v0.82. The arguments of `args()` and what a program reads are not in it | First, before the program starts. |
| `rounding` | `file`, `line`, `function`, `builtin`, `rule`, `named`, `currency`, `exact`, `result`, `difference` | Every call of `money(d, code, r)`, `mul`, `div`, `prorate`, `ratio`, `round_to`, `to_int`, and `to_fixed`, of money and of decimals. `exact` is the value before rounding, `result` after, `difference` is `result - exact`. `named` is `false` for the forms without a `Rounding` argument, whose rule is fixed: `round_to(d, places)` and `to_fixed(d, places)` round `HalfUp`, `to_int(d)` drops the fraction, `Down`. `currency` is the result's, `null` for a `decimal`, an `int`, or a text (`ratio` of two amounts is a `decimal`). A call that keeps every digit is recorded too, with a difference of `0`. Since v0.79 also every step outside money and decimals that drops part of a number, when it does: `int / int` with a remainder (`builtin` `/`, rule `Down`), `floor` (`Floor`), `ceil` (`Ceiling`), `round` (`HalfUp`), `to_int` of a float (`Down`), `to_fixed` of a float (`HalfUp`), and `to_float` and `parse_float` when the float is not the exact value (`NearestFloat`); all with `named` `false` and `currency` `null`. `parse_float` of a text over 1,024 bytes, or with an exponent beyond 2,000, has the text (cut as below) as `exact` and `unknown` as `difference`. Since the second review of v0.79 also a float written as a text the program can go on with, when the text is not the float's exact value: an interpolation (`builtin` `interpolation`) or `to_string`, rule `ShortestText` (the shortest text that reads back as the same float): `y := 0.615` then `"{y}"` gives `exact` `0.61499999999999999111821580299874767661094665527343750`, `result` `0.615`. A text that goes straight to `echo` or `print` (`echo("{y}")`, `echo(y)`) is output, not recorded. Only a float itself is recorded, not one inside a list, a tuple, or a struct that is written as a text. Float literals and float arithmetic (`0.1 + 0.2`) are not recorded: a literal is already the nearest float to what is written, a binary approximation. |
| `conversion` | `file`, `line`, `function`, `builtin` (`convert` or `convert_div`), `rule`, `from`, `to`, `amount`, `rate`, `exact`, `result`, `difference` | Every currency conversion. `exact` is `amount × rate`, or `amount ÷ rate` for `convert_div`. |
| `split` | `file`, `line`, `function`, `currency`, `amount`, `parts`, `rule` (the `Leftover`), `result` (the parts) | Every `split` of money. |
| `allocate` | `file`, `line`, `function`, `currency`, `amount`, `weights`, `rule` (`largest remainder`), `result` | Every `allocate`. |
| `capability` | `file`, `line`, `function`, `kind` (`read`, `write`, `env`, `args`, `stdin`), `target`, `target_cut` (when cut), `allowed` | Every call of `read_file`, `write_file`, `env`, `args`, and `read_line`. `target` is the path as the program wrote it, or the variable's name; `null` for `args` and `stdin`. Never a file's contents or a variable's value. `allowed` is whether the grant let the call go ahead: `false` for a refused path, a path that could not be resolved, the audit log itself, and a refused `env`, which then stops the program. |
| `database` | `file`, `line`, `function`, `database`, `statement`, `statement_cut` (when cut), `parameters`, `rows`, `error`, `transaction` | Every statement of `db_query`, `db_query_one`, `db_query_optional`, and `db_execute` (v0.86, `databases.md`), when it is over. `statement` is the SQL, a literal of the program, so no data is in it. `parameters` is how many values went with it, never a value. `rows` is how many rows came back or were changed, `null` when it failed. `error` is `null`, the five characters of the server's `SQLSTATE`, or `connection`, `columns` (they do not fit the type; nothing ran), `rows` (a row does not fit, or there were none or too many), `too_large`, or `stopped` (the program stopped meanwhile). `transaction` says whether it was part of a `db_transaction`. One that was not has a transaction of its own, committed right after this record when `error` is `null`. |
| `transaction` | `file`, `line`, `function`, `database`, `action`, `error` | The parts of a `db_transaction` (v0.86): `action` is `begin`, `commit`, or `rollback`. `commit` is written before the commit is sent. One that did not succeed, also of a statement by itself, has a second record: `commit_failed` when it was refused, so that nothing was kept, or `commit_unknown` when no answer came and only the database knows. `begin_failed` is a transaction that did not begin, so its function did not run. `error` is `null`, or the `SQLSTATE` or word as above. The `rollback` of a program that stopped is written at the end of the run. |
| `approval` | `file`, `line`, `function`, `action`, `request`, `by`, `until` | Every step for which the program calls `require_approval` (v0.87, `approvals.md`). `action` is `approved`, written before the program goes on, or why it stopped there: `requested` (nobody has answered), `denied`, `expired`, `used` (the yes was good for one time), or `invalid` (a file that is no answer of this key). `request` is the SHA-256 of what was asked, which names the file that says it whole: no text and no value is in the log. `by` is who answered, as the holder of the key said it, and `until` how long the answer holds; both `null` where there is none. |
| `contract_failed` | `file`, `line`, `function`, `kind` (`requires`, `ensures`, `invariant`), `owner`, `clause`, `clause_cut` (when cut), `clause_file`, `clause_line` | A clause that did not hold, which stops the program (`SFR-E0105`). `line` is where the diagnostic points: the call, the `return`, or the struct literal. |
| `secret` | `file`, `line`, `function`, `builtin` (`reveal` or `mask`) | Every call of `reveal`, which takes a secret value out of its `secret[T]`, and of `mask`, which shows a part of one (`secrets.md`). Never the value, nor any part of it: no record of the log holds a secret's content, and a value that holds one is never written into a record. |
| `truncated` | `reason` (`records` or `bytes`), `max_records`, `max_bytes` | Once, when a cap on event records is reached. |
| `contract_passed` | `kind`, `owner`, `clause`, `clause_cut` (when cut), `file`, `line`, `passed` | After the events, one per clause that held at least once, in the order of the source: how many times it held. They are event records under the caps since the second review of v0.79. |
| `aborted` | `reason` (`memory`, `cpu_time`, `wall_clock`, `output`, `crashed`, `output_closed`, `lost`, `not_started`, or, when `sarfar serve` was ended with the call running, `server_ended`), `diagnostic` (`SFR-E0112` or `SFR-E0113`), and `chain` as in the header when it is the whole log | Last, in place of `end` or after it, when the run's worker process was stopped by a hard limit or ended abnormally (v0.80). Written by the process that started the worker, never by the interpreter: the worker is gone and cannot write how it ended. `seq` is one more than the last whole record's. It says how the run ended and holds nothing of the program's: no value, no path, no text. |
| `end` | `status` (`finished` or `stopped`), `diagnostic` (the id that stopped the program, or `null`; for a call the one its report has, so `SFR-E0122` for refused arguments, since v0.85), `steps` (never above the step limit), `steps_over` (what the operation that met the step limit would have charged past it, `0` when the run did not stop there; v0.79, second review), `memory_peak`, `records` (lines in the log, this one included), `dropped` (event records past the cap), and for a call that returned `result`: `{bytes, sha256}` of the result's JSON text, never the result | Last. |

**A run that is stopped from outside (v0.80).** With a worker process (under `--strict`, or with a `--hard-*` flag; `security.md`, "Two layers of limits"), a run that passes a hard limit is killed where it stands, so its log has the records up to that moment and no totals: no `contract_passed` counts and no `end`. The process that started the worker then cuts off a last line the worker did not finish, so every line is a whole record, and appends one `aborted` record, `{"record":"aborted","seq":3,"reason":"memory","diagnostic":"SFR-E0112","hash":"..."}` for a log of two records whose worker passed its memory limit, which goes on with the log's hash chain, so the seal of a stopped run is that record's hash. It ends only a log this run began: it looks at the file before the worker starts, and a file that is as it was afterwards (the worker was stopped before it opened its log, or refused the file because it is a source file of the program) is left alone, so a record of this run is never added to an older log; when nothing was there, the record is the whole log. Only a regular file is written to, never through a symbolic link.

`sarfar audit summarize` reports such a log as incomplete, with the reason: `status: incomplete (SFR-E0112)` and `INCOMPLETE: the worker process passed its hard memory limit; the log ends where the run was stopped and has no totals` (in JSON, `"status": "incomplete"`, `"diagnostic": "SFR-E0112"`, `"reason": "memory"`); its sums are of the records that are there. A log is incomplete in this sense whenever it has an `aborted` record, also after an `end` (a worker that died after its run had ended). The record is the last of its log: a record after it, or one with a `seq` that is not the next, makes the log malformed, as for any record (third review). A log with neither `end` nor `aborted` was cut some other way (the machine went down, or the whole process tree was killed): `status` is `incomplete` and there is no `reason`. Under `sarfar mcp`, where the log is returned and not written, a call whose worker was stopped returns `"audit"` with the one `aborted` record: the worker's records went with it. A stop by a hard limit is not reproducible, so neither is such a log; a log that ends with `end` is.

`memory_peak` is the largest count of the program's values the interpreter measured, in the model of `security.md`: never above the true peak, and at most an eighth of it (or 1 KiB) below.

**The caps.** At most `--audit-max-records N` event records (`rounding` to `contract_failed`), 100,000 by default, and at most `--audit-max-bytes BYTES` of them as the file holds them, 64 MiB by default (`audit_max_records` and `audit_max_bytes` under `sarfar mcp`, where the records the result returns count as a file would hold them); the header, `truncated`, and `end` do not count. The pass counts (`contract_passed`) count since the second review of v0.79: a clause with a literal of 300,000 bytes once wrote a log of 302 KB under a cap of 2 KiB. Its record now keeps 256 bytes of the clause, and one that does not fit is dropped and counted like any other; under `--strict` that is `SFR-E0111` after the run. Past either, one `truncated` record is written, later events are only counted in `end`'s `dropped` (pass counts included: nothing but `end` follows `truncated`), and the run goes on: a log with `dropped` above 0 is incomplete, and `sarfar audit summarize` says so. Under `--strict` the program stops instead, with `SFR-E0111`, at the first event the log could not take; that event is counted in `dropped` after a `truncated` record too, so even a strict log says what it lost, a contract failure that stopped the program at the cap included; under `sarfar mcp` the result returns the records written up to the stop, `truncated`, and `end` (third review: it returned an empty `audit`).

**Failures.** A log that cannot be created, or whose path is a symbolic link (refused, never followed; a link made between the check and the open is not caught), is `SFR-E0024`, and the program does not start. A record that cannot be written later stops the program with `SFR-E0111`, and the part of it that was written is cut off the file again, where the file allows that, so the log ends with a whole line. A program that stops with a diagnostic still gets its pass counts and `end` record, with `status` `stopped`. A pass count that could not be written makes the `end` record say `stopped` with `SFR-E0111` (v0.82; it said `finished`).

**Deterministic.** No record holds a time, a process id, or a host path (files are named relative to the program), so the same program, inputs, and flags give the same bytes, and the same seal, on every run and every machine. A host that needs to know when a run was, who started it, or which run came first stores that beside the seal, in a record of its own: the log cannot say it.

**Out of the program's reach.** This is the interpreter's to keep, also in the sandbox (v0.88), whose rules are about directories: keep the log out of the ones you grant. The program cannot read or write the log: `read_file` and `write_file` of its path, through `..`, a symbolic link, a hard link (on Unix), or another case of its name (on Windows and macOS), return a `Result.Err` that says it is the audit log, whatever the grants, and the attempt is recorded with `allowed` `false`.

**What is in it is partly the program's choice.** No record holds a file's contents or a variable's value, but a capability's `target` is the path the program wrote, so a program that wants to can put a value it was granted into a path, and so into the log, 256 bytes of it per record. Read a log as data the program could shape.

What a record does not show: a wrong amount computed without rounding (adding the wrong lines), a value read from a file and used, or anything a test does: only `sarfar run` and `sarfar_run` write a log.

## The hash chain

Since v0.82 every record ends in a hash over the hash before it and its own bytes, so no record can be edited, removed, added, or moved without breaking the chain at that place.

**The bytes.** A line of the log is a record's JSON object, whose last field is `hash`, and one `\n` (never `\r\n`): it ends in `,"hash":"`, 64 lowercase hexadecimal digits, and `"}`. Let *R* be the line without its `\n` and without `,"hash":"..."`, that is, the JSON object the record would be without the field, byte for byte. Let *P* be the 64 digits of the line before, as ASCII text; for the first line, 64 zeros. Then

- with `"chain":"sha256-v1"` in the first record, `hash` is `SHA-256(P R)`;
- with `"chain":"hmac-sha256-v1"`, it is `HMAC-SHA-256(key, P R)`, where the key is all the bytes of the key file, a line end at its end included.

Nothing of the JSON has to be understood to check it, and nothing in it can imitate the field: in a JSON string every `"` is written `\"`. This script, `scripts/verify_audit_log.py`, checks a log with nothing of SARFAR's (a test compares its answer with `sarfar`'s):

```python
#!/usr/bin/env python3
"""Check the hash chain of a SARFAR audit log: verify_audit_log.py LOG [KEY-FILE].

Prints the seal and exits 0 when every line follows from the one before.
Standard library only; docs/audit.md, "The hash chain", defines the bytes.
"""
import hashlib, hmac, json, sys

key = open(sys.argv[2], "rb").read() if len(sys.argv) > 2 else None
prev = b"0" * 64
for number, line in enumerate(open(sys.argv[1], "rb"), 1):
    # R without its "}", then ,"hash":" and 64 digits and "} and the \n.
    record, field, digits, end = line[:-76] + b"}", line[-76:-67], line[-67:-3], line[-3:]
    if key is None:
        digest = hashlib.sha256(prev + record).hexdigest().encode()
    else:
        digest = hmac.new(key, prev + record, "sha256").hexdigest().encode()
    if (field, digits, end) != (b',"hash":"', digest, b'"}\n') or json.loads(record)["seq"] != number:
        sys.exit(f"line {number} does not follow from the line before")
    prev = digest
if prev == b"0" * 64:
    sys.exit("the log is empty")
print(prev.decode())
```

**The seal.** The hash of the last record stands for the whole log. `sarfar run` and `sarfar call` print it as the last line of standard error, `audit seal: HASH`, after everything the program or the tool writes there, so take the last line, not the first that looks like one; with `--output json` it is the report's `audit_seal`, and `sarfar_run` and `sarfar_call` of `sarfar mcp` return `audit_seal` too (`mcp.md`). A run stopped by a hard limit gives the seal of the log with its `aborted` record. A run that began no log gives none.

**`sarfar audit verify FILE [--seal HASH] [--audit-key-file FILE] [--output human|json]`** reads the log once, a line at a time (a log of any size takes the memory of its longest line, and a line of more than 16 MiB is refused), and with `--strict` or a `--hard-*` flag in a worker process:

| Answer | `status` | Exit code | Meaning |
| --- | --- | --- | --- |
| `intact and complete` | `intact` | 0 | Every line follows from the one before, the log has its `end`, no record was dropped, and the seal is the one given, if one was. |
| `intact but INCOMPLETE` | `incomplete` | 4 | The chain holds as far as the log goes. `reason` is that of the `aborted` record, `no_end`, `unfinished_line` (the last line is half a record), or `dropped` (the run left records out at a cap). Without a seal, a log somebody cut off after a whole record looks like this. |
| `ALTERED` | `altered` | 1 | `line` is the first line that does not hold, and `change` what is wrong with it, as far as the lines tell. |
| `not chained` | `not_chained` | 1 | A log of v0.79 or v0.80, a log whose hashes were all taken out, or no log. Nothing can be said about it, so it is never called intact. |
| `NOT CHECKED` | `not_checked` | 1 | The chain has a key that was not given, or has none though one was, or is of a kind this version does not know. |

Without `--seal`, two changes cannot be seen: another whole log in the place of this one, and an `aborted` record that followed an `end` and was taken off. With the seal both are `altered`. The seal of a call to `sarfar mcp` that a hard limit stopped is that of a lone `aborted` record, which names no program, so two such calls can have the same one.

`change` is `edited` (the hash is not that of the bytes), `removed` (records before this one are missing, or were moved), `repeated`, `out_of_place` (a record from further up), `another_log` (a second `header`), `appended` (a line after the last record, or after the one the seal is of), `start_missing`, `not_a_record`, `hash_missing`, `line_end` (`\r\n`, or no line end after the last record), `wrong_total` (`end` counts another number of records), or `other_seal` (the chain holds and ends in another hash). A record that was edited and one from another log with the same number look the same. The JSON has `status`, `chain`, `records` (how many lines hold), `seal`, `seal_matches`, `line`, `change`, `reason`, and `message`, `null` where there is nothing to say; a file that cannot be read is `SFR-E0024`, exit 3.

**What a chain without a key does not prove.** Anybody can compute SHA-256. Whoever can write the whole file can change a record, compute every later hash again, and leave a log whose chain holds. So the chain alone shows only that a log was not changed by accident or by somebody who did not trouble to do that; `verify` says so when it is given no seal. What shows that a log is the one a run wrote is the seal, compared with a copy kept where whoever can write the log cannot: another machine, an append-only store, a ledger, a ticket. Compare it (`--seal HASH`) and every change is found, a log cut short and a whole log put in another's place among them.

**The logs of a server (v0.85).** `sarfar serve --audit DIR` writes one log for each call, named by the time, the server's process id, and the number of the call, so every log is verified, stored, and deleted by itself. The seal of each is in the answer to the call and in the server's own log. A log that is missing altogether leaves a gap in the numbers; nothing chains one log to the next ([serving.md](serving.md)).

**With a key.** `--audit-key-file FILE` on `sarfar run` and `sarfar call` (with `--audit`), and on `sarfar mcp` for every log the server returns, makes the chain an HMAC: without the key nobody can compute a line. The file holds 32 to 4,096 random bytes (`openssl rand -out audit.key 32`), and should be readable by the operator only. No program can read it, whatever it was granted: neither the file under any name, nor another text file that holds the key, such as a copy, or the old file after a key was rotated by renaming it while the server runs. (That is a guard against slips, not a vault: keep the key outside every directory a program may read.) `summarize` with a key exits 1 when the log's chain was not made with it. The key does not replace the seal: a keyed log cut off after a whole record still holds as far as it goes (`incomplete`), and another log of the same key can be put in its place. Whoever has the key can write any log, and anybody who is to verify needs it: it shows a change to those who share the key, and is not a signature.

- The key is the host's. No text of the program reaches it: `read_file` and `write_file` refuse the key's file through `..`, a symbolic link, a hard link (on Unix), or another case of its name (on Windows and macOS), as they do the log, whatever the grants, with a log or without; an import, a manifest, or a lock is never read from it, so no diagnostic quotes it; and the log cannot be written over it. This holds for the whole process, so a client of `sarfar mcp`, which chooses the grants of each call, cannot choose it either.
- It is in no log, diagnostic, or report, and on no command line: a worker process of `run` or `call` reads the file itself, and the server passes the key to its workers through a pipe.
- There is no way to give it in an environment variable. A process's environment can be read as a file on Linux (`/proc/self/environ`), so a program with a wide read grant would have found it there.
- A copy of the key elsewhere is a file like any other: a grant that reaches it gives it away. Keep one copy, outside every directory a program is granted.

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
| `entries` | Every `@entry` function of the file you check (v0.79), the program's doors, in source order: `name`, `file`, `line`, `parameters` (`[{name, type}]`, the types a caller's JSON arguments are decoded into, as written), `result` (its type as written, `null` for none), `clauses` (its `requires` and `ensures`, as for `contracts`). The human output gives each as `entry `vat(net: money[EUR], rate: decimal) -> money[EUR]`: a caller's JSON arguments enter here`, with its clauses under it. Since v0.94 also `reach`, what a call can do outside the program (`calling.md`), each of its `uses` with `via`, the functions on the way to it, and `file` and `line` of the call there that does it; and `author_note`, its doc comment, when it has one. |
| `notes` | Since v0.94, the other texts an agent or a client is told, left out when there are none: the doc comments of the structs, fields, enums, and variants that the entries' schemas have, in source order: `name` (`Payment.invoice`), `text`, `file`, `line`. |
| `choices` | Every place the program's own files choose a variant of `Rounding`, `Leftover`, `MonthEnd`, or `DayCount`, in source order: `enum`, `variant`, `file`, `line`, `column`, and `function`, named as in the log (`const NAME` for a constant). A variant stored in a variable or a constant is listed where it is written. `named` is `false` for a call that rounds by the fixed rule of a form that names none (v0.79): `round_to(d, places)` and `to_fixed(d, places)` (`Rounding.HalfUp`) and `to_int(d)` (`Rounding.Down`), listed at the call. |
| `statements` | Every statement of a database (v0.86), in source order, left out when there is none: `database`, `builtin`, `sql`, `file`, `line`, `column`, `function`. The SQL is whole: with it a reviewer reads everything the program can ask of a database. |
| `unwraps` | Every call of `amount`, the method form `m.amount()` included, where money becomes a plain `decimal` that no currency rule protects: `builtin` (`amount`), `file`, `line`, `column`, `function`. |
| `doorways` | Every conversion between exact money or decimal and another representation, and every operation that drops part of a number without naming a rounding (v0.79), in source order: `direction`, `builtin`, `value` (second review), `file`, `line`, `column`, `function`. `leaves`: a value becomes a text, a float, or an int, through `amount`, `to_string`, `group_digits`, an interpolation (`builtin` `interpolation`, at the interpolated expression), `to_fixed`, `to_float`, or `to_int`; `value` says what it carries: `money or decimal` for a `money` or `decimal`, or a value whose type holds one anywhere (a list, a map, a tuple, a field of a struct, an `Option`: `"{[m]}"`, `to_string((d, 0))`, `"{Line(net: m, rate: d)}"`, `"{Option.Some(value: d)}"`; since the third review also a field declared `money` and a generic struct's or enum's argument passed on to another, `struct H[T] { g: G[T] }`), `any` for a value of a type parameter or a `dyn` type, which may hold money (`show[T](x: T) -> string { return "{x}" }` is listed in `show`, whatever calls it), and `float` for a float made into a text the program goes on with (an interpolation or `to_string` whose text is not written straight out by `echo` or `print`, and, since the third review, `to_fixed` of a float). `enters`: money or a decimal is made from what is not a literal, through `money` of anything but a written decimal, `parse_money`, `parse_decimal`, or `to_decimal`; and, since the third review, with `value` `int`, an int the program computed enters money arithmetic: `money * int` and `int * money` (`builtin` `*`), and `mul`, `div`, `prorate`, and `allocate` given an int (the third review truncated 19% VAT to the cent through `to_string` of a struct, `parse_int`, and `money * int`, and the review listed nothing). Typed JSON (`json.md`): `from_json` (`enters`) and `to_json` and `to_json_numbers` (`leaves`), with `value` `json, exact`: a conversion between text and typed values that is exact both ways (digits are read and written as they are, and an amount finer than its currency's minor unit is refused, never rounded), listed so that a reviewer sees every place data comes in or goes out as text. Databases (v0.86, `databases.md`): each query (`enters`) and each statement with values (`leaves`), with `value` `database, exact`: rows are read and values are sent digit by digit; what a column does with a value it cannot hold is the database's. `drops` (second review): `%` of two decimals anywhere (`d - d % 0.01d` truncates to the cent), and `%` or `/` of two ints in a declaration that also computes with money (`value` `decimal` or `int`). Between a `leaves` and an `enters` the program computes on its own terms: the audit log records the lossy steps it can see there, but the arithmetic is the program's. A reviewer should ask for a reason for every doorway, and refuse a program that has one without. |
| `limits` | The limits a strict run with the same flags would apply: those given (`--max-steps`, `--max-memory`, `--max-output`, `--max-source` of `sarfar check`), else the strict defaults; under `sarfar mcp`, the server's defaults. `max_source` since the second review of v0.79. Since v0.80 also `hard`, the hard limits of the worker process of such a run, `{hard_memory, hard_seconds, hard_wall_seconds, hard_output}` (`security.md`, "Two layers of limits"): those given with `--hard-*`, else derived from the counted ones; under `sarfar mcp`, the server's. The human output prints them on a line of their own, `hard limits: --hard-memory 4563402752 --hard-seconds 160 --hard-wall-seconds 320 --hard-output 135266304`. The library alone, which starts no worker, leaves `hard` out. |

**What an agent will be told, and what it can do with it (v0.94).** For each entry the human output has the same two things, ``what a call can do: writes the database `shop`, asks a person`` and, below `whoever may call it is told, as its author's words:`, the doc comment, each line behind `|`. Read the second against the first: the compiler found the one, and the author wrote the other. An entry that is said to do more than its name promises has in `via` the way there.

The header of a call's log has the access that the person granted, as before v0.94, not what the entry was cut down to.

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
