# Contributing

SARFAR is dual-licensed under MIT OR Apache-2.0. By contributing, you agree that your contributions are available under those same licenses. See `LICENSE`, `LICENSE-MIT`, and `LICENSE-APACHE`.

## Build and test

```sh
cargo build
cargo test
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

`cargo test` tests this compiler. `sarfar test <file>` runs the `test` blocks of a SARFAR program (v0.24).

## Scope

v0.24 is a lexer, parser, dedicated type checker, move and borrow checker, interpreter, test runner, diagnostics, formatter, and CLI. Do not add regions, stored references, native code generation, a package manager, a standard library, or a benchmark harness in a drive-by change. Those have homes on `docs/roadmap.md`.

If a change would drop the Rust implementation or alter a core form in `docs/grammar.md` (`main`, `:=`, `mut` with `=`, function syntax, `echo`, interpolation), stop and write the decision down. Do not take it silently.

## Rules that keep the tree honest

- A behavior described as implemented needs a test.
- A command that does not exist yet must say it is not implemented and exit non-zero.
- Diagnostics use a stable `SFR-E` id from `docs/diagnostics.md`, and human output and JSON are two views of the same struct.
- Do not publish a performance or benchmark number that this repository did not measure.
- The interpreter is a prototype. Do not describe it as an LLVM backend or as a transpiler.
