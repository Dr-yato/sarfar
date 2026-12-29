# SARFAR is AI-native

SARFAR is meant to be written by people and by coding agents. v0.1 keeps that promise small and concrete. This page separates what an agent can use today from what is only a design.

An agent must not need to scrape human diagnostic text. `sarfar check <file> --output json` and `sarfar run <file> --output json` return the same `Diagnostic` values the terminal renderer uses. The schema, ids, and exit codes are in `diagnostics.md`. The grammar in `grammar.md` is the one the parser implements, with one syntax per construct.

Also implemented and tested: `sarfar fmt`, which parses and pretty-prints the supported subset. It is idempotent. It keeps comments and collapses blank lines to at most one.

Since v0.44 an agent can also reach these through MCP: `sarfar mcp` is a Model Context Protocol server over stdio (see `mcp.md`). Its tools take the program as text and return JSON with schemas: `sarfar_check` (the diagnostics of `sarfar check --output json`), `sarfar_run` (output, exit code, and diagnostics, under a step limit and with no file access unless the call grants it), `sarfar_test` (the report of `sarfar test --output json`), `sarfar_fmt`, and `sarfar_explain` (the registry entry for an `SFR-E` id).

## SARFAR Agent Protocol (planned)

Not implemented. The protocol is the stable tool surface an agent calls instead of reading prose:

| Tool | Job |
| --- | --- |
| Project inspection | Workspace layout, entry file, package identity |
| Symbol discovery | Functions, bindings, their spans. A file's declarations with their kinds, signatures, and spans, and the definition and references of a name, as the MCP tools `sarfar_symbols`, `sarfar_definition`, and `sarfar_references` (v0.57); the language server also searches the symbols of a workspace |
| Type info | Type of an expression or binding, as the MCP tool `sarfar_type_at` (v0.57) |
| Dependencies | Lockfile, checksums, direct and transitive packages. Local packages and `sarfar.lock` exist since v0.59 (`packages.md`); the MCP tools report a missing or stale lock in a `lock` field, and there is no tool that lists dependencies |
| Format | The canonical printer, already available as `sarfar fmt` and the MCP tool `sarfar_fmt` |
| Static analysis | Name, type, and capability diagnostics, as CLI JSON and the MCP tool `sarfar_check`. Capability diagnostics (v0.52) compare a program's `@allow(...)` declarations with its file calls (`SFR-E0075`) and with a run's grant (`SFR-E0076`) |
| Tests | Run the package tests, not `cargo test` of this compiler. One file's tests (with its imports) run with `sarfar test` and the MCP tool `sarfar_test`, and since v0.59 a whole package's with `sarfar test` inside it; the MCP tool still takes one file |
| Compile | Native build, which v0.1 does not do |
| Profiling | Measurements from a real run |
| Security analysis | Capability use and sandbox results. `sarfar_check` lists the file access a program declares (v0.52); since v0.88 the kernel enforces the grants on Linux (`security.md`, "The sandbox") |
| Tool schemas | Machine-readable descriptions of these tools. The MCP tools have JSON Schemas for their input and output (v0.44) |

LSP and MCP are the ways that protocol is exposed. `sarfar lsp` (v0.21) serves editors. `sarfar mcp` (v0.44) serves agents with the check, run, test, format, and explain tools, and since v0.57 with symbols, the type at a position, definitions, and references; project inspection, dependencies, compile, profiling, and security analysis are not tools yet. The CLI JSON remains an agent interface too. Human output remains the default for people.

## Fast agent loop (planned)

Not implemented. The intended loop is:

generate → parse → typecheck → security analysis → compile → test → structured results → repair

Around that loop: incremental compilation, an artifact cache, selective tests, and deterministic builds. v0.1 can parse, typecheck, interpret, and return structured diagnostics. It does not cache artifacts, select tests, or produce a deterministic native binary. There is no native binary.

## AI agent security (planned)

Mostly not implemented. What exists: the interpreter recursion cap (default 100000 heap frames), a runaway guard; file access only by explicit grant (v0.18); a step limit for each test of `sarfar test` (v0.40); for `sarfar mcp` (v0.44), source passed as text, imports only under a `root` the call names, no standard input, and a step limit on every run and test; and file access declared in source with `@allow(...)` (v0.52), which the checker compares with the code, a run compares with the grant before it starts, and which narrows a wider grant. An agent can read a program's declarations from `sarfar_check` and ask the person for exactly that access. A program still never grants itself anything. See `security.md`. None of this is an OS sandbox.

The design requires:

- Sandboxed execution beyond Linux (v0.88) and around the check of a program.
- Explicit filesystem and network permissions. Files are declared and granted since v0.52; there is no network yet.
- Resource limits and timeouts.
- Secret isolation. Since v0.76 a value declared `secret[T]` cannot be shown or written by code whose file does not declare `@allow(reveal)` (`secrets.md`); that is not information-flow control, and not protection against the host.
- Dependency verification once a package manager exists.
- Audit logs.
- A human approval checkpoint before any financial transfer, production deploy, database deletion, credential access, or other sensitive system change. Since v0.87 a program marks such a step with `require_approval`, and a run goes past it only with a person's yes to exactly its facts (`approvals.md`). A program that does not mark it does not ask; that an operator can demand it is not built.

A program that compiles is not a program that is trusted. Approval is a separate step from a successful build.

## SARFAR AI framework (planned, separate from the compiler)

Not implemented, and not part of `sarfarc`. The framework would sit beside the language:

- LLM providers and local models
- Tool calling
- MCP client and server for SARFAR programs (`sarfar mcp` serves the toolchain itself; since v0.90 `sarfar serve` serves the entries of a program as tools; a client is not started)
- Agent workflows and multi-agent coordination
- Structured responses
- Memory and retrieval
- Observability
- Human-in-the-loop pauses (the language has the step that waits for a yes since v0.87; asking, notifying, and starting again are the host's)
- Secure execution of model-produced code

Keeping it out of the compiler means a SARFAR program does not need a model to typecheck, and the compiler does not need a network.

## Enterprise AI (planned)

ERP, CRM, accounting, and similar systems would be libraries, schemas, templates, and generators on top of the language and the framework. They are not in v0.1. The enterprise track on `roadmap.md` lists the non-AI pieces (decimal, database, HTTP, auth) the same way: not started.

## Agent-productivity benchmark (method only)

No results exist. Do not invent any. When the suite is built, it compares SARFAR with Rust, Go, Python, TypeScript, Java, and C# under the same rules:

- Time to a working application
- Compiler or tool errors
- Repair attempts
- Test pass rate
- Vulnerability rate
- Code size
- Runtime performance
- Compile time
- Token use
- Cost

The same models must be used for every language. A number from this list is reportable only after that run, with the model, the prompt, the commit, and the harness recorded. v0.1 does not include the harness.
