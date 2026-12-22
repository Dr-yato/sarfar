# Benchmarks

The first results of SARFAR's benchmark suite (v0.49, roadmap phase 12): eight small programs run by SARFAR's **tree-walking interpreter**, against the same work in Rust compiled with optimizations. SARFAR has no native compiler yet, so this measures the interpreter prototype, not the language as it is planned. Read [what the numbers mean](#what-the-numbers-mean) before quoting any of them.

Every number on this page comes from one committed results file, [`bench/results/2026-12-11-35413bc.json`](../bench/results/2026-12-11-35413bc.json), and from nowhere else.

**Which version was measured:** v0.46.0, the interpreter at commit `35413bc` (the integrated v0.46), with the suite's own files added. The suite ran before v0.47, v0.48, and v0.49 were integrated, and it was not run again for v0.49.0, so nothing on this page measures v0.47.0 or later.

## The programs

Each program is `bench/<name>.sfr` with a Rust counterpart, `bench/rust/<name>.rs`. Both take the size as their only argument and print one line, a checksum. `bench/suite.json` records the size that is timed, a tiny smoke size, and the checksum at each.

| Program | Exercises | Rust counterpart |
| --- | --- | --- |
| `loops` | `for` over a range, `while`, `%`, `/`, `*`, `+` on `int` (the Collatz steps of 1 to n) | The same loops on `i64` |
| `fib` | Calls and returns (naive doubly recursive Fibonacci) | The same recursion |
| `sort` | `push` to build an array, the built-in `sort`, and the prelude's stable `sort_by`, a merge sort written in SARFAR, with a closure | `Vec::push`, `sort_unstable`, and the stable `sort_by_key` |
| `strings` | Interpolation, `join`, `split`, `parse_int`, `contains`, `upper`, `len` | `format!`, `join`, `split` into borrowed slices, `parse` |
| `maps` | `Map[int, int]`, `Map[string, int]`, and `Set[int]`: `get`, `insert`, `has`, and loops in key order | `BTreeMap` and `BTreeSet`, since SARFAR keeps keys in order |
| `match` | `match` over an enum with guards, a nested field pattern, or-patterns, and range patterns | The same `enum` and `match` |
| `closures` | Closures that capture a value, through the prelude's `map`, `filter`, `fold`, and `count` | Iterator chains, collected where SARFAR builds an array |
| `money` | `decimal` and `money`: `money * int`, `round_to` (half away from zero), money times a `decimal` (half to even), sums, `allocate`, `split` | Whole cents in `i64`, with the same rounding written out, since Rust's standard library has no decimal type |

Each Rust program is written the ordinary way for Rust and computes the same result. It is not a line-by-line translation.

Since v0.70 `bench/money.sfr` writes its tax as `mul(net, rate, Rounding.HalfEven)` and its split as `split(total, 7, Leftover.Spread)`, because `net * rate` and `split(total, 7)` no longer compile. The arithmetic and both checksums are the same, and the Rust counterpart is unchanged, but the results below were measured with the earlier text of that program: they are not a measurement of `mul`.

## How it was run

The exact command, from the repository root:

```sh
cargo run --release -p sarfar-bench
```

It measures the interpreter of the tree it runs in. The results below are of the v0.46.0 interpreter: `crates/sarfarc` and `crates/sarfar` as at commit `35413bc`, with this suite's files added but not yet committed (the results file lists them).

`sarfar-bench` (`crates/sarfar-bench`) builds `target/release/sarfar` with `cargo build --release -p sarfar` and each Rust program with `rustc --edition 2021 -C opt-level=3 -C codegen-units=1`. Before timing anything it runs every program in both languages at its smoke size and at its full size and checks each checksum; then it makes 2 untimed warmup runs and 10 timed runs of each program in each language, SARFAR first, checking every one again. A wrong or failed run stops the suite, and nothing is written. The time of a run is the wall time from starting the process to its exit: for SARFAR that includes lexing, parsing, and checking the program and the prelude before interpreting it, and for Rust starting the binary.

The table below is the output of `cargo run -p sarfar-bench -- --render bench/results/2026-12-11-35413bc.json`. Load averages are those of `/proc/loadavg` (1, 5, and 15 minutes) before the build and after the last timed run.

## Results

Measured 2026-12-11T23:08:33Z at commit 35413bc554eda76564518df0b682540cef5b0682, with uncommitted changes to 32 paths.

- Machine: AMD EPYC Processor (with IBPB), 12 logical CPUs, Ubuntu 24.04.5 LTS, Linux 6.8.0-151-generic
- Load average (1, 5, 15 min): 0.86 1.35 1.40 at the start, 1.55 1.44 1.42 at the end
- SARFAR: sarfar 0.46.0, the tree-walking interpreter, built with `cargo build --release -p sarfar`
- Rust: rustc 1.100.1 (20ddd0171 2026-11-25), `rustc --edition 2021 -C opt-level=3 -C codegen-units=1`
- Runs: 2 warmups, then 10 timed runs of each program in each language; wall time of the whole process

| Program | Exercises | Size | SARFAR median (min to max) | Rust median (min to max) | SARFAR / Rust |
| --- | --- | ---: | ---: | ---: | ---: |
| loops | integer loops and arithmetic (Collatz steps) | 10,000 | 874 ms (816 to 955) | 1.77 ms (1.48 to 2.14) | 495x |
| fib | recursion (naive Fibonacci) | 29 | 1165 ms (1074 to 1282) | 2.05 ms (1.75 to 3.05) | 569x |
| sort | array building, `sort`, and the prelude's `sort_by` | 20,000 | 1237 ms (1159 to 1327) | 2.54 ms (2.13 to 3.40) | 487x |
| strings | string building, `join`, `split`, and `parse_int` | 300,000 | 1073 ms (1004 to 1153) | 42.4 ms (39.3 to 59.4) | 25x |
| maps | `Map[int, int]`, `Map[string, int]`, and `Set[int]` | 100,000 | 890 ms (818 to 1241) | 30.5 ms (29.2 to 34.1) | 29x |
| match | `match` over enums with guards, nested, or-, and range patterns | 150,000 | 921 ms (888 to 961) | 2.80 ms (2.61 to 3.27) | 329x |
| closures | closures with `map`, `filter`, `fold`, and `count` | 20,000 | 916 ms (873 to 988) | 2.19 ms (1.71 to 3.03) | 419x |
| money | `decimal` and `money` arithmetic, rounding, `allocate`, `split` | 200,000 | 808 ms (760 to 901) | 3.05 ms (2.94 to 3.68) | 265x |

## What the numbers mean

- They compare a **tree-walking interpreter prototype** with **native code** from `rustc -C opt-level=3`. SARFAR has no compiler backend (roadmap phase 8), so nothing here measures native SARFAR code, and nothing here predicts how fast a native SARFAR build would be.
- It is one run of the suite on **one shared VPS** whose load varies; the load average at the start and end of the run is above. The minimum and maximum show the spread of the 10 timed runs. There are no confidence intervals and no repeated runs on other machines, so small differences between rows mean nothing.
- The interpreter measured is v0.46.0's, from commit `35413bc`. A later change to the interpreter is not measured until the suite is run again and its results committed.
- Six of the eight Rust programs take 1.5 to 3.7 ms per run. Every time includes starting the process, which this suite does not measure apart from the work, and in runs this short it may be much of the time, so those six ratios are the least precise. A ratio is one median over the other, nothing more. Across the eight programs the SARFAR median was 25 to 569 times the Rust median in this run; there is no single factor, and no average is given.
- The two sides do not do identical machine work. SARFAR checks every `int` operation for overflow; Rust's release build does not. SARFAR's `map` and `filter` build new arrays, and the Rust version collects them likewise, but its `split` borrows slices where SARFAR copies strings. SARFAR's built-in `sort` is Rust's sort over the interpreter's values, while `sort_by` is a merge sort the interpreter runs.
- The programs are small and were written for this suite. They are not real applications, and they do not measure memory use, compile time, or start-up on their own.

These results say how long these eight programs took on this machine, on this day, in SARFAR's interpreter and in optimized Rust. They do not say SARFAR is fast or slow in general, and they compare it with no language but Rust.

## Against Python

Measured on 2026-12-22 on the same shared 12-CPU Linux machine, SARFAR v0.80.0 (release build) and CPython 3.12.3, 11 runs each, median (min to max) of the wall time with start-up included. The programs are `bench/loops.sfr` and `bench/fib.sfr` and the same algorithms in `bench/python/`; both print the same result. Nothing else ran on purpose, but the machine was not idle.

| Program | Size | SARFAR | Python | SARFAR / Python |
| --- | ---: | ---: | ---: | ---: |
| loops | 10,000 | 756 ms (718 to 798) | 56 ms (51 to 59) | 14x |
| fib | 29 | 1108 ms (1066 to 1343) | 57 ms (55 to 65) | 19x |

So today's interpreter is slower than Python at integer loops and at calls. It looks variables up by name while it runs, which a compiler has no need to do. This is the baseline that the speed work of `roadmap.md` is measured against. Two programs do not describe a language; the other six have no Python version yet.
