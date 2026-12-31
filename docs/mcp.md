# MCP server (v0.44)

`sarfar mcp` is a [Model Context Protocol](https://modelcontextprotocol.io/specification) server. An AI agent (Claude Code, Claude Desktop, or any MCP client) starts it as a subprocess and calls its tools to check, run, test, format, and look up SARFAR code, and since v0.57 to find its way around it: a file's symbols, and the type, the definition, and the references of a name. The tools return the same diagnostics as `sarfar check --output json`, so an agent never has to scrape terminal text.

These tools work on source text that the agent sends. To give an agent the functions of a program of yours as tools, without letting it change the program or the grants, start `sarfar serve` (["A server for one program"](#a-server-for-one-program-v090), below).

It speaks MCP's stdio transport only: one JSON-RPC 2.0 message per line on stdin, one per line on stdout, and log lines on stderr. It opens no network port. It exits with status 0 when its stdin is closed, which is how clients stop it.

`sarfar mcp` takes these options, all for the person who starts it: `--audit-key-file FILE` (v0.82), `--approvals DIR` with `--approval-key-file FILE` (v0.87, below), `--sandbox=required|on|off` (v0.88, "Sandbox and limits"), and since v0.80 `--hard-memory BYTES` and `--hard-seconds N`, the memory and CPU time the worker process of each request may take, and `--max-request BYTES` and `--max-result BYTES`, the longest request line read and the largest reply returned ("Workers and hard limits", below). Any other argument is a usage error, exit code 2.

## Register it with a client

Install `sarfar` so the client can find it on `PATH`:

```console
$ cargo install --path crates/sarfar
```

Claude Code:

```console
$ claude mcp add --transport stdio sarfar -- sarfar mcp
$ claude mcp list
```

Add `--scope project` to write it to the project's `.mcp.json` for everyone working on the project, or `--scope user` for all your projects. The `.mcp.json` entry, and the `mcpServers` entry of Claude Desktop's `claude_desktop_config.json`, look like this:

```json
{
  "mcpServers": {
    "sarfar": {
      "command": "sarfar",
      "args": ["mcp"]
    }
  }
}
```

Any other client: run the command `sarfar` with the single argument `mcp` over stdio. It takes no options and no environment, except `SARFAR_RECURSION_LIMIT`, which works as it does for `sarfar run`.

Try it by hand:

```console
$ printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"me","version":"1"}}}' \
  '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"sarfar_run","arguments":{"source":"main {\n    echo(\"hi\")\n}\n"}}}' \
  | sarfar mcp
```

## Protocol revisions

The current MCP revision is **2026-07-28** (checked against the specification at modelcontextprotocol.io in December 2026). It has no handshake: every request carries its revision and the client's capabilities in `_meta`. Earlier revisions open each session with `initialize`. `sarfar mcp` speaks both, as the 2026-07-28 revision allows for a "dual-era" server:

| Revision | How a client uses it |
| --- | --- |
| 2026-07-28 | Each request has `_meta["io.modelcontextprotocol/protocolVersion"]` and `_meta["io.modelcontextprotocol/clientCapabilities"]`. No `initialize`. `server/discover` lists the supported revisions. Results carry `resultType: "complete"` and `_meta["io.modelcontextprotocol/serverInfo"]`; `tools/list` and `server/discover` also carry `ttlMs` (one hour) and `cacheScope: "public"`. |
| 2025-11-25, 2025-06-18, 2025-03-26, 2024-11-05 | `initialize` with that `protocolVersion`, then `notifications/initialized`, then requests without `_meta`. |

`initialize` answers with the revision the client asked for when it is one of the four handshake revisions above. Otherwise, including when a client asks for 2026-07-28, which has no handshake, it answers with 2025-11-25, the newest one, and the client decides whether to go on. A modern request that names a revision the server does not have gets the error `-32022` (`Unsupported protocol version`) with `data.supported` and `data.requested`. `tools/list`, `tools/call`, or `server/discover` with neither `_meta` nor an earlier `initialize` gets `-32602`; `ping` is answered at any time.

Methods: `initialize`, `notifications/initialized`, `ping`, `server/discover`, `tools/list`, and `tools/call`. Other notifications, such as `notifications/cancelled`, are ignored. A JSON-RPC batch (an array of messages, allowed by 2025-03-26) gets an array of replies.

## A server for one program (v0.90)

`sarfar serve FILE` speaks the protocol too, at `POST /mcp` and with `--stdio` over standard input and output ([serving.md](serving.md#for-an-ai-agent-the-entries-as-tools-v090)). Its tools are the `@entry` functions of `FILE`, and the person who starts it decides everything that is an argument of a tool here: the program, the grants, and the limits. It speaks the same revisions, by the same code, with these differences:

| | `sarfar mcp` | `sarfar serve` |
| --- | --- | --- |
| Transport | stdio | stdio, and streamable HTTP with one JSON answer for each message: no event stream, no session |
| Batches (2025-03-26) | Answered with an array | Refused, `-32600` |
| Requests | One after the other | Calls at the same time, `--max-calls` of them |
| `ttlMs`, `cacheScope` | An hour, `public`: the tools change with the binary | Five minutes, `private`: they change with the program, and may need a token |
| The headers of 2026-07-28 (`MCP-Protocol-Version`, `Mcp-Method`, `Mcp-Name`) | None: there is no HTTP | Must be there over HTTP and agree with the body, else `-32020` |
| `id` | Read as a number or a string and written again | Given back as it was written |

## Tools

Every tool except `sarfar_explain` takes the program as text:

| Argument | Type | Meaning |
| --- | --- | --- |
| `source` | string, required | The whole text of a `.sfr` file. |
| `path` | string | A file name for diagnostics to show. Default `<source>`. It is only shown: nothing is read from it. |
| `root` | string | The directory `import`s are resolved against. Imports must stay inside it, after resolving `..` and symbolic links. Without `root`, every import is `SFR-E0051` and no file is read. It must be an existing directory. When it holds a `sarfar.toml`, it is a package (v0.59, below). |

`sarfar_run` and `sarfar_test` also take:

| Argument | Type | Meaning |
| --- | --- | --- |
| `max_steps` | integer, 1 to 1,000,000,000 | Interpreter steps the program, or each test, may take. Default 10,000,000. Past them, the next loop turn or call stops it with `SFR-E0064`. |
| `max_memory` | integer, 1 to 4 GiB | Bytes the program's values, or each test's, may take, as the interpreter counts them (v0.79, `security.md`). Default 268,435,456 (256 MiB). Past them it stops with `SFR-E0109`. |
| `max_output` | integer, 1 to 4 GiB | Bytes the program, or each test, may write with `echo`, `print`, and `write_file` together (v0.79). Default 16,777,216 (16 MiB). A write that would pass them is not made, and it stops with `SFR-E0110`. |
| `strict` | boolean | Strict mode (v0.79), like `--strict`: every capability, `args()` and `read_line()` included, must be declared with `@allow(...)` (`SFR-E0075`), and since v0.82, when `root` is a package, its dependencies must be the ones its `sarfar.lock` records (`SFR-E0123`). `sarfar_check` takes it too. Default `false`. |
| `max_source` | integer, 1 to 4 GiB | The bytes of source the program and its imports may have together, like `--max-source` (v0.79, second review). Default 1,048,576 (1 MiB) under `strict`, 16,777,216 (16 MiB) without (third review; before, it took `strict` and there was no limit without); more is `SFR-E0046`, before the source is lexed. `sarfar_check` takes it too. |
| `allow_read` | `true`, or a list of directories | Let `read_file` open files: `true` for any path, like `sarfar run --allow-read`; each directory for paths under it, like `--allow-read=DIR`. Default: none. |
| `allow_write` | `true`, or a list of directories | The same for `write_file`, like `--allow-write[=DIR]`. Default: none. |
| `allow_env` | `true`, or a list of names | Let `env` read the server's environment variables (v0.67): `true` for every variable, like `sarfar run --allow-env`; a list for those names, like `--allow-env=HOME,PATH`. On Windows a name matches without regard to case, as Windows looks variables up. Default: none, and a call of `env` stops the program with `SFR-E0094`. A name that is empty or holds `=` is a bad argument. |

`sarfar_test` also takes `filter`, a string: only the tests whose name contains it run, like `sarfar test --filter`.

`sarfar_run` also takes `input` and `args` (v0.78): the program's standard input as a string, and what `args()` returns as a list of strings. Together they take at most 64 MiB (v0.79: more is a bad argument), and what the program reads of them counts against `max_memory` like a file `read_file` reads.

`sarfar_call` (v0.78) takes the arguments of `sarfar_run` but `input` and `args`, its limits, `strict`, and `audit` included (v0.79: the decode of the arguments and the encode of the result count against the limits, a limit met there is `failed`, not `refused`, and the log's header names the function and hashes the arguments, never holding them), and:

| Argument | Type | Meaning |
| --- | --- | --- |
| `function` | string, required | The name of an `@entry` function of `source` (`calling.md`). A function of a file it imports, a method, or a function without the mark is `SFR-E0121`. |
| `arguments` | object, string, or `null` | One key for each parameter, each value as `from_json` reads its type, but a `decimal` and the amount of a `money` only as a string, `"19.99"`, unless `numbers` is `true`: a JSON number is `SFR-E0122` (`calling.md`, "A decimal is a string, not a number"; proposed after v0.91.1, not released). An object reaches SARFAR's strict reader as the exact text the client sent (v0.78), so every digit of every number is kept; a string is the JSON text of the object, read the same way, and the route for arguments that nest deeper than the 128 levels a request may have. `null`, or no `arguments`, is `{}`. Passed to the program as data, never spliced into source. |
| `numbers` | boolean | This host speaks JSON numbers: take decimals and amounts of `arguments` as numbers too, and write those of the result as numbers (`to_json_numbers`). Only for a host that keeps every digit. Default `false`. The schemas of `sarfar_entries` are those of a call without it. |

`sarfar_run` also takes `audit` (v0.79), `false`, `true`, or `"text"`: `true` returns the run's audit log in the result, as `audit`, an array of the records `sarfar run --audit FILE` would write, one per rounding, split, allocation, conversion, capability use, and failed contract, then a pass count per clause and the totals (`audit.md`). It is never written to a file. Since v0.82 each record has its `hash`, and the result has `audit_seal`, the last one, which the host stores away from the log. `"text"` (v0.82) returns the log as `audit_text`, one string, instead of `audit`: the exact bytes of the file, which stored as they are pass `sarfar audit verify FILE --seal HASH`. The objects of `audit` hold the same values, but a hash is over the bytes of a line, and JSON does not promise the order of an object's fields, so they cannot be verified. `audit_max_records`, 1 to 1,000,000 (default 100,000), caps the event records, and needs `audit`; `audit_max_bytes`, 1 to 4 GiB (default 4 MiB, smaller than the 64 MiB of `sarfar run`, since the third review: a result holds every record in memory), caps their bytes as a file would hold them, so the records the result returns stay bounded too, and needs `audit` (v0.79); past either cap the log ends in a `truncated` record, or under `strict` the program stops with `SFR-E0111` and the result still returns the records written before the stop, the `truncated` record, and `end` (third review: it returned none). The records are in `structuredContent` only; the text block says how many there are instead of repeating them (third review: they were returned twice, 107 MB for a program of 786 bytes). Files in the records are named relative to `root`, never by their host path.

The navigation tools (v0.57: `sarfar_symbols`, `sarfar_type_at`, `sarfar_definition`, `sarfar_references`) also take:

| Argument | Type | Meaning |
| --- | --- | --- |
| `files` | object of strings | Other files of the program, as the agent has them, unsaved: each key a path relative to `root`, each value the file's text. An import of one of them reads this text instead of the disk, as the language server reads an editor's open buffers, and the file need not exist yet. Each path must stay inside `root` after resolving `..` and symbolic links (an absolute path, `../x.sfr`, or a link out of `root` is a bad argument), and `files` needs `root`. |
| `line`, `column` | integers from 1, required (not for `sarfar_symbols`) | The position in `source`: 1-based, with columns counting Unicode scalars, exactly as diagnostic spans count them. Not 0-based, and not UTF-16, as the language server's positions are. |

`sarfar_references` also takes `include_declaration`, a boolean, default `true`: list the declaration with the uses.

Unknown arguments are refused, so a misspelled grant does not pass silently.

A program that declares capabilities with `@allow(...)` (v0.52, see `security.md`) is compared with the grant before it runs, by `sarfar_run` and `sarfar_test` as by `sarfar run`: a declaration the call's `allow_read`, `allow_write`, or (v0.67) `allow_env` does not cover is `SFR-E0076`, nothing runs, and the fix names the argument, such as `"allow_read": ["data"]` or `"allow_env": ["HOME"]`. A declared directory is found under `root`, so a program that declares one needs `root`; a bare `@allow(read)` does not. A grant wider than the declarations is narrowed to them. `sarfar_check` lists the declarations under `capabilities`, so an agent can read what a program asks for, and ask the person for exactly that, before running it (since v0.76 an `@allow(reveal)` is listed too, with `kind` `reveal`: it needs no argument of the call, and says that the program may show secret values; see `secrets.md`):

```json
"capabilities": [
  { "kind": "read", "dir": "data/", "path": "/work/data", "file": "/work/tool.sfr", "span": { "...": "..." } }
]
```

`path` is `dir` under `root`, written relative to `root` (v0.54), or `null` without `root` or for a bare declaration. An `@allow(env: "HOME")` declaration (v0.67) is listed as `{ "kind": "env", "dir": null, "path": null, "name": "HOME", ... }`; `name` is left out for a bare `@allow(env)` and for `read` and `write`. An `@allow(db_read: "shop")` or `@allow(db_write: "shop")` (v0.86) is listed with its `name` too.

**Databases (v0.86).** No tool takes a grant of a database: with one, an agent would choose what the server's machine connects to, and as whom. `sarfar_run` and `sarfar_call` refuse a program that declares one, `SFR-E0076`, and the fix names the `sarfar run` flag for a person to use. `sarfar_check` checks it like any other, and with `strict` lists every statement. `sarfar_test` runs its tests, and one that reaches the database fails with `SFR-E0126`. See `databases.md`.

**Approvals (v0.87).** A program that reaches `require_approval` stops there: `sarfar_run` gives exit code 7, `sarfar_call` also `status` `needs_approval`, with `SFR-E0128`, and `approval` holds the `digest` of the question and the `request`, its exact text, for the agent to show to the person. No tool can approve, and none takes a directory or a key: the person who starts the server gives them, `sarfar mcp --approvals DIR --approval-key-file FILE`, answers with `sarfar approve`, and the agent makes the same call again. After a no the exit code is 8 (`denied`, `SFR-E0129`). The key and the directory are withheld from every program of every request, whatever the call grants. Since the agent also sends the program, and can send one that does not ask, this shows a person a question and does not guard anything by itself; a server the agent can only call does (`sarfar serve`, `approvals.md`).

**Paths relative to `root` (v0.54).** A client is not shown where `root` is on the server's disk: `capabilities[].path`, and the message and fix of `SFR-E0076` from `sarfar_run` and `sarfar_test`, write a declared directory relative to `root` (`data`, or `.` for `root` itself), never as the absolute path `root` resolves to. To match, when the call names `root`, a relative directory in `allow_read` or `allow_write` is relative to `root`, and so is a relative path in the program's own `read_file` and `write_file`. So the fix works when it is pasted, wherever the server was started: the grant, the declaration, and the program's reads all start from `root`. Only where a relative path starts changes. The grant is still checked on the path after `..` and links are resolved, so a program cannot reach past what the call granted. A declared directory that leads out of `root` through a symbolic link is refused without saying where the link leads. The CLI is unchanged: `sarfar check` and `sarfar run` show paths from where the command runs. A program that declares nothing gets the same result as before v0.52, without the field.

**Packages (v0.59).** When `root` holds a `sarfar.toml`, `sarfar_check`, `sarfar_run`, and `sarfar_test` read it, as `sarfar check` does in a package (`packages.md`): `import "geo:shapes.sfr"` reads the dependency `geo` the manifest declares, a manifest problem is `SFR-E0083`, and a dependency that cannot be used is `SFR-E0084`. Nothing outside `root` is read, so a dependency whose path leads out of `root` (a sibling, `../geo`) is refused with `SFR-E0084`, whose fix says to put it inside the package (`vendor/geo`) or use the CLI; the manifest is named relative to `root`. The server never writes `sarfar.lock`: when it is missing, or a dependency changed since it was written, the result has a `lock` field, `{"status": "missing" | "stale", "file": "sarfar.lock", "message": "..."}`, whose message says to run `sarfar lock` in the package. It is left out when the lock is current and outside a package, and, since v0.63, when the package has no dependency, so nothing to lock, as for the CLI; it never makes `isError` true. The tools still take one file as `source`; checking or testing every file of a package is the CLI's (`sarfar check`, `sarfar test` without a file).

**Data for a program (v0.77).** A program run by `sarfar_test` gets no standard input and no arguments: `read_line()` is `Option.None` at once and `args()` is empty. Since v0.78 `sarfar_run` takes `input`, a string that is the program's standard input (`read_line()` reads it line by line, `read_input()` whole), and `args`, a list of strings that `args()` returns; both are data, never source, and both default to nothing. A rule a host calls is better an `@entry` function, called with `sarfar_call` (below), whose arguments are decoded into its declared types before it runs. A program also reads its data with `read_file`, under `root` and `allow_read`: with `"root": "/work"` and `"allow_read": ["data"]`, `read_file("data/invoice.json")` reads `/work/data/invoice.json`, and `Invoice.from_json(text)` decodes it (`json.md`). A document can also be a string literal in `source`, with `"`, `{`, and `}` escaped. `sarfar_check` reports the JSON diagnostics (`SFR-E0114`, and `SFR-E0048` for a `from_json` that names no type) like any other.

| Tool | Does | Structured result |
| --- | --- | --- |
| `sarfar_check` | Parse, type-check, and ownership-check, and check `@allow(...)` declarations against the file calls (v0.52, `SFR-E0075`), as `sarfar check` does; with `"strict": true` (v0.79), as `sarfar check --strict` does, and a program that checks gets a `review`: every contract and its clauses, every `Rounding`, `Leftover`, `MonthEnd`, and `DayCount` chosen, every `amount` call, and the limits of a strict run with the server's defaults, the hard limits of its worker among them (`audit.md`). Nothing runs. Since v0.47 a source with `test` blocks and no `main` is a test file and checks without `SFR-E0013`, as for `sarfar check`; since v0.64 so is a library, a source with a `pub` item and no `main`. A tuple `match` that misses a case (`SFR-E0044`) has the case in `missing_case` (v0.64), and still in `actual_type`. | `{ok, stdout, diagnostics}`, exactly what `sarfar check --output json` prints (`stdout` is always empty), and `capabilities` when the program declares any: the access it expects, each with the directory a grant must cover (see below). |
| `sarfar_run` | Check, then run `main` in the interpreter. A test file without `main` is `SFR-E0013`, whose fix (v0.47) points at the `sarfar_test` tool. | `{ok, exit_code, stdout, diagnostics}`, and `audit` with `"audit": true` (v0.79). `exit_code` is the one `sarfar run` would exit with: 0, or 1 for any diagnostic. `stdout` keeps the output written before a run-time error. |
| `sarfar_test` | Check without requiring `main`, then run each `test` block on its own, as `sarfar test` does. | The report of `sarfar test --output json` for one file: `{ok, status, diagnostics, tests, passed, failed, filtered_out, skipped}`, each test with `{name, ok, stdout, diagnostics}`, and `stdout_cut`, the bytes the test printed, when `stdout` keeps only part of them: at most 64 KiB of each test's output and 4 MiB of all of them are kept (third review: a file of 600 tests printing 1 MB each took the server down). `status` (v0.54) is `ran`, `does_not_check`, or `does_not_start` when the program checked but a capability it declares was not granted (`SFR-E0076`); no test ran unless it is `ran`. There is no `skip` argument, so `skipped` is 0. |
| `sarfar_fmt` | Print the program in canonical form, as `sarfar fmt` does. Only parsing must succeed. It writes nothing; it also takes `root`, but reads no imports. A source of more than 16 MiB, or one whose formatted text would pass four times its size and 16 MiB besides, is `SFR-E0046` (third review). | `{ok, changed, formatted, diagnostics}`. `formatted` is `null` when the source does not parse. |
| `sarfar_call` (v0.78) | Check, then call one `@entry` function with `arguments`, as `sarfar call` does (`calling.md`): the arguments are decoded into the parameters' types and the `requires` clauses checked before the body runs. The program gets no standard input. | `{ok, status, exit_code, function, result, stdout, diagnostics}`, `result` the exact text `to_json` wrote (v0.78), fields in declared order, not a value read back: `status` is `returned`, `returned_err`, `refused` (`SFR-E0121`, `SFR-E0122`: the caller's fault), `failed` (the program's), `does_not_check`, or `does_not_start`; `exit_code` the one `sarfar call` would exit with (0, 4, 5, or 1); `result` the result as JSON, `null` when the call did not return; `capabilities` and `lock` as for `sarfar_run`. `isError` is false for `returned` and `returned_err`. |
| `sarfar_entries` (v0.78) | List the `@entry` functions of the source, the ones `sarfar_call` may call. Read-only. | `{ok, entries, diagnostics}`, each entry `{name, signature, file, span, parameters, result, returns_result, contracts}`; each parameter `{name, type, required, lent, schema}`, `schema` a JSON Schema (2020-12) of the value made from the table the decoder reads by; `result` `{type, schema}` or `null`; `contracts` the `requires` and `ensures` clauses as text. When the program does not check, `ok` is false, `entries` empty, and `diagnostics` says why. |
| `sarfar_explain` | Return the entry for a diagnostic id from `docs/diagnostics.md`, which is built into the binary. Takes only `id`, such as `SFR-E0008` (case and surrounding spaces do not matter). | `{id, title, markdown, docs}`. |
| `sarfar_symbols` (v0.57) | List the source's declarations, as an editor's outline: functions, structs, enums, traits, `impl` blocks, constants, `main`, and tests, with their fields, variants, and methods. Only parsing must succeed (since v0.64 a mistake the parser reports in code it read whole, such as an open range as a value, `SFR-E0082`, still lists the symbols, with that diagnostic, `ok` `true`); an import that fails leaves the rest listed, and since v0.63 `diagnostics` says why, as the position tools do: a dependency outside `root` is `SFR-E0084`. An import with an alias is a `module` symbol that lists the `pub` items it reaches when the program loads. | `{ok, symbols, diagnostics}`, each symbol `{name, kind, signature, file, span, name_span, children}`, and since v0.74 `contracts` when the declaration has a contract: the clauses as SARFAR writes them (`requires n > 0`, `ensures sum(result) == total`, or a struct's `invariant debit >= 0`), a declaration's own (a method of an `impl` does not repeat what its trait's method lists). An agent asked to write a function's body reads there what the body must keep; a body that breaks a clause stops with `SFR-E0105` under `sarfar_run` and `sarfar_test`. `kind` is `function`, `method`, `struct`, `field`, `enum`, `variant`, `trait`, `impl`, `main`, `test`, `constant`, or `module`; `signature` is the head of the declaration as SARFAR writes it (`area(s: &Shape) -> float`, `x: int`, `const LIMIT: int`; see `editors.md`). `ok` is `false`, with the syntax errors in `diagnostics`, when the source does not parse. When it parses, `ok` is `true` and `isError` is `false` even when an import cannot be loaded: the file's own symbols are all there, with that import's diagnostic (v0.63; before, `diagnostics` was empty). |
| `sarfar_type_at` (v0.57) | The type of the innermost expression at `line` and `column`, as an editor's hover shows it. Works in a program with type errors, as long as every file parses. | `{found, type, span, diagnostics}`: the type as SARFAR writes it (`[int]`, `Option[Point]`) and the span of the expression, or `found: false` and `null`s. |
| `sarfar_definition` (v0.57) | Where the name at `line` and `column` is declared, by the language server's go to definition (`editors.md`): a function, type, field, variant, method, constant, local, or parameter, in the source or a file it imports. The prelude and the built-ins have no file, so they are not found. | `{found, definition, diagnostics}`, `definition` a `{file, span}` or `null`. |
| `sarfar_references` (v0.57) | Every use of what the name at `line` and `column` declares, by the language server's find references: in the source, the files it imports, and the programs of the `files` that contain the declaration's file. Comments and the text of strings are never matches. | `{references, diagnostics}`, each reference a `{file, span}`: the source's first, then the other files by their absolute path, by position in each. |

`tools/list` gives each tool a JSON Schema (2020-12) `inputSchema` and `outputSchema`, a `title`, and `annotations`: `sarfar_check`, `sarfar_fmt`, `sarfar_explain`, `sarfar_entries`, and the four navigation tools are read-only; `sarfar_run`, `sarfar_test`, and `sarfar_call` run code that may write files when the call allows it. None reaches the network (`openWorldHint: false`). Diagnostics have the shape described in `diagnostics.md`.

Each result has `structuredContent` and, for clients older than 2025-06-18, one text block holding the same JSON (a bad argument, below, has only the text), except that the text block of `sarfar_run` with `audit` gives `"audit"` as the number of records, `"8 records, in structuredContent"`, not the records.

**Navigation results (v0.57).** Spans are 1-based, with columns in Unicode scalars and an exclusive end, as in diagnostics. A `file` is `path` (default `<source>`) for the source, and a file under `root` is written relative to `root` (`lib/util.sfr`, with the platform's separator), as v0.54 writes paths under `root`, so a client is not told where `root` is on the server's disk. Nothing found (no name there, a keyword, a built-in) is not an error: `found` is `false`, or `references` is empty, and `isError` is `false`. When nothing was found because the program could not be read, a syntax error in any of its files or an import that failed, `diagnostics` holds why and `isError` is `true`. Type errors do not stop the navigation tools.

## Errors

Code with problems is a successful call: the result has `isError: true` and the diagnostics in `structuredContent`, so the model sees them and can fix the code. That covers diagnostics from any phase, a failed test, a run-time error, and the step limit. A bad argument (a missing `source`, a `max_steps` of 0, a `root` that is not a directory, an unknown argument or diagnostic id) is also a result with `isError: true`, with one text block that names the argument and no structured content, as MCP asks for input-validation errors.

JSON-RPC errors are for the protocol itself:

| Code | When |
| --- | --- |
| `-32700` | A line that is not JSON. The reply's `id` is `null`, and the server reads on. |
| `-32600` | Not a JSON-RPC 2.0 request: not an object, `jsonrpc` not `"2.0"`, no string `method`, an `id` that is `null` or not a string or number, or an empty batch. Since v0.80 also a request line longer than the request cap (128 MiB, `--max-request`), which is not read: the reply's `id` is `null` and its message gives the line's length and the cap. |
| `-32601` | An unknown method. |
| `-32602` | Bad `params`: not an object, `initialize` without `protocolVersion`, `tools/call` without a `name` or with `arguments` that are not an object, an unknown tool, a `tools/list` cursor, a modern request without client capabilities, or a request with no revision before `initialize`. |
| `-32022` | A modern request names a revision the server does not have. |
| `-32603` | The compiler itself failed (a bug in SARFAR). The server logs it to stderr and keeps serving. Since v0.80 also a request that is no tool call (`ping`, `tools/list`, `initialize`) whose worker process was stopped or ended abnormally: the message is the diagnostic's, and `data` holds `{"diagnostic": "SFR-E0112" or "SFR-E0113", "suggested_fix"}`. A tool call whose worker was stopped is not an error but a tool result with that diagnostic (below). |

## Sandbox and limits

- **Only the protocol on stdout.** A run's output is always collected, never streamed, so nothing a program prints can reach the protocol stream, and the program reads none of the server's standard input: its input is the `input` argument of `sarfar_run` (v0.78), or nothing, and `args()` is the `args` argument, or empty.
- **No files but the ones the call names.** The tools take source text and do not read `path`. Imports are read only under `root`, from disk: unlike the language server (v0.47), the server holds no editor buffers. The navigation tools' `files` (v0.57) are texts the call passes, not files the server opens, and their paths must be inside `root` all the same. The programs of those files, which `sarfar_references` searches, read their imports from the file's own directory and only under it, as `sarfar run` would, so they cannot reach outside `root` either. `read_file` and `write_file` return `Result.Err("permission denied: ...")` unless `allow_read` or `allow_write` grants the path (since v0.47 the message names that argument, as in ``needs the `allow_read` argument of the tool call``, not the CLI's `--allow-read`; since v0.59, when the argument was given as a list that does not cover the path, ``is outside the directories the `allow_read` argument of the tool call grants (`data`)``, with the directories relative to `root`; the same text reaches `SFR-E0050` when a `?` in `main` meets it), under the same rules as `sarfar run --allow-read` and `--allow-write` (see `security.md`): directories are resolved, links cannot lead out of them, writes never follow links, and only regular files of at most 64 MiB are read. A program's `@allow` declarations (v0.52) can only narrow a grant, never widen it, and when a declaration is not granted, `SFR-E0076`'s fix names the `allow_read` or `allow_write` argument to pass, never the CLI's flag. A relative `root` is relative to the directory the client started the server in. In a call with `root`, relative grants and the program's own relative paths in `read_file` and `write_file` are relative to `root` (v0.54); in a call without `root`, both are relative to the server's directory, as before. Absolute paths avoid the question.
- **The server's environment stays with the server (v0.67).** The server runs with the environment of whoever started it, which often holds credentials. A program reads none of it unless the call passes `allow_env`: without it, `env` stops the program with `SFR-E0094` before the variable is read, and the message and fix name the `allow_env` argument (``needs the `allow_env` argument of the tool call``, fix `"allow_env": ["HOME"]`), never the CLI's `--allow-env`. With a list, only those names; with `true`, every variable. A granted value is plain text: the program may print it, so it can reach the tool result and the agent. Grant by name.
- **A step limit.** 10,000,000 interpreter steps by default, at most 1,000,000,000, counted afresh for each test and each call (see `SFR-E0064`); a call's decode of its arguments and encode of its result count too. It is the step limit of `sarfar test` (v0.40), with its default of 50,000,000 replaced: copying a value, and a built-in that builds or reorders one, also count its size. Checking is not counted; it is bounded by the size of the program. `sarfar run` has no step limit.
- **A memory and an output limit (v0.79).** 256 MiB of values as the interpreter counts them (`SFR-E0109`) and 16 MiB of output and files written (`SFR-E0110`) by default, each at most 4 GiB, counted afresh for each test. Memory is counted in a fixed model, not read from the operating system, so a program stops at the same operation wherever the server runs (`security.md`).
- **Output is cut at 64 KiB** per run, and per test, with a last line `[sarfar mcp: output cut after N of M bytes]`.
- **One strict request (v0.78).** A key written twice anywhere in a request, at the level of the tool call (`allow_write`, `max_steps`, `function`) or inside `arguments`, is refused with `-32600` and the request's id, for every tool, before any reader decides which one counts. A request nests at most 128 levels, the JSON-RPC reader's limit; a deeper one is `-32700`, with the request's id when the line can be read.
- **One call at a time.** Requests are answered in order, each one to its end. A `notifications/cancelled` cannot stop a call that has started; the step limit bounds it, and the hard time limit of its worker (below) bounds it whatever the steps cost.
- **A sandbox on Linux (v0.88).** Once a program was checked and before it runs, the kernel refuses its worker every file outside the call's `allow_read` and `allow_write`, every socket, and every other process (`security.md`, "The sandbox"). Nothing in a request changes it. `sarfar mcp --sandbox=required` starts no server where the kernel does not have all of it, `--sandbox=off` does without; by default the server says once, on standard error, what is missing. The server itself, and the reading and checking of a request, are not in it, and on macOS and Windows there is none: there a grant is kept by the interpreter alone. Recursion keeps the interpreter's usual cap of 100,000 calls. Run the server in a container, with a read-only mount and no network, when the code is not trusted (`security.md`, "What is not enforced").
- **The client decides.** Grants are arguments of each call, so they appear in the call a client shows for approval. A program cannot grant itself anything.

**A key for the logs (v0.82).** `sarfar mcp --audit-key-file FILE` chains every audit log the server returns with the key in `FILE` (HMAC-SHA-256, `audit.md`, "The hash chain"), so whoever has the key can tell a log this server made from one the client wrote. Only the operator names the file. No tool returns anything of it: a program cannot read or write it whatever the call grants, and no import is read from it. The server passes the key to its workers through a pipe. A server that cannot read its key does not start (exit 2).

## Workers and hard limits (v0.80)

The counted limits above are the interpreter's, and three reviews showed that a count does not bound a process: each round of fixes held for the programs it was written against, and another program still took gigabytes, or minutes in the checker, and the server down with it without a reply. Since v0.80 the server reads no request itself. Every request line goes, exactly as it came, to a **worker**: the server starts `sarfar` again for the one line, the worker lowers its own limits before it reads the line, reads it (strictly first: a key written twice is refused, v0.78), does what it asks, writes the reply, and ends. The server keeps one bit between requests, whether a client has opened the session with `initialize`. `security.md`, "Two layers of limits", has the whole design and what enforces each limit on each platform.

| Limit | Default | Set by who starts the server |
| --- | --- | --- |
| memory of a request's worker | 4,352 MiB: what a strict run has, 256 MiB + 4 × 256 MiB of values + 3,072 × the 1 MiB of a strict source | `sarfar mcp --hard-memory BYTES`, at least 128M |
| CPU seconds of a request's worker | 120 | `sarfar mcp --hard-seconds N` |
| elapsed seconds of a request's worker | twice the CPU seconds: 240 | follows `--hard-seconds` |
| the largest reply returned | 16 MiB | `sarfar mcp --max-result BYTES` |
| the longest request line read | 128 MiB | `sarfar mcp --max-request BYTES` |

Every worker has the same limits, whatever the request asks for: no argument names a hard limit, and a larger `max_memory` or `max_steps` only moves the counted limit, which then may no longer be the one that is met first. So what a request can cost the machine is decided by the person who starts the server, not by the agent. With the defaults a call's counted limits (10,000,000 steps, 256 MiB) stop a program long before its worker's. On a small machine, start the server with less: `sarfar mcp --hard-memory 1G --hard-seconds 30` is enough for any program an agent writes by hand, and a source too large for it is answered with `SFR-E0112`.

**One number for the size of a request.** `--max-request` bounds the whole line: the `source`, the `arguments` of a `sarfar_call` (at most 64 MiB by their own rule, `calling.md`), the `input` and `args` of a `sarfar_run` (64 MiB together), and what writing them as JSON adds. The default, 128 MiB, admits the largest call the tools accept; the tools' own bounds still apply inside it, and a worker refuses what passes them with the tool's own message. The server holds a line once and builds nothing from it (no parsed form, no copy), so a request costs it its length and no more; the worker, under its hard limits, does the parsing. A longer line is read to its end in small blocks, dropped, and answered with `-32600`.

What a client sees:

- **A worker that passes a limit, or dies, is a tool result** when the request was a `tools/call`: `isError: true`, in the tool's own shape with its fields empty and one diagnostic, `SFR-E0112` (category `limit`) for memory, CPU time, elapsed time, or a reply over the cap, `SFR-E0113` (category `internal`) for a worker that ended abnormally or could not be started. `sarfar_run` has `exit_code` 6 and, when the call asked for the audit log, `audit` with the one `aborted` record that says how the run ended (`audit.md`); `sarfar_call` has `status` `stopped`, `exit_code` 6, `result` `null`, and the function's name; `sarfar_entries` has no entries; `sarfar_test` has `status` `stopped` and no tests; `sarfar_fmt` has `formatted` `null`; the navigation tools have `found` `false` or empty lists. The fix names the server's flag, which only its operator can change. Any other request whose worker was stopped is answered with the JSON-RPC error `-32603`.

  ```json
  {"ok": false, "exit_code": 6, "stdout": "", "diagnostics": [{"id": "SFR-E0112", "severity": "error", "category": "limit", "message": "the worker process of this request used more than 120 seconds of CPU time, the hard limit, and the operating system stopped it; its work was not finished", "file": "<source>", "span": {"start": {"line": 1, "column": 1}, "end": {"line": 1, "column": 1}}, "snippet": "", "expected_type": null, "actual_type": null, "suggested_fix": "Check that every loop and every recursion ends, and that the source is not larger or more deeply nested than it needs to be. If the work is only long, ask the server's operator to raise the limit: `sarfar mcp --hard-seconds 240`.", "docs": "docs/diagnostics.md#sfr-e0112"}]}
  ```

- **The server finds whom to answer without reading the request.** For a stopped worker it needs the request's `id`, its method, and for a tool call the tool's name, `path`, and function name (each shown only when at most 1,024 bytes) and whether `audit` was asked for. It finds them by skipping through the line in one pass with a fixed amount of memory, and builds nothing. A batch is one line and has one worker; when that worker is stopped, each of its requests that has an `id` gets its answer (the first 1,000 of them; a longer batch gets one error).
- **Nothing of a stopped worker is returned.** Not its output so far, not the tests that had passed, not its audit records: a partial result of a money program is worse than none. The diagnostic holds no value of the program, and nothing of the request but what the point above lists.
- **A reply is passed on whole or not at all.** The server does not read a worker's reply; it checks that it is one whole JSON value on one line within the result cap, without building it, and passes it on: the bytes a client gets are the bytes the worker wrote, so the result of a `sarfar_call` is still the exact text `to_json` wrote. A reply over the cap is replaced by `SFR-E0112`, ``the result of this request is larger than 16777216 bytes, the most `sarfar mcp` returns for one request, so none of it is returned``.
- **The server goes on.** The next request is answered as if nothing had happened: workers share nothing with each other or with the server but the server's working directory and environment, which every call has always had. Several servers do not disturb each other either: there are no shared files and no fixed names.
- **Time.** A request returns at the latest after its worker's elapsed-time limit, 240 seconds at the defaults (120 of CPU time for a worker that keeps computing), and the server needs a fraction of a second more to stop and reap the worker.
- **Secrets.** The request, with the `arguments` of a `sarfar_call` and the `input` of a `sarfar_run`, reaches the worker through a pipe, never on its command line or in its environment.

What this costs: one process start for each request, a few milliseconds on Linux. What it does not give: a memory limit enforced by the kernel on macOS and Windows (there the worker's own allocator enforces it), a way to cancel a call that has started, or calls answered side by side.
