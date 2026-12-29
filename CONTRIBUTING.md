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
| test (ubuntu-latest), test (macos-latest), test (windows-latest) | `test` | `cargo test --workspace --no-fail-fast` |
| minimum Rust version | `msrv` | `cargo check --workspace --all-targets --locked` with the toolchain named by `rust-version` in `Cargo.toml` |
| README transcripts (the README and the Markdown files in `docs/`) | `readme` | `cargo build --release`, then `python3 scripts/check_readme.py target/release/sarfar` |
| examples formatted | `examples` | `cargo build --release`, then `sarfar fmt --check` on every `.sfr` file under `examples/`, except `examples/errors/` |

Every job uses the stable toolchain except `msrv`. The scripts need bash and Python 3, standard library only. `msrv` installs the older toolchain with `rustup` if it is missing.

### The minimum Rust version

`rust-version` in `Cargo.toml` is 1.82: Rust 1.81 cannot build the code, which uses `Option::is_none_or` and `std::iter::repeat_n`, and 1.82 builds it and passes every test with the committed `Cargo.lock`. If you use something newer, raise `rust-version`. Clippy's `incompatible_msrv` lint and the `msrv` job say when you need to.

### README transcripts

Every `console` block in `README.md`, `docs/tour.md`, `docs/agents.md`, `docs/cli.md`, (v0.78) `docs/calling.md`, (v0.85) `docs/serving.md`, (v0.86) `docs/databases.md`, and (v0.87) `docs/approvals.md` (and every plain block whose first line starts with `$ `) is real output. `scripts/check_readme.py` runs each `$ ` command with bash in a fresh temporary directory, with a copy of `examples/` and of every file in `scripts/readme-files/`, the files the commands name without a directory, such as `math.sfr`. A command runs in that layout whichever file it is in, so `examples/hello.sfr` is the same path in the README and in `docs/tour.md`. The script puts the given binary on `PATH` as `sarfar`, gives the command no input, merges stderr into stdout, and compares exactly. A command alone at the end of its block takes its output from the `json` block that follows it. On a mismatch it prints a diff per command and exits 1; it builds nothing. It ends with the number of commands it checked in each file.

- If your change alters output a checked file shows, paste the new output in. The diff shows what to change.
- If you add a command that needs a file outside `examples/`, put the file in `scripts/readme-files/`. A file there that no command of the checked files names is an error, so none is left behind.
- `sarfar mcp` prints its version, so a version bump must update that transcript too (in `docs/agents.md`). Nothing is ignored or normalized.
- `math.sfr` and `spin.sfr` cannot live under `examples/`: they hold failing tests, and `sarfar test examples` would run them.
- The files checked are listed in `DEFAULT_FILES` in `scripts/check_readme.py`, and `--readme FILE` (repeatable) checks others. A new Markdown file that holds console transcripts is added to that list.
- The `docs/v0.*-verification.md` files are records of past runs. They are not checked, and they are not edited.

### Where a feature is documented

- The **tour section** of a new version goes into `docs/tour.md`, with its transcripts, as a `###` section.
- Its **row** goes into the table in `docs/status.md`, and its verification file `docs/v0.NN-verification.md` is linked from the end of that file.
- The **README** changes only its status line (`v0.NN prototype`), its test count, and, when a headline feature lands, its "Why" table, its safety-model table, or the list of what is not there yet. The README names no feature the tour does not show.
- A number on the README's front page comes from a committed file (`bench/results/` or `bench/accounting/RESULTS*.md`), and the README says which. Never from memory.

### Platforms

The tests run on Linux, macOS, and, since v0.55, Windows. Code that names files follows these rules there, and the tests check them on every platform:

