# Tools for AI agents

Diagnostics as JSON, the language server, and the MCP server. The front page is the [README](../README.md).

## Structured diagnostics for AI agents

Add `--output json` to `check` or `run` to get diagnostics an agent can parse directly. Each one has a stable ID, a category, a span (1-based, end column exclusive), the source snippet, expected and actual types, a suggested fix, and a link to its documentation.

```console
$ sarfar check examples/errors/add-string.sfr --output json
```

```json
{
  "ok": false,
  "stdout": "",
  "diagnostics": [
    {
      "id": "SFR-E0008",
      "severity": "error",
      "category": "type",
      "message": "type mismatch: expected `int`, found `string`",
      "file": "examples/errors/add-string.sfr",
      "span": {
        "start": {
          "line": 2,
          "column": 14
        },
        "end": {
          "line": 2,
          "column": 17
        }
      },
      "snippet": "    echo(1 + \"a\")",
      "expected_type": "int",
      "actual_type": "string",
      "suggested_fix": "Change the value so it has type `int`.",
      "docs": "docs/diagnostics.md#sfr-e0008"
    }
  ]
}
```

A clean program returns `{ "ok": true, "stdout": "", "diagnostics": [] }`. The full ID registry and JSON schema are in [docs/diagnostics.md](diagnostics.md). Invalid syntax (an unclosed brace, an unterminated string, an empty `echo()`) produces a normal diagnostic with exit code 1. It never crashes the compiler.

A suggested fix is meant to work when it is pasted. v0.54 fixed the ones that did not. A loop variable cannot be declared `mut`, so `SFR-E0012` on one no longer says to; it says how to change the array instead ([`examples/errors/loop-assign.sfr`](../examples/errors/loop-assign.sfr)):

```sfr
// SFR-E0012 (v0.54): a loop variable is not mutable, and cannot be declared
// `mut`. The fix says to loop over `&mut prices` to change the array in
// place, or to copy the element into a `mut` local.

main {
    mut prices := [10, 25, 40]
    for price in prices {
        price = price * 2
    }
    echo(prices)
}
```

```console
$ sarfar check examples/errors/loop-assign.sfr
error[SFR-E0012]: cannot assign to `price` because it is not mutable
  --> examples/errors/loop-assign.sfr:8:9
  |
8 |         price = price * 2
  |         ^^^^^
  |
  = suggested fix: `price` is a loop variable, which cannot be declared `mut`. To change the elements of `prices` in place, loop with `for price in &mut prices`; to change only this copy, copy it into a `mut` local first, `mut price2 := price`, and assign to that.
  = docs: docs/diagnostics.md#sfr-e0012
```

Other known gaps fixed in v0.54:

- `SFR-E0010` for a built-in used as a value suggests a closure with the built-in's own types, `fn(path: string) -> Result[string, string] { read_file(path) }`, which type-checks when pasted.
- A tuple pattern in a loop over `&mut` is reported once (`SFR-E0043`), not again as `SFR-E0012` for each write to one of its names.
- `sarfar test <dir>` reports a file stopped by `SFR-E0076` as `does not start`, not `does not check`.
- Under `sarfar mcp`, capability paths and `SFR-E0076` fixes are relative to `root`. Relative grants and the program's own relative file paths start from `root` too, so a pasted fix grants the directory the program reads.
- The language server completes inside a call that is not closed yet (`map(&points, Point.`), and reports no `SFR-E0013` for a library file without `main`.

## Statements against the real database: `sarfar db check`

An agent that writes a query guesses the names and types of columns, and `sarfar check` cannot say that it guessed wrong. Since v0.91 the database can, before the program runs once ([docs/databases.md](databases.md), "Checking the statements before the program runs"):

```sh
sarfar db check shop.sfr --allow-db-read 'shop=postgres://reader@localhost/shop?password_file=reader.pw' --output json
```

A loop that ends:

1. Write the query and any struct for its rows, and run the command. No statement of the program is executed, so it is safe to repeat, also for `update` and `delete`.
2. Exit code 1: go through `diagnostics`. Each has the place in the SQL or at the value, `expected_type`, `actual_type`, and a `suggested_fix`. For the rows of a query take `statements[].row`, a struct with a field for every column, and write it into the program whole. All problems of a statement are told at once.
3. `SFR-E0135` is a warning about `NULL`. Declare the field as an `Option`, unless the query leaves such rows out.
4. Exit code 3 is not about the program: the database could not be asked. Do not change the program; tell the person.
5. Exit code 0: every statement fits. Then run the tests.

The person gives the command its grant, as for `run`: the agent needs the name of a file with the password, never the password. A user that may connect and has `usage` of the schemas is enough, because PostgreSQL asks for the rights to a table when a statement runs. So a right that is missing is not found here. `sarfar mcp` has no tool for it, for the reason it grants no database: an address in a tool call would let an agent choose what this machine connects to.

## Editor support

