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
    "DEC": """1.50d|d|(d + 0.125d)|to_decimal(i)|-d|ds[i % 3]|amount(m)|rate(i)|line.rate|RATE|big|(d * 1.5d)
        |div(d, 7d, 6, Rounding.HalfUp)|round_to(d, 1)|sums.get(i % 4).unwrap_or(d)|lines[i % 2].rate
        |(if i % 3 == 0 {; d = d + 0.25d; d } else { 0.5d })|div(1d, 3d, 18, Rounding.Down)""",
    "MONEY": """money(1.25d, "EUR")|m|(m + cent)|(m * 3)|-m|ms[i % 2]|line.price|fee(i)|lines[i % 2].price|much
        |mul(m, 0.19d, Rounding.HalfEven)|books.get("k").unwrap_or(m)|total(&line)
        |(if i % 3 == 0 {; m = m + cent; m } else { cent })|max(m, cent)""",
    "ANY": """m|any|money(2d, "EUR")|(any + any)|(any * 2)|cent""",
    "MODE": """Rounding.HalfUp|Rounding.HalfEven|Rounding.Floor|mode|modes[i % 7]|line.mode|mode_of(i)
        |(if i % 2 == 0 { mode } else { Rounding.Up })""",
    "DAY": """date(2024, 2, 29)|due|add_days(due, i)|days[i % 2]|line.day|end_of_month(due)""",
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
d = round_to(DEC + DEC, 4) % 1000d
d = round_to(DEC - DEC, 4) % 1000d
d = round_to(DEC, 6) * round_to(DEC, 6) % 1000d
d = DEC * 1.25d % 100d
d = DEC % (abs(DEC) + 1d)
d = DEC / 8d % 1000d
d = round_to(DEC, 2)
d = round_to(DEC, abs(INT) % 5, MODE) % 1000d
d = round_to(DEC, 3, MODE) % 1000d
d = mul(DEC, DEC, 4, MODE) % 1000d
d = div(DEC, DEC + 2000d, 7, MODE) % 1000d
d = -(DEC)
d = abs(DEC) % 1000d
d = min(DEC, DEC)
d = max(DEC, DEC) % 1000d
ok = DEC < DEC
if DEC == DEC { n = n + 1 }
if DEC >= DEC && DEC != DEC { n = n + 1 }
n = sign(DEC) + sign(MONEY)
m = mul(MONEY + MONEY, 0.5d, Rounding.Down)
m = mul(MONEY - MONEY, 0.5d, Rounding.HalfUp)
m = mul(MONEY, DEC, MODE); if abs(m) > money(500d, "EUR") { m = cent }
m = div(MONEY, 7d, MODE)
m = div(MONEY, abs(DEC) + 1d, MODE)
m = mul(MONEY, INT, Rounding.HalfUp); if abs(m) > money(500d, "EUR") { m = cent }
m = MONEY * INT; if abs(m) > money(500d, "EUR") { m = cent }
m = INT * MONEY; if abs(m) > money(500d, "EUR") { m = cent }
m = prorate(MONEY, INT, abs(INT) + 2, MODE); if abs(m) > money(500d, "EUR") { m = cent }
m = prorate(MONEY, 7, 31, MODE)
m = round_to(MONEY, 1, MODE)
m = money(round_to(DEC, 2), "EUR")
m = money(DEC, "EUR", MODE)
m = -(MONEY)
m = abs(MONEY)
m = min(MONEY, MONEY)
m = max(MONEY, cent)
ok = MONEY < MONEY
ok = MONEY == MONEY
if MONEY > MONEY { n = n + 1 }
if MONEY <= MONEY || MONEY != MONEY { n = n + 1 }
any = ANY + ANY; if i % 9 == 8 { any = money(2d, "USD") }
if i == 50 { any = money(2d, "USD") }; ok = ANY >= ANY
if ANY == ANY { any = money(3d, if i > 47 { "USD" } else { "EUR" }) }
any = abs(ANY); n = n + sign(ANY)
d = amount(ANY); push(&mut cs, ANY)
mode = MODE
ok = MODE == MODE
if MODE != MODE { n = n + 1 }
match MODE { HalfUp { n = 3 } HalfEven | Floor { n = 4 } Up { m = -m } else { n = 5 } }
due = add_days(DAY, INT % 90)
ok = DAY < DAY
if DAY == DAY { n = n + 1 }
n = days_between(DAY, DAY)
n = year(DAY) + month(DAY) * day(DAY) - weekday(DAY)
t = "{DEC} {MONEY}"
t = "{MODE} {DAY}"
push(&mut ps, MONEY)
push(&mut qs, DEC)
push(&mut os, MODE)
books.insert(TEXT, MONEY)
sums.insert(INT, DEC)
line.price = MONEY; line.rate = DEC
lines[abs(INT) % 2] = Line(price: MONEY, rate: DEC, count: INT, mode: MODE, day: DAY)
v := MONEY; w := DEC; m = mul(v, w % 3d, Rounding.HalfUp); if abs(m) > money(500d, "EUR") { m = cent }
rows := [MONEY, MONEY]; m = mul(sum(rows), 0.5d, Rounding.HalfDown)
for x in &ms { m = mul(m + x + MONEY, 0.3d, Rounding.HalfUp) }
m = owed(MONEY, DEC)
m = owed(owed(MONEY, DEC), DEC)
m = mul(plus(MONEY, MONEY), 0.4d, Rounding.Ceiling)
m = fee(INT)
"""

PROGRAM = """const G := 11
const RATE := 0.075d
struct Line { price: money[EUR], rate: decimal, count: int, mode: Rounding, day: date }
rate(a: int) -> decimal { return to_decimal(a % 9) * 0.05d }
fee(a: int) -> money[EUR] {
    if a % 7 == 3 { return money(0.99d, "EUR") }
    return money(to_decimal(a % 100) / 4d, "EUR")
}
owed(m: money[EUR], by: decimal) -> money[EUR] {
    if m < money(0d, "EUR") { return money(0.01d, "EUR") }
    return mul(m, by % 2d, Rounding.HalfEven) + money(0.05d, "EUR")
}
total(line: &Line) -> money[EUR] { return line.price * (line.count % 5) }
mode_of(a: int) -> Rounding { return if a % 3 == 0 { Rounding.HalfDown } else { Rounding.Ceiling } }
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
    mut d := 2.5d
    big := 123456789012345.678d
    mut ds := [0.5d, 1.25d, 3d]
    cent := money(0.01d, "EUR")
    much := money(90071992547409.93d, "EUR")
    mut m := money(10d, "EUR")
    mut ms := [money(1d, "EUR"), money(2.22d, "EUR")]
    mut any: money := money(5d, "EUR")
    mut mode := Rounding.HalfUp
    modes := [Rounding.HalfUp, Rounding.HalfEven, Rounding.HalfDown, Rounding.Up, Rounding.Down, Rounding.Floor, Rounding.Ceiling]
    mut due := date(2025, 1, 31)
    days := [due, date(2023, 12, 31)]
    mut line := Line(price: money(3.33d, "EUR"), rate: 0.5d, count: 3, mode: Rounding.Down, day: due)
    mut lines := [clone(line), Line(price: money(7d, "EUR"), ..clone(line))]
    plus := fn(a: money[EUR], b: money[EUR]) -> money[EUR] { a + b + cent }
    mut books: Map[string, money[EUR]] := {"k": cent}
    mut sums: Map[int, decimal] := {1: 0.75d}
    mut ps: [money[EUR]] := []
    mut qs: [decimal] := []
    mut cs: [money] := []
    mut os: [Rounding] := []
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
    echo("{d} {m} {any} {mode} {due} {line} {lines} {ds} {ms}")
    echo("{books} {sums} {ps} {qs} {cs} {os}")
}
main {
    mut xs := [8, 1, 6, 2]
    mut r := 2
    work(&mut xs, &mut r)
}
"""
HOLE = re.compile(r"\b(?:INT|BOOL|FLOAT|TEXT|DEC|MONEY|ANY|MODE|DAY)\b")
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
