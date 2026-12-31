# SARFAR

[![CI](https://github.com/Dr-yato/sarfar/actions/workflows/ci.yml/badge.svg)](https://github.com/Dr-yato/sarfar/actions/workflows/ci.yml)

**SARFAR is a programming language for business software that AI agents write and people have to trust: SaaS back ends, ERP and finance, automation, and agent tools. A wrong program stops, with an error an agent can fix, instead of quietly returning a wrong answer.**

> **Status: v0.91.1 prototype.** SARFAR programs are lexed, parsed, type-checked, move- and borrow-checked, and then run by an **interpreter**. SARFAR does **not** compile to native code. There is no LLVM backend. A worker process bounds a program's memory and time, and under `--strict` on 64-bit Linux the kernel keeps it to the files and databases it was granted; on macOS and Windows only the interpreter's capability checks do. The [benchmarks](docs/benchmarks.md) measure the interpreter against optimized Rust and Python, not native SARFAR code. Written in Rust.

`.sfr` files · CLI `sarfar` · compiler library `sarfarc` · license MIT OR Apache-2.0 · 2941 tests passing

## What SARFAR is built to be

More and more business code is written by AI agents and reviewed by people who cannot read every line. Most languages were designed before that. SARFAR is designed for it, around three goals. The table says how far each one is today.

| Goal | What it means | Today |
| --- | --- | --- |
| **Secure** | A person writes the rules, and code an agent writes cannot get around them. A program reaches only what it was granted, secrets do not end up in logs, and no program takes the machine down | Built: contracts, ownership, capabilities, secret values, strict typed JSON, an audit log, a worker process with hard limits, approval by a person, and on Linux a sandbox |
| **Made for agents** | An agent can find out what a program offers, call it with typed data, and repair its own mistakes | Built: errors with stable ids and a fix to paste, JSON output, an MCP server, a language server, and `@entry` functions a host calls with JSON |
| **Fast** | Business services and data jobs run at native speed | **Not reached.** Programs run in an interpreter. On the eight programs of the benchmark suite v0.89 is faster than Python on five, level with it on three, and 2.2 to 35 times slower than optimized Rust ([measured](docs/benchmarks.md#results), from `bench/results/2026-12-29-856fccc.json`). Native code comes after |

What a business needs is part of the language, not an afterthought: exact decimals, money with its currency, dates with named conventions, typed documents, and rules written next to the code. Of what a SaaS back end also needs, an HTTP server for a program's entries is built (`sarfar serve`), and so is access to PostgreSQL with typed rows and transactions.

## Why

A person writes the rules of a business: who may see what, which state may follow which, that totals add up and a cent is never lost. An agent writes the code that has to keep them. In mainstream languages the code can break those rules without a sound. SARFAR turns each of the failures below into a compile error or a stop. The examples come mostly from finance, the field measured so far.

| What goes wrong elsewhere | What SARFAR does | Since |
| --- | --- | --- |
| Binary floats: `0.1 + 0.2` is not `0.3`, and cents drift | `decimal` is exact base 10 with up to 18 places, and `money` is built on it. `0.1d + 0.2d == 0.3d` | v0.30, v0.46 |
| Silent rounding: a tax or a share is rounded by a default nobody chose | `money * decimal` does not compile (`SFR-E0097`). Every rounding is a named `Rounding`, every left-over cent a named `Leftover`. Decimal `/` is exact or names its rounding (`SFR-E0099`) | v0.70, v0.71 |
| Mixed currencies: euros added to dollars | Adding or comparing two currencies stops the program (`SFR-E0070`). `money[EUR]` puts the currency in the type, so two currencies in one place is a compile error (`SFR-E0107`), and a dollar amount entering a `money[EUR]` place stops at that point (`SFR-E0108`) | v0.46, v0.75 |
| An amount finer than the currency's minor unit, such as half a cent | A `money` value cannot hold it. The amount is refused where the data enters (`SFR-E0071`) | v0.46 |
| Hand-rolled date arithmetic: day counts, month ends, off-by-one | A `date` type. A month's end rule and a day-count convention (30E/360, Bond Basis, SIA 30/360 US, Actual) are named in the call. There is no clock | v0.73 |
| Account numbers in logs: an agent prints a value to debug, or builds an error message out of whatever is at hand | A person declares `account: secret[string]`. Showing it in `echo`, interpolation, a file, or a message does not compile (`SFR-E0117`); `mask` and `redact` show it partly or as `<secret>`, and only a file that declares `@allow(reveal)` can take it out | v0.76 |
| JSON at the boundary: an amount passes through a binary float, a misspelt or missing field becomes a default, an unknown field is ignored, a repeated key is settled by the parser | A document is decoded into a declared type, strictly and exactly: `Invoice.from_json(text)` reads amounts from their digits, and an unknown, missing, or repeated field, a value of another kind, an amount finer than a cent or in another currency is an `Err` that names the place. `to_json` writes amounts as strings | v0.77 |
| Data pasted into source text: a host system that wants a rule computed writes its invoice into the program, where an agent makes mistakes and an injection lives | A person marks a function `@entry`; a host calls it with `sarfar call` or the `sarfar_call` tool, passing the arguments as JSON that is decoded into the declared parameter types and checked against `requires` before any of its code runs, never spliced into source. A refused call is the caller's fault (`SFR-E0122`, exit 5), a broken `ensures` the program's | v0.78 |
| A rule the code quietly breaks: parts that do not add up, a balance below zero | A person writes `requires`, `ensures` and `invariant` next to the declaration. A rule that does not hold stops the program (`SFR-E0105`), and the names of built-ins are reserved so code cannot redefine what a rule means | v0.74 |

Contracts are checks made on every run, not proofs. A rule is checked on the paths that run, and the reviewer still has to read what it does not say: [docs/contracts.md](docs/contracts.md) lists that.

## Evidence

The project has measured one field, finance: how well a model writes accounting programs in SARFAR compared with Python and its `decimal` module. Everything on this page comes from five write-ups in [`bench/accounting/`](bench/accounting/): [RESULTS.md](bench/accounting/RESULTS.md), [RESULTS-RERUN.md](bench/accounting/RESULTS-RERUN.md), [RESULTS-ROUND3.md](bench/accounting/RESULTS-ROUND3.md), [RESULTS-ROUND4.md](bench/accounting/RESULTS-ROUND4.md) and [RESULTS-ROUND5.md](bench/accounting/RESULTS-ROUND5.md). Each task was solved 5 times in each language by the same model, with no tools, from a language card, the ticket, the required declarations and two examples. The model got feedback from the two examples only, for at most 5 attempts. Hidden tests judged the result. Models: `claude-sonnet-5-5`, and `claude-haiku-5-5` as a second run. Tasks: 20 in round 1, 10 new ones in round 2, 10 banking tasks in round 3, 10 ERP tasks with JSON in and out in round 4 (Sonnet only), and 10 tasks with a reviewer's rules in round 5, written by the project.

**The latest round found no advantage for contracts.** Round 5 (2026-12-31, SARFAR 0.91.1) gave both languages the same business rules: contracts in SARFAR, equivalent checks that are already called in Python. Tasks, tests and cards were frozen and published before the first run.

| Round 5: 100 runs in each language, Sonnet 5.5 and Haiku 5.5 | Python + checks | SARFAR + contracts |
| --- | --- | --- |
| A wrong business result that nothing stopped | 1 | 3 |
| Every business test correct, first try | 98 | 94 |
| Every business test correct, in the end | 98 | 96 |
| Accepted an amount written as a JSON number, which the ticket forbids | 0 | 100 |
| Accepted any other bad input | 0 | 0 |
| Lines of a program, Sonnet / Haiku | 332 / 358 | 215 / 233 |

Python is ahead on correctness, by a difference that is within chance (p = 0.62 for wrong results), and clearly ahead on JSON numbers, which SARFAR 0.91.1 reads by design. SARFAR's programs are a third shorter and cost about 15% less to write. The rules stopped the same kind of mistake in both languages and missed the same kind. Most of the tasks were too easy to tell the languages apart.

**Python wins on writing the program.** Runs where every hidden test passed on the first try:

| Round, tasks, model | Python | SARFAR (version) |
| --- | --- | --- |
| 1: 20 tasks, Sonnet 5.5, 100 runs | 100 | 60 (0.67) |
| 1: 20 tasks, Haiku 5.5, 100 runs | 100 | 63 (0.67) |
| 2: 10 new tasks, Sonnet 5.5, 50 runs | 49 | 40 (0.70) |
| 2: 10 new tasks, Haiku 5.5, 50 runs | 49 | 37 (0.70) |
| 3: 10 banking tasks, Sonnet 5.5, 50 runs | 50 | 48 (0.74) |
| 3: 10 banking tasks, Haiku 5.5, 50 runs | 50 | 38 (0.74) |
| 4: 10 ERP tasks with JSON in and out, Sonnet 5.5, 50 runs | 49 | 41 (0.78) |
| 5: 10 tasks with a reviewer's rules, Sonnet 5.5, 50 runs (business tests) | 49 | 47 (0.91.1) |
| 5: 10 tasks with a reviewer's rules, Haiku 5.5, 50 runs (business tests) | 49 | 47 (0.91.1) |

In round 1 all 77 failed first attempts in SARFAR were compile errors, and none was a money mistake. Most came from ownership rules, which v0.68, v0.69 and v0.72 then relaxed where they protected nothing. In round 3 Sonnet cost $0.022 per run in Python and $0.029 in SARFAR 0.74. With Haiku, Python is clearly ahead in round 3.

**Wrong results with no error were rare, and SARFAR had more of them.** Runs that ended with a wrong result and no error:

| Round, model, runs | Python | SARFAR (version) |
| --- | --- | --- |
| 1: Sonnet 5.5, 100 runs | 0 | 0 (0.67) |
| 1: Haiku 5.5, 100 runs | 0 | 2 (0.67) |
| 2: Sonnet 5.5, 50 runs | 1 | 4 (0.70) |
| 2: Haiku 5.5, 50 runs | 1 | 3 (0.70) |
| 3: Sonnet 5.5, 50 runs | 0 | 0 (0.74) |
| 3: Haiku 5.5, 50 runs | 0 | 2 (0.74) |
| 4: Sonnet 5.5, 50 runs | 1 | 0 (0.78) |
| 5: Sonnet 5.5, 50 runs (business tests) | 1 | 2 (0.91.1) |
| 5: Haiku 5.5, 50 runs (business tests) | 0 | 1 (0.91.1) |

The write-ups go through each one. In round 2 all of Sonnet's are the same test of one task, and Haiku's three in SARFAR came from a decimal `/` that rounded silently, which v0.71 turned into a compile error. In round 3 both are slips in the logic that no language rule catches.

**SARFAR programs stop on bad data, and most Python programs do not.** Every finished, correct program was run again on its first example with one amount changed (`probe_bad_data.py`, no model calls). Programs that stopped:

| Bad input | Python | SARFAR (version) |
| --- | --- | --- |
| Third decimal (12.905 EUR), round 1, Sonnet's programs | 15 of 100 | 100 of 100 (0.67) |
| Third decimal, round 3 banking tasks, Sonnet's programs | 0 of 50 | 50 of 50 (0.74) |
| One USD amount among EUR, round 1, Sonnet's programs | cannot tell | 24 of 55 (0.67) |
| One USD amount among EUR, round 3 banking tasks | cannot tell | 45 of 45 (0.74) |
| One USD amount among EUR, the 30 earlier tasks | cannot tell | 88 of 94 (0.74) |

A Python `Decimal` carries no currency, so a Python program cannot notice a mixed currency. The six SARFAR misses on the 30 earlier tasks: five are one task where the program never reads the changed amount.

**Round 4: wrong data in a JSON document.** In round 4 each program receives one JSON document and returns one. The 49 Python and 50 SARFAR 0.78 programs that passed every hidden test were run again on a document with one thing wrong (`probe_bad_json.py`, no model calls). A program can stop, return the same result as for the good document, or return a different result with no error:

| One thing wrong in the document | Python: stopped / same / different | SARFAR 0.78: stopped / same / different |
| --- | --- | --- |
| An amount with a third decimal | 30 / 4 / 15 | 50 / 0 / 0 |
| A field the shape does not declare | 0 / 49 / 0 | 50 / 0 / 0 |
| A key written twice with two values | 44 / 0 / 5 | 50 / 0 / 0 |
| An amount as the JSON number 1234567.89 where the shape says a string | 45 / 4 / 0 | 0 / 50 / 0 |
| All 13 kinds together | 479 / 65 / 20 | 450 / 125 / 0 |

No SARFAR program returned a different result for a wrong document; Python programs did 20 times. The Python card for this round tells the model how to validate (`parse_float=Decimal`, repeated keys, a third decimal), and with it Sonnet's Python programs stopped 85% of the cases on their own checks: the gap is much smaller than in round 3. On one kind SARFAR is the less strict language: it reads a JSON number exactly where the shape says a string, and returns the same result, where most Python programs refuse.

**What this does not show.**

- The tasks and the language cards were written by the project. The language changed between rounds in response to round 1, so later rounds are not a blind test of one fixed language.
- Rounds 1 to 5 measured SARFAR 0.67, 0.70, 0.74, 0.78 and 0.91.1. Round 4 ran with Sonnet only, and with a Python card that explains validation; a weaker model, or Python without that advice, was not measured.
- The bad-data probe is not part of the task score: the tickets do not ask for those checks.
- Contracts were first measured in round 5, against Python with the same rules as checks. Python without such checks was not measured, and a small difference would not have been seen.
- Two models, 60 tasks, one benchmark. It does not show that SARFAR is safer on real ledgers.

## An example

[`examples/payment_split.sfr`](examples/payment_split.sfr): an invoice with VAT, paid in three instalments. The rule under `instalments` was written by a person.

```sfr
gross(net: money[EUR], vat: decimal) -> money[EUR] {
    return net + mul(net, vat, Rounding.HalfUp)
}

instalments(total: money[EUR], count: int) -> [money[EUR]]
    requires count > 0
    ensures len(result) == count
    ensures sum(result) == total
{
    return split(total, count, Leftover.First)
}

main {
    net := money(1234.50d, "EUR")
    total := gross(net, 0.19d)
    echo("net {net}, with VAT {total}")
    parts := instalments(total, 3)
    for i, part in &parts {
        echo("instalment {i + 1}: {part}")
    }
}
```

```console
$ sarfar run examples/payment_split.sfr
net EUR 1234.50, with VAT EUR 1469.06
instalment 1: EUR 489.70
instalment 2: EUR 489.68
instalment 3: EUR 489.68
```

The same program with one mistake: [`examples/errors/payment-split-broken.sfr`](examples/errors/payment-split-broken.sfr) rounds every part on its own (`each := div(total, count, Rounding.HalfUp)` and `return [each, each, each]`). The parts add up to a cent too much, and the program stops at the `return`, before the caller gets the wrong figures:

```console
$ sarfar run examples/errors/payment-split-broken.sfr
net EUR 1234.50, with VAT EUR 1469.06
error[SFR-E0105]: contract broken: `instalments` returned a value that does not meet `ensures sum(result) == total` (line 13): result = [EUR 489.69, EUR 489.69, EUR 489.69], total = EUR 1469.06
  --> examples/errors/payment-split-broken.sfr:16:5
   |
16 |     return [each, each, each]
   |     ^^^^^^^^^^^^^^^^^^^^^^^^^
   |
   = suggested fix: Change the body of `instalments` so that `sum(result) == total` holds for the value returned here. The rule is part of the declaration: do not change it to make the body pass.
   = docs: docs/diagnostics.md#sfr-e0105
```

## The safety model

| Property | How it works | Read more |
| --- | --- | --- |
| Exact decimal and money | `decimal` and `money` are exact, checked, and never floats | [decimals](docs/tour.md#decimals-exact-money), [money](docs/tour.md#money-with-currencies) |
| Currency in the type | `money[EUR]` is always euros. Plain `money` is checked where it enters a `money[EUR]` place | [the currency in the type](docs/tour.md#the-currency-in-the-type) |
| Named rounding | No arithmetic rounds without a `Rounding`; left-over cents go where a `Leftover` says | [rounding](docs/tour.md#money-arithmetic-that-says-how-it-rounds), [division](docs/tour.md#division-says-how-it-rounds) |
| Dates with named conventions | A `date` type, month-end and day-count rules in the call, no clock | [dates](docs/tour.md#dates) |
| Contracts | `requires`, `ensures`, `invariant`: rules a person writes, checked on every run | [contracts](docs/tour.md#contracts), [docs/contracts.md](docs/contracts.md) |
| Checked arithmetic and bounds | Integer overflow, division by zero and an index out of bounds are diagnostics, not wrap-around | [checked arithmetic](docs/tour.md#checked-arithmetic-and-bounds-checks) |
| Ownership | Moves and borrows are checked before the program runs | [ownership](docs/tour.md#ownership-moves-and-clone), [docs/memory-safety.md](docs/memory-safety.md) |
| Secret values | `secret[T]` cannot be shown or written by code whose file does not declare `@allow(reveal)`; diagnostics and reports show `<secret>`. Not information-flow control | [secret values](docs/tour.md#secret-values), [docs/secrets.md](docs/secrets.md) |
| Typed JSON | Data from outside becomes values only through a declared type; nothing is converted, defaulted, rounded, or ignored, an invariant holds for what is decoded, and no code of the program can take the built-ins' names | [typed JSON](docs/tour.md#typed-json), [docs/json.md](docs/json.md) |
| Calling a function | Only a function marked `@entry` can be called; its arguments are data, decoded strictly before it runs, and its result comes back as JSON | [calling a function](docs/tour.md#calling-a-function), [docs/calling.md](docs/calling.md) |
| Limits, strict mode, audit log | Steps, memory, output and source can be limited on every run and call, in a deterministic counted model: a stop is the same on every machine; `--strict` makes every capability declared and every run limited; `--audit` logs every rounding with its exact value | [limits](docs/tour.md#limits-strict-mode-and-the-audit-log), [docs/audit.md](docs/audit.md), [docs/security.md](docs/security.md) |
| Two layers of limits | Under `--strict`, and for every MCP request and editor check, the work is done by a worker process under hard limits on memory, CPU time, elapsed time, and output, which hold whatever the count says; a worker that passes one or crashes is one diagnostic (`SFR-E0112`, `SFR-E0113`), never a dead command or server. A resource and crash boundary | [hard limits](docs/tour.md#hard-limits-and-the-worker-process), [docs/security.md](docs/security.md) |
| A sandbox, on Linux | Under `--strict`, in `sarfar serve`, and in `sarfar mcp`, the kernel (Landlock and seccomp) refuses a program files outside its granted directories, sockets but to its databases, and every other process, also when the interpreter is mistaken. `--sandbox=required` runs nothing without it | [the sandbox](docs/tour.md#the-sandbox), [docs/security.md](docs/security.md) |
| Databases | A program names a database it declares, and the person who runs it says which one that is. SQL is a literal and values go beside it, so no input becomes part of a statement; rows arrive as declared types; a transaction is kept whole or not at all | [databases](docs/tour.md#databases), [docs/databases.md](docs/databases.md) |
| Approval by a person | A step the program marks goes ahead only after a yes that a person gave, with a key the program cannot read, for exactly these facts, this program, and these arguments, and one time | [approvals](docs/tour.md#approval-by-a-person), [docs/approvals.md](docs/approvals.md) |
| Capabilities | A program reads no file, no environment variable, and no database it was not granted, and may declare what it needs | [permissions](docs/tour.md#input-output-and-permissions), [declared capabilities](docs/tour.md#declared-capabilities-allow), [docs/security.md](docs/security.md) |

## For agents

- **Stable diagnostic ids with fixes.** Every error has an `SFR-E` id, a span, the expected and actual types, a suggested fix meant to work when pasted, and a link to [docs/diagnostics.md](docs/diagnostics.md).
- **JSON output.** `--output json` on `check`, `run` and `test` prints the same diagnostics as data.
- **MCP server.** `sarfar mcp` serves check, run, test, format, explain, and read-only navigation tools over stdio, with step, memory, and output limits and no file access unless the call grants it. Every request is done by a worker process of its own under hard limits that the person who starts the server sets and no call can change, so a call that exhausts or crashes its worker is answered with a diagnostic and the server answers the next one. See [docs/mcp.md](docs/mcp.md).
- **Code an agent wrote, run with limits.** `--strict` on `run`, `test`, `check`, and `call` (`"strict": true` on the tools) requires every capability declared and applies default limits; `sarfar check --strict` lists for a reviewer the contracts, the entries, the rounding conventions chosen, and every place money leaves exact arithmetic; `--audit FILE` writes a log of every rounding with its exact value. See [docs/audit.md](docs/audit.md).
- **Calling a rule.** `sarfar call FILE FUNCTION --args JSON`, and the MCP tools `sarfar_call` and `sarfar_entries`, call an `@entry` function with JSON arguments and list what may be called, with JSON Schemas and contracts. See [docs/calling.md](docs/calling.md).
- **Entries over HTTP.** `sarfar serve FILE` answers `POST /call/NAME` as `sarfar call` would, and describes what can be called at `/openapi.json`. An AI agent finds the same functions as MCP tools, at `/mcp` or with `--stdio`: the person who starts the server fixes the program, the grants, and the limits, and nothing the agent sends changes them. See [docs/serving.md](docs/serving.md).
- **Language server.** `sarfar lsp` gives errors as you type, hover, go to definition, completion, references and rename. See [docs/editors.md](docs/editors.md).

Transcripts and details: [docs/agents.md](docs/agents.md).

## Not there yet

- **No native compiler.** `sarfar build` exits with code 2. Programs run in an interpreter.
- **Slow next to compiled code.** On eight small programs the interpreter took 2.2 to 35 times as long as optimized Rust; against Python it was faster on five and level on three (v0.89, one shared machine). See [docs/benchmarks.md](docs/benchmarks.md).
- **The sandbox is Linux's alone, and has edges.** Since v0.88 the kernel keeps a strict run, a call of `sarfar serve`, and a call of `sarfar mcp` to what was granted, on 64-bit Linux (x86-64 and ARM64) and as far as the kernel's version goes; what is missing is said. On macOS and Windows there is none, and a plain `sarfar run` has none unless `--sandbox` asks for it. It is not around the check of the program, it knows ports and not addresses, and it does not hide that a file exists. Run code that is not trusted in a container as well ([docs/security.md](docs/security.md)).
- **The hard limits are not the same everywhere, and not always on.** The kernel enforces the memory limit on Linux only; on macOS and Windows the worker's own allocator does, which does not count the allocator's overhead. They are on under `--strict`, with a `--hard-*` flag, for every MCP request, and in the language server; a plain `sarfar run` has no worker. A stop by a hard limit is not reproducible and loses the worker's results.
- **The counted limits are a model, not a bound.** `--max-steps` and `--max-memory` count interpreter operations and the program's values in a fixed model, so a stop is the same on every machine; the process's real time and memory follow only as far as measured (a step up to about 40 times a normal one, memory up to about twice the limit, the checker up to about 2,600 bytes per byte of source; [docs/security.md](docs/security.md)). The hard limits are what holds when the count is wrong.
- **The audit log is chained, not signed.** Since v0.82 `sarfar audit verify` finds a record that was changed, removed, or moved; whoever can rewrite the whole file can compute the chain again, so its last hash (the seal) must be stored elsewhere, or a key used. Only a run and a call write a log. No network or process access but for a database that was granted.
- **Databases: PostgreSQL, on this machine or through a tunnel.** No TLS, no migrations, no arrays as parameters, no fake database for tests, no grant under `sarfar mcp`, and a new connection for every call of a server ([docs/databases.md](docs/databases.md)).
- **Approvals bind who asks, not who runs.** A program that does not call `require_approval` asks nobody, and whoever starts the program with a key of their own approves for themselves: the key, the database's password, and the server belong to a user the agent is not. One shared key, no signatures, no roles ([docs/approvals.md](docs/approvals.md)).
- **A call is one process, one call**, also over HTTP. No state between calls and no transaction across calls. `sarfar serve` speaks plain HTTP: no TLS, no users, no limit for each client, no keep-alive ([docs/serving.md](docs/serving.md)).
- **Money has limits.** A fixed table of 33 currencies, no exchange-rate source (a conversion takes a rate the program supplies), no money literals. Dates have no clock, times of day, time zones, or business-day calendars.
- **Contracts are run-time checks**, not proofs: no `old(expr)` and no loop invariants.
- **JSON is typed only.** No dynamic JSON value, no renamed keys, no pretty-printed form. An `int` is written as a JSON number, which a consumer that parses floats damages above 2^53. A program reads a document from a file or, since v0.78, all of standard input with `read_input()`.
- **Secret values are not information-flow control.** A `secret[T]` cannot be shown by accident, but a program can compare it with guesses, and its content is plain in the interpreter's memory.

[docs/status.md](docs/status.md) lists every area, what it lacks, and what is planned. [docs/security.md](docs/security.md) lists what is not enforced.

## Install and build from source

You need a Rust toolchain with `cargo`, Rust 1.82 or newer (`rust-version` in `Cargo.toml`, checked by CI).

```sh
git clone https://github.com/Dr-yato/sarfar.git
cd sarfar

cargo build --release          # binary at target/release/sarfar
cargo test                     # run the compiler's test suite
cargo install --path crates/sarfar   # optional: put `sarfar` on your PATH
```

You can also run the CLI without installing it: `cargo run -p sarfar -- run examples/payment_split.sfr`.

`cargo test` tests the compiler itself. `sarfar test <file|dir>` runs the tests written in SARFAR programs (see [Tests](docs/tour.md#tests-sarfar-test)).

GitHub Actions ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)) checks every pull request and every push to `main`: formatting, clippy, the API documentation, the tests on Linux, macOS and Windows, a build with the minimum Rust version, every console transcript in the README and in `docs/`, and the formatting of the examples. Each job runs one step of `scripts/ci.sh`, so the same checks run locally (they need bash and Python 3):

```sh
bash scripts/ci.sh              # every step: fmt, clippy, doc, test, msrv, readme, examples
bash scripts/ci.sh readme       # one step: re-run the transcripts against target/release/sarfar
```

[CONTRIBUTING.md](CONTRIBUTING.md#continuous-integration) describes each step.

## CLI usage

| Command | What it does |
| --- | --- |
| `sarfar run [<file>] [--allow-read[=DIR]] [--allow-write[=DIR]] [--allow-env[=NAMES]] [--output human\|json]` | Type-check, move-check, then interpret. Files and environment variables are off limits unless allowed |
| `sarfar check [<file>] [--output human\|json]` | Parse, type-check, and move-check without running |
| `sarfar test [<file\|dir>] [--filter TEXT] [--skip TEXT]... [--list] [--output human\|json]` | Run the `test "name" { ... }` blocks of a program and report each |
| `sarfar call <file> <function> --args JSON`, `sarfar call <file> --list` | Call an `@entry` function with JSON arguments and print its result as JSON; list the entries ([docs/calling.md](docs/calling.md)) |
| `sarfar serve <file> [--listen ADDR:PORT] [--token-file FILE] [--audit DIR]` | Serve the `@entry` functions over HTTP, each call in a worker process of its own ([docs/serving.md](docs/serving.md)) |
| `--strict`, `--max-steps N`, `--max-memory BYTES`, `--max-output BYTES`, `--audit FILE` on `run`, `test`, `call`; `sarfar audit summarize <log>`, `sarfar audit verify <log>` | Limits, strict mode, and the audit log, the totals of a log, and whether it was changed ([docs/audit.md](docs/audit.md)) |
| `--allow-db-read NAME=URL`, `--allow-db-write NAME=URL` on `run`, `test`, `call`, `serve` | Give the program the PostgreSQL database it calls `NAME` ([docs/databases.md](docs/databases.md)) |
| `--approvals DIR`, `--approval-key-file FILE` on `run`, `call`, `serve`, `mcp`; `sarfar approve <request> --key-file FILE` | Let a person approve the steps for which the program asks, and answer such a question ([docs/approvals.md](docs/approvals.md)) |
| `sarfar fmt <file> [--write \| --check]` | Canonical formatter. Keeps comments and is idempotent |
| `sarfar new <name>`, `sarfar lock` | Create a package, and write its `sarfar.lock` ([docs/packages.md](docs/packages.md)) |
| `sarfar lsp`, `sarfar mcp` | Language server and Model Context Protocol server, over stdio |
| `sarfar --version`, `sarfar --help` | Print the version or usage |
| `sarfar build` | **Not implemented.** Reserved for native compilation; exits with code 2 |

**Exit codes:** `0` success · `1` diagnostics reported, a test failed, or `fmt --check` would change the file · `2` usage error or unimplemented command · `3` I/O error · `4` and `5` for `sarfar call`: an `Err` returned, a call refused. The full table of options is in [docs/cli.md](docs/cli.md).

## Documentation

| Document | Contents |
| --- | --- |
| [docs/tour.md](docs/tour.md) | The language tour: every feature with a program and its real output |
| [docs/status.md](docs/status.md) | What is implemented, what is planned, and the per-version verification transcripts |
| [docs/architecture.md](docs/architecture.md) | Project structure and the compiler pipeline |
| [docs/cli.md](docs/cli.md) | The command line in full |
| [docs/agents.md](docs/agents.md) | JSON diagnostics, the language server, and the MCP server |
| [docs/contracts.md](docs/contracts.md) | Contracts for the reviewer: what a rule can state, rules of accounting, what a reviewer must still read |
| [docs/security.md](docs/security.md) | Security design and current limits, with the measured worst cases of the counted limits |
| [docs/audit.md](docs/audit.md) | Limits, strict mode, the review of `check --strict`, and the audit log: its schema, its hash chain, a worked example, `sarfar audit summarize` and `verify` |
| [docs/secrets.md](docs/secrets.md) | Secret values: the rules, the table of every built-in, what is and is not claimed, how a reviewer uses it |
| [docs/calling.md](docs/calling.md) | Calling a function: `@entry`, `sarfar call`, the arguments and the result, status and exit codes, what is guaranteed, the card for an AI model |
| [docs/serving.md](docs/serving.md) | Serving entries over HTTP: the routes, every status, who may call, the audit logs, what a proxy has to add |
| [docs/databases.md](docs/databases.md) | Databases: the grant and the declaration, literal SQL, how rows become types, errors, transactions, limits, the card for an AI model |
| [docs/approvals.md](docs/approvals.md) | Approval by a person: the call, what a yes is for, who holds the key, `sarfar approve`, tests, the card for an AI model |
| [docs/json.md](docs/json.md) | Typed JSON: how each type is read and written, the strict rules, what a reviewer and a consumer must know, the card for an AI model |
| [docs/grammar.md](docs/grammar.md) | Formal EBNF grammar |
| [docs/types.md](docs/types.md) | Type rules and inference |
| [docs/memory-safety.md](docs/memory-safety.md) | Ownership model, guarantees, and limitations |
| [docs/diagnostics.md](docs/diagnostics.md) | Diagnostic ID registry and JSON schema |
| [docs/packages.md](docs/packages.md) | Packages: `sarfar.toml`, local dependencies, and `sarfar.lock` |
| [docs/mcp.md](docs/mcp.md), [docs/editors.md](docs/editors.md) | Setup of the MCP server and of editors |
| [docs/ai-native.md](docs/ai-native.md) | AI-agent design: protocol, sandboxing (design, not code) |
| [docs/benchmarks.md](docs/benchmarks.md) | The speed benchmark suite, its results, and what they do not mean |
| [bench/accounting/](bench/accounting/) | The accounting benchmark against Python: tasks and the five results files |
| [docs/roadmap.md](docs/roadmap.md) | Phase-by-phase roadmap |

## Roadmap

SARFAR aims to be the best language for one thing: business software that agents write and people have to trust. In order:

1. **Speed.** The first steps are in v0.83, v0.84, and v0.89: variables have fixed places instead of being looked up by name, common groups of operations run in one go, reading takes no copy, limits cost little, and hot loops and functions keep their numbers in registers, measured against Python and Rust on the same programs. Next, more of the same where a measurement shows it is worth it, then native code.
2. **Services.** Serve `@entry` functions over HTTP, with the same typed arguments, rules, limits, and audit log as a call. A first version is built: `sarfar serve`.
3. **Data.** Databases with typed rows and transactions, behind a capability. A first version is built, for PostgreSQL.
4. **Trust.** Approval by a person before an action that matters, and an operating-system sandbox. A first version of approvals is built (`require_approval`), and so is the sandbox, for Linux.

Speed has begun, first versions of services, data, approvals, and the sandbox are built, and none has a date. [docs/roadmap.md](docs/roadmap.md) has the details, version by version, and [docs/status.md](docs/status.md) the summary of phases.

## Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) first. In short: every feature needs tests, `bash scripts/ci.sh` must pass, and no feature or performance claim goes in without evidence.

## License

Dual-licensed under either of

- MIT license ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option. See [LICENSE](LICENSE).
