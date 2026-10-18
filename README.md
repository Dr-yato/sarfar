# SARFAR

SARFAR is a new programming language. v0.3 is a Rust library (`sarfarc`) and a command (`sarfar`) that lex, parse, typecheck, move-check, and run `.sfr` files. Running is a temporary interpreter with an explicit call stack. It is not a native compiler, not an LLVM backend, and not a transpiler.

```sfr
main {
    name := "SARFAR"
    number := 100

    echo("Hello from {name}")
    echo(number + 50)
}
```

```
Hello from SARFAR
150
```

The language is dual-licensed under MIT OR Apache-2.0.

## Install

From a checkout of this repository:

```sh
cargo install --path crates/sarfar
```

That installs the `sarfar` binary. The compiler library is the `sarfarc` crate next to it.

## Build, run, test

```sh
cargo build
cargo test
cargo clippy --workspace --all-targets -- -D warnings
```

Run the examples:

```sh
cargo run -p sarfar -- run examples/hello.sfr
cargo run -p sarfar -- run examples/variables.sfr
cargo run -p sarfar -- run examples/flow.sfr
cargo run -p sarfar -- run examples/moves.sfr
```

Check without executing:

```sh
cargo run -p sarfar -- check examples/hello.sfr
cargo run -p sarfar -- check examples/hello.sfr --output json
```

`cargo test` tests this repository. `sarfar test` is not that command.

## Commands

| Command | v0.3 |
| --- | --- |
| `sarfar run <file> [--output human\|json]` | Typecheck, check moves, then interpret |
| `sarfar check <file> [--output human\|json]` | Parse, typecheck, and check moves; do not run |
| `sarfar fmt <file> [--write \| --check]` | Parse and pretty-print. Keeps comments |
| `sarfar new <name>` | Create `<name>/main.sfr` |
| `sarfar --version` / `sarfar --help` | Version and usage |
| `sarfar build` | Stub. Prints `not implemented yet in v0.3` and exits 2 |
| `sarfar test` | Stub. Prints `not implemented yet in v0.3` and exits 2 |

Exit codes: `0` success, `1` diagnostics (or `fmt --check` would change the file), `2` usage or an unimplemented command, `3` an I/O error. Details and the JSON schema are in [docs/diagnostics.md](docs/diagnostics.md).

`sarfar fmt` keeps `//` comments and collapses runs of blank lines to one blank line. Formatting twice is a no-op. Type rules are in [docs/types.md](docs/types.md).

## Project tree

```
.
├── Cargo.toml
├── CONTRIBUTING.md
├── LICENSE
├── LICENSE-APACHE
├── LICENSE-MIT
├── README.md
├── crates
│   ├── sarfar                 CLI binary `sarfar`
│   │   ├── src/main.rs
│   │   └── tests/cli.rs
│   └── sarfarc                library `sarfarc`
│       ├── src
│       │   ├── lib.rs         pipeline: lex → parse → check → interpret
│       │   ├── lexer.rs
│       │   ├── parser.rs
│       │   ├── ast.rs
│       │   ├── check.rs       re-exports the type pass
│       │   ├── types.rs       static types
│       │   ├── ownership.rs   move checker
│       │   ├── interpreter.rs temporary interpreter
│       │   ├── pretty.rs      canonical formatter
│       │   ├── diagnostics.rs
│       │   └── span.rs
│       └── tests/language.rs, types.rs, ownership.rs
├── docs
│   ├── grammar.md
│   ├── diagnostics.md
│   ├── types.md
│   ├── roadmap.md
│   ├── memory-safety.md
│   ├── security.md
│   └── ai-native.md
└── examples
    ├── hello.sfr
    ├── variables.sfr
    ├── flow.sfr
    ├── typed.sfr
    └── moves.sfr
```

## Architecture

Source moves through separate modules:

`lexer → parser → AST → static type check → move check → interpreter`

`check` stops before the interpreter. `run` interprets only when checking produced no diagnostics. A runtime failure still keeps whatever `echo` already wrote.

Human diagnostics and `--output json` render one struct. Error ids are stable (`SFR-E0001` and the rest of the registry). Spans are 1-based, and the end column is exclusive.

### Decisions

- **Rust, one workspace.** `sarfarc` is the library. `sarfar` is the CLI. No extra language is involved in running a `.sfr` file.
- **Interpreter on purpose.** Native code is a later phase. Calls use a heap stack, so overflow, division by zero, and bad indexes are SARFAR diagnostics instead of host panics. v0.3 makes no speed claim. The default recursion cap is 100000 frames.
- **One syntax each.** Bindings are `name := value`. Updates are `mut name := value` and later `name = value`. Statements end with a newline. Semicolons are not accepted. The EBNF is [docs/grammar.md](docs/grammar.md).
- **Checked `int`.** Values are signed 64-bit. `+ - * / %` and unary `-` use checked arithmetic. Division truncates toward zero. The remainder takes the sign of the dividend.
- **Types where they are cheap to check.** `int`, `string`, `bool`, and arrays. Locals are inferred. Function parameters and return types are written out. `check` does not execute.
- **Moves for heap values.** `string` and `[T]` move. `int` and `bool` are copied. `clone(expr)` is an explicit deep copy. Borrows are not in v0.3. The rules are in [docs/memory-safety.md](docs/memory-safety.md).
- **Small dependency set.** `serde` and `serde_json` encode diagnostics. The CLI parser is hand-written.

### Prototype versus planned

| In v0.3, tested | Planned, not in this tree |
| --- | --- |
| Lexer, parser, AST, formatter | IR, optimization, LLVM, native executables |
| Names, types, `echo`, arithmetic | Borrows (`&` / `&mut`), regions |
| Moves, `clone`, use-after-move | Standard library, concurrency |
| Functions, `if` / `else`, `repeat`, arrays, `for` | |
| JSON diagnostics and exit codes | Capability permissions, OS sandbox |
| | Package manager, lockfiles |
| | Decimal / money, HTTP, database, auth |
| | Benchmarks (no numbers exist) |
| | Agent protocol beyond JSON diagnostics and `fmt` |

[docs/roadmap.md](docs/roadmap.md) is the phase list. [docs/ai-native.md](docs/ai-native.md) is the agent design. [docs/security.md](docs/security.md) states the security limits in one place.
