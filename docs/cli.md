# Command line

| Command | What it does in v0.88 |
| --- | --- |
| `sarfar run [<file>] [--allow-read[=DIR]] [--allow-write[=DIR]] [--allow-env[=NAMES]] [--output human\|json] [-- args...]` | Type-check, move-check, then interpret the program. Output streams as it runs. Files are off limits unless allowed (v0.18), and so are environment variables (v0.67); a program's `@allow` declarations narrow the grant, and one the grant does not cover stops the program before it starts (v0.52). Without a file, inside a package, runs the package's main file (v0.59) |
| `sarfar check [<file>] [--output human\|json]` | Parse, type-check, and move-check without running. A file with `test` blocks and no `main` checks as a test file (v0.47). Checks `@allow` declarations against the file calls and prints each with the flag it needs (v0.52). Without a file, inside a package, checks every file of the package, a file without `main` as a library (v0.59) |
| `sarfar test [<file\|dir>] [--filter TEXT] [--skip TEXT]... [--list] [--timeout-steps N] [--allow-read[=DIR]] [--allow-write[=DIR]] [--allow-env[=NAMES]] [--output human\|json]` | Check the program, then run each `test "name" { ... }` block on its own and report every result (v0.24). A directory runs every test file under it; `--skip` leaves tests out, `--list` only names them, and a test stops after 50,000,000 interpreter steps unless `--timeout-steps` says otherwise (v0.40). Without either, inside a package, runs every test file of the package (v0.59) |
| `sarfar call <file> <function> [--args JSON \| --args-file FILE \| --args-stdin] [--numbers] [--allow-read[=DIR]] [--allow-write[=DIR]] [--allow-env[=NAMES]] [--output human\|json]`, `sarfar call <file> --list` | Call one `@entry` function of the file with its arguments as one JSON object, and print its result as JSON, alone on stdout (v0.78). The arguments are decoded into the parameters' types before any of its code runs; `--numbers` writes decimals and amounts as JSON numbers; `--list` lists the file's entries with their contracts. Exit codes 4 (the function returned an `Err`) and 5 (the call was refused: not an entry, or arguments). See [docs/calling.md](calling.md) |
| `sarfar serve <file> [--listen ADDR:PORT] [--token-file FILE \| --no-token] [--audit DIR] [the grants and limits of `call`]` | Serve the file's `@entry` functions over HTTP (v0.85): `POST /call/NAME` is one call, answered with the report of `sarfar call --output json`; `GET /entries`, `/openapi.json`, and `/health`. The program is checked once, at the start, and every call runs in a worker process of its own. Listens on `127.0.0.1:7370` unless told otherwise, and where other machines reach it only with a token or `--no-token`. Every option, every HTTP status, and what a proxy has to add: [docs/serving.md](serving.md) |
| `--allow-db-read NAME=URL`, `--allow-db-write NAME=URL`, `--db-seconds N`, `--db-plain-host HOST` on `run`, `test`, `call`, and `serve` | The PostgreSQL databases the program may use, by the names it declares (v0.86): `NAME=postgres://USER@HOST/DATABASE?password_file=FILE`. See [docs/databases.md](databases.md) |
| `--approvals DIR --approval-key-file FILE` on `run`, `call`, `serve`, and `mcp` | Let a person approve the steps for which the program calls `require_approval` (v0.87): questions and answers are files in `DIR`, and answers are checked with the key in `FILE`. Both or neither. See [docs/approvals.md](approvals.md) |
| `sarfar approve <request> --key-file FILE [--by NAME] [--valid-for TIME] [--yes \| --deny [--reason TEXT]]` | Show a question that a run wrote, ask on the terminal, and write the answer next to it (v0.87). Runs no program. See [docs/approvals.md](approvals.md) |
| `sarfar fmt <file> [--write \| --check]` | Canonical formatter. Keeps `//` comments and is idempotent |
| `sarfar new <name>` | Create a package: `<name>/main.sfr` and, since v0.59, `<name>/sarfar.toml` |
| `sarfar lock` | Write the package's `sarfar.lock` again, after a dependency changed; `check`, `run`, and `test` write a missing one when they succeed and the package has a dependency (v0.59; since v0.63 only then). See [docs/packages.md](packages.md) |
| `sarfar audit summarize <file>`, `sarfar audit verify <file> [--seal HASH]`, both with `[--audit-key-file FILE] [--output human\|json]` | Add up an audit log that `sarfar run --audit FILE` or `sarfar call --audit FILE` wrote (v0.79); check its hash chain, and that it ends in the seal the run gave (v0.82). `verify` exits with 0 for a log that is intact and complete, 4 for one that is intact as far as it goes, and 1 for one that was altered, has no chain, or was not checked. See [docs/audit.md](audit.md) |
| `sarfar lsp` | Language server for editors: errors as you type, formatting, hover types (v0.21), go to definition, completion, and an outline of the file (v0.39), find references and rename (v0.43), workspace symbols and signature help (v0.57). Setup: [docs/editors.md](editors.md) |
| `sarfar mcp` | Model Context Protocol server for AI agents over stdio, with tools to check, run, test, format, and explain diagnostic ids (v0.44), to list symbols and find the type, declaration, and uses at a position (v0.57), and to call an entry and list the entries (v0.78). Setup: [docs/mcp.md](mcp.md) |
| `sarfar --version` / `sarfar --help` | Print the version (`sarfar 0.88.0`) or usage |
| `sarfar build` | ⛔ **Not implemented yet.** Reserved for native compilation; exits with code 2 |

