# Benchmarks

SARFAR's benchmark suite (v0.49, roadmap phase 12): eight small programs run by SARFAR's **interpreter**, against the same work in Rust compiled with optimizations and, since v0.83, in Python, and against an earlier SARFAR. SARFAR has no native compiler yet, so this measures the interpreter prototype, not the language as it is planned. Read [what the numbers mean](#what-the-numbers-mean) before quoting any of them.

Every number under "Results" comes from one committed results file, [`bench/results/2026-12-29-856fccc.json`](../bench/results/2026-12-29-856fccc.json), and from nowhere else; "Under limits and with an audit log", "Entries over HTTP", "The sandbox", and "Earlier results" give their own files.

**Which version was measured:** v0.89.0 at commit `856fccc`, with v0.88.0 (commit `309c3b8`) as the baseline, in turn with it on the same machine.

## The programs

Each program is `bench/<name>.sfr` with a Rust counterpart, `bench/rust/<name>.rs`, and since v0.83 a Python one, `bench/python/<name>.py`. All take the size as their only argument and print one line, a checksum. `bench/suite.json` records the size that is timed, a tiny smoke size, and the checksum at each.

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
| `invoices` (v0.93) | An invoice run: structs with arrays of structs, `money`, functions that are lent them | Whole cents in `i64` |
| `ledger` (v0.93) | Entries booked to accounts in a `Map[string, money[USD]]`, and a map whose values are structs | `BTreeMap`, ordered as SARFAR's maps are; whole cents |
| `csv` (v0.93) | A text taken apart row by row into structs, with `?`, and another built with `+` | The amounts read and written by hand |
| `rules` (v0.93) | Orders held against rules, an enum whose variants have fields: `match` with guards | The same enum; whole cents |

Each Python program is written the ordinary way for Python, with its standard library. Three choices matter for the ratios. `sort.py` uses `list.sort` with a `key`, which is C code, where SARFAR's `sort_by` is a merge sort that its interpreter runs. `money.py` uses `decimal`, the usual choice for exact money in Python, where Rust uses whole cents in `i64`; Python with whole cents would be faster. `match.py` needs Python 3.10 for `match` and spends part of its time importing `dataclasses` and `enum`.

Each Rust program is written the ordinary way for Rust and computes the same result. It is not a line-by-line translation.

The last four, of the kinds of work that businesses run, joined the suite in v0.93. Results published before have the first eight only.

Since v0.70 `bench/money.sfr` writes its tax as `mul(net, rate, Rounding.HalfEven)` and its split as `split(total, 7, Leftover.Spread)`, because `net * rate` and `split(total, 7)` no longer compile. The arithmetic and both checksums are the same, and the Rust counterpart is unchanged, but the results of v0.46.0 were measured with the earlier text of that program: they are not a measurement of `mul`.

## How it was run

The exact command, from the repository root:

```sh
cargo run --release -p sarfar-bench -- --baseline /tmp/v088/sarfar --python python3
```

It measures the interpreter of the tree it runs in. `/tmp/v088/sarfar` is a release build of commit `309c3b8`, v0.88.0.

`sarfar-bench` (`crates/sarfar-bench`) builds `target/release/sarfar` with `cargo build --release -p sarfar` and each Rust program with `rustc --edition 2021 -C opt-level=3 -C codegen-units=1`. Before timing anything it runs every program in both languages at its smoke size and at its full size and checks each checksum; then it makes 2 untimed warmup runs and 10 timed runs of each program in each language, checking every one again. With a baseline or Python, the runs of one program take turns, SARFAR, baseline, Rust, Python, so that a busy moment of the machine meets all of them; without either, all runs of SARFAR come first. A wrong or failed run stops the suite, and nothing is written. The time of a run is the wall time from starting the process to its exit: for SARFAR that includes lexing, parsing, and checking the program and the prelude before interpreting it, for Python starting its interpreter, and for Rust starting the binary.

The table below is the output of `cargo run -p sarfar-bench -- --render bench/results/2026-12-29-856fccc.json`. Load averages are those of `/proc/loadavg` (1, 5, and 15 minutes) before the build and after the last timed run.

## Results

Measured 2026-12-29T00:16:04Z at commit 856fccc094b6138616ddd876fb212878e3779683.

- Machine: Intel(R) Xeon(R) Processor, 4 logical CPUs, Ubuntu 24.04.5 LTS, Linux 6.18.44-fc-v5796
- Load average (1, 5, 15 min): 1.19 1.98 1.96 at the start, 1.13 1.90 1.93 at the end
- SARFAR: sarfar 0.89.0, the interpreter, built with `cargo build --release -p sarfar`
- Baseline: sarfar 0.88.0, given as /tmp/v088/sarfar
- Rust: rustc 1.100.1 (20ddd0171 2026-11-25), `rustc --edition 2021 -C opt-level=3 -C codegen-units=1`
- Python: Python 3.13.18, `python3 bench/python/<name>.py`
- Runs: 2 warmups, then 10 timed runs of each program in each implementation, in turn (SARFAR, baseline, Rust, Python); wall time of the whole process

| Program | Exercises | Size | SARFAR median (min to max) | Baseline median (min to max) | Rust median (min to max) | Python median (min to max) | SARFAR / Rust | SARFAR / Python | Baseline / SARFAR |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| loops | integer loops and arithmetic (Collatz steps) | 10,000 | 15.4 ms (15.3 to 15.6) | 47.4 ms (47.2 to 50.5) | 2.23 ms (2.17 to 2.33) | 61.8 ms (61.5 to 62.4) | 6.9x | 0.25x | 3.1x |
| fib | recursion (naive Fibonacci) | 29 | 18.0 ms (17.7 to 18.2) | 65.8 ms (65.5 to 70.4) | 2.46 ms (2.37 to 2.50) | 56.4 ms (55.9 to 57.2) | 7.3x | 0.32x | 3.6x |
| sort | array building, `sort`, and the prelude's `sort_by` | 20,000 | 21.8 ms (21.6 to 22.3) | 74.1 ms (73.8 to 74.7) | 2.29 ms (2.25 to 2.36) | 21.3 ms (21.1 to 21.5) | 9.5x | 1.0x | 3.4x |
| strings | string building, `join`, `split`, and `parse_int` | 300,000 | 112 ms (111 to 114) | 145 ms (144 to 146) | 42.4 ms (41.8 to 42.6) | 114 ms (112 to 114) | 2.6x | 0.98x | 1.3x |
| maps | `Map[int, int]`, `Map[string, int]`, and `Set[int]` | 100,000 | 69.9 ms (69.0 to 71.3) | 94.7 ms (93.7 to 96.7) | 31.5 ms (31.3 to 32.7) | 67.5 ms (67.1 to 73.2) | 2.2x | 1.0x | 1.4x |
| match | `match` over enums with guards, nested, or-, and range patterns | 150,000 | 54.9 ms (54.6 to 55.3) | 54.4 ms (54.3 to 55.2) | 3.10 ms (3.06 to 3.18) | 145 ms (141 to 148) | 18x | 0.38x | 0.99x |
| closures | closures with `map`, `filter`, `fold`, and `count` | 20,000 | 16.4 ms (16.1 to 16.6) | 73.9 ms (73.4 to 74.4) | 2.07 ms (2.00 to 2.12) | 41.3 ms (40.6 to 42.1) | 7.9x | 0.40x | 4.5x |
| money | `decimal` and `money` arithmetic, rounding, `allocate`, `split` | 200,000 | 122 ms (121 to 122) | 119 ms (118 to 119) | 3.45 ms (3.35 to 3.48) | 186 ms (184 to 188) | 35x | 0.65x | 0.98x |

So on programs that work with numbers, call functions, or pass closures v0.89 is 3.1 to 4.5 times as fast as v0.88 (`loops`, `sort`, `fib`, `closures`); on text and maps 1.3 and 1.4 times; and `match` and `money` take what they took: their loops work with enums and decimals, which are not in registers. It is faster than Python on five of the eight (`loops`, `fib`, `closures`, `match`, `money`) and level with it, within 4%, on three (`strings`, `sort`, `maps`). Optimized Rust stays 2.2 to 35 times faster.

### Under limits and with an audit log

A step limit, a memory limit, and an audit log make the interpreter count what a program does, and `--strict`, `sarfar mcp`, and a call that is audited run that way. `python3 bench/limits.py /tmp/v088/sarfar target/release/sarfar --runs 5 --write 2026-12-29-856fccc` times the same programs so, and wrote [`bench/results/2026-12-29-856fccc-limits.json`](../bench/results/2026-12-29-856fccc-limits.json).

Measured 2026-12-29T00:16:04Z at commit 856fccc094b6138616ddd876fb212878e3779683.

- Machine: 4 logical CPUs, Linux-6.18.44-fc-v5796-x86_64-with-glibc2.39
- Load average (1, 5, 15 min): 1.13 1.90 1.93 at the start, 1.29 1.79 1.89 at the end
- sarfar 0.88.0 → sarfar 0.89.0, release builds
- Medians of 5 runs, in turn, in ms; wall time of the whole process
- Limits: `--max-steps 100000000000`, `--max-memory 1G`; the log with `--audit-max-records 1000000000 --audit-max-bytes 4G`

| Program | plain | step limit | memory limit | both limits | audit log | Records |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| loops | 47 → 16 | 50 → 17 | 55 → 17 | 55 → 17 | 56 → 19 | 3 |
| fib | 66 → 18 | 99 → 23 | 109 → 26 | 109 → 25 | 110 → 26 | 3 |
| sort | 75 → 23 | 92 → 25 | 97 → 25 | 98 → 25 | 100 → 26 | 3 |
| strings | 146 → 114 | 288 → 285 | 300 → 299 | 316 → 315 | 325 → 320 | 3 |
| maps | 95 → 70 | 190 → 185 | 193 → 188 | 207 → 202 | 198 → 194 | 3 |
| match | 55 → 55 | 87 → 86 | 86 → 86 | 107 → 106 | 400 → 399 | 172,567 |
| closures | 74 → 17 | 96 → 27 | 105 → 27 | 105 → 28 | 106 → 28 | 3 |
| money | 119 → 122 | 244 → 232 | 251 → 238 | 253 → 241 | 1398 → 1403 | 600,004 |

What runs in registers is counted there too, so `loops`, `fib`, `sort`, and `closures` keep their gain under every limit. `strings` and `maps` do not: a counted run charges the copies that a plain run leaves out, so it makes them. The last column counts the records of the log: `match` and `money` round in their loops, and each rounding is a record of its own with a hash, written before the program goes on.

## What the numbers mean

- They compare an **interpreter prototype** with **native code** from `rustc -C opt-level=3`, and with another interpreter, CPython. SARFAR has no compiler backend (roadmap phase 8), so nothing here measures native SARFAR code, and nothing here predicts how fast a native SARFAR build would be.
- It is one run of the suite on **one virtual machine** with 4 CPUs; the load average at the start and end of the run is above. The minimum and maximum show the spread of the 10 timed runs. There are no confidence intervals and no repeated runs on other machines, so small differences between rows mean nothing.
- The machine loads a small library into every process that watches its memory (`LD_PRELOAD`), which adds a little to each allocation. It was left in place for every program. An interpreter that allocates more, as v0.82 did, pays more for it; in a count of instructions it was about 2% of v0.82's.
- Six of the eight Rust programs take 2 to 3.5 ms per run. Every time includes starting the process, which this suite does not measure apart from the work, and in runs this short it may be much of the time, so those ratios are the least precise. A ratio is one median over the other, nothing more, and no average is given.
- The implementations do not do identical machine work. SARFAR checks every `int` operation for overflow; Rust's release build does not, and Python's integers grow instead. SARFAR's `map` and `filter` build new arrays, and the Rust version collects them likewise, but its `split` borrows slices where SARFAR copies strings. SARFAR's built-in `sort` is Rust's sort over the interpreter's values, while `sort_by` is a merge sort the interpreter runs.
- The programs are small and were written for this suite. They are not real applications, and they do not measure memory use, compile time, or start-up on their own.

These results say how long these eight programs took on this machine, on this day. They do not say that SARFAR is fast or slow in general.

## What made v0.89 faster

A loop that has turned 40 times, or a function that was called 40 times, is compiled while the program runs: from the operations of the interpreter to shorter instructions over a list of 8-byte cells, in which every `int`, `bool`, and `float` variable has its own ([roadmap.md](roadmap.md), v0.89). One instruction does what three or four operations did, a function that uses only such values is called without a frame, and a small one is put where it is called. An instruction that cannot do its work (an overflow, an index out of bounds, a limit that comes near) changes nothing and gives the run back to the operations, so errors, steps, and limits are theirs, as before. It is not machine code, and it is written in safe Rust.

## What made v0.84 faster

Three things, each found in a profile of v0.83 ([roadmap.md](roadmap.md), v0.84). **Reading in place:** a loop over an array, a comparison, and a built-in that only reads took a copy of the variable first; now they read it where it is, when nothing in the loop can change it. **Calls:** the frame of a call is smaller and holds nothing to free, and its arguments move straight to their places. **Counting:** the memory estimate now also goes down when something is freed, so the values are counted again only near the limit, or, for an audit log, when the largest count so far may have grown by an eighth; and a record of the log is written into one buffer with small-number arithmetic and a faster SHA-256.

## What made v0.83 faster

A profile of v0.82 showed most of its time in three places: looking variables up by name (each block had a hash table of its variables), allocating and freeing small blocks of memory, and copying values through a list of work to do even when the value was one number. v0.83 gives every variable a fixed place when the program is compiled, makes a value half as large, and runs common groups of operations, such as comparing a variable with a number and jumping, in one go ([roadmap.md](roadmap.md), v0.83). What a program prints, where a limit stops it, and what its audit log says did not change: `scripts/compare_runs.py` and `scripts/fuzz_runs.py` run two binaries on thousands of programs and compare every byte ([v0.83-verification.md](v0.83-verification.md)).

## Earlier results

**v0.84.0** ([`bench/results/2026-12-25-649d4c9.json`](../bench/results/2026-12-25-649d4c9.json)), on a machine of the same kind, with v0.83.0 as the baseline. v0.85 to v0.88 were not about speed: v0.88, the baseline above, takes these times within about 5%.

Measured 2026-12-25T04:02:16Z at commit 649d4c9d1074b5690d684bf24a542bcfa4d0f88c.

- Machine: Intel(R) Xeon(R) Processor, 4 logical CPUs, Ubuntu 24.04.5 LTS, Linux 6.18.44-fc-v5705
- Load average (1, 5, 15 min): 2.00 1.70 2.12 at the start, 1.55 1.62 2.07 at the end
- SARFAR: sarfar 0.84.0, the interpreter, built with `cargo build --release -p sarfar`
- Baseline: sarfar 0.83.0, given as /tmp/v083/sarfar
- Rust: rustc 1.100.1 (20ddd0171 2026-11-25), `rustc --edition 2021 -C opt-level=3 -C codegen-units=1`
- Python: Python 3.13.18, `python3 bench/python/<name>.py`
- Runs: 2 warmups, then 10 timed runs of each program in each implementation, in turn (SARFAR, baseline, Rust, Python); wall time of the whole process

| Program | Exercises | Size | SARFAR median (min to max) | Baseline median (min to max) | Rust median (min to max) | Python median (min to max) | SARFAR / Rust | SARFAR / Python | Baseline / SARFAR |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| loops | integer loops and arithmetic (Collatz steps) | 10,000 | 46.7 ms (46.5 to 47.5) | 49.3 ms (49.1 to 49.6) | 2.30 ms (2.26 to 2.40) | 62.0 ms (61.8 to 62.2) | 20x | 0.75x | 1.1x |
| fib | recursion (naive Fibonacci) | 29 | 65.5 ms (64.5 to 65.8) | 107 ms (107 to 108) | 2.47 ms (2.42 to 2.55) | 55.8 ms (55.5 to 56.6) | 27x | 1.2x | 1.6x |
| sort | array building, `sort`, and the prelude's `sort_by` | 20,000 | 73.1 ms (72.8 to 76.1) | 96.7 ms (96.2 to 97.8) | 2.32 ms (2.28 to 2.39) | 21.2 ms (21.0 to 21.5) | 32x | 3.5x | 1.3x |
| strings | string building, `join`, `split`, and `parse_int` | 300,000 | 138 ms (136 to 141) | 245 ms (243 to 248) | 40.0 ms (39.4 to 42.2) | 108 ms (107 to 109) | 3.4x | 1.3x | 1.8x |
| maps | `Map[int, int]`, `Map[string, int]`, and `Set[int]` | 100,000 | 93.8 ms (93.2 to 94.5) | 184 ms (183 to 188) | 31.5 ms (31.3 to 31.7) | 66.1 ms (65.2 to 67.5) | 3.0x | 1.4x | 2.0x |
| match | `match` over enums with guards, nested, or-, and range patterns | 150,000 | 53.7 ms (53.2 to 54.9) | 68.5 ms (68.0 to 68.8) | 3.11 ms (3.06 to 3.25) | 142 ms (140 to 146) | 17x | 0.38x | 1.3x |
| closures | closures with `map`, `filter`, `fold`, and `count` | 20,000 | 73.0 ms (72.5 to 73.5) | 104 ms (104 to 105) | 2.10 ms (2.02 to 2.20) | 41.1 ms (40.4 to 41.5) | 35x | 1.8x | 1.4x |
| money | `decimal` and `money` arithmetic, rounding, `allocate`, `split` | 200,000 | 120 ms (119 to 121) | 236 ms (234 to 238) | 3.50 ms (3.48 to 3.61) | 187 ms (184 to 209) | 34x | 0.64x | 2.0x |

So v0.84 takes between half as long as v0.83 (`maps`, `money`) and nearly as long (`loops`), and v0.83 was 4.0 to 14 times as fast as v0.82 ("Earlier results"). It is faster than Python on three of the eight (`match`, `money`, and `loops`) and slower on five, from 1.2 times (`fib`) to 3.5 times (`sort`). Optimized Rust stays 3.0 to 35 times faster.

The same programs under limits and with an audit log (`python3 bench/limits.py /tmp/v083/sarfar target/release/sarfar --runs 5 --write 2026-12-25-649d4c9`; [`bench/results/2026-12-25-649d4c9-limits.json`](../bench/results/2026-12-25-649d4c9-limits.json)):

Measured 2026-12-25T04:03:21Z at commit 649d4c9d1074b5690d684bf24a542bcfa4d0f88c.

- Machine: 4 logical CPUs, Linux-6.18.44-fc-v5705-x86_64-with-glibc2.39
- Load average (1, 5, 15 min): 0.90 1.43 1.98 at the start, 1.04 1.29 1.85 at the end
- sarfar 0.83.0 → sarfar 0.84.0, release builds
- Medians of 5 runs, in turn, in ms; wall time of the whole process
- Limits: `--max-steps 100000000000`, `--max-memory 1G`; the log with `--audit-max-records 1000000000 --audit-max-bytes 4G`

| Program | plain | step limit | memory limit | both limits | audit log | Records |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| loops | 50 → 48 | 50 → 50 | 128 → 55 | 128 → 55 | 130 → 56 | 3 |
| fib | 110 → 66 | 108 → 98 | 261 → 109 | 261 → 109 | 260 → 110 | 3 |
| sort | 97 → 74 | 98 → 92 | 234 → 96 | 235 → 97 | 249 → 100 | 3 |
| strings | 246 → 139 | 395 → 280 | 1066 → 296 | 1083 → 308 | 979 → 312 | 3 |
| maps | 184 → 94 | 219 → 181 | 476 → 184 | 490 → 199 | 480 → 185 | 3 |
| match | 68 → 54 | 88 → 84 | 371 → 84 | 398 → 104 | 1417 → 392 | 172,567 |
| closures | 105 → 74 | 105 → 93 | 304 → 102 | 307 → 103 | 311 → 105 | 3 |
| money | 235 → 120 | 245 → 248 | 386 → 255 | 391 → 258 | 4075 → 1362 | 600,004 |

A memory limit made v0.83 take 1.6 to 5.5 times as long as a plain run of its own. In v0.84 it takes 1.1 to 2.1 times as long. The last column counts the records of the log: `match` and `money` round in their loops, and each rounding is a record of its own with a hash, written before the program goes on. A step limit alone gains less (`money` nothing), because the reads that v0.84 does in place are for runs that count nothing: a counted copy is charged, so it is made.

**v0.83.0** ([`bench/results/2026-12-25-8c7f6fc.json`](../bench/results/2026-12-25-8c7f6fc.json)), on the same machine, with v0.82.0 as the baseline.

Measured 2026-12-25T01:01:37Z at commit 8c7f6fc0f3d88d91c9945734cbef309a2fe7ab77.

- Machine: Intel(R) Xeon(R) Processor, 4 logical CPUs, Ubuntu 24.04.5 LTS, Linux 6.18.44-fc-v5705
- Load average (1, 5, 15 min): 2.14 2.76 3.37 at the start, 1.15 2.18 3.08 at the end
- SARFAR: sarfar 0.83.0, the interpreter, built with `cargo build --release -p sarfar`
- Baseline: sarfar 0.82.0, given as /tmp/v082/sarfar
- Rust: rustc 1.100.1 (20ddd0171 2026-11-25), `rustc --edition 2021 -C opt-level=3 -C codegen-units=1`
- Python: Python 3.13.18, `python3 bench/python/<name>.py`
- Runs: 2 warmups, then 10 timed runs of each program in each implementation, in turn (SARFAR, baseline, Rust, Python); wall time of the whole process

| Program | Exercises | Size | SARFAR median (min to max) | Baseline median (min to max) | Rust median (min to max) | Python median (min to max) | SARFAR / Rust | SARFAR / Python | Baseline / SARFAR |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| loops | integer loops and arithmetic (Collatz steps) | 10,000 | 49.2 ms (49.0 to 49.4) | 701 ms (688 to 711) | 2.29 ms (2.24 to 2.58) | 61.9 ms (61.4 to 64.4) | 21x | 0.79x | 14x |
| fib | recursion (naive Fibonacci) | 29 | 107 ms (107 to 122) | 1079 ms (1069 to 1093) | 2.46 ms (2.41 to 3.03) | 56.2 ms (55.6 to 62.8) | 44x | 1.9x | 10x |
| sort | array building, `sort`, and the prelude's `sort_by` | 20,000 | 95.9 ms (95.2 to 96.8) | 1063 ms (1044 to 1069) | 2.30 ms (2.22 to 2.39) | 20.8 ms (20.6 to 21.0) | 42x | 4.6x | 11x |
| strings | string building, `join`, `split`, and `parse_int` | 300,000 | 239 ms (236 to 241) | 957 ms (950 to 970) | 38.5 ms (37.9 to 38.9) | 104 ms (103 to 106) | 6.2x | 2.3x | 4.0x |
| maps | `Map[int, int]`, `Map[string, int]`, and `Set[int]` | 100,000 | 185 ms (183 to 188) | 898 ms (893 to 915) | 31.5 ms (31.2 to 32.3) | 65.4 ms (64.2 to 67.3) | 5.9x | 2.8x | 4.9x |
| match | `match` over enums with guards, nested, or-, and range patterns | 150,000 | 68.5 ms (67.9 to 69.5) | 842 ms (831 to 853) | 3.07 ms (2.99 to 3.28) | 142 ms (140 to 146) | 22x | 0.48x | 12x |
| closures | closures with `map`, `filter`, `fold`, and `count` | 20,000 | 103 ms (102 to 114) | 906 ms (901 to 934) | 2.04 ms (1.94 to 2.14) | 40.4 ms (39.8 to 40.8) | 51x | 2.6x | 8.8x |
| money | `decimal` and `money` arithmetic, rounding, `allocate`, `split` | 200,000 | 235 ms (234 to 238) | 1004 ms (993 to 1010) | 3.46 ms (3.40 to 3.53) | 186 ms (183 to 191) | 68x | 1.3x | 4.3x |

**v0.46.0** ([`bench/results/2026-12-11-35413bc.json`](../bench/results/2026-12-11-35413bc.json)), on another machine. Since v0.70 `bench/money.sfr` is written differently, as said above.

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

**v0.80.0 against Python**, measured on 2026-12-22 on the same shared 12-CPU Linux machine as v0.46.0, SARFAR release build and CPython 3.12.3, 11 runs each, median (min to max) of the wall time with start-up included. This table was made by hand, before `sarfar-bench` could run Python, and has no results file.

| Program | Size | SARFAR | Python | SARFAR / Python |
| --- | ---: | ---: | ---: | ---: |
| loops | 10,000 | 756 ms (718 to 798) | 56 ms (51 to 59) | 14x |
| fib | 29 | 1108 ms (1066 to 1343) | 57 ms (55 to 65) | 19x |

## Entries over HTTP (v0.85)

How many calls `sarfar serve` ([serving.md](serving.md)) answers in a second, and how long a client waits for one. Every number is from [`bench/results/2026-12-25-790a065-serve.json`](../bench/results/2026-12-25-790a065-serve.json), written by [`bench/serve/load.py`](../bench/serve/load.py):

```sh
cargo build --release -p sarfar
python3 bench/serve/load.py target/release/sarfar
```

The call is `vat` of `examples/calling.sfr`: one multiplication and one rounding, so what is measured is everything around the work and not the interpreter. A client opens a connection, sends one request, reads the whole answer, and sends the next. The clients and the server share the machine. Every answer was checked.

Measured 2026-12-25T04:14:28Z at commit 790a06570204088343217ecd16a778190eca6986.

- Machine: Intel(R) Xeon(R) Processor, 4 logical CPUs, Linux-6.18.44-fc-v5705-x86_64-with-glibc2.39
- Load average (1, 5, 15 min): 1.95 2.39 2.24 at the start, 5.25 3.15 2.51 at the end
- sarfar 0.85.0, release build, `examples/calling.sfr`, `POST /call/vat`; 10 seconds for each row; the clients ran on the same machine

| What | Clients | Requests | Requests/s | Median | 95% | 99% | Longest |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `sarfar call --strict`, a process for each call | 1 | 1462 | 146 | 6.6 ms | 8.6 ms | 13.2 ms | 21.5 ms |
| no worker ready (`--ready-workers 0`), 20 ms between requests | 1 | 374 | - | 6.4 ms | 8.6 ms | 11.1 ms | 12.4 ms |
| no worker ready (`--ready-workers 0`) | 1 | 1826 | 183 | 5.3 ms | 6.3 ms | 8.6 ms | 15.7 ms |
| no worker ready (`--ready-workers 0`) | 4 | 5804 | 580 | 6.6 ms | 9.9 ms | 11.7 ms | 17.3 ms |
| no worker ready (`--ready-workers 0`) | 16 | 5325 | 532 | 29.9 ms | 35.5 ms | 39.1 ms | 57.0 ms |
| workers ready (the default), 20 ms between requests | 1 | 448 | - | 2.0 ms | 3.7 ms | 5.1 ms | 9.8 ms |
| workers ready (the default) | 1 | 4644 | 464 | 1.7 ms | 4.4 ms | 5.3 ms | 14.7 ms |
| workers ready (the default) | 4 | 5948 | 595 | 6.2 ms | 12.6 ms | 16.4 ms | 46.5 ms |
| workers ready (the default) | 16 | 5422 | 542 | 29.1 ms | 38.2 ms | 43.1 ms | 71.5 ms |
| `GET /health`, a request that makes no call | 1 | 96198 | 9620 | 0.1 ms | 0.1 ms | 0.2 ms | 6.1 ms |

- **A call costs a process.** With the machine full, four cores made about 530 to 600 of these calls a second, with and without workers kept ready: each call has a process of its own, which starts, checks the program (the standard prelude and the file), and ends. That is the price of the isolation.
- **Workers kept ready take the start and the check out of the wait**, as long as calls do not come faster than workers can be made ready: the median of a request was 2.0 ms in place of 6.4 ms when one came every 20 ms. Under full load they are used up, and the wait is the same.
- **It is one run on one virtual machine**; the load averages are above. The 95% and 99% columns hold the pauses of that machine too. The program is small: a longer one takes longer to check, for each worker.
- `sarfar call --strict` in the first row is started from Python, which is part of its time.

## The sandbox (v0.88)

What the sandbox (`security.md`, "The sandbox") adds to a run and to a call, each command 500 times with `--sandbox=on` and `--sandbox=off` in turn, medians of the wall time in ms, on the machine of "How it was run" with other work now and then. From [`bench/results/2026-12-25-a368983-sandbox.json`](../bench/results/2026-12-25-a368983-sandbox.json), which `python3 bench/sandbox.py target/release/sarfar --write` wrote: v0.88.0 at commit `a368983`.

| | with the sandbox | without | difference |
| --- | ---: | ---: | ---: |
| `sarfar run --strict`, no grant | 6.64 | 6.33 | 0.30 |
| `sarfar run --strict`, a directory granted and a file read | 6.53 | 6.25 | 0.28 |
| `sarfar serve`, one call at a time | 2.27 | 2.00 | 0.27 |