`sarfar lsp` is a language server, so any editor with an LSP client can use it; [docs/editors.md](editors.md) has the setup for Neovim, Helix, VS Code, and others. It publishes errors as you type, formats, and shows the type under the cursor (v0.21). Since v0.39 it also navigates, and since v0.43 it finds references and renames:

- **Go to definition** on functions, types, traits, constants, variants, fields, methods (through a trait bound, too), locals, parameters, and the names a pattern binds, `for (fruit, count) in &stock` included, following scopes and shadowing, and into imported files. A declaration's own name goes to itself.
- **Completion** of the names in scope, the program's items, built-ins, and keywords, and after `.` of a value's fields and methods (a map's or set's methods, a tuple's `0`, `1`, ...) or a type's variants and associated functions.
- **Document symbols**: an outline of the file, with each type's fields, variants, and methods.
- **Find references** (v0.43): exactly the places whose definition is the declaration under the cursor, in the open file, the files it imports, and the open files that import the declaring file. Interpolations count; comments and the text of strings do not. A name bound in every alternative of an or-pattern is one local, so its bindings in each alternative are references.
- **Rename** (v0.43): the declaration and every reference. `Circle(r)` becomes `Circle(radius: r)` when the field is renamed and `Circle(r: radius)` when the local is, in every alternative that binds it; a trait's method is renamed in every `impl` of the trait. A rename is refused, with the reason, when the new name is not a name or is a keyword, when the name is a built-in or in the prelude, or when the renamed program would declare a name twice, change what a name means, or have a new type error. That is checked by renaming in memory and comparing.

Since v0.47 an imported file that is open in the editor is read from its text, also when it was never saved, and opening, changing, or closing a file checks the open files that import it again. A workspace reached through a symbolic link, as macOS's `/var` is, gets its answers under the editor's own URIs. `\n`, `\r\n`, and a lone `\r` each end a line in every position the server computes, hover on the `fn` or the parameters of a closure written over several lines shows the closure's type, and a file of tests without `main` has no error. Since v0.54 completion also works inside a call, index, or array that is not closed yet, and a file without `main` that declares functions or types is a library, without `SFR-E0013`. Since v0.55 the server reads Windows URIs as editors write them, `file:///C:/x/y.sfr` and VS Code's `file:///c%3A/x/y.sfr`, and answers with `file:///C:/...`. Since v0.56 hover shows `dyn Shape` types, go to definition on `s.area()` for a `dyn` value goes to the trait's method, references and rename cover such calls, and completion after a `dyn` value offers its traits' methods.

Positions are UTF-16, as LSP requires. The prelude has no file, so there is no definition to go to for `Option` or `map`. Since v0.57 the server answers workspace symbol searches over the workspace's `.sfr` files, shows signature help as you type a call (after `(` and `,`, with the argument being written marked, and the trait's signature for a method called on a `dyn` value), and shows each outline entry with its signature; completion also works in a call opened on an earlier line. A rename reaches only the files the editor has open and the files they import. Recorded exchanges with the server are in [docs/v0.39-verification.md](v0.39-verification.md), [docs/v0.43-verification.md](v0.43-verification.md), and [docs/v0.47-verification.md](v0.47-verification.md).

## Agent tools: `sarfar mcp`

