# Architecture

## Project structure

```
.
├── .gitattributes             every text file checked out with LF line ends, on Windows too (v0.55)
├── .github/workflows/ci.yml   continuous integration: each job runs a step of scripts/ci.sh (v0.48)
├── Cargo.toml                 workspace
├── bench                      benchmark programs: <name>.sfr, rust/<name>.rs, suite.json (sizes and checksums), results/ (v0.49), serve/load.py (`sarfar serve` under load, v0.85), sandbox.py (what the sandbox costs, v0.88)
├── crates
│   ├── sarfar                 CLI binary `sarfar`
│   │   ├── src/main.rs
│   │   ├── src/lsp.rs         `sarfar lsp`, the language server
│   │   ├── src/mcp.rs         `sarfar mcp`, the Model Context Protocol server (v0.44)
│   │   ├── src/protocol.rs    what it shares with `sarfar serve`: revisions, messages, methods, errors (v0.90)
│   │   ├── src/serve.rs       `sarfar serve` (v0.85): the server, its connections, places for calls, and workers kept ready; serve/config.rs (its command line), serve/worker.rs (the workers that check the program and make a call), serve/openapi.rs, serve/mcp.rs (the entries as MCP tools, v0.90)
│   │   ├── src/approve.rs     `sarfar approve` (v0.87), and the flags of approvals
│   │   ├── src/http.rs        reading one HTTP/1.1 request, strictly and within limits, and writing one answer (v0.85)
│   │   ├── src/uri.rs         `file://` URIs to paths and back, for Unix and Windows (v0.55)
│   │   ├── src/strict.rs      the strict first reading of an MCP request: a key written twice refused, the text of `arguments` kept (v0.78)
│   │   ├── src/hard.rs        hard limits and the worker process (v0.80): the limits and how `--strict` derives them, the supervisor that starts a worker, passes its output on within a cap, and watches the clock, every end of a worker as an exit code or `SFR-E0112` / `SFR-E0113`, and the `aborted` record of an audit log
│   │   ├── src/os.rs          what a worker asks of the operating system, and the only `unsafe` code of the CLI (v0.80): `setrlimit`, `alarm`, `prctl` declared by hand, the allocator that counts a worker's heap, and since v0.88 the calls of Landlock and seccomp (`os::walls`)
│   │   ├── src/sandbox.rs     the sandbox (v0.88): `--sandbox`, what a run would need and this system lacks; sandbox/linux.rs, the rules of Landlock and the list of system calls the filter lets through; sandbox/linux/tests.rs tries them from inside
│   │   ├── src/scan.rs        finding a request's `id` and a tool's name in a line of JSON without building it, for the answer to a request whose worker was stopped (v0.80)
│   │   └── tests/cli.rs, tests/lsp.rs, tests/mcp.rs, tests/hard.rs, tests/hard_mcp.rs, tests/hard_lsp.rs (v0.80: each limit hit by a real program), tests/serve.rs (v0.85: a real server and clients over plain sockets), tests/databases.rs (v0.86), tests/approvals.rs (v0.87), tests/sandbox.rs (v0.88)
│   ├── sarfar-bench           `cargo run --release -p sarfar-bench`, the benchmark runner (v0.49); tests/runner.rs, tests/smoke.rs
│   └── sarfarc                compiler library `sarfarc`
│       ├── src
│       │   ├── lib.rs         pipeline: load files → lex → parse → types → moves → interpret (or run the tests)
│       │   ├── testing.rs     the `sarfar test` report, and test runs over a directory (v0.40)
│       │   ├── sources.rs     imports: loading files and mapping errors back to them; a loaded program as text, to load again without its files (`Snapshot`, v0.85)
│       │   ├── paths.rs       resolved paths, without Windows' `\\?\` prefix where the plain path names the same file (v0.55)
│       │   ├── namespaces.rs  import aliases and `pub`: a module's items renamed before any check (v0.53); import lists and re-exports (v0.60)
│       │   ├── capabilities.rs `@allow` declarations: the check against the code, and the grant before a run (v0.52); environment variables (v0.67)
│       │   ├── package.rs     packages: the manifest, dependencies, and the lock (v0.59); package/toml.rs (the TOML subset), package/sha256.rs
│       │   ├── lexer/         tokens (token.rs) and the lexer
│       │   ├── parser/        expressions (mod.rs), literals.rs, items.rs, stmts.rs, values.rs (`if` / `match` as values), let_fix.rs (the fix of a binding written with `=`, v0.81)
│       │   ├── ast.rs
│       │   ├── types/         static type checker: mod.rs, stmts.rs, calls.rs, user_types.rs (structs, enums, match), methods.rs and desugar.rs (impl blocks), traits.rs and lower.rs (traits, bounds, and their lowering to plain calls), trait_objects.rs (`dyn` types, conversions, and calls), patterns.rs (nested, tuple, and since v0.66 struct patterns), closures.rs (function values), method_values.rs (methods as values), bound_methods.rs (bound methods and variant constructors as values, v0.65), loop_vars.rs (fixes for loop variables), generics.rs (inference), values.rs (`if` / `match` as values), constants.rs (constants), sets.rs (sets), money.rs (money), division.rs (decimal division and its fixes, v0.71), dates.rs (dates, v0.73), contracts.rs (contract clauses, reserved function names, v0.74), currency.rs (the currency in the type, v0.75), secrets.rs (secret values: which types hold one, `SFR-E0117`, v0.76), json.rs (typed JSON: the walk of a type into the shapes a call reads or writes, `SFR-E0114`, v0.77), one_field.rs (`Some(d)`, and the names it refuses, v0.81), reborrow.rs (a `&mut` borrow passed on to a built-in, v0.81), option_reads.rs (an `Option` read in place, v0.81)
│       │   ├── check.rs       re-exports the type pass
│       │   ├── ownership/     move and borrow checker: mod.rs, loans.rs, last_use.rs, escapes.rs (call-only parameters, v0.62)
│       │   ├── lend_fix.rs    the fixes of `SFR-E0028` and `SFR-E0030`: a parameter declared as a borrow, tried on the program within a counted budget before it is named, or a `clone` and its line (v0.81)
│       │   ├── declared.rs    a declaration as its line stands, with `mut` added, for fixes (v0.81)
│       │   ├── interpreter/   prototype interpreter: compile.rs (AST to ops, and since v0.83 the place of every variable), ops.rs, mod.rs (VM), slots.rs (where variables live, v0.83), hot.rs (fast paths for common groups of ops, v0.83), reads.rs (loops and built-ins that read a variable where it is, v0.84), flat/ (hot loops and functions in registers, v0.89: build.rs compiles ops, run.rs runs them), memory.rs, value.rs, floats.rs, decimals.rs, sets.rs, money.rs, ranges.rs (range values, v0.58), format.rs (formatting built-ins, v0.61), secrets.rs (`secret`, `reveal`, `mask`, `redact`, and the run-time net for secrets, v0.76), json.rs (the JSON built-ins: trees to values and back, and the invariants of what was decoded, v0.77), budget.rs (the counted memory model and the count, v0.79), record.rs (what each operation may allocate, steps charged before the work, and the audit records of a run, v0.79)
│       │   ├── pretty/        canonical formatter: mod.rs, values.rs (`if` / `match` as values)
│       │   ├── decimal.rs     exact decimal arithmetic (v0.30); exact `div` and `mul` with places, and 256-bit intermediates (v0.71)
│       │   ├── money.rs       the currency table and money arithmetic, split, and allocate (v0.46)
│       │   ├── date.rs        the calendar: dates as ordinals, months, day counts (v0.73)
│       │   ├── currency.rs    the run-time currency checks the type checker asks the interpreter for (v0.75)
│       │   ├── json.rs        typed JSON (v0.77): the shapes a call reads or writes, the strict decoder, and the encoder; json/tests.rs has its unit tests, the round-trip property, and the fuzz run
│       │   ├── db.rs          databases (v0.86): the grants, where a password comes from; db/sql.rs (what the checker reads in an SQL literal), db/wire.rs (PostgreSQL's protocol), db/scram.rs (SCRAM-SHA-256), db/rows.rs (columns to declared types), db/check.rs (every statement read and described by the server and compared with the program, `sarfar db check`, v0.91); types/db.rs checks the calls, interpreter/db.rs runs them and ends transactions
│       │   ├── approvals.rs   approvals by a person (v0.87): requests, how one is shown, answers, and the directory with its key; types/approvals.rs checks the calls, interpreter/approvals.rs asks and goes on or stops
│       │   ├── entry.rs       calling a function (v0.78): the code written for a call of an `@entry` function, its report, what a refusal means, and the JSON Schemas of `sarfar_entries`; types/entry.rs checks the marks
│       │   ├── audit.rs       the audit log (v0.79): its records, the recorder that writes them under their caps, and `sarfar audit summarize`
│       │   ├── chain.rs       the hash chain of an audit log, its seal and key, and `sarfar audit verify` (v0.82)
│       │   ├── exact.rs       exact values of roundings for the audit log, as decimals or fractions, and the scaled sums of `summarize` (v0.79)
│       │   ├── review.rs      the review of `sarfar check --strict` (v0.79): contracts, entries, conventions chosen, `amount` calls, doorways of exact arithmetic, limits
│       │   ├── contracts.rs   what a contract clause reaches: input and output, function values, and the order of constants an invariant reads (v0.74)
│       │   ├── navigation.rs  go to definition, completion, and document symbols for the language server (v0.39)
│       │   ├── navigation/    references.rs: find references and rename (v0.43); symbols.rs, signature.rs, brackets.rs: file and workspace symbols, signature help, and calls still open (v0.57)
│       │   ├── diagnostics.rs
│       │   ├── lines.rs       one line index, where `\n`, `\r\n`, and a lone `\r` each end a line (v0.47)
│       │   └── span.rs
│       └── tests              language.rs, types.rs, ownership.rs, borrows.rs, element_borrows.rs, returned_borrows.rs, local_borrows.rs, regressions.rs, builtins.rs, last_use.rs, stdlib.rs, loops.rs, structs.rs, enums.rs, methods.rs, strings.rs, generics.rs, results.rs, io.rs, maps.rs, imports.rs, expressions.rs, traits.rs, testing.rs, closures.rs, floats.rs, patterns.rs, ranges.rs, trait_defaults.rs, decimals.rs, nested_patterns.rs, tuples.rs, collections.rs, strings2.rs, combinators.rs, constants.rs, tuple_patterns.rs, sets.rs, navigation.rs, testing2.rs, struct_defaults.rs, or_range_at_patterns.rs, references_rename.rs, step_limit.rs, closure_inference.rs, money.rs, line_endings.rs, method_values.rs, mut_map_loops.rs, capabilities.rs, namespaces.rs, namespace_navigation.rs, gap_fixes.rs, trait_objects.rs, symbols.rs, signature_help.rs, range_values.rs, packages.rs, single_imports.rs, single_import_navigation.rs, formatting.rs, mut_captures.rs, gap_fixes2.rs, gap_fixes3.rs, bound_methods.rs, struct_patterns.rs, env.rs, string_values.rs, return_paths.rs, rounding.rs, division.rs (data/: rounding-vectors.txt and limit-vectors.txt, from Python's `decimal`), friction.rs, dates.rs (data/date-vectors.txt, from Python's `datetime`), contracts.rs, currency_types.rs, secrets.rs (v0.76; data/secrets/: the canary corpus, support/canary.rs: the canary scan shared with the CLI, MCP, and LSP tests), json.rs (v0.77; data/json-vectors.txt: documents with what Python's `json` module says of each), entry.rs (calling a function, v0.78), limits.rs, strict.rs, audit.rs, host_memory.rs (Linux: the process's memory against the count, in a child process per kind), review079.rs, review079b.rs, review079c.rs (the three review passes), limits_with_secrets_and_json.rs, limits_with_calls.rs (limits, strict mode, and the audit log, v0.79), first_try.rs (v0.81: every fix pasted back and its result compared), variable_slots.rs (v0.83: output, steps, and counted memory of the cases that numbered variables get wrong easily, as v0.82 had them), databases.rs (v0.86: against the fake server of support/pg.rs, hostile answers included), approvals.rs (v0.87: every way around a question we could think of), databases_check.rs (v0.91: `sarfar db check`, with the same fake server), databases_real.rs (v0.86: against PostgreSQL, when one is named), text_lines.rs and gap_fixes4.rs (v0.92: texts between `"""`, values that nothing uses, and messages for what other languages write)
├── docs                       the language tour (tour.md), status.md, this file, design docs, and verification transcripts
├── examples                   runnable programs
│   ├── billing/                  a whole service on PostgreSQL (v0.92, docs/service.md)
│   ├── payment_split.sfr          the README's example: a payment split with a contract
│   ├── secrets.sfr                totals per customer with masked accounts (v0.76)
│   ├── serving.sfr                a small billing service for `sarfar serve` (v0.85)
│   ├── warehouse.sfr              orders against a stock in PostgreSQL (v0.86); data/warehouse.sql has its tables
│   ├── approval.sfr               a payment that a person approves above a limit (v0.87)
│   ├── calling.sfr                rules a host calls with JSON: VAT and a payment allocation, `@entry` (v0.78)
│   ├── audited_invoice.sfr        an invoice run with `--audit`: the worked example of docs/audit.md (v0.79)
│   ├── json_invoice.sfr           an invoice file in, its totals and the VAT of each rate out, both JSON (v0.77); data/invoice.json and data/invoice-wrong.json are its documents
│   ├── contracts              five benchmark programs with their contracts, and a copy of each with one mistake (v0.74)
│   └── errors                 programs that intentionally fail
├── scripts                    ci.sh (the CI checks, run locally), verify_audit_log.py (checks an audit log without SARFAR, v0.82), compare_runs.py (runs two SARFAR binaries on every program of the repository under many limits and compares each byte, v0.83) with compare-programs/, fuzz_runs.py (the same on random programs, v0.83), check_readme.py (re-runs the console transcripts of the README and of the Markdown files in docs/), readme-files/ (the files they use) (v0.48), json_vectors.py (writes data/json-vectors.txt and compares a binary's `from_json` with Python's `json` module, v0.77), test_databases.sh (starts a PostgreSQL of its own and runs the tests that need one, v0.86)
├── CONTRIBUTING.md
├── LICENSE, LICENSE-MIT, LICENSE-APACHE
└── README.md
```

**Pipeline:** `lexer → parser → AST → static type check → move and borrow check → interpreter`. `check` stops before the interpreter, and `run` only interprets a program that has no diagnostics. The only runtime dependencies are `serde` and `serde_json`, which encode diagnostics. The CLI argument parser is hand-written.
