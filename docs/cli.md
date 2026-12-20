# Command line

| Command | What it does in v0.77 |
| --- | --- |
| `sarfar run [<file>] [--allow-read[=DIR]] [--allow-write[=DIR]] [--allow-env[=NAMES]] [--output human\|json] [-- args...]` | Type-check, move-check, then interpret the program. Output streams as it runs. Files are off limits unless allowed (v0.18), and so are environment variables (v0.67); a program's `@allow` declarations narrow the grant, and one the grant does not cover stops the program before it starts (v0.52). Without a file, inside a package, runs the package's main file (v0.59) |
| `sarfar check [<file>] [--output human\|json]` | Parse, type-check, and move-check without running. A file with `test` blocks and no `main` checks as a test file (v0.47). Checks `@allow` declarations against the file calls and prints each with the flag it needs (v0.52). Without a file, inside a package, checks every file of the package, a file without `main` as a library (v0.59) |
| `sarfar test [<file\|dir>] [--filter TEXT] [--skip TEXT]... [--list] [--timeout-steps N] [--allow-read[=DIR]] [--allow-write[=DIR]] [--allow-env[=NAMES]] [--output human\|json]` | Check the program, then run each `test "name" { ... }` block on its own and report every result (v0.24). A directory runs every test file under it; `--skip` leaves tests out, `--list` only names them, and a test stops after 50,000,000 interpreter steps unless `--timeout-steps` says otherwise (v0.40). Without either, inside a package, runs every test file of the package (v0.59) |
| `sarfar fmt <file> [--write \| --check]` | Canonical formatter. Keeps `//` comments and is idempotent |
| `sarfar new <name>` | Create a package: `<name>/main.sfr` and, since v0.59, `<name>/sarfar.toml` |
| `sarfar lock` | Write the package's `sarfar.lock` again, after a dependency changed; `check`, `run`, and `test` write a missing one when they succeed and the package has a dependency (v0.59; since v0.63 only then). See [docs/packages.md](packages.md) |
| `sarfar lsp` | Language server for editors: errors as you type, formatting, hover types (v0.21), go to definition, completion, and an outline of the file (v0.39), find references and rename (v0.43), workspace symbols and signature help (v0.57). Setup: [docs/editors.md](editors.md) |
| `sarfar mcp` | Model Context Protocol server for AI agents over stdio, with tools to check, run, test, format, and explain diagnostic ids (v0.44), and to list symbols and find the type, declaration, and uses at a position (v0.57). Setup: [docs/mcp.md](mcp.md) |
| `sarfar --version` / `sarfar --help` | Print the version (`sarfar 0.77.0`) or usage |
| `sarfar build` | ⛔ **Not implemented yet.** Reserved for native compilation; exits with code 2 |

**Exit codes:** `0` success · `1` diagnostics reported, a test failed, or `fmt --check` would change the file · `2` usage error or unimplemented command · `3` I/O error.

Since v0.47 an argument that is not valid UTF-8 is a clean error, not a crash (exit 101 before). A path, such as the file to check or the directory of `--allow-read=DIR`, is `SFR-E0024` with exit code 3, also as `--output json`; any other argument is a usage error with exit code 2:

```console
$ sarfar check $'caf\xe9.sfr'
error[SFR-E0024]: cannot read `caf�.sfr`: the path is not valid UTF-8
  --> caf�.sfr:1:1
  |
  = suggested fix: SARFAR reads paths as UTF-8 text. Rename the file or directory to a UTF-8 name.
  = docs: docs/diagnostics.md#sfr-e0024
```