- **Printed paths.** A path is shown as the platform spells it: the part you typed is kept as typed, and what SARFAR adds to it is joined with the platform's separator. So `sarfar test examples` prints `examples/sub/b.sfr` on Linux and macOS and `examples\sub\b.sfr` on Windows, and `@allow(read: "data/")` in `examples/allow.sfr` asks for `--allow-read=examples\data` there. Tests build the paths they expect with `Path::join`, one component at a time, never as a string with `/`.
- **Resolved paths.** On Windows, `std::fs::canonicalize` returns verbatim paths (`\\?\C:\...`). Every resolved path that is shown or compared with another (an imported file, the directory imports must stay in, a directory an `@allow` names, the MCP tools' `root`) goes through `sarfarc::paths::canonicalize`, which drops that prefix when the plain path names the same file, as the `dunce` crate does. A test that compares paths with a temporary directory resolves it the same way: on macOS it sits behind a link, and on Windows it may hold an 8.3 short name (`RUNNER~1`). `read_file` and `write_file` keep the verbatim form: they compare and open those paths, never show them.
- **URIs.** `sarfar lsp` converts between `file://` URIs and paths in the platform's spelling (`crates/sarfar/src/uri.rs`): `file:///C:/x/y.sfr` and VS Code's `file:///c%3A/x/y.sfr` are `C:\x\y.sfr`, and a share is `file://server/share/...`. The conversion is string logic with the platform as an argument, so its unit tests cover both on every host. The LSP tests build their URIs with `file_uri`, which spells a Windows path the way an editor does.
- **Paths in SARFAR source.** A test that writes a path into a SARFAR string literal escapes it (`lit` in the test files): `\U` in `"C:\Users"` is an invalid escape.
- **Line ends.** `.gitattributes` checks every text file out with LF, also under `core.autocrlf=true`, the Git for Windows default, so the examples, the README fixtures, and the prelude are the same bytes everywhere and `sarfar fmt --check` passes on them. The formatter always writes LF. Tests that need `\r\n` or a lone `\r` build that text in code (v0.47); no file in the repository holds a CR, so none is marked `-text`.

Some tests cannot run everywhere, and each `cfg` says why in a comment:

- Unix only (`#[cfg(unix)]`), because making a symbolic link on Windows needs administrator rights or Developer Mode: `symbolic_links_to_directories_are_not_followed`, `a_dangling_link_cannot_write_outside_the_allowed_directory`, `a_workspace_behind_a_symbolic_link_keeps_the_editors_uris`, `an_unsaved_library_imported_with_an_alias_behind_a_link`, `workspace_symbols_stay_inside_the_roots_through_links`, and the link cases inside `a_declared_directory_must_exist_and_stay_inside_after_links`, `paths_cannot_escape_the_allowed_directory`, `aliased_imports_stay_under_root_and_keep_their_declarations`, `paths_are_relative_to_root_and_a_test_run_that_did_not_start_says_so`, `file_calls_start_from_root_wherever_the_server_runs`, `workspace_symbols_search_the_roots_the_open_files_and_their_imports`, and `navigation_tools_never_read_outside_root`, whose other cases run everywhere.
- Unix only, for other reasons: `a_subdirectory_that_cannot_be_read_is_reported_not_skipped` (`chmod 000`; Windows has no such mode bits), `only_regular_files_are_read_so_a_pipe_cannot_hang_the_run` (`mkfifo`; Windows has no named pipes in directories), `sarfar-bench`'s `process_runs_are_timed_and_their_output_and_status_kept` (`#!/bin/sh` stubs), and `outside_a_package_a_file_whose_name_has_a_colon_is_imported_as_before` (v0.59; a Windows file name cannot hold `:`, which is why a dependency import, `geo:shapes.sfr`, never meets one there).
- In `crates/sarfar/tests/audit_chain.rs`: `a_log_that_cannot_be_written_on_is_still_one_chain` is Unix only (`ulimit -f`, a limit on the size of a file), and `an_independent_script_verifies_the_log` runs `scripts/verify_audit_log.py` and says that it was skipped where there is no Python 3; the bytes it checks are also pinned, on every platform, by `the_hashes_are_the_documented_ones` (`crates/sarfarc/tests/chain.rs`).
- Linux only, in `crates/sarfar/tests/hard.rs` (hard limits, v0.80): `a_worker_that_dies_is_a_diagnostic_not_a_dead_command` (it finds the worker process through `/proc` and sends it a signal; a worker that dies on Windows ends with an exit code no command gives, which is `SFR-E0113` by the same rule, unit-tested everywhere), `an_outer_address_space_limit_is_kept_and_never_a_panic` (it needs `ulimit -v`, a limit on address space that only Linux enforces), `no_worker_is_left_behind` (it counts processes through `/proc`, and a worker is killed with its supervisor only where `PR_SET_PDEATHSIG` exists), `the_arguments_of_a_call_are_not_on_the_workers_command_line` (it reads `/proc/<pid>/cmdline` and `environ`), the check inside `hostile_calls_are_all_answered_within_bounds` (`hard_mcp.rs`) that the server has no child left, and `a_worker_that_cannot_be_started_is_a_diagnostic_too` (`hard_mcp.rs`: it removes the running server's binary, which Windows does not allow). Unix only: `a_reader_that_goes_away_ends_the_command_quietly` (a closed pipe) and the unit test `the_supervisor_touches_only_a_regular_log_file` (a symbolic link). The other hard-limit tests run everywhere; where they name what stopped a worker they follow the platform (`security.md`, "Two layers of limits"): the kernel stops a worker at its CPU time limit on Linux and macOS, the supervisor's clock on Windows, and the worker's own allocator enforces the memory limit on every platform. A test that starts workers gives them small limits (128 or 256 MiB, one or two seconds), puts a deadline on every wait, and never passes a large argument on a command line (Windows allows about 32 KB).
- In `crates/sarfar/tests/serve.rs` (`sarfar serve`, v0.85): `a_server_that_is_asked_to_end_ends_its_calls_first` and `a_log_that_nobody_reads_does_not_keep_the_server_from_ending` are Unix only (Windows has no signal to ask a process to end with), so is `a_full_disk_leaves_no_empty_log` (it needs `ulimit`), and `no_worker_outlives_its_call_or_its_server` Linux only (it finds workers through `/proc`, and only there is a worker ended with its server whatever ends it). The others start the real server on a free port of `127.0.0.1` everywhere. A test that waits for the server waits for something it can see (a line of its log, an audit log that appears), never for a time.
- The sandbox (v0.88): `crates/sarfar/src/sandbox/linux/tests.rs` is compiled only on 64-bit Linux on x86-64 and ARM64. Its tests start the test binary again, put the sandbox up as a worker does, and try to get out, with calls that `sarfar` itself has no code for. In `crates/sarfar/tests/sandbox.rs`, `the_kernel_refuses_what_the_interpreter_would_let_through` and `every_thread_of_the_worker_is_inside` are Linux only (`/proc`, and the wall itself). Each asks the kernel what it has, skips only what that is not enough for, and says `not run` with the reason. A change that makes the interpreter need another system call after the check has to add it to `sandbox/linux.rs`, for both processors: `strace -f sarfar run --sandbox=on ...` shows a refused one as `EPERM` or `ENOSYS`.
- `crates/sarfarc/tests/databases_real.rs` (v0.86) needs a PostgreSQL server and runs only where `SARFAR_TEST_POSTGRES` names one; without it every test in it says `not run` and passes. `scripts/test_databases.sh` starts a server of its own with a standby (it was written with PostgreSQL 16; `merge` needs 15), runs them, and removes it. CI does not run it, so run it for every change of `crates/sarfarc/src/db/`, `interpreter/db.rs`, or `types/db.rs`. The other tests of databases (`databases.rs` in both crates) have a fake server, `crates/sarfarc/tests/support/pg.rs`, on a free port of `127.0.0.1`, and run everywhere. A `console` block cannot show a command that needs a database: write it as a `text` block, which nothing checks, and have `databases_real.rs` compare the output with the docs, as it does for `examples/warehouse.sfr`.
- Not on macOS: `a_path_that_is_not_utf8_is_reported_and_the_rest_still_run`, because its file systems refuse a name that is not UTF-8. On Windows it uses an unpaired surrogate, which NTFS accepts, and `a_non_utf8_argument_is_a_clean_error_not_a_panic` does the same for arguments.

On Linux, `a_workspace_behind_a_symbolic_link_keeps_the_editors_uris` makes the link that macOS has for its temporary directory (`/var` is `/private/var`), so the LSP's v0.47 rule, answering with the URIs the editor uses, is tested on both.

Clippy runs on Linux only. To catch code that only Windows compiles, such as a variable that is only changed under `#[cfg(unix)]`, also run `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings` (after `rustup target add x86_64-pc-windows-gnu`; checking needs no linker).

## Scope

v0.24 is a lexer, parser, dedicated type checker, move and borrow checker, interpreter, test runner, diagnostics, formatter, and CLI. Do not add regions, stored references, native code generation, a package manager, a standard library, or a benchmark harness in a drive-by change. Those have homes on `docs/roadmap.md`.

If a change would drop the Rust implementation or alter a core form in `docs/grammar.md` (`main`, `:=`, `mut` with `=`, function syntax, `echo`, interpolation), stop and write the decision down. Do not take it silently.

## Benchmarks

`bench/` holds the benchmark suite (v0.49). Each `bench/<name>.sfr` takes its size as an argument and prints one line, a checksum; `bench/rust/<name>.rs` does the same work in idiomatic Rust and prints the same line, and `bench/python/<name>.py` does it in ordinary Python, standard library only (`match.py` and `rules.py` need Python 3.10); `bench/suite.json` records the sizes and the checksums. Run the suite from the repository root, with nothing else busy on the machine:

```sh
cargo run --release -p sarfar-bench
```

It builds `target/release/sarfar` and the Rust programs (`rustc -C opt-level=3 -C codegen-units=1`), checks every checksum at two sizes in both languages, then makes 2 untimed warmup runs and 10 timed runs of each program in each language, checking each one again. A wrong or failed run stops it, and it writes nothing. Otherwise it writes `bench/results/<date>-<commit>.json` and a markdown table beside it. `--check` builds and checks without timing; `--render FILE` prints the table of a results file. The timed suite is not part of `cargo test`; a smoke test there runs each program at its tiny size, the Python ones where a Python 3.10 or later is found. CI (`scripts/ci.sh`) runs those smoke tests and `sarfar-bench`'s own tests, and builds the runner with the minimum Rust version, but it never times the suite.

Two more options measure SARFAR against something else in the same run:

```sh
cargo run --release -p sarfar-bench -- --baseline /path/to/earlier/sarfar --python python3
```

- `--baseline PATH` also runs an earlier `sarfar` binary, and reports baseline / SARFAR: how many times faster than it the measured one is. Build it from the tag of its version (`cargo build --release -p sarfar`), so that anyone can build it again. It has to run today's `bench/*.sfr`.
- `--python PATH` also runs `bench/python/` with that interpreter (a path, or a command such as `python3`), and reports SARFAR / Python.

With either, everything is checked first as before, and then for each program SARFAR, the baseline, Rust, and Python take turns, one run each, so that a busy moment on the machine falls on all of them. The results file records both versions, and a wrong or failed run of any of them stops the suite. Without them the run is what it was: SARFAR's runs, then Rust's.

`sarfar serve` has a load script of its own (v0.85), standard library only, which measures the requests per second and the latency of one small call, with and without workers kept ready, and of `sarfar call` for comparison:

```sh
cargo build --release -p sarfar
python3 bench/serve/load.py target/release/sarfar
```

It checks every answer, and writes `bench/results/<date>-<commit>-serve.json` with its table as Markdown.

- Published numbers come only from a results file committed under `bench/results/`, and each says which version and commit it measured. `docs/benchmarks.md`, the README, and any other document quote only those, with the file they come from; the tables come from `sarfar-bench --render`. Never a number from an uncommitted run or from memory.
- `bench/sandbox.py BINARY --write` times what the sandbox adds to a run and to a call of `sarfar serve` (v0.88), and writes its own results file.
- `bench/limits.py OLD NEW` times the same programs under limits and with an audit log, and writes its own results file.
- A program, its size, or its checksum is part of the suite: change the SARFAR, Rust, and Python versions and `bench/suite.json` together, then rerun the suite and commit the new results, or say plainly that the published ones are from the earlier suite.

## Changing the interpreter

A program's output, diagnostics, step count, counted memory, and audit log are promises: tests, limits, and logs of earlier runs rest on them. A change that means to keep them, such as one for speed (v0.83), is checked against a release build of the version before it:

```sh
python3 scripts/compare_runs.py OLD NEW    # every program in the repository, those inside tests too, under many limits: about 3 minutes
python3 scripts/fuzz_runs.py OLD NEW       # random programs, for as long as `--time` says
python3 scripts/fuzz_typed.py OLD NEW      # well-typed random programs around hot loops, from a second generator: 500, or as long as `--time` says
python3 scripts/fuzz_business.py OLD NEW   # random programs with orders, rules, amounts, days, and texts that grow: a third generator, with the options of the second (v0.93)
python3 scripts/fuzz_currencies.py OLD NEW # random programs where plain `money` enters `money[EUR]`, with the same options (v0.93)
python3 scripts/mutate_programs.py OLD NEW # the programs of the repository and the accounting solutions, changed at random and put in loops, with the same options (v0.93)
python3 scripts/operand_runs.py OLD NEW    # each operation with each kind of operand, in a loop that turns often: about 2 minutes
```

Each prints the differences and exits with 1 when there is one. `python3 scripts/check_money.py NEW` needs no earlier version (v0.93): it works out in Python what programs of decimals, amounts, and days must print, from the rules in the documentation, and so also finds a fault that both versions have. Run it for every change of `decimal.rs`, `money.rs`, or how the interpreter handles them; give it `--short` with the eager build below. A change that means to move a number says so in the pull request and in `docs/roadmap.md`.

Code that runs often is compiled to work in registers (v0.89, `interpreter/flat`), after 40 turns or calls. `RUSTFLAGS="--cfg sarfar_eager" CARGO_TARGET_DIR=<another directory>` builds an interpreter that does so after 2, so that nearly every loop and call of a test or a random program meets it: give such a build to these scripts too when you change that module. Three tests of `variable_slots.rs`, which write down the memory peak of an audit log to the byte, do not pass in it.

Memory is counted by an estimate that must never be below the count of the program's values (v0.84, `interpreter/budget.rs`): whatever makes a value, or room for one, adds it to the estimate at once, and only what is certainly gone is taken off. A debug build compares the two as it runs and panics when that is broken, so run the tests in one. A change to when the memory is counted, and not to what counts, passes both scripts with `--peaks-may-differ`; one that sees something earlier than before, with `--earlier-memory-stops` too.

## Rules that keep the tree honest

- A behavior described as implemented needs a test.
- A command that does not exist yet must say it is not implemented and exit non-zero.
- Diagnostics use a stable `SFR-E` id from `docs/diagnostics.md`, and human output and JSON are two views of the same struct.
- Do not publish a performance or benchmark number that this repository did not measure.
- The interpreter is a prototype. Do not describe it as an LLVM backend or as a transpiler.
