#!/usr/bin/env python3
"""Look for an operation that two `sarfar` binaries do differently for some
kinds of operands.

Usage:
    python3 scripts/operand_runs.py OLD_BINARY NEW_BINARY [--jobs N]
        [--filter TEXT] [-- FLAGS FOR sarfar run ...]

An operation has other instructions in a loop that turns often (v0.89) for a
literal, a variable, a part of an array, and a value just made, and each pair
of these is a case of its own. This script writes them all: for each form in
FORMS, a program for each choice of operands from OPERANDS (for more than two
operands, a sample that is the same every time), whose loop turns 56 times. It
runs each program on both binaries, with the flags after `--` if there are
any, and compares what they print, and their exit codes. About 14,000
programs, one to two minutes. compare_runs.py and fuzz_runs.py compare much
more about a run, and fewer pairs of operands.

Exit status: 0 when no run differs, 1 when any does, 2 for a usage problem.
"""

import argparse
import itertools
import random
import re
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

OPERANDS = {
    "INT": """3|n|i|(n + i)|(i % 5)|-n|xs[i % 4]|xs[n % 4]|r|(if i % 2 == 0 { n } else { 7 })
        |twice(i)|add(n)|len(xs)|G|p.0|abs(n - i)|min(i, 9)|back(n)|seen.get(i).unwrap_or(2)
        |(if i % 3 == 0 {; n = n + 1; n * 2 } else { 2 })
        |(if i % 3 != 0 {; xs[1] = i; xs[0] = 2; 1 } else { n })
        |(match i % 4 { 0 { n } 1, 2 { i } else { 7 } })
        |(if ok {; mut z := 0; for j in 0..3 { z = z + j * n }; z } else { i })
        |(if n > 3 {; seen.insert(2, i); 3 } else { i })""",
    "BOOL": """true|ok|(i < n)|!ok|(ok && i > 3)|(ok or i % 3 == 0)|(n == 4)|even(i)|flags[i % 2]
        |(f < 9.0)|(if i % 3 == 0 {; ok = !ok; ok } else { true })""",
    "FLOAT": """0.5|f|(f + 1.0)|to_float(i)|-f|(f * g)|hs[i % 3]|half(i)
        |(if i % 3 == 0 {; f = f + 1.0; f } else { 0.5 })""",
    "TEXT": """"k"|t|"a{i % 3}"|ws[i % 2]|clone(t)
        |(if i % 3 == 0 {; t = "k"; clone(t) } else { "z" })""",
}
# `|` stands between operands, and `;` for the end of a line.
OPERANDS = {
    kind: [
        part.strip().replace(";", "\n").replace(" or ", " || ").replace("1, 2 {", "1 | 2 {")
        for part in parts.split("|")
    ]
    for kind, parts in OPERANDS.items()
}

FORMS = """
n = (INT + INT) % 1009
n = (INT - INT) % 1009
n = (INT * INT) % 1009
n = INT / (abs(INT) + 1)
n = INT % (abs(INT) + 1)
n = -(INT) % 1009
n = (INT + (INT - INT) * INT) % 1009
ok = INT < INT
ok = INT == INT
if INT >= INT { n = n + 1 }
if INT != INT && INT < INT { n = (n + 3) % 97 }
n = min(INT, INT)
n = max(INT, INT) % 1009
n = joined(INT, INT) % 1009
n = joined(joined(INT, INT), INT) % 1009
n = add2(INT, INT) % 1009
xs[abs(INT) % 4] = INT % 1009
hs[abs(INT) % 3] = FLOAT
flags[abs(INT) % 2] = BOOL
push(&mut ys, INT)
push(&mut fs, FLOAT)
push(&mut bs, BOOL)
push(&mut ts, TEXT)
seen.insert(INT, INT)
has.insert(INT, BOOL)
wide.insert(INT, FLOAT)
names.insert(TEXT, INT)
notes.insert(INT, TEXT)
some.insert(INT)
n = seen.get(INT).unwrap_or(INT) % 1009
ok = has.get(INT).unwrap_or(BOOL)
n = names.get(TEXT).unwrap_or(INT) % 1009
ok = seen.has(INT) == BOOL
ok = some.has(INT)
ok = names.has(TEXT)
f = FLOAT + FLOAT
ok = FLOAT < FLOAT
ok = BOOL == BOOL
ok = BOOL && BOOL || BOOL
t = "{INT}-{BOOL}"
t = "x{FLOAT}"
t = TEXT + "z"; if len(t) > 9 { t = "k" }
ok = TEXT < TEXT
for j in INT % 7..INT % 9 { n = (n + j) % 1009 }
repeat abs(INT) % 4 { n = (n * 3 + 1) % 1009 }
tup := (INT, BOOL, FLOAT); n = tup.0 % 1009; ok = tup.1
arr := [INT, INT, INT]; n = (arr[0] + arr[1] - arr[2]) % 1009
v := INT; w := INT; n = (v - w) % 1009
calls = held[abs(INT) % 3]; n = calls(INT) % 1009
other := &mut calls; other = if BOOL { held[1] } else { add }; n = calls(INT) % 1009
match INT { 3 { n = 4 } x if x > 20 { n = x % 1009 } else { n = 5 } }
"""