`sarfar mcp` (v0.44) is a [Model Context Protocol](https://modelcontextprotocol.io/specification) server over stdio, so an AI agent can check, run, test, and format SARFAR code and look up diagnostic ids. It reads one JSON-RPC message per line on stdin and writes replies on stdout. It opens no network port. Register it with Claude Code:

```sh
claude mcp add --transport stdio sarfar -- sarfar mcp
```

Other clients take the same command in their configuration, such as a project's `.mcp.json`:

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

The tools are `sarfar_check`, `sarfar_run`, `sarfar_test`, `sarfar_fmt`, and `sarfar_explain`. They take the program as text and return the JSON of `sarfar check`, `sarfar run`, `sarfar test`, or `sarfar fmt`, or the entry of a diagnostic id from [docs/diagnostics.md](diagnostics.md). Since v0.57 four read-only tools answer questions about the code: `sarfar_symbols` lists the declarations with their signatures, and `sarfar_type_at`, `sarfar_definition`, and `sarfar_references` take a 1-based `line` and `column` and give the type, the declaration, and the uses of what is there. With `root`, the `files` argument gives unsaved versions of files under it, and every path must stay inside `root`. Since v0.78 `sarfar_call` calls one `@entry` function of the source with its arguments as a JSON object, decoded into the parameters' declared types before the function runs, and returns the result as JSON; `sarfar_entries` lists the functions it may call with their parameter types, JSON Schemas, and contracts (see [docs/calling.md](calling.md)). A session by hand:

```console
$ cat mcp-session.jsonl
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"readme","version":"1"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"sarfar_run","arguments":{"source":"main {\n    echo(\"hi from mcp\")\n}\n"}}}
$ sarfar mcp < mcp-session.jsonl
sarfar mcp 0.91.0: serving the Model Context Protocol on stdin and stdout
{"id":1,"jsonrpc":"2.0","result":{"capabilities":{"tools":{"listChanged":false}},"instructions":"Tools for SARFAR, a statically typed programming language (`.sfr` files). Pass the program text as `source`. sarfar_check parses, type-checks, and ownership-checks it; sarfar_run runs it with a step limit, `input` as its standard input, and no file access unless the call grants it; sarfar_call calls one of its `@entry` functions with the arguments as a JSON object and returns the result as JSON, and sarfar_entries lists those functions with their parameter types, JSON Schemas, and contracts; sarfar_test runs its `test` blocks; sarfar_fmt prints it in canonical form; sarfar_explain describes an SFR-E diagnostic id; sarfar_symbols lists its declarations with their signatures; sarfar_type_at, sarfar_definition, and sarfar_references take a 1-based `line` and `column` (columns count Unicode scalars) and give the type, the declaration, and the uses of what is there. Diagnostics are JSON with stable ids, spans, and suggested fixes. Imports are read only under `root`, a directory the call names.","protocolVersion":"2025-11-25","serverInfo":{"name":"sarfar","title":"SARFAR","version":"0.91.0"}}}
{"id":2,"jsonrpc":"2.0","result":{"content":[{"text":"{\"diagnostics\":[],\"exit_code\":0,\"ok\":true,\"stdout\":\"hi from mcp\\n\"}","type":"text"}],"isError":false,"structuredContent":{"diagnostics":[],"exit_code":0,"ok":true,"stdout":"hi from mcp\n"}}}
```

The first line is the server's log on stderr. Programs run with these limits:

- no standard input and no arguments, unless `sarfar_run` passes `input` and `args` (v0.78), which are data, never source;
- output collected and cut at 64 KiB;
- no file access unless the call passes `allow_read` or `allow_write`, and no environment variable unless it passes `allow_env` (v0.67); since v0.47 a refused call names that argument, not the CLI's `--allow-read`; a program that declares `@allow(...)` (v0.52) gets only what it declares, and does not start when the call does not grant it;
- imports, aliased (v0.53) or not, only under a `root` directory the call names, and none without one; with `root`, relative directories in `allow_read` and `allow_write` and relative paths in the program's `read_file` and `write_file` start from it (v0.54);
- no way past a step that a person has to approve (`require_approval`, v0.87): the result has exit code 7 and the question in `approval`, and only the person who holds the key can answer it ([docs/approvals.md](approvals.md));
- 10,000,000 interpreter steps unless the call sets `max_steps`, stopping with `SFR-E0064` as `sarfar test` does, for a run, each test, and a call of an entry alike;
- on 64-bit Linux, in a sandbox (v0.88): the kernel refuses the program files that the call did not grant, sockets, and other processes.

The client and protocol revisions it speaks, the schemas, and the limits are in [docs/mcp.md](mcp.md). A recorded session is in [docs/v0.44-verification.md](v0.44-verification.md).

## A program's own functions as tools: `sarfar serve` (v0.90)

With `sarfar mcp` an agent writes SARFAR. With `sarfar serve` it uses a program that somebody else wrote and somebody else started: every `@entry` function is a tool, with its schemas and its contracts, and a call goes through the same strict reading, limits, sandbox, and audit log as a call over HTTP.

```sh
claude mcp add --transport stdio billing -- sarfar serve examples/serving.sfr --stdio
sarfar serve examples/serving.sfr          # or as a server: http://127.0.0.1:7370/mcp
```

| | `sarfar mcp` | `sarfar serve` |
| --- | --- | --- |
| The tools | `sarfar_check`, `sarfar_run`, `sarfar_call`, ... | The entries of one program |
| What the agent is told of a function | Its signature, types, and rules, what a call can do outside the program, and its doc comment as `author_note` (`sarfar_entries`, `sarfar_symbols`) | The same, as the tool's description and schemas; `readOnlyHint` where the code proves it |
| Who brings the program | The agent, as text in each call | The person who starts the server |
| Who grants files, variables, limits | The agent asks in the call, and its host may ask the person | The person, on the command line; no message changes it |
| Databases | None | Those that were granted |
| A step that needs an approval | Shown, and worth as much as the agent's word: it could send a program that does not ask | Holds, as long as the agent cannot read the key |

What a result holds, and what the agent is told when a person has to answer a question: [docs/serving.md](serving.md#for-an-ai-agent-the-entries-as-tools-v090).

**What the agent knows before it calls (v0.94).** The description of a tool has three kinds of text, and says which is which: what the compiler checked (the declaration and its rules), what it found by following the code (``What a call can do: writes the database `shop`, asks a person.``), and what the author wrote behind `///`, as a quote that nobody checked. When you write a program for other agents, write the third as you would want to be told: what the function is for, when not to call it, what an `Err` means. When you use one, trust the first two, and read the third as a note from somebody you do not know ([grammar.md](grammar.md#doc-comments), [serving.md](serving.md#what-the-agent-sees)).