**Exit codes:** `0` success · `1` diagnostics reported, a test failed, or `fmt --check` would change the file · `2` usage error or unimplemented command · `3` I/O error, or an address `serve` cannot listen on · `4` `call`: the function returned the `Err` of its `Result`; `audit verify`: the log is intact but incomplete · `5` `call`: refused for what the caller passed · `6` the command's worker process was stopped by a hard limit or ended abnormally (`SFR-E0112`, `SFR-E0113`, v0.80) · `7` `run`, `call`: stopped at a step that a person has to approve (`SFR-E0128`, v0.87) · `8` `run`, `call`: a person said no (`SFR-E0129`). `approve` gives `0` when an answer was written and `1` when none was given.

**Serving (v0.85).** `sarfar serve` runs until it is asked to end (Ctrl-C, `SIGTERM`), and then exits with 0. The last line of its start, on standard error, is `sarfar serve: listening on http://ADDR:PORT`, with the port the system chose for `--listen 127.0.0.1:0`. It takes the grants and limits of `call`, which hold for every call, with the defaults of `--strict` and `--hard-output 4M`; `--audit` names a directory, which gets one log for each call.

**Databases (v0.86).** A program that declares `@allow(db_read: "shop")` starts only with `--allow-db-read shop=URL` or `--allow-db-write shop=URL`, and one that declares `db_write` only with the second (`SFR-E0076`, exit code 1). Under `sarfar test` it starts, and the tests that reach the database fail (`SFR-E0126`). A password in the URL, a server that is not on this machine without `--db-plain-host`, and a name granted twice are usage errors, exit code 2, and no message repeats the URL. A password file or variable that cannot be read is `SFR-E0024`, exit code 3. See [docs/databases.md](databases.md).

**Hard limits (v0.80).** `run`, `call`, `check`, `test`, `fmt`, `audit summarize`, and `audit verify` take `--hard-memory BYTES` (at least 128M), `--hard-seconds N` (CPU time), `--hard-wall-seconds N` (elapsed time), and `--hard-output BYTES`. With any of them, and always under `--strict` (which `fmt` and `audit` take for this alone), the command's work is done by a worker process under those limits, and the command itself only passes its output on and reports how the worker ended; its exit code and output are the worker's, byte for byte, when the worker ended by itself. `sarfar mcp` (`--hard-memory`, `--hard-seconds`, `--max-request`, `--max-result`, and `--audit-key-file` for the logs it returns) and `sarfar lsp` (`--hard-memory`, `--hard-seconds`) always work that way. See [docs/security.md](security.md), "Two layers of limits".

**The sandbox (v0.88).** `run`, `call`, `test`, `serve`, and `mcp` take `--sandbox=required|on|off`: on 64-bit Linux the kernel refuses the program what its grants do not need, once it was checked. `on`, what this system has, is the default with `--strict` and for `serve` and `mcp`; what is missing is a line on standard error. `required` runs nothing when something is missing (`SFR-E0132`, exit code 1). Without `--strict` the default is `off`; with `on` or `required` the command then has a worker process too, and writes no `sarfar.lock`. See [docs/security.md](security.md#the-sandbox-v088).

**The audit log's seal (v0.82).** With `--audit FILE`, `run` and `call` print the hash of the log's last record as the last line of standard error, `audit seal: HASH`, or give it as `audit_seal` with `--output json`. Store it away from the log. `--audit-key-file FILE` chains the log with a key. See [docs/audit.md](audit.md), "The hash chain".

**Dependencies under `--strict` (v0.82).** In a package, `run`, `call`, `check`, and `test` with `--strict` refuse dependencies that `sarfar.lock` does not record as they are (`SFR-E0123`), with a file named or without. See [docs/packages.md](packages.md).

A call (v0.78, [docs/calling.md](calling.md)) prints the result alone, as `to_json` writes it:

```console
$ sarfar call examples/calling.sfr vat --args '{"net": {"amount": "100.00", "currency": "EUR"}, "rate": "0.19"}'
{"amount":"19.00","currency":"EUR"}
$ sarfar call examples/calling.sfr vat --args '{"net": {"amount": "100.00", "currency": "EUR"}, "rate": "0.19"}' --numbers
{"amount":19.00,"currency":"EUR"}
```

Since v0.47 an argument that is not valid UTF-8 is a clean error, not a crash (exit 101 before). A path, such as the file to check or the directory of `--allow-read=DIR`, is `SFR-E0024` with exit code 3, also as `--output json`; any other argument is a usage error with exit code 2:

```console
$ sarfar check $'caf\xe9.sfr'
error[SFR-E0024]: cannot read `caf�.sfr`: the path is not valid UTF-8
  --> caf�.sfr:1:1
  |
  = suggested fix: SARFAR reads paths as UTF-8 text. Rename the file or directory to a UTF-8 name.
  = docs: docs/diagnostics.md#sfr-e0024
```