PROGRAM = """const G := 11
twice(a: int) -> int { return a * 2 }
joined(a: int, b: int) -> int {
    c := a - b
    if c > 5 { return c }
    return c * 3 + a
}
even(a: int) -> bool { return a % 2 == 0 }
half(a: int) -> float { return to_float(a) * 0.5 }
back(a: int) -> int {
    if a > 900 { return a }
    if a < 0 { return 1 }
    return back(a + 300) + 1
}
work(xs: &mut [int], r: &mut int) {
    mut n := 4
    mut ok := true
    mut f := 1.5
    g := 0.25
    mut t := "k"
    mut hs := [0.5, 1.5, 2.5]
    mut flags := [true, false]
    ws := ["k", "w"]
    p := (6, "p")
    by := r % 7 + 3
    add := fn(a: int) -> int { a + by }
    mut calls := add
    held := [add, twice, fn(a: int) -> int { a - by }]
    add2 := fn(a: int, b: int) -> int { a * 3 - b + by }
    mut ys: [int] := []
    mut fs: [float] := []
    mut bs: [bool] := []
    mut ts: [string] := []
    mut seen: Map[int, int] := {1: 5}
    mut has: Map[int, bool] := {1: true}
    mut wide: Map[int, float] := {1: 0.5}
    mut names: Map[string, int] := {"k": 5}
    mut notes: Map[int, string] := {1: "n"}
    mut some: Set[int] := {2, 3}
    for i in 0..56 {
        FORM
        ok = !ok
        f = f * 0.75 + 0.1
        r = (r + n) % 1009
        n = n % 1009
    }
    echo("{n} {ok} {f} {t} {hs} {flags} {r}")
    echo("{ys} {fs} {bs} {ts}")
    echo("{seen} {has} {wide} {names} {notes} {some} {xs}")
}
main {
    mut xs := [8, 1, 6, 2]
    mut r := 2
    work(&mut xs, &mut r)
}
"""
HOLE = re.compile(r"INT|BOOL|FLOAT|TEXT")
SAMPLE = 220  # programs for a form of more than two operands


def programs(only):
    for form in FORMS.strip().splitlines():
        if only not in form:
            continue
        kinds = [OPERANDS[kind] for kind in HOLE.findall(form)]
        if len(kinds) <= 2:
            choices = itertools.product(*kinds)
        else:
            rng = random.Random(form)
            choices = ([rng.choice(kind) for kind in kinds] for _ in range(SAMPLE))
        for chosen in choices:
            operands = iter(chosen)
            yield HOLE.sub(lambda _: next(operands), form.replace("; ", "\n"))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("old", metavar="OLD_BINARY")
    parser.add_argument("new", metavar="NEW_BINARY")
    parser.add_argument("--jobs", type=int, default=3)
    parser.add_argument("--filter", default="", metavar="TEXT", help="only forms with TEXT")
    argv = sys.argv[1:]
    at = argv.index("--") if "--" in argv else len(argv)
    args, flags = parser.parse_args(argv[:at]), argv[at + 1 :]
    differ = stopped = refused = 0
    with tempfile.TemporaryDirectory() as scratch, ThreadPoolExecutor(args.jobs) as pool:

        def runs(job):
            number, form = job
            (Path(scratch) / f"p{number}.sfr").write_text(PROGRAM.replace("FORM", form), encoding="utf-8")
            made = []
            for binary in (args.old, args.new):
                command = [Path(binary).resolve(), "run", f"p{number}.sfr", *flags]
                run = subprocess.run(command, capture_output=True, text=True, cwd=scratch, timeout=60)
                made.append((run.stdout, run.stderr, run.returncode))
            return form, made

        jobs = list(enumerate(programs(args.filter)))
        for form, (old, new) in pool.map(runs, jobs):
            if "error[" in old[1]:
                # The loop is reached unless the program does not check.
                refused += not re.search(r"SFR-E00(19|20|21)\b|SFR-E0064|SFR-E0109", old[1])
                stopped += 1
            if old != new:
                differ += 1
                if differ <= 10:
                    print(f"DIFF  {form}\n  old: {old}\n  new: {new}")
    print(f"programs: {len(jobs)}; {refused} do not check, {stopped - refused} stop with an error")
    print(f"differences: {differ}")
    return 1 if differ else 0


if __name__ == "__main__":
    sys.exit(main())
