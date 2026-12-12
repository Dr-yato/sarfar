# Contributing

SARFAR is dual-licensed under MIT OR Apache-2.0. By contributing, you agree that your contributions are available under those same licenses. See `LICENSE`, `LICENSE-MIT`, and `LICENSE-APACHE`.

## Build and test

```sh
cargo build
cargo test
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
```

`cargo test` tests this compiler. `sarfar test <file>` runs the `test` blocks of a SARFAR program (v0.24).

## Continuous integration

Since v0.48, GitHub Actions runs `.github/workflows/ci.yml` on every pull request and every push to `main`. Each job runs one step of `scripts/ci.sh`, so you can run the same checks before you push, in the same order:

```sh
scripts/ci.sh              # every step
scripts/ci.sh readme       # one step
scripts/ci.sh fmt clippy   # several
```

| CI job | Step | What it runs |
| --- | --- | --- |
| rustfmt | `fmt` | `cargo fmt --all -- --check` |
| clippy | `clippy` | `cargo clippy --workspace --all-targets -- -D warnings` |
| rustdoc | `doc` | `cargo doc --workspace --no-deps` with `RUSTDOCFLAGS="-D warnings"`, so a broken intra-doc link, or one to a private item, fails (v0.54) |
| test (ubuntu-latest), test (macos-latest) | `test` | `cargo test --workspace` |
| tests compile (windows-latest) | `build-tests` | `cargo test --workspace --no-run` |
| minimum Rust version | `msrv` | `cargo check --workspace --all-targets --locked` with the toolchain named by `rust-version` in `Cargo.toml` |
| README transcripts | `readme` | `cargo build --release`, then `python3 scripts/check_readme.py target/release/sarfar` |
| examples formatted | `examples` | `cargo build --release`, then `sarfar fmt --check` on every `.sfr` file under `examples/`, except `examples/errors/` |

Every job uses the stable toolchain except `msrv`. The scripts need bash and Python 3, standard library only. `msrv` installs the older toolchain with `rustup` if it is missing.

### The minimum Rust version

`rust-version` in `Cargo.toml` is 1.82: Rust 1.81 cannot build the code, which uses `Option::is_none_or` and `std::iter::repeat_n`, and 1.82 builds it and passes every test with the committed `Cargo.lock`. If you use something newer, raise `rust-version`. Clippy's `incompatible_msrv` lint and the `msrv` job say when you need to.

### README transcripts

Every `console` block in `README.md` (and every plain block whose first line starts with `$ `) is real output. `scripts/check_readme.py` runs each `$ ` command with bash in a fresh temporary directory, with a copy of `examples/` and of every file in `scripts/readme-files/`, the files the README names without a directory, such as `math.sfr`. It puts the given binary on `PATH` as `sarfar`, gives the command no input, merges stderr into stdout, and compares exactly. A command alone at the end of its block takes its output from the `json` block that follows it. On a mismatch it prints a diff per command and exits 1; it builds nothing.

- If your change alters output the README shows, paste the new output in. The diff shows what to change.
- If you add a README command that needs a file outside `examples/`, put the file in `scripts/readme-files/`. A file there that no command names is an error, so none is left behind.
- `sarfar mcp` prints its version, so a version bump must update that transcript too. Nothing is ignored or normalized.
- `math.sfr` and `spin.sfr` cannot live under `examples/`: they hold failing tests, and `sarfar test examples` would run them.
- The `docs/v0.*-verification.md` files are records of past runs. They are not checked, and they are not edited.

### Platforms

The tests run on Linux and macOS. On Windows they are compiled but not run, because the code assumes Unix paths in places that tests check:

- `sarfar lsp` maps `file://` URIs to paths by dropping the scheme (`uri_to_path` and `path_to_uri` in `crates/sarfar/src/lsp.rs`), so an editor's `file:///C:/...` is not `C:\...`, and the LSP tests compare URIs that end in `/geo.sfr`.
- Paths are printed as the OS builds them: `sarfar test <dir>` would print `sub\b.sfr` where the CLI tests expect `sub/b.sfr`, and an imported file's resolved path is `\\?\C:\...`.
- With `core.autocrlf=true`, the Git for Windows default, files are checked out with CRLF line ends, which `sarfar fmt --check` and the tests that read `examples/` would see.

Tests that need Unix (symbolic links, `chmod`, named pipes) are `#[cfg(unix)]`. The test for a path that is not UTF-8 also skips macOS, whose file systems refuse such names. On macOS the temporary directories of the tests sit behind a link (`/var` is `/private/var`), as an editor names them there; the LSP tests keep that path, and the server answers with the URIs the editor uses (v0.47). On Linux, `a_workspace_behind_a_symbolic_link_keeps_the_editors_uris` makes such a link itself.

## Scope

v0.24 is a lexer, parser, dedicated type checker, move and borrow checker, interpreter, test runner, diagnostics, formatter, and CLI. Do not add regions, stored references, native code generation, a package manager, a standard library, or a benchmark harness in a drive-by change. Those have homes on `docs/roadmap.md`.

If a change would drop the Rust implementation or alter a core form in `docs/grammar.md` (`main`, `:=`, `mut` with `=`, function syntax, `echo`, interpolation), stop and write the decision down. Do not take it silently.

## Benchmarks

`bench/` holds the benchmark suite (v0.49). Each `bench/<name>.sfr` takes its size as an argument and prints one line, a checksum; `bench/rust/<name>.rs` does the same work in idiomatic Rust and prints the same line; `bench/suite.json` records the sizes and the checksums. Run the suite from the repository root, with nothing else busy on the machine:

```sh
cargo run --release -p sarfar-bench
```

It builds `target/release/sarfar` and the Rust programs (`rustc -C opt-level=3 -C codegen-units=1`), checks every checksum at two sizes in both languages, then makes 2 untimed warmup runs and 10 timed runs of each program in each language, checking each one again. A wrong or failed run stops it, and it writes nothing. Otherwise it writes `bench/results/<date>-<commit>.json` and a markdown table beside it. `--check` builds and checks without timing; `--render FILE` prints the table of a results file. The timed suite is not part of `cargo test`; a smoke test there runs each program at its tiny size. CI (`scripts/ci.sh`) runs those smoke tests and `sarfar-bench`'s own tests, and builds the runner with the minimum Rust version, but it never times the suite.

- Published numbers come only from a results file committed under `bench/results/`, and each says which version and commit it measured. `docs/benchmarks.md`, the README, and any other document quote only those, with the file they come from; the tables come from `sarfar-bench --render`. Never a number from an uncommitted run or from memory.
- A program, its size, or its checksum is part of the suite: change the SARFAR and Rust versions and `bench/suite.json` together, then rerun the suite and commit the new results, or say plainly that the published ones are from the earlier suite.

## Rules that keep the tree honest

- A behavior described as implemented needs a test.
- A command that does not exist yet must say it is not implemented and exit non-zero.
- Diagnostics use a stable `SFR-E` id from `docs/diagnostics.md`, and human output and JSON are two views of the same struct.
- Do not publish a performance or benchmark number that this repository did not measure.
- The interpreter is a prototype. Do not describe it as an LLVM backend or as a transpiler.
