#!/usr/bin/env python3
"""Attack hot code with well-typed programs, and compare two `sarfar` binaries.

Usage:
    python3 scripts/fuzz_typed.py OLD_BINARY NEW_BINARY [--seed N]
        [--count N | --time SECONDS | --only I] [--jobs N] [--limits N]
        [--print I] [--keep DIR]

A second generator beside scripts/fuzz_runs.py, written without a look at how
that one makes its programs, so that the two do not miss the same mistakes. It
is made for code that is compiled while the program runs
(crates/sarfarc/src/interpreter/flat): loops of up to 140 turns, functions and
closures that such loops call, and every kind of value around them.

How a program is made. Each expression is made from the type it must have, and
that type says more than the language's: an `int` has the least and the
greatest value it may take, an array how many elements it has at the least. So
the generator knows which sums fit in 64 bits and which indexes exist, writes
`% m` or a clamp only where something would not fit, and gets programs that run
to their end with numbers near both ends of `int`. Half of the programs get a
few operations that may fail all the same (a division by a loop's variable
less one of its values, an index one too far, an `assert`), mostly late in a
loop that is hot by then.

A wrong value must not stay hidden: after each loop a program prints all its
variables, in a loop it prints some of them now and then, and a running
checksum takes in one more of them in most turns.

What the values are made of is mixed on purpose: operands that are literals,
constants, variables, elements, fields, calls, and blocks which change a
variable that the operand before them has read.

For each program: a run with an audit log and both limits out of reach, which
tells its steps and its memory; a plain run; then `--max-steps` at limits up to
its own steps, `--max-memory` up to its own peak, both at once, and a recursion
limit of a few calls, in turns with an audit log, with JSON, and plain.
Everything a run does must be the same, but for what scripts/compare_runs.py
calls --peaks-may-differ and --earlier-memory-stops, which always hold here.

A program that differs is made smaller, as far as it goes on differing in the
same way, and printed. Exit status: 0 without a difference, 1 with one, 2 for a
usage or setup problem.
"""

import argparse
import json
import os
import random
import re
import subprocess
import sys
import tempfile
import threading
import time
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare_runs  # noqa: E402

MIN, MAX = -(1 << 63), (1 << 63) - 1
PRIME = 1_000_000_007

# ---------------------------------------------------------------- types
#
# ("int", low, high), ("float", most), ("decimal", most), ("money", most),
# ("bool",), ("string", most characters), ("array", element, least length),
# ("map", key, value), ("set", key), ("tuple", (types)), ("option", type),
# ("struct", name), ("enum", name), ("fn", (types), result).

BOOL, WORD = ("bool",), ("string", 12)
SMALL, IDX = ("int", -9, 9), ("int", 0, 40)
MID, BIG = ("int", -1000, 1000), ("int", -(10**9), 10**9)
HUGE, FULL = ("int", -(1 << 62), 1 << 62), ("int", MIN, MAX)
SUM = ("int", 0, PRIME - 1)
REAL, WIDE_REAL = ("float", 1000.0), ("float", 1e200)
DEC, CASH = ("decimal", 10**6), ("money", 10**6)
KEY = ("int", -9, 40)
ROW = ("int", 0, 2)  # always a position in an array of arrays
INTS = [(SMALL, 2), (ROW, 1.5), (IDX, 2), (MID, 5), (BIG, 4), (HUGE, 2), (FULL, 2)]
XS, WIDE_XS = ("array", MID, 6), ("array", FULL, 3)
FS, BS, NAMES = ("array", REAL, 4), ("array", BOOL, 5), ("array", WORD, 3)
GRID = ("array", ("array", MID, 3), 3)
BY_KEY, BY_NAME = ("map", KEY, BIG), ("map", WORD, MID)
FLAGS, RATES = ("map", KEY, BOOL), ("map", KEY, REAL)
LISTS = ("map", KEY, ("array", MID, 0))
TITLES, NICKS = ("map", KEY, WORD), ("map", WORD, WORD)
SEEN, WORDS = ("set", KEY), ("set", WORD)
PAIR, TRIPLE = ("tuple", (MID, BOOL)), ("tuple", (BIG, REAL, WORD))
PAIRS, MAYBE = ("array", ("tuple", (MID, MID)), 3), ("option", MID)
MAYBES = ("array", MAYBE, 2)
TO_INT, TO_BOOL = ("fn", (MID,), BIG), ("fn", (MID, MID), BOOL)
PLAIN = ("int", "bool", "float")
COPIED = PLAIN + ("string", "decimal", "money")
WORDS_USED = ["", "a", "b", "ab", "xy", "Zed", "é", "k1", "k2", "k3", "long text"]
NUMBERS = [
    0, 0, 1, 1, 1, -1, 2, 2, 3, 4, 5, 7, 8, 10, 16, 31, 64, 100, 127, 128, 255, 256, -2, -3, -7, -8,
    -128, 1000, 32767, 32768, -32768, -32769, 65536, 2**31 - 1, 2**31, -(2**31), -(2**31) - 1,
    2**32, 2**53, 2**62, -(2**62), MAX, MAX - 1, MIN + 1, MIN,
]  # fmt: skip
REALS = ["0.0", "-0.0", "0.1", "0.5", "1.0", "-1.0", "2.0", "1.5", "-2.5", "3.0", "1e-9", "100.25"]
WIDE_REALS = REALS + ["1e150", "-1e150", "5e-324", "1e-200", "123456789.125"]


def type_text(t):
    kind = t[0]
    if kind in COPIED:
        return kind
    if kind == "array":
        return f"[{type_text(t[1])}]"
    if kind == "map":
        return f"Map[{type_text(t[1])}, {type_text(t[2])}]"
    if kind == "set":
        return f"Set[{type_text(t[1])}]"
    if kind == "tuple":
        return "(" + ", ".join(map(type_text, t[1])) + ")"
    if kind == "option":
        return f"Option[{type_text(t[1])}]"
    if kind == "fn":
        return "fn(" + ", ".join(map(type_text, t[1])) + ") -> " + type_text(t[2])
    return t[1]


def number(n):
    return str(n)


def cut_div(a, b):
    """`a / b` as the language divides."""
    q = abs(a) // abs(b)
    return q if (a < 0) == (b < 0) else -q


# ---------------------------------------------------------------- programs


class Var:
    def __init__(self, name, type, mutable=False, form="own", fixed=False):
        self.name, self.type, self.mutable = name, type, mutable
        self.form = form  # own, ref, mref
        self.fixed = fixed  # a loop's counter: read only for the generator, and not hidden
        self.reads_only = 0  # lent to a loop: nothing may change it
        self.hidden = 0  # changed by a loop: nothing may name it
        self.gone = False  # moved out

    def writable(self):
        ok = self.mutable if self.form == "own" else self.form == "mref"
        return ok and not (self.fixed or self.reads_only or self.hidden or self.gone)


class Func:
    def __init__(self, name, params, ret, cost, brief=False):
        self.name, self.params, self.ret, self.cost, self.brief = name, params, ret, cost, brief


class Call:
    """The arguments of one call: what they read, and what they change, which
    may not meet."""

    def __init__(self, own=None):
        # `own`: what a built-in changes, which its other arguments may read.
        self.reads, self.lent, self.own = set(), set(), own


class Maker:
    """One program."""

    def __init__(self, seed):
        self.rng = random.Random(seed)
        r = self.rng
        self.names = 0
        self.scopes = [[]]
        self.calls = []
        self.funcs = []
        self.structs, self.enums, self.consts = {}, {}, []
        self.guarded = False  # whether a struct has an invariant
        self.cost, self.mult = 0, 1
        self.spent = 0  # what loops before this one cost
        self.budget = r.choice([8_000, 15_000, 30_000])  # the steps of one loop
        self.risk = r.choice([0, 0, 0, 0.03, 0.08, 0.2])
        self.failing = 4 if self.risk else 0  # how many may be written
        self.loops = []  # (counter, its last value or None) around here
        self.pure = 0  # nothing may be changed
        self.flat_text = 0  # no line may end inside an expression
        self.inside = 0  # closures around here
        self.closure_base = 0  # where the scopes of the innermost begin
        self.changes = False  # whether it may change what is around it
        self.closure_reads, self.closure_changed = set(), set()
        self.jumps = False  # whether `break` and `continue` may be written
        self.ret = None  # what `return` gives, or "none" in `main`
        self.tries = None  # the type of `?` here
        self.big = r.random() < 0.06
        self.long = r.choice([0, 0, 0, 0.05])
        self.nested = 0
        self.lean = False
        self.sure = None  # a variable that is true
        self.indexes = 0  # how deep in indexes this is
        self.room = 0  # how much longer the statement may get
        self.depth = 0  # how deep in statements this is

    # -------------------------------------------- choices

    def chance(self, p):
        return self.rng.random() < p

    def pick(self, options):
        return self.rng.choice(options)

    def weigh(self, options):
        values, weights = zip(*options)
        return self.rng.choices(values, weights)[0]

    def thin(self, kinds, rare):
        """In lean code, those of `rare` nearly never: a loop stays in registers
        only as long as every op in it has an instruction."""
        if not self.lean:
            return kinds
        return [(kind, weight * 0.04 if kind in rare else weight) for kind, weight in kinds]

    def fails(self):
        """Whether to write something here that may stop the program."""
        hot = self.mult >= 30 or self.chance(0.1)
        if self.failing and hot and not self.pure and self.chance(self.risk):
            self.failing -= 1
            return True
        return False

    def spend(self, steps):
        self.cost += steps * self.mult
        self.room -= 1

    def tired(self):
        """Whether what is being written is long enough, or runs so."""
        return self.cost > self.budget or self.room <= 0

    def fresh(self, stem="v"):
        self.names += 1
        # A loan holds its variable's name, and a long one is another case.
        return f"{stem}{self.names}" + ("_and_so_on" * 7 if self.chance(self.long) else "")

    # -------------------------------------------- variables

    def visible(self):
        seen, found = set(), []
        for scope in reversed(self.scopes):
            for var in reversed(scope):
                if var.name not in seen:
                    seen.add(var.name)
                    if not (var.gone or var.hidden):
                        found.append(var)
        return found

    def readable(self, test):
        """The variables that an expression may read here."""
        locked = {name for call in self.calls for name in call.lent if name != call.own}
        found = []
        for var in self.visible():
            if var.name in locked or not test(var):
                continue
            # A closure copies what it reads; anything else it would move.
            if self.outer(var) and (var.type[0] not in COPIED or var.form != "own"):
                continue
            found.append(var)
        return found

    def outer(self, var):
        """Whether the variable belongs to what is around the closure."""
        if not self.inside:
            return False
        own = [v for scope in self.scopes[self.closure_base :] for v in scope]
        return not any(v is var for v in own)

    def read(self, var):
        for call in self.calls:
            call.reads.add(var.name)
        return var.name

    def changeable(self, test, lend=False):
        """The variables that may be changed here; `lend`: by a loan."""
        if self.pure:
            return []
        # What the arguments around this one change, and what they read.
        lent = {name for call in self.calls for name in call.lent}
        busy = {name for call in self.calls for name in call.reads}
        found = []
        for var in self.visible():
            meets = var.name in lent or var.name in busy and (lend or var.type[0] not in COPIED)
            if var.writable() and not meets and test(var):
                if self.outer(var):
                    if not self.changes or var.form != "own" or var.name in self.closure_reads:
                        continue
                found.append(var)
        return found

    def chosen(self, found):
        """One of them, which will be changed."""
        var = self.pick(found)
        if self.outer(var):
            self.closure_changed.add(var.name)
        if var.type[0] not in COPIED:
            for call in self.calls:
                call.lent.add(var.name)
        return var

    def lend(self, var):
        for call in self.calls:
            call.lent.add(var.name)
        return f"&mut {var.name}"

    def declare(self, type, mutable=False, form="own", fixed=False, stem="v", may_hide=True):
        """A new variable of the innermost scope. Now and then it takes the
        name of one of another scope."""
        name = None
        if may_hide and not fixed and self.chance(0.12) and len(self.scopes) > 1:
            here = {v.name for v in self.scopes[-1]}
            others = [v for v in self.visible() if v.name not in here and not v.fixed]
            others = [v for v in others if not (v.reads_only or v.form != "own")]
            if others:
                name = self.pick(others).name
        var = Var(name or self.fresh(stem), type, mutable, form, fixed)
        return var

    def add(self, var):
        self.scopes[-1].append(var)
        return var

    # -------------------------------------------- whole numbers

    def fit(self, text, low, high, want):
        """`text`, from `low` to `high`, brought between the bounds of the type
        `want`."""
        _, least, most = want
        if least <= low and high <= most:
            return text
        if least == 0 and most < MAX and low >= 0:
            return f"({text} % {most + 1})"
        ways = ["clamp", "clamp2"]
        if least <= 0 <= most:
            room = min(-least, most) + 1
            if room > 1:
                ways += ["rem"] * 6
            if least == 0 and low > MIN and most < MAX:
                ways += ["abs"] * 8
        way = self.pick(ways)
        if way == "rem":
            return f"({text} % {self.pick([room, room, -room])})"
        if way == "abs":
            return f"abs({text} % {most + 1})"
        if way == "clamp":
            return f"max({least}, min({text}, {most}))"
        return f"min(max({text}, {least}), {most})"

    def whole(self, want, depth=2):
        text, low, high = self.whole_any(depth, want)
        return self.fit(text, low, high, want)

    def literal(self, want):
        _, least, most = want
        fits = [n for n in NUMBERS if least <= n <= most]
        if fits and self.chance(0.6):
            n = self.pick(fits)
        else:
            near = max(least, -100000), min(most, 100000)
            n = self.rng.randint(*(near if near[0] < near[1] else (least, most)))
        return number(n), n, n

    def tame(self, part, most):
        """An operand no further from 0 than `most`."""
        text, low, high = part
        if -most <= low and high <= most:
            return part
        m = self.pick([n for n in (3, 8, 10, 64, 97, 1000, 1024, 10007, 65536) if n <= most + 1] or [2])
        return f"({text} % {m})", 1 - m if low < 0 else 0, m - 1 if high > 0 else 0

    def whole_any(self, depth, want=MID):
        """An `int`: its text and the least and the greatest it can be."""
        self.spend(2)
        if depth <= 0 or self.tired():
            return self.whole_leaf(want)
        kinds = [
            ("leaf", 6), ("arith", 14), ("divide", 5), ("negate", 2), ("choose", 5), ("call", 7),
            ("measure", 3), ("bound", 3), ("look", 4), ("cast", 2), ("closure", 3), ("change", 3),
            ("over", 1.2), ("match", 2.5), ("text", 1), ("option", 2), ("literal_array", 0.6),
        ]  # fmt: skip
        if any(v.type[0] == "fn" and v.type[2][0] == "int" for v in self.visible()):
            kinds.append(("closure", 5))
        kinds = self.thin(kinds, ("over", "match", "text", "option", "literal_array", "cast", "measure"))
        if self.lean and not self.flat_text and self.nested < 2:
            kinds.append(("block", 1.2))
        for _ in range(6):
            made = getattr(self, "whole_" + self.weigh(kinds))
            found = made(want) if made == self.whole_leaf else made(depth, want)
            if found:
                return found
        return self.whole_leaf(want)

    def whole_leaf(self, want):
        roll = self.rng.random()
        if roll < 0.62:
            found = self.readable(lambda v: v.type[0] == "int")
            if found:
                var = self.pick(found[: 6 if self.chance(0.6) else 99])
                return self.read(var), var.type[1], var.type[2]
        if roll < 0.80:
            part = self.part("int")
            if part:
                return part[0], part[1][1], part[1][2]
        consts = [c for c in self.consts if c[1][0] == "int"]
        if roll > 0.93 and consts:
            name, t = self.pick(consts)
            return name, t[1], t[2]
        return self.literal(self.pick([want, SMALL, MID, MID, FULL]) if self.chance(0.7) else MID)

    def whole_arith(self, depth, want):
        a = self.whole_any(depth - 1)
        b = self.whole_any(depth - self.pick([1, 1, 2]))
        op = self.pick("+++---**")
        if self.fails():
            late = self.late(1)
            if late and self.chance(0.7):
                a, b = (str(self.pick([MAX, -MAX])),), (f"({b[0]} % 1000 * {late})",)
            return f"({a[0]} {op} {b[0]})", MIN, MAX
        if op == "*":
            b = self.tame(b, 1 << 20)
            most = max(abs(b[1]), abs(b[2]), 1)
            if max(abs(a[1]), abs(a[2])) * most > MAX:
                a = self.tame(a, 1 << 40)
            ends = [x * y for x in a[1:] for y in b[1:]]
        else:
            for _ in range(2):
                ends = [a[1] + b[1], a[2] + b[2]] if op == "+" else [a[1] - b[2], a[2] - b[1]]
                if min(ends) >= MIN and max(ends) <= MAX:
                    break
                a, b = (self.tame(a, 1 << 60), b) if self.chance(0.5) else (a, self.tame(b, 1 << 60))
            else:
                a, b = self.tame(a, 1 << 60), self.tame(b, 1 << 60)
                ends = [a[1] + b[1], a[2] + b[2]] if op == "+" else [a[1] - b[2], a[2] - b[1]]
        if self.chance(0.5) and op != "-":
            a, b = b, a
        return f"({a[0]} {op} {b[0]})", min(ends), max(ends)

    def whole_divide(self, depth, want):
        a = self.whole_any(depth - 1)
        op = self.pick("/%%")
        if self.fails() and self.loops:
            counter, last = self.pick(self.loops)
            by = f"({self.read(counter)} - {last if last is not None else self.rng.randint(0, 50)})"
            return f"({a[0]} {op} {by})", MIN, MAX
        if self.chance(0.65):
            n = self.pick([2, 3, 4, 7, 8, 10, 16, 64, 100, 1024, 97, -2, -3, -8, 1, 2**31, 2**40, -(2**31), MAX, MIN])
            by, least, exact = number(n), abs(n), n
        elif self.chance(0.3):
            # By -1 as well, which only the least `int` does not take.
            if a[1] == MIN:
                a = self.tame(a, 1 << 40)
            by, least, exact = self.pick([("-1", 1, -1), (f"({self.whole(('int', 0, 3), 1)} * 2 - 3)", 1, None)])
        else:
            text = self.whole(("int", 0, self.pick([5, 100, 1 << 40])), depth - 1)
            by, least, exact = f"({text} + 1)", 1, None
        if op == "/":
            most = max(abs(a[1]), abs(a[2])) // least
            low, high = -most, most
            if exact:
                ends = [cut_div(a[1], exact), cut_div(a[2], exact)]
                low, high = min(ends), max(ends)
            if low < MIN or high > MAX:
                return None
            return f"({a[0]} / {by})", max(low, MIN), min(high, MAX)
        most = (abs(exact) if exact else 1 << 62) - 1
        low, high = max(a[1], -most) if a[1] < 0 else 0, min(a[2], most) if a[2] > 0 else 0
        return f"({a[0]} % {by})", low, high

    def whole_negate(self, depth, want):
        a = self.whole_any(depth - 1)
        if a[1] == MIN and not self.fails():
            a = self.tame(a, 1 << 60)
        if self.chance(0.5):
            most = min(max(abs(a[1]), abs(a[2])), MAX)
            return f"abs({a[0]})", 0, most
        return f"(-{a[0]})" if not a[0].startswith("-") else f"(-({a[0]}))", -a[2], min(-a[1], MAX)

    def whole_bound(self, depth, want):
        self.calls.append(Call())
        a, b = self.whole_any(depth - 1), self.whole_any(depth - 1)
        self.calls.pop()
        which = self.pick(["min", "max"])
        pick = min if which == "min" else max
        return f"{which}({a[0]}, {b[0]})", pick(a[1], b[1]), pick(a[2], b[2])

    def whole_choose(self, depth, want):
        """An `if` as a value. A branch may change what is around it first."""
        if self.flat_text:  # no `}` may stand inside `{...}` of a text
            return None
        test = self.truth(depth - 1)
        a, one, two = None, *(self.branch_value(want, depth - 1) for _ in range(2))
        return f"(if {test} {{ {one} }} else {{ {two} }})", want[1], want[2]

    def branch_value(self, want, depth):
        """The inside of a block that gives a value of the type `want`."""
        if self.flat_text or self.pure or self.chance(0.55) or self.tired() or self.nested > 2:
            return self.value(want, depth)
        self.scopes.append([])
        self.nested += 1
        jumps, self.jumps = self.jumps, False  # none may leave a value
        lines = []
        for _ in range(self.pick([1, 1, 2])):
            lines += self.statement(small=self.chance(0.8))
        self.jumps = jumps
        value = self.value(want, depth)
        self.nested -= 1
        self.scopes.pop()
        return "\n".join(lines + [value])

    def whole_measure(self, depth, want):
        found = self.readable(lambda v: v.type[0] in ("array", "string", "map", "set"))
        if not found:
            return None
        var = self.pick(found)
        kind = var.type[0]
        name = self.read(var)
        if kind in ("map", "set"):
            return f"{name}.len()", 0, 1 << 20
        if kind == "string":
            return f"len({name})", 0, 1 << 16
        self.spend(4)
        if var.type[1] == MID and self.chance(0.25):
            return f"sum({name})", -(1 << 40), 1 << 40
        return f"len({name})", var.type[2], 1 << 20

    def whole_look(self, depth, want):
        """`m.get(key).unwrap_or(other)`, and what a map held before."""
        found = self.readable(lambda v: v.type[0] == "map" and v.type[2][0] == "int")
        if not found:
            return None
        var = self.pick(found)
        _, key, held = var.type
        changes = self.changeable(lambda v: v is var, lend=True)
        if changes and self.chance(0.12):
            self.chosen(changes)
            self.calls.append(Call(var.name))
            self.lend(var)
            text = f"{var.name}.insert({self.value(key, depth - 1)}, {self.value(held, depth - 1)})"
            self.calls.pop()
        else:
            text = f"{self.read(var)}.get({self.arguments([key], depth - 1, var)})"
        self.calls.append(Call())
        self.read(var)
        other = self.whole_any(self.pick([0, 0, 1]), held)
        self.calls.pop()
        return f"{text}.unwrap_or({other[0]})", min(held[1], other[1]), max(held[2], other[2])

    def whole_cast(self, depth, want):
        roll = self.rng.random()
        if roll < 0.5:
            return f"to_int({self.real(('float', 1e6), depth - 1)})", -(10**6), 10**6
        if roll < 0.75:
            return f"to_int({self.value(DEC, depth - 1)})", -(10**6), 10**6
        if roll < 0.85:
            return f"sign({self.value(self.pick([CASH, DEC]), depth - 1)})", -1, 1
        a = self.whole(SMALL, depth - 1)
        n = self.rng.randint(0, 5)
        return f"pow({a}, {n})", -(9**5), 9**5

    def whole_text(self, depth, want):
        if self.chance(0.4):
            self.flat_text += 1
            text = self.whole(MID, 1)
            self.flat_text -= 1
            return f'parse_int("{{{text}}}").unwrap_or({self.whole(MID, 0)})', -1000, 1000
        return f"len({self.value(WORD, depth - 1)})", 0, 1 << 16

    def whole_option(self, depth, want):
        value = self.value(MAYBE, depth - 1)
        if self.tries == "option" and not self.inside and self.chance(0.5):
            return f"{self.simple(value)}?", -1000, 1000
        if self.chance(0.2) and self.fails():
            return f'{self.simple(value)}.expect("no value")', -1000, 1000
        self.calls.append(Call())
        self.calls[-1].reads |= {v.name for v in self.visible() if v.name in value}
        other = self.whole(MID, self.pick([0, 0, 1]))
        self.calls.pop()
        return f"{self.simple(value)}.unwrap_or({other})", -1000, 1000

    def simple(self, text):
        """`text` as something that a `.` may follow."""
        if re.fullmatch(r"[\w.\[\]]+|[\w.]+\([^()]*\)", text):
            return text
        return f"({text})"

    def whole_literal_array(self, depth, want):
        count = self.rng.randint(1, 4)
        items = ", ".join(self.whole(MID, depth - 2) for _ in range(count))
        return f"[{items}][{self.whole(('int', 0, count - 1), 1)}]", -1000, 1000

    def whole_block(self, depth, want):
        """A `match` with one arm, whose block nearly always changes a variable
        that an operand before it may have read."""
        if self.pure or self.inside or self.calls:
            return None
        a = self.fresh("z")
        subject = self.simple(self.whole(MID, 0))
        self.scopes.append(self.bound([(a, MID)]))
        self.nested += 1
        lines = (self.do_assign() or []) + (self.do_step() or [])
        value = self.whole(want, 0)
        self.nested -= 1
        self.scopes.pop()
        body = "\n".join([*lines, value])
        return f"(match {subject} {{ {a} {{ {body} }} }})", want[1], want[2]

    def whole_match(self, depth, want):
        """A `match` as a value."""
        if self.flat_text:
            return None
        return self.match_value(want, depth), want[1], want[2]

    def whole_change(self, depth, want):
        """An operand that changes something on the way."""
        roll = self.rng.random()
        if roll < 0.35:
            found = self.changeable(lambda v: v.type[0] == "array" and v.type[1][0] in PLAIN, lend=True)
            if not found:
                return None
            var = self.chosen(found)
            self.calls.append(Call(var.name))
            lent = self.lend(var)
            value = self.value(var.type[1], depth - 1)
            self.calls.pop()
            self.spend(6)
            if self.mult > 150:
                return None
            return f"push({lent}, {value})", 1, 1 << 20
        if roll < 0.55:
            found = self.changeable(lambda v: v.type[0] == "array" and v.type[1][0] == "int", lend=True)
            if not found or not self.fails():
                return None
            var = self.chosen(found)
            return f"pop({self.lend(var)})", var.type[1][1], var.type[1][2]
        found = [f for f in self.funcs if f.ret[0] == "int" and any(p[1] == "mref" for p in f.params)]
        return self.call_of(found, depth)

    def whole_call(self, depth, want):
        return self.call_of([f for f in self.funcs if f.ret[0] == "int"], depth)

    def call_of(self, found, depth):
        text = self.call_any(found, depth)
        return text and (text[0], text[1].ret[1], text[1].ret[2])

    def call_any(self, found, depth):
        """A call of one of the functions `found`, with that function."""
        found = [f for f in found if self.cost + f.cost * self.mult < self.budget * 1.3]
        if self.lean and self.chance(0.85):
            found = [f for f in found if all(p[1] == "val" and p[2][0] in PLAIN for p in f.params) and f.ret[0] in PLAIN]
        if self.flat_text:
            found = [f for f in found if all(p[2][0] != "fn" for p in f.params)]
        if self.pure:
            found = [f for f in found if all(p[1] != "mref" for p in f.params)]
        if not found or len(self.calls) > 3:
            return None
        func = self.pick(found)
        self.calls.append(Call())
        args = []
        for _, mode, type in func.params:
            arg = self.argument(mode, type, depth - 1)
            if arg is None:
                self.calls.pop()
                return None
            args.append(arg)
        self.calls.pop()
        self.spend(func.cost)
        return f"{func.name}({', '.join(args)})", func

    def argument(self, mode, type, depth):
        if mode == "val":
            return self.value(type, depth)
        if mode == "ref":
            found = self.readable(lambda v: self.serves(v.type, type) and not v.fixed)
            if found:
                return "&" + self.read(self.pick(found))
            place = self.part_like(type)
            return place and "&" + place
        found = self.changeable(lambda v: v.type == type, lend=True)
        if found and self.chance(0.8):
            return self.lend(self.chosen(found))
        if type[0] in PLAIN or self.chance(0.5):
            place = self.place_for(type, depth, lend=True)
            if place or type[0] in PLAIN:
                return place and "&mut " + place
        return self.lend(self.chosen(found)) if found else None

    def arguments(self, types, depth, reads=None):
        self.room = max(self.room, 4)
        self.calls.append(Call())
        if reads:
            self.read(reads)
        text = ", ".join(self.value(t, depth) for t in types)
        self.calls.pop()
        return text

    def serves(self, have, want):
        """Whether a value of the type `have` may be lent as `want`."""
        if have == want:
            return True
        if have[0] != want[0]:
            return False
        if have[0] == "int":
            return want[1] <= have[1] and have[2] <= want[2]
        if have[0] == "float":
            return have[1] <= want[1]
        if have[0] == "array":
            return have[2] >= want[2] and self.serves(have[1], want[1])
        return False

    def whole_closure(self, depth, want):
        found = self.readable(lambda v: v.type[0] == "fn" and v.type[2][0] == "int") if not self.inside else []
        if not found:
            return None
        var = self.pick(found)
        self.spend(20)
        return f"{self.read(var)}({self.arguments(var.type[1], depth - 1)})", var.type[2][1], var.type[2][2]

    def whole_over(self, depth, want):
        """A function of the prelude over an array."""
        found = self.readable(lambda v: v.type[0] == "array" and v.type[1][0] in PLAIN)
        if not found or self.nested > 1 or self.inside or self.flat_text:
            return None
        var = self.pick(found)
        item = var.type[1]
        self.spend(60)
        self.calls.append(Call())
        name = self.read(var)
        roll = self.rng.random()
        if roll < 0.5:
            closure = self.closure((MID, item), MID, changes=True, letters="az")
            made = f"fold(&{name}, {self.whole(MID, 0)}, {closure})", -1000, 1000
        elif roll < 0.8:
            made = f"count(&{name}, {self.closure((item,), BOOL, changes=True)})", 0, 1 << 20
        else:
            made = f"position(&{name}, {self.closure((item,), BOOL, changes=True)}).unwrap_or(-1)", -1, 1 << 20
        self.calls.pop()
        return made

    # -------------------------------------------- parts of values

    def index_of(self, var_type, depth):
        least = var_type[2]
        self.indexes += 1
        text = self.index_in(least, depth if self.indexes < 2 else 0)
        self.indexes -= 1
        return text

    def late(self, room):
        """A number that a loop's variable takes out of 0 up to `room`, near its
        last turn, up or down."""
        known = [(v, last) for v, last in self.loops if last is not None and v.type[2] - v.type[1] > 40]
        known = [(v, last) for v, last in known if any(v is w for w in self.visible()) and abs(last) < 1 << 40]
        if not known:
            return None
        var, last = self.pick(known)
        self.read(var)
        before = self.pick([0, 0, 1, 2, 6])
        if room > 1 and self.chance(0.7):
            # Without a call an element is read in one step.
            low, turns = var.type[1], var.type[2] - var.type[1]
            if self.chance(0.5):
                return f"({last - before} - {var.name}) % {room}"
            return f"({var.name} - {low}) / {max(turns // room, 1)}"
        if self.chance(0.4):
            return f"max({last - before} - {var.name}, -1) % {max(room, 1)}"
        return f"(max({var.name} - {last - before}, 0) + {max(room, 1) - 1})"

    def index_in(self, least, depth):
        if self.fails():
            late = self.late(least)
            return late or self.whole(("int", -1, least + 3), depth)
        if not least:
            return None
        if self.indexes > 2:
            return str(self.rng.randint(0, least - 1))
        # A variable alone, when it is always a position.
        if self.chance(0.6):
            fits = self.readable(lambda v: v.type[0] == "int" and v.type[1] >= 0 and v.type[2] < least)
            if fits:
                return self.read(self.pick(fits))
        if self.chance(0.6):
            found = self.readable(lambda v: v.type[0] == "int" and v.type[1] > MIN and v.type[2] < 1 << 61)
            if found:
                a, b = self.pick(found), self.pick(found)
                text, low = self.read(a), a.type[1]
                if self.chance(0.4):
                    text, low = f"({text} + {self.read(b)})", low + b.type[1]
                if a.type[1] < -(1 << 61) or b.type[1] < -(1 << 61):
                    return self.whole(("int", 0, least - 1), depth)
                return f"{text} % {least}" if low >= 0 else f"({text} % {least} + {least}) % {least}"
        return self.whole(("int", 0, least - 1), depth)

    def part(self, kind, depth=1):
        """An element or a field of that kind, with its type."""
        options = []
        lean = self.lean and self.chance(0.9)
        for var in self.readable(lambda v: v.type[0] in ("array", "tuple", "struct")):
            for steps, type in self.parts_of(var.type):
                if type[0] == kind and not (lean and (len(steps) > 1 or var.type[0] != "array")):
                    options.append((var, steps, type))
        if not options:
            return None
        var, steps, type = self.pick(options)
        text = self.read(var)
        for step in steps:
            if isinstance(step, tuple):
                index = self.index_of(step, depth)
                if index is None:
                    return None
                text += f"[{index}]"
            else:
                text += f".{step}"
        self.spend(2)
        return text, type

    def parts_of(self, type, deep=2):
        """[(steps, type)] of what is in a value: a field's name, or for an
        element the type of the array."""
        found = []
        if deep == 0:
            return found
        if type[0] == "array":
            inner = [(type, type[1])]
        elif type[0] == "tuple":
            inner = [(str(i), t) for i, t in enumerate(type[1])]
        elif type[0] == "struct":
            inner = self.structs[type[1]]
        else:
            return found
        for step, t in inner:
            found.append(([step], t))
            found += [([step, *more], u) for more, u in self.parts_of(t, deep - 1)]
        return found

    def part_like(self, type):
        """The place of a part that may be lent as `type`."""
        options = []
        for var in self.readable(lambda v: v.type[0] in ("array", "tuple", "struct")):
            for steps, have in self.parts_of(var.type):
                if self.serves(have, type):
                    options.append((var, steps))
        return self.place_text(*self.pick(options)) if options else None

    def place_text(self, var, steps):
        text = self.read(var)
        for step in steps:
            if isinstance(step, tuple):
                index = self.index_of(step, 1)
                if index is None:
                    return None
                text += f"[{index}]"
            else:
                text += f".{step}"
        return text

    def place_for(self, type, depth, lend=False):
        """A part of a variable that a value of `type` may be written to."""
        options = []
        for var in self.changeable(lambda v: v.type[0] in ("array", "tuple", "struct"), lend=lend):
            for steps, have in self.parts_of(var.type):
                # No loan of a field that an invariant speaks of.
                if self.lean and len(steps) > 1 and not lend and self.chance(0.9):
                    continue
                if have == type and not (lend and self.guarded and any(str(s).startswith("m") for s in steps)):
                    options.append((var, steps))
        if not options:
            return None
        var, steps = self.pick(options)
        self.chosen([var])
        text = self.place_text(var, steps)
        if lend:
            self.lend(var)
        return text

    # -------------------------------------------- truth

    def truth(self, depth=1):
        self.spend(2)
        if depth < 0 or self.tired():
            return self.truth_leaf()
        kinds = [
            ("leaf", 3), ("compare", 14), ("both", 6), ("not", 3), ("same", 3), ("has", 3), ("call", 3),
            ("choose", 1.5), ("closure", 1), ("option", 1), ("over", 0.7), ("change", 1), ("match", 1),
        ]  # fmt: skip
        kinds = self.thin(kinds, ("over", "match", "option"))
        for _ in range(6):
            found = getattr(self, "truth_" + self.weigh(kinds))
            text = found() if found == self.truth_leaf else found(depth)
            if text:
                return text
        return self.truth_leaf()

    def truth_leaf(self):
        found = self.readable(lambda v: v.type == BOOL)
        if found and self.chance(0.6):
            return self.read(self.pick(found))
        part = self.part("bool")
        if part and self.chance(0.6):
            return part[0]
        return self.truth_compare(0) if self.chance(0.6) else self.pick(["true", "false"])

    def truth_compare(self, depth):
        op = self.pick(["==", "!=", "<", "<=", ">", ">="])
        roll = self.rng.random()
        if roll < 0.72:
            a, b = self.whole_any(depth), self.whole_any(depth - 1)
            if self.chance(0.35):
                # Close enough to meet.
                m = self.pick([2, 3, 4, 5, 8])
                a, b = (f"({a[0]} % {m})",), (str(self.rng.randint(0, m - 1)),)
            if self.chance(0.25):
                a, b = b, a
            return f"({a[0]} {op} {b[0]})"
        if roll < 0.9:
            if self.chance(0.2):
                zero = self.pick([f"({self.real(REAL, depth - 1)} * {self.pick(['0.0', '-0.0'])})", "-0.0", f"({self.real(REAL, 0)} % 0.5)"])
                return f"({zero} {op} 0.0)" if self.chance(0.7) else f"(-0.0 {op} {zero})"
            return f"({self.real(REAL, depth)} {op} {self.real(REAL, depth - 1)})"
        type = self.pick([WORD, DEC])
        return f"({self.value(type, depth - 1)} {op} {self.value(type, depth - 1)})"

    def truth_both(self, depth):
        parts = [self.truth(depth - 1) for _ in range(self.pick([2, 2, 2, 3]))]
        if self.chance(0.3) and len(parts) == 3:
            return f"({parts[0]} && {parts[1]} || {parts[2]})"
        return "(" + self.pick([" && ", " || "]).join(parts) + ")"

    def truth_not(self, depth):
        return f"!{self.simple(self.truth(depth - 1))}"

    def truth_same(self, depth):
        if self.chance(0.6):
            return f"({self.truth(depth - 1)} {self.pick(['==', '!='])} {self.truth(depth - 1)})"
        kinds = ("array", "tuple", "option") + (() if self.flat_text else ("set", "map", "struct"))
        found = self.readable(lambda v: v.type[0] in kinds)
        if not found:
            return None
        var = self.pick(found)
        self.spend(20)
        return f"({self.read(var)} {self.pick(['==', '!='])} {self.value(var.type, depth - 1)})"

    def truth_has(self, depth):
        found = self.readable(lambda v: v.type[0] in ("map", "set") or v.type[0] == "array" and v.type[1][0] in PLAIN + ("string",))
        if not found:
            return None
        var = self.pick(found)
        name = self.read(var)
        self.spend(5)
        if var.type[0] == "array":
            return f"contains({name}, {self.arguments([var.type[1]], depth - 1, var)})"
        flags = var.type[0] == "map" and var.type[2] == BOOL
        if flags and self.chance(0.7):
            return f"{name}.get({self.arguments([var.type[1]], depth - 1, var)}).unwrap_or({self.pick([self.truth_leaf(), 'true', 'false'])})"
        return f"{name}.has({self.arguments([var.type[1]], depth - 1, var)})"

    def truth_call(self, depth):
        made = self.call_any([f for f in self.funcs if f.ret == BOOL], depth)
        return made and made[0]

    def truth_choose(self, depth):
        if self.flat_text:
            return None
        return f"(if {self.truth(depth - 1)} {{ {self.branch_value(BOOL, depth - 1)} }} else {{ {self.branch_value(BOOL, depth - 1)} }})"

    def truth_match(self, depth):
        return None if self.flat_text else self.match_value(BOOL, depth)

    def truth_closure(self, depth):
        found = self.readable(lambda v: v.type[0] == "fn" and v.type[2] == BOOL) if not self.inside else []
        if not found:
            return None
        var = self.pick(found)
        self.spend(20)
        return f"{self.read(var)}({self.arguments(var.type[1], depth - 1)})"

    def truth_option(self, depth):
        return f"{self.simple(self.value(MAYBE, depth - 1))}.{self.pick(['is_some', 'is_none'])}()"

    def truth_over(self, depth):
        found = self.readable(lambda v: v.type[0] == "array" and v.type[1][0] in PLAIN)
        if not found or self.nested > 1 or self.inside or self.flat_text:
            return None
        var = self.pick(found)
        self.spend(60)
        self.calls.append(Call())
        name = self.read(var)
        made = f"{self.pick(['any', 'all'])}(&{name}, {self.closure((var.type[1],), BOOL, changes=True)})"
        self.calls.pop()
        return made

    def truth_change(self, depth):
        found = self.changeable(lambda v: v.type[0] == "set", lend=True)
        if not found:
            return None
        var = self.chosen(found)
        self.calls.append(Call(var.name))
        self.lend(var)
        text = f"{var.name}.{self.pick(['insert', 'insert', 'insert', 'remove'])}({self.value(var.type[1], depth - 1)})"
        self.calls.pop()
        return text

    # -------------------------------------------- floats

    def real(self, want, depth=1):
        text, most = self.real_any(depth, want)
        if most <= want[1]:
            return text
        if self.chance(0.7):
            return f"({text} % {self.pick(['7.5', '100.0', '0.7', '1000.0'])})"
        return f"max(-{want[1]!r}, min({text}, {want[1]!r}))".replace("e+", "e")

    def real_any(self, depth, want=REAL):
        """A `float`, and how far from 0 it can be."""
        self.spend(2)
        roll = self.rng.random()
        if depth <= 0 or roll < 0.3 or self.tired():
            found = self.readable(lambda v: v.type[0] == "float")
            if found and self.chance(0.65):
                var = self.pick(found)
                return self.read(var), var.type[1]
            part = self.part("float")
            if part and self.chance(0.6):
                return part[0], part[1][1]
            text = self.pick(WIDE_REALS if want[1] > 1e100 else REALS)
            return text, abs(float(text))
        if roll < 0.72:
            (a, most_a), (b, most_b) = self.real_any(depth - 1), self.real_any(depth - 1)
            op = self.pick("+-*/%")
            if op in "+-":
                return f"({a} {op} {b})", (most_a + most_b) * 1.01
            if op == "*":
                if most_a * most_b > 1e290:
                    return a, most_a
                return f"({a} * {b})", most_a * most_b * 1.01
            if self.fails():
                last = [(v, n) for v, n in self.loops if n is not None and any(v is w for w in self.visible())]
                if last:
                    var, n = self.pick(last)
                    b = f"(if {self.read(var)} == {n} {{ 0.0 }} else {{ 2.0 }})" if not self.flat_text else b
                return f"({a} {op} {b})", 1e300
            by = self.pick(["2.0", "0.5", "3.0", "-7.0", "0.1", f"(abs({b}) + 1.0)"])
            least = 0.1 if by == "0.1" else 0.5
            if op == "/":
                return f"({a} / {by})", most_a / least * 1.01
            return f"({a} % {by})", most_a
        if roll < 0.78:
            a, most = self.real_any(depth - 1)
            way = self.pick(["(-{})", "abs({})", "floor({})", "round({})"])
            return way.format(a if not a.startswith("-") else f"({a})"), most + 1
        if roll < 0.84:
            return f"to_float({self.whole(BIG, depth - 1)})", 1e9
        if roll < 0.88:
            self.calls.append(Call())
            (a, most_a), (b, most_b) = self.real_any(depth - 1), self.real_any(0)
            self.calls.pop()
            return f"{self.pick(['min', 'max'])}({a}, {b})", max(most_a, most_b)
        if roll < 0.91:
            made = self.call_any([f for f in self.funcs if f.ret[0] == "float"], depth)
            if made:
                return made[0], made[1].ret[1]
        found = self.readable(lambda v: v.type == RATES)
        if found and roll < 0.97:
            return f"{self.read(self.pick(found))}.get({self.value(KEY, depth - 1)}).unwrap_or({self.pick(REALS)})", 1000.0
        if self.flat_text:
            return self.pick(REALS), 101.0
        one, two = self.branch_value(REAL, depth - 1), self.branch_value(REAL, depth - 1)
        return f"(if {self.truth(depth - 1)} {{ {one} }} else {{ {two} }})", 1000.0

    # -------------------------------------------- any type

    def value(self, type, depth=1):
        """An expression of the type `type`."""
        kind = type[0]
        self.spend(2)
        if kind == "int":
            return self.whole(type, depth)
        if kind == "bool":
            return self.truth(depth)
        if kind == "float":
            return self.real(type, depth)
        return getattr(self, "make_" + kind)(type, depth)

    def known(self, type, depth, p=0.5):
        """A copy of a variable of that very type, or what a function makes."""
        if self.chance(p):
            found = self.readable(lambda v: v.type == type)
            if found:
                name = self.read(self.pick(found))
                self.spend(4)
                return name if type[0] in COPIED + ("fn",) else f"clone({name})"
        if self.chance(0.3) and depth > 0:
            made = self.call_any([f for f in self.funcs if f.ret == type], depth)
            if made:
                return made[0]
        return None

    def make_string(self, type, depth):
        known = self.known(type, depth, 0.6 if self.calls else 0.45)
        if known:
            return known
        part = self.part("string")
        if part and self.chance(0.3):
            return part[0]
        found = self.readable(lambda v: v.type in (TITLES, NICKS))
        if found and self.chance(0.4) and not self.flat_text:
            var = self.pick(found)
            return f"{self.read(var)}.get({self.arguments([var.type[1]], depth - 1, var)}).unwrap_or({self.value(WORD, 0)})"
        if depth <= 0 or self.chance(0.4) or self.tired():
            return f'"{self.pick(WORDS_USED)}"'
        roll = self.rng.random()
        if roll < 0.6:
            self.flat_text += 1
            parts = []
            for _ in range(self.rng.randint(1, 3)):
                parts.append(self.pick(["", " ", "k", "-", "é:"]))
                t = self.pick([MID, MID, MID, BOOL, REAL, WORD, DEC, CASH, KEY])
                parts.append("{" + self.value(t, self.pick([0, 0, 1])) + "}")
            self.flat_text -= 1
            text = '"' + "".join(parts) + '"'
        elif roll < 0.75:
            text = f"({self.value(WORD, depth - 1)} + {self.value(WORD, depth - 1)})"
        elif roll < 0.85:
            text = f"to_string({self.value(self.pick([MID, BOOL, REAL, DEC]), depth - 1)})"
        elif roll < 0.93:
            text = f"{self.pick(['upper', 'trim'])}({self.value(WORD, depth - 1)})"
        else:
            text = f"to_fixed({self.real(REAL, depth - 1)}, 2)"
        self.spend(8)
        # Nothing may grow without an end.
        return f"slice({text} + \"            \", 0, 12)" if self.chance(0.3) else f"cut({text})"

    def make_decimal(self, type, depth):
        known = self.known(type, depth)
        if known:
            return known
        if depth <= 0 or self.chance(0.4):
            return self.pick(["0d", "1d", "0.01d", "2.50d", "19.99d", "100d", "0.005d", "3.333d"])
        roll = self.rng.random()
        if roll < 0.25:
            return f"to_decimal({self.whole(MID, depth - 1)})"
        if roll < 0.35:
            return f"amount({self.value(CASH, depth - 1)})"
        a, b = self.value(type, depth - 1), self.value(type, depth - 1)
        op = self.pick("+-*%")
        if op == "%":
            return f"({a} % 7.25d)"
        return f"(round_to({a} {op} {b}, 2) % 1000d)"

    def make_money(self, type, depth):
        known = self.known(type, depth)
        if known:
            return known
        if depth <= 0 or self.chance(0.3):
            return f'money({self.pick(["0d", "1.25d", "10d", "99.99d"])}, "EUR")'
        roll = self.rng.random()
        if roll < 0.5:
            return f'money({self.value(DEC, depth - 1)}, "EUR", Rounding.{self.pick(["HalfUp", "HalfEven", "Down"])})'
        if roll < 0.7:
            return f"mul({self.value(CASH, 0)}, 0.19d, Rounding.HalfUp)"
        a = f'money(({self.value(DEC, depth - 1)}) % 100d, "EUR", Rounding.HalfUp)'
        if roll < 0.85:
            return f"({a} * {self.whole(SMALL, depth - 1)})"
        return f"({a} {self.pick('+-')} money(2.5d, \"EUR\"))"

    def make_array(self, type, depth):
        known = self.known(type, depth)
        if known:
            return known
        _, item, least = type
        made = self.over_array(type, depth)
        if made:
            return made
        count = least + self.rng.randint(0, 3)
        if not count:
            count = 1
        return "[" + ", ".join(self.value(item, self.pick([0, 0, 0, 1])) for _ in range(count)) + "]"

    def over_array(self, type, depth):
        """What `map`, `filter`, and others make of an array."""
        _, item, least = type
        if depth < 0 or self.nested > 1 or self.inside or self.flat_text or self.tired() or not self.chance(0.3):
            return None
        found = self.readable(lambda v: v.type[0] == "array" and v.type[1][0] in PLAIN and v.type[2] >= least)
        if not found:
            return None
        var = self.pick(found)
        self.spend(80)
        self.calls.append(Call())
        name = self.read(var)
        made = f"map(&{name}, {self.closure((var.type[1],), item, changes=True)})"
        if var.type[1] == item and least == 0:
            made = f"filter(&{name}, {self.closure((item,), BOOL, changes=True)})"
        self.calls.pop()
        return made

    def make_map(self, type, depth):
        known = self.known(type, depth)
        if known:
            return known
        _, key, held = type
        keys = self.rng.sample(range(-6, 30), 4) if key[0] == "int" else self.rng.sample(WORDS_USED, 4)
        keys = keys[: self.rng.randint(1, 4)]
        return "{" + ", ".join(f"{json.dumps(k, ensure_ascii=False)}: {self.value(held, 0)}" for k in keys) + "}"

    def make_set(self, type, depth):
        known = self.known(type, depth)
        if known:
            return known
        return "{" + ", ".join(self.value(type[1], 0) for _ in range(self.rng.randint(1, 4))) + "}"

    def make_tuple(self, type, depth):
        known = self.known(type, depth, 0.3)
        return known or "(" + ", ".join(self.value(t, depth - 1) for t in type[1]) + ")"

    def make_option(self, type, depth):
        known = self.known(type, depth, 0.4)
        if known:
            return known
        if depth > 0 and self.chance(0.4):
            made = self.call_any([f for f in self.funcs if f.ret == type], depth)
            if made:
                return made[0]
        found = self.readable(lambda v: v.type[0] == "map" and v.type[2] == type[1])
        if found and self.chance(0.4):
            var = self.pick(found)
            return f"{self.read(var)}.get({self.value(var.type[1], 0)})"
        if self.chance(0.3):
            return "no_value()"
        return f"Option.Some(value: {self.value(type[1], depth - 1)})"

    def make_struct(self, type, depth):
        known = self.known(type, depth, 0.4)
        if known:
            return known
        fields = [f"{name}: {self.value(t, depth - 1)}" for name, t in self.structs[type[1]]]
        base = self.readable(lambda v: v.type == type) if self.chance(0.3) else []
        if base and len(fields) > 1:
            fields = fields[: self.rng.randint(1, len(fields) - 1)] + [f"..clone({self.read(self.pick(base))})"]
        elif self.chance(0.3):
            self.rng.shuffle(fields)
        return f"{type[1]}({', '.join(fields)})"

    def make_enum(self, type, depth):
        known = self.known(type, depth, 0.4)
        if known:
            return known
        name, fields = self.pick(self.enums[type[1]])
        if not fields:
            return f"{type[1]}.{name}"
        return f"{type[1]}.{name}({', '.join(f'{f}: {self.value(t, depth - 1)}' for f, t in fields)})"

    def make_fn(self, type, depth):
        known = self.known(type, depth, 0.2)
        if known and not self.inside:
            return known
        named = [f for f in self.funcs if [("val", t) for t in type[1]] == [(p[1], p[2]) for p in f.params]]
        named = [f.name for f in named if f.ret == type[2]]
        if named and self.chance(0.4):
            return self.pick(named)
        return self.closure(type[1], type[2], changes=False)

    # -------------------------------------------- closures

    def closure(self, params, ret, changes, letters=None):
        """A function value. `changes`: it may change what is around it, as one
        that is handed straight to a call may."""
        before = (self.inside, self.closure_base, self.changes, self.closure_reads, self.closure_changed)
        self.closure_reads = {name for call in self.calls for name in call.reads | call.lent}
        self.closure_changed = set()
        held = (self.loops, self.jumps, self.ret, self.tries, self.nested)
        self.inside += 1
        self.closure_base = len(self.scopes)
        self.changes = changes
        self.loops, self.jumps, self.ret, self.tries = [], False, None, None
        self.nested = 2
        args = [Var(self.fresh("p"), t) for t in params]
        self.scopes.append(list(args))
        turns = 8 if changes else 1
        self.mult *= turns
        lines = []
        if not self.flat_text and self.chance(0.4):
            for _ in range(self.pick([1, 1, 2, 4])):
                lines += self.statement(small=True)
        value = self.value(ret, self.pick([1, 2, 2, 3]))
        self.mult //= turns
        self.scopes.pop()
        self.loops, self.jumps, self.ret, self.tries, self.nested = held
        for call in self.calls:
            call.lent |= self.closure_changed
        self.inside, self.closure_base, self.changes, self.closure_reads, self.closure_changed = before
        typed = self.chance(0.7) or not changes
        head = ", ".join(f"{a.name}: {type_text(a.type)}" if typed else a.name for a in args)
        gives = f" -> {type_text(ret)}" if typed else ""
        body = "\n".join(lines + [value])
        return f"fn({head}){gives} {{ {body} }}" if not lines else f"fn({head}){gives} {{\n{body}\n}}"

    # -------------------------------------------- match

    def match_value(self, want, depth):
        subject, arms = self.arms(depth)
        text = []
        for pattern, bound in arms:
            self.scopes.append(self.bound(bound))
            guard = ""
            if pattern != "else" and self.chance(0.25) and not pattern.startswith("!"):
                self.pure += 1
                guard = f" if {self.truth(0)}"
                self.pure -= 1
                again = pattern
            body = self.branch_value(want, depth - 1)
            text.append(f"{pattern.lstrip('!')}{guard} {{ {body} }}")
            if guard and pattern.startswith("Some("):
                text.append(f"{again} {{ {self.value(want, 0)} }}")
            self.scopes.pop()
        return f"(match {subject} {{ {' '.join(text)} }})"

    def arms(self, depth):
        """A subject and [(pattern, what it binds)] that cover it. `!` before a
        pattern that must not have a guard."""
        roll = self.rng.random()
        a, b = self.fresh("z"), self.fresh("z")
        owned = self.readable(lambda v: v.type[0] in ("enum", "option") or v.type == PAIR)
        if roll < 0.12:
            # One arm for everything: a block in the middle of an expression
            # that no jump goes around.
            type = self.plain_type()
            subject = self.simple(self.value(type if type[0] != "float" else MID, depth - 1))
            return subject, [(f"!{a}", [(a, type if type[0] != "float" else MID)])]
        if roll < 0.4 and owned:
            var = self.pick(owned)
            name = self.read(var)
            if var.type[0] == "option":
                return name, [(f"Some({a})", [(a, var.type[1])]), ("!None", [])]
            if var.type == PAIR:
                return name, [("(3, _)", []), (f"!({a}, {b})", [(a, MID), (b, BOOL)])]
            arms = []
            for variant, fields in self.enums[var.type[1]]:
                if fields:
                    arms.append((f"!{variant}({', '.join(f for f, _ in fields)})", list(fields)))
                else:
                    arms.append((f"!{variant}", []))
            if len(arms) > 2 and self.chance(0.3):
                arms[-1] = ("else", [])
            return name, arms
        if roll < 0.52:
            return self.simple(self.truth(depth - 1)), [("!true", []), ("!false", [])]
        if roll < 0.65:
            subject = f"({self.whole(('int', -9, 9), depth - 1)}, {self.truth(depth - 1)})"
            return subject, [("(0, _)", []), (f"({a} @ 1..=4, true)", [(a, ("int", 1, 4))]), (f"!({a}, _)", [(a, SMALL)])]
        subject = self.whole(self.pick([SMALL, MID]), depth - 1)
        arms = [
            (str(self.rng.randint(-2, 2)), []),
            ("3 | 5 | -7", []),
            (f"{a} @ {self.rng.randint(6, 7)}..=9", [(a, ("int", 6, 9))]),
            ("10..=300", []),
            ("..-8", []),
        ]
        arms = self.rng.sample(arms, self.rng.randint(1, 4))
        last = ("else", []) if self.chance(0.5) else (f"!{b}", [(b, MID)])
        return subject, arms + [last]

    @staticmethod
    def bound(names):
        """What a pattern binds. Its names stay free in the arm's block, which
        is the same scope."""
        return [Var(name, type, fixed=True) for name, type in names]

    # -------------------------------------------- statements

    def block(self, count, small=False, first=()):
        """The lines of `count` statements in a scope of their own."""
        self.scopes.append(list(first))
        lines = []
        for _ in range(count):
            lines += self.statement(small)
            if lines and re.match(r"(return|break|continue)\b", lines[-1]):
                break
        self.scopes.pop()
        return lines

    def statement(self, small=False):
        kinds = [
            ("let", 9 if not small else 3), ("assign", 14), ("change", 7), ("branch", 6), ("sum", 6),
            ("match", 1.2), ("tuple", 1.5), ("call", 3), ("jump", 2.5 if self.jumps else 0),
            ("print", 0.7), ("closure", 1.2), ("check", 0.6), ("loan", 1), ("move", 1), ("step", 4),
        ]  # fmt: skip
        if not small and not self.tired() and self.nested < 3:
            kinds += [("loop", 7), ("scope", 1)]
        kinds = self.thin(kinds, ("closure", "match", "loan", "move", "tuple"))
        around = self.room
        own = self.pick([6, 12, 25, 50, 90])
        if self.depth or self.inside:
            own = min(own, around)
        self.room = own
        self.depth += 1
        if own <= 0 or self.depth > 5:
            kinds = [(k, w) for k, w in kinds if k not in ("branch", "match", "loop", "scope", "loan", "closure")]
        lines = None
        for _ in range(8):
            kind = self.weigh(kinds)
            lines = getattr(self, "do_" + kind)()
            if lines:
                break
        self.depth -= 1
        self.spend(3)
        self.room = around - max(own - self.room, 1)
        return lines or self.do_let()

    def plain_type(self):
        return self.weigh([(self.weigh(INTS), 10), (BOOL, 3), (REAL, 3)])

    def any_type(self):
        if self.lean and self.chance(0.9):
            return self.pick([self.plain_type(), self.plain_type(), self.plain_type(), WORD])
        rest = [(XS, 4), (WIDE_XS, 1), (FS, 1.5), (BS, 1), (NAMES, 1), (GRID, 1.5), (BY_KEY, 2), (BY_NAME, 1.5)]
        rest += [(FLAGS, 1), (RATES, 0.7), (LISTS, 0.6), (TITLES, 0.6), (NICKS, 0.6), (SEEN, 1.5), (WORDS, 0.6), (PAIR, 1), (TRIPLE, 0.7)]
        rest += [(PAIRS, 1), (MAYBE, 1.5), (MAYBES, 0.4), (WORD, 3), (DEC, 1.5), (CASH, 1.2)]
        rest += [(("struct", s), 1.5) for s in self.structs] + [(("enum", e), 1.2) for e in self.enums]
        return self.weigh([(self.plain_type(), 24), *rest])

    def do_let(self, type=None):
        type = type or self.any_type()
        value = self.value(type, self.pick([1, 2, 2, 3]))
        var = self.declare(type, mutable=self.chance(0.7))
        # What looks empty, or like another type, is written with its type.
        bare = type[0] in PLAIN and self.chance(0.8)
        note = "" if bare else f": {type_text(type)}"
        self.add(var)
        made = [f"{'mut ' if var.mutable else ''}{var.name}{note} := {value}"]
        # One that nothing reads could hide a wrong value.
        if (self.mult > 1 or self.nested) and self.chance(0.6):
            made += self.do_sum(var) or []
        return made

    def do_assign(self):
        changed = self.do_other() if self.chance(0.1) else None
        if changed:
            return changed
        found = self.changeable(lambda v: v.type[0] != "fn")
        plain = [v for v in found if v.type[0] in PLAIN]
        if plain and self.chance(0.7):
            found = plain
        if not found:
            return None
        var = self.chosen(found)
        if var.type[0] == "int" and self.chance(0.5):
            name = self.read(var)
            a, b = (name, var.type[1], var.type[2]), self.whole_any(self.pick([1, 1, 2]))
            op = self.pick("+-*")
            if op == "*":
                a, b = self.tame(a, 1 << 40), self.tame(b, 1 << 20)
            else:
                a = self.tame(a, 1 << 60) if self.chance(0.5) else a
                b = self.tame(b, 1 << 60)
            ends = {
                "+": [a[1] + b[1], a[2] + b[2]],
                "-": [a[1] - b[2], a[2] - b[1]],
                "*": [x * y for x in a[1:] for y in b[1:]],
            }[op]
            if min(ends) >= MIN and max(ends) <= MAX:
                if self.chance(0.3) and op != "-":
                    a, b = b, a
                text = f"({a[0]} {op} {b[0]})"
                return [f"{var.name} = {self.fit(text, min(ends), max(ends), var.type)}"]
        return [f"{var.name} = {self.value(var.type, self.pick([1, 2, 2, 3]))}"]

    def do_other(self):
        """Another function for a variable that holds one, mostly late in the
        loop."""
        found = self.changeable(lambda v: v.type[0] == "fn")
        if not found or self.inside or self.calls:
            return None
        var = self.pick(found)
        others = self.readable(lambda v: v.type == var.type and v is not var)
        text = self.read(self.pick(others)) if others and self.chance(0.7) else self.make_fn(var.type, 1)
        lines = [f"{var.name} = {text}"]
        sums = self.changeable(lambda v: v.type == SUM)
        if sums and var.type[2][0] == "int":
            # What it holds shows in the checksum of the same loop.
            total = sums[-1].name
            call = f"{total} = ({total} * 31 + abs({var.name}({self.arguments(var.type[1], 1)}) % 1009)) % {PRIME}"
            return [call, *self.at_some_turn(lines)] if self.chance(0.7) else [*self.at_some_turn(lines), call]
        return self.at_some_turn(lines)

    def at_some_turn(self, lines):
        inner = [c for c, _ in self.loops if any(c is v for v in self.visible())]
        if inner and self.chance(0.6):
            return [f"if {self.read(self.pick(inner))} % {self.pick([7, 13, 50])} == {self.rng.randint(0, 6)} {{", *lines, "}"]
        return lines

    def do_step(self):
        """A plain counter, changed as most programs change one."""
        found = self.changeable(lambda v: v.type[0] == "int" and v.type[1] <= -1000 or v.type == BOOL)
        if not found:
            return None
        var = self.chosen(found)
        if var.type == BOOL:
            return [f"{var.name} = !{var.name}"]
        most = min(var.type[2], 1 << 61)
        n = self.rng.randint(1, 9)
        return [f"{var.name} = ({var.name} + {n}) % {most}" if var.type[2] < 1 << 62 else f"{var.name} = {var.name} / 2 + {n}"]

    def do_change(self):
        """Write to a part of something, or add to it or take from it."""
        roll = self.rng.random()
        if roll < 0.45:
            types = [MID, MID, BOOL, REAL, BIG, FULL, WORD]
            type = self.pick(types)
            late = self.late(6) if self.failing and self.mult >= 30 and self.chance(0.1) else None
            lists = self.changeable(lambda v: v.type[0] == "array" and v.type[1][0] in PLAIN) if late else []
            if lists:
                self.failing -= 1
                var = self.chosen(lists)
                return [f"{var.name}[{late}] = {self.value(var.type[1], 1)}"]
            if self.chance(0.5):
                value = self.value(type, 2)
                place = self.place_for(type, 1)
            else:
                place = self.place_for(type, 1)
                value = place and self.value(type, 2)
            return place and [f"{place} = {value}"]
        found = self.changeable(lambda v: v.type[0] in ("array", "map", "set"), lend=True)
        if not found:
            return None
        var = self.chosen(found)
        kind = var.type[0]
        self.calls.append(Call(var.name))
        lent = self.lend(var)
        try:
            if kind == "array":
                least = var.type[2]
                if self.chance(0.02 if self.lean else 0.35):
                    order = self.pick(["pop", "reverse", "sort", "sort_by", "sort"])
                    if order == "pop":
                        return [f"if len({var.name}) > {least} {{", f"pop({lent})", "}"]
                    if order == "reverse":
                        return [f"reverse({lent})"]
                    self.spend(100)
                    if self.tired() or var.type[1][0] not in PLAIN + ("string",) or self.inside:
                        return None
                    if order == "sort":
                        return [f"sort({lent})"] if var.type[1][0] != "bool" else None
                    by = self.closure((var.type[1], var.type[1]), BOOL, changes=False)
                    if self.chance(0.6) and var.type[1][0] != "bool":
                        by = f"fn(a, b) {{ a {self.pick('<>')} b }}"
                    return [f"sort_by({lent}, {by})"]
                value = self.value(var.type[1], 1)
                add = f"push({lent}, {value})" if self.chance(0.7) else f"{var.name}.push({value})"
                if self.mult > 40:
                    return [f"if len({var.name}) < {least + 20} {{", add, "}"]
                return [add]
            key = self.value(var.type[1], self.pick([0, 1, 1]))
            if self.chance(0.25) and var.type[1] == KEY:
                key = str(self.rng.randint(-9, 40))
            if kind == "set":
                return [f"{var.name}.{self.pick(['insert', 'insert', 'remove'])}({key})"]
            if self.chance(0.15):
                return [f"{var.name}.remove({key})"]
            held = var.type[2]
            if held[0] == "int" and self.chance(0.4):
                text = f"({var.name}.get({key}).unwrap_or(0) % {held[2] // 2} + {self.whole(('int', 0, 100), 1)})"
                return [f"{var.name}.insert({key}, {text})"]
            return [f"{var.name}.insert({key}, {self.value(held, self.pick([1, 1, 2]))})"]
        finally:
            self.calls.pop()

    def do_branch(self):
        test = self.truth(self.pick([0, 1, 1, 2]))
        lines = [f"if {test} {{", *self.block(self.pick([1, 1, 2]), self.chance(0.8))]
        while self.chance(0.2):
            lines += [f"}} else if {self.truth(1)} {{", *self.block(1, True)]
        if self.chance(0.45):
            lines += ["} else {", *self.block(self.pick([1, 1, 2]), self.chance(0.8))]
        return lines + ["}"]

    def do_sum(self, var=None):
        """Take one more variable into a checksum."""
        sums = self.changeable(lambda v: v.type == SUM)
        if not sums or var is sums[-1]:
            return None
        total = self.chosen(sums[-1:]).name
        found = self.readable(lambda v: v.name != total and v.type[0] not in ("fn", "enum", "struct", "map", "decimal", "money"))
        if not found:
            return None
        var = var if any(var is v for v in found) else self.pick(found[:8])
        return [f"{total} = ({total} * 31 + {self.digest(var)}) % {PRIME}"]

    def digest(self, var):
        """An `int` from 0 to 1000 that tells of the variable."""
        name, kind = self.read(var), var.type[0]
        if kind == "int":
            return f"abs({name} % 1009)"
        if kind == "bool":
            return f"(if {name} {{ 1 }} else {{ 0 }})"
        if kind == "float":
            if self.lean and self.chance(0.9):
                return f"(if {name} < {self.pick(REALS)} {{ 3 }} else {{ 8 }})"
            return f"abs(to_int({name} % 1000.0))"
        if kind == "array" and var.type[1][0] in PLAIN and var.type[2]:
            inner = Var(f"{name}[len({name}) - 1]", var.type[1])
            self.spend(6)
            return self.digest(inner) if kind != "array" or var.form == "own" else f"len({name})"
        if kind == "set":
            return f"{name}.len()"
        if kind == "option":
            return f"(if {name}.is_some() {{ 1 }} else {{ 0 }})"
        if kind == "tuple":
            return self.digest(Var(f"{name}.0", var.type[1][0]))
        return f"len({name})"

    def do_match(self):
        if self.flat_text:
            return None
        subject, arms = self.arms(1)
        lines = [f"match {subject} {{"]
        for pattern, bound in arms:
            lines += [f"{pattern.lstrip('!')} {{", *self.block(1, True, first=self.bound(bound)), "}"]
        return lines + ["}"]

    def do_tuple(self):
        types = self.pick([(MID, MID), (BIG, BOOL), (REAL, MID), (MID, WORD)])
        values = ", ".join(self.value(t, 1) for t in types)
        mutable = self.chance(0.4)
        made = [Var(self.fresh("t"), t, mutable) for t in types]
        hidden = self.chance(0.2)
        names = [v.name for v in made]
        if hidden:
            names[1] = "_"
            made.pop()
        self.scopes[-1] += made
        return [f"{'mut ' if mutable else ''}({', '.join(names)}) := ({values})"]

    def do_call(self):
        """A call whose value is dropped, or of a function that gives none."""
        if self.chance(0.12) and not self.flat_text:
            type = self.pick([XS, WORD, MID, FS, PAIR, MAYBE, BOOL])
            text = self.value(type, 1)
            return [text] if re.match(r"\w+\(", text) else None
        found = [f for f in self.funcs if f.ret == ("nothing",) or any(p[1] == "mref" for p in f.params)]
        made = self.call_any(found or self.funcs, 2)
        return made and [made[0]]

    def do_jump(self):
        kind = self.pick(["break", "continue", "continue", "return"])
        if kind == "return":
            if self.ret is None or self.ret == "none" or self.inside:
                return None
            kind = self.give()
            if self.chance(0.6):
                return [f"if {self.truth(1)} && {self.truth(0)} {{", kind, "}"]
        return [f"if {self.truth(1)} {{", *(self.block(1, True) if self.chance(0.3) else []), kind, "}"]

    def do_print(self):
        if self.mult > 60 and self.loops:
            counter = self.loops[-1][0]
            if not any(counter is v for v in self.visible()) or self.inside:
                return None
            return [f"if {self.read(counter)} % {self.pick([13, 17, 29])} == 3 {{", self.dump(5), "}"]
        return [self.dump(4)]

    def dump(self, most=99):
        found = self.readable(lambda v: v.type[0] != "fn")
        if self.inside:
            found = [v for v in found if v.type[0] in COPIED]
        self.rng.shuffle(found)
        parts = [f"{v.name}={{{self.read(v)}}}" for v in found[:most]]
        self.names += 1
        return f'echo("#{self.names} {" ".join(parts)}")'

    def do_closure(self):
        if self.inside or self.flat_text or self.nested > 1:
            return None
        type = self.pick([TO_INT, TO_INT, TO_BOOL, ("fn", (REAL,), REAL), ("fn", (), MID)])
        var = self.declare(type, mutable=self.chance(0.4), may_hide=False, stem="f")
        text = self.make_fn(type, 1)
        note = f": {type_text(type)}" if self.chance(0.5) else ""
        self.add(var)
        return [f"{'mut ' if var.mutable else ''}{var.name}{note} := {text}"]

    def capture(self):
        """A short function value that holds several variables, for the loop
        after it."""
        found = self.readable(lambda v: v.form == "own" and v.type[0] == "int")
        if len(found) < 2:
            return []
        held = [self.whole_name(v, MID) for v in self.rng.sample(found, min(len(found), self.pick([2, 2, 3])))]
        params = [Var(self.fresh("p"), MID) for _ in range(self.pick([1, 1, 2]))]
        parts = held + [p.name for p in params]
        self.rng.shuffle(parts)
        text = parts[0]
        for part in parts[1:]:
            text = f"({text}) {self.pick(['- ', '- ', '+ 2 * ', '- 3 * ', '+ '])}{part}"
        flags = self.readable(lambda v: v.form == "own" and v.type == BOOL)
        if flags and self.chance(0.4):
            text = f"if {self.pick(flags).name} {{ {text} }} else {{ {parts[-1]} }}"
        var = self.add(Var(self.fresh("f"), ("fn", (MID,) * len(params), BIG), self.chance(0.4)))
        head = ", ".join(f"{p.name}: int" for p in params)
        lines = [f"{'mut ' if var.mutable else ''}{var.name} := fn({head}) -> int {{ {text} }}"]
        return lines + (self.capture() if var.mutable else [])

    def whole_name(self, var, want):
        return self.fit(var.name, var.type[1], var.type[2], want)

    def do_check(self):
        """An `assert` that holds, or may not."""
        if self.sure and self.chance(0.5) and any(v.name == self.sure for v in self.visible()) and not self.inside:
            return [f"assert({self.sure})"]
        if self.fails():
            return [f"assert({self.truth(1)})"] if self.chance(0.7) else [f"if {self.truth(1)} {{", 'panic("stop {0}")'.replace("{0}", "here"), "}"]
        text, low, high = self.whole_any(1)
        if self.chance(0.5):
            return [f"assert({text} <= {high})"] if high < MAX else [f"assert({text} >= {low})"]
        return [f"assert_eq({text}, {text})"] if "(" not in text else None

    def do_loan(self):
        """A local that lends another, up to the end of its block."""
        if self.inside or self.flat_text or self.nested > 2:
            return None
        found = self.changeable(lambda v: v.form == "own" and v.type[0] in PLAIN + ("array", "map", "struct"), lend=True)
        if self.calls or not found:
            return None
        var = self.pick(found)
        lender = Var(self.fresh("r"), var.type, False, "mref" if self.chance(0.6) else "ref")
        place = var.name
        if var.type[0] == "array" and self.chance(0.4):
            place += f"[{self.whole(('int', 0, var.type[2] - 1), 1)}]" if var.type[2] else ""
            lender.type = var.type[1] if var.type[2] else var.type
        fields = self.structs[var.type[1]] if var.type[0] == "struct" and not self.guarded else []
        fields = [(f, t) for f, t in fields if t[0] in ("map", "set", "array")]
        if fields and self.chance(0.8):
            field, lender.type = self.pick(fields)
            place += f".{field}"
        head = f"{lender.name} := {'&mut ' if lender.form == 'mref' else '&'}{place}"
        attribute = "hidden" if lender.form == "mref" else "reads_only"
        setattr(var, attribute, getattr(var, attribute) + 1)
        self.nested += 1
        body = self.block(self.pick([2, 3]), self.chance(0.5), first=[lender])
        self.nested -= 1
        setattr(var, attribute, getattr(var, attribute) - 1)
        return ["{", head, *body, "}"]

    def do_move(self):
        """Move an array to another name, and do not name it again."""
        if self.inside or self.calls or self.pure:
            return None
        found = [v for v in self.scopes[-1] if v.form == "own" and v.type[0] not in COPIED + ("fn",)]
        found = [v for v in found if any(v is w for w in self.visible()) and not (v.reads_only or v.fixed)]
        if not found:
            return None
        var = self.pick(found)
        self.read(var)
        type = var.type
        targets = [v for v in self.changeable(lambda v: v.type == type) if v is not var]
        var.gone = True
        if targets and self.chance(0.5):
            return [f"{self.pick(targets).name} = {var.name}"]
        made = self.add(Var(self.fresh(), type, self.chance(0.6)))
        return [f"{'mut ' if made.mutable else ''}{made.name} := {var.name}"]

    def do_scope(self):
        self.nested += 1
        lines = self.block(3)
        self.nested -= 1
        return ["{", *lines, "}"]

    # -------------------------------------------- loops

    def turns(self):
        left = max(self.budget - self.cost, 0) / max(self.mult, 1) / 60
        options = [(self.rng.randint(0, 3), 1), (self.rng.randint(4, 20), 4), (self.rng.randint(42, 140), 5)]
        n = self.weigh(options)
        return int(min(n, max(left, 3)))

    def do_loop(self):
        if self.flat_text or self.pure or (self.inside and self.chance(0.7)):
            return None
        lean, before = self.lean, []
        if self.mult == 1:
            self.cost, self.spent = 0, self.spent + self.cost
            self.lean = lean = self.chance(0.6)
            before = self.capture() if self.chance(0.4) and not self.calls else []
            if self.chance(0.3) and not self.inside and any(f.name == "bump" for f in self.funcs):
                # Plain values that were lent, which no register holds.
                n, ok = self.fresh("held"), self.fresh("ok")
                before = [*before, f"mut {n} := {self.rng.randint(0, 9)}", f"bump(&mut {n}, 2)", f"mut {ok} := true", f"flip(&mut {ok}, false)"]
                self.add(Var(n, MID, mutable=True))
                self.add(Var(ok, BOOL, fixed=True))
                self.sure = ok
            if self.chance(0.3) and self.readable(lambda v: v.type[0] == "array" and v.type[1][0] == "array"):
                row = self.add(Var(self.fresh("row"), ROW, mutable=True))
                before = [*before, f"mut {row.name} := {self.rng.randint(0, 2)}"]
        kinds = [("range", 9), ("while", 6), ("repeat", 3), ("array", 7), ("map", 1.5), ("step", 1.5), ("pairs", 1), ("change", 1.5)]
        for _ in range(5):
            made = getattr(self, "loop_" + self.weigh(kinds))()
            self.lean = lean and self.mult > 1
            if made:
                return before + made
        return before or None

    def body(self, bound, turns, counter=None, last=None, count=None, ahead=(), after=(), jumps=True):
        """The inside of a loop, with `ahead` in front."""
        jumps, self.jumps = self.jumps, jumps
        self.nested += 1
        self.mult *= max(turns, 1)
        if counter:
            self.loops.append((counter, last))
        self.scopes.append(list(bound))
        lines = list(ahead)
        around, self.depth = (self.room, self.depth), 0
        for _ in range(count or self.pick([1, 2, 2, 3, 3, 4])):
            self.room = 90
            lines += self.statement(small=self.nested > 2)
        self.room, self.depth = around
        if self.chance(0.6):
            lines += self.do_sum() or []
        lines += after
        self.scopes.pop()
        if counter:
            self.loops.pop()
        self.mult //= max(turns, 1)
        self.nested -= 1
        self.jumps = jumps
        return lines

    def finish(self, lines):
        """A loop and, most often, what everything holds after it."""
        if self.mult <= 3 and not self.inside or self.chance(0.25) and self.mult < 40:
            return [*lines, self.dump()]
        return lines

    def loop_range(self):
        turns = self.turns()
        shown = self.pick([0, 0, 0, 1, 2, -3, MIN, MAX - turns, 32700, 2**31 - 5])
        inclusive = self.chance(0.4)
        low, high = shown, shown + turns - 1
        start, end = number(shown), number(high if inclusive else high + 1)
        if inclusive and high < MIN:
            return None
        if self.chance(0.25):  # not known before
            a = self.whole(("int", 0, 3), 1)
            b = self.whole(("int", 0, turns + 3), 1)
            start, end, low, high, inclusive = a, f"({b} + {turns})", 0, 2 * turns + 3, True
        counter = Var(self.fresh("i"), ("int", low, max(low, high)), fixed=True)
        lines = self.body([counter], turns, counter, max(high - self.rng.randint(0, 2), low))
        head = f"for {counter.name} in {start}{'..=' if inclusive else '..'}{end} {{"
        return self.finish([head, *lines, "}"])

    def loop_step(self):
        turns, by = self.turns(), self.pick([-7, -2, -1, 1, 2, 5])
        start = self.rng.randint(-5, 200)
        ends = [start, start + by * turns]
        counter = Var(self.fresh("i"), ("int", min(ends), max(ends)), fixed=True)
        lines = self.body([counter], turns, counter, start + by * (turns - 1))
        return self.finish([f"for {counter.name} in step({start}..{ends[1]}, {by}) {{", *lines, "}"])

    def loop_while(self):
        turns = self.turns()
        counter = Var(self.fresh("w"), ("int", 0, turns + 1), mutable=True, fixed=True)
        self.add(counter)
        name = counter.name
        way = self.pick(["first", "first", "last", "break", "down", "test"])
        if way == "down":
            head = [f"mut {name} := {turns}", f"while {name} > 0 {{"]
            lines = self.body([], turns, counter, 1, ahead=[f"{name} = {name} - 1"])
        elif way == "first":
            head = [f"mut {name} := 0", f"while {name} < {turns} {{"]
            lines = self.body([], turns, counter, turns, ahead=[f"{name} = {name} + 1"])
        elif way == "last":
            head = [f"mut {name} := 0", f"while {name} <= {turns} {{"]
            lines = self.body([], turns, counter, turns, after=[f"{name} = {name} + 1"], jumps=False)
        elif way == "break":
            head = [f"mut {name} := 0", "while true {"]
            ahead = [f"{name} = {name} + 1", f"if {name} > {turns} {{", "break", "}"]
            lines = self.body([], turns, counter, turns, ahead=ahead)
        else:
            self.pure += 1
            test = self.truth(1)
            self.pure -= 1
            head = [f"mut {name} := 0", f"while {name} < {turns} && {test} {{"]
            lines = self.body([], turns, counter, turns, ahead=[f"{name} = {name} + 1"])
        return self.finish([*head, *lines, "}"])

    def loop_repeat(self):
        turns = self.turns()
        count = str(turns)
        if self.chance(0.3):
            count = f"({self.whole(('int', 0, 3), 1)} + {turns})"
        if self.fails() or self.failing and self.mult >= 30 and self.chance(0.1):
            late = self.late(1)
            count = f"(3 - {late} * 2)" if late else self.whole(("int", -2, turns), 1)
        return self.finish([f"repeat {count} {{", *self.body([], turns), "}"])

    def loop_array(self):
        """Over the elements of an array: lent, copied, or just made."""
        ahead = []
        roll = self.rng.random()
        if roll < 0.12:
            item, turns = self.pick([MID, BOOL, REAL, WORD]), self.rng.randint(2, 9)
            items = ", ".join(self.value(item, 0) for _ in range(turns))
            source, var, how = f"[{items}]", None, "own"
        elif roll < 0.2:
            turns = self.turns()
            item, source, var, how = ("int", 0, turns), f"to_array(0..{turns})", None, "own"
        elif roll < 0.27:
            found = self.readable(lambda v: v.type[0] == "set") if not self.inside else []
            if not found:
                return None
            var, how = self.pick(found), "ref"
            item, source, turns = var.type[1], f"&{self.read(var)}", 8
        else:
            found = self.readable(lambda v: v.type[0] == "array") if not self.inside else []
            if not found:
                return None
            var = self.pick(found)
            grids = [v for v in found if v.type[1][0] == "array"]
            if grids and self.chance(0.4):
                var = self.pick(grids)
            item, how, turns = var.type[1], self.pick(["ref", "ref", "own"]), 12
            source = f"&{self.read(var)}" if how == "ref" else f"clone({self.read(var)})"
            if item[0] == "array" and self.chance(0.6):
                how = "ref"
                rows = self.changeable(lambda v: v.type == ROW)
                if rows and var.type[2] > 2 and self.chance(0.6):
                    # The row to walk is a variable that has just changed.
                    row = self.pick(rows).name
                    ahead = [f"{row} = ({row} + {self.pick([1, 2, 5])}) % 3"]
                    source, item = f"&{var.name}[{row}]", item[1]
                else:
                    source, item = f"&{var.name}[{self.index_in(var.type[2], 1)}]", item[1]
        element = Var(self.fresh("x"), item, form="own" if how == "own" else "ref")
        bound, names, counter = [element], element.name, None
        if self.chance(0.4) and not (var and var.type[0] == "set"):
            counter = Var(self.fresh("i"), ("int", 0, 1 << 20 if var else turns), fixed=True)
            bound, names = [counter, element], f"{counter.name}, {element.name}"
        if var and how == "ref":
            var.reads_only += 1
        lines = self.body(bound, turns, counter, self.rng.randint(0, 5))
        if var and how == "ref":
            var.reads_only -= 1
        return self.finish([*ahead, f"for {names} in {source} {{", *lines, "}"])

    def loop_change(self):
        """Over an array or a map whose elements the loop changes."""
        found = self.changeable(lambda v: v.type[0] == "array" or v.type[0] == "map", lend=True)
        if not found or self.inside or self.calls:
            return None
        var = self.pick(found)
        var.hidden += 1
        element = Var(self.fresh("x"), var.type[2] if var.type[0] == "map" else var.type[1], form="mref")
        bound, names = [element], element.name
        if var.type[0] == "map":
            key = Var(self.fresh("k"), var.type[1])
            bound, names = [key, element], f"{key.name}, {element.name}"
        elif self.chance(0.4):
            counter = Var(self.fresh("i"), ("int", 0, 1 << 20), fixed=True)
            bound, names = [counter, element], f"{counter.name}, {element.name}"
        lines = self.body(bound, 10)
        var.hidden -= 1
        return self.finish([f"for {names} in &mut {var.name} {{", *lines, "}"])

    def loop_map(self):
        found = self.readable(lambda v: v.type[0] == "map") if not self.inside else []
        if not found:
            return None
        var = self.pick(found)
        key = Var(self.fresh("k"), var.type[1])
        value = Var(self.fresh("x"), var.type[2], form="ref")
        var.reads_only += 1
        lines = self.body([key, value], 8)
        var.reads_only -= 1
        return self.finish([f"for {key.name}, {value.name} in &{self.read(var)} {{", *lines, "}"])

    def loop_pairs(self):
        found = self.readable(lambda v: v.type == PAIRS) if not self.inside else []
        a, b = Var(self.fresh("a"), MID), Var(self.fresh("b"), MID)
        if not found:
            return None
        var = self.pick(found)
        var.reads_only += 1
        counter = Var(self.fresh("i"), ("int", 0, 1 << 20), fixed=True)
        with_index = self.chance(0.4)
        lines = self.body([a, b] + [counter] * with_index, 8)
        var.reads_only -= 1
        head = f"{counter.name}, " if with_index else ""
        return self.finish([f"for {head}({a.name}, {b.name}) in &{self.read(var)} {{", *lines, "}"])

    # -------------------------------------------- functions

    def give(self):
        """A `return` of this function."""
        self.room = self.pick([6, 12, 25, 50])
        if self.ret == ("nothing",):
            return "return"
        if self.tries == "result":
            if self.chance(0.2):
                return f'return Result.Err(error: "no {self.rng.randint(1, 9)}")'
            return f"return Result.Ok(value: {self.whole(MID, 2)})"
        return f"return {self.value(self.ret, self.pick([1, 2, 2, 3]))}"

    def enter(self, params, ret, tries=None):
        """Begin the body of a function."""
        self.held = (self.scopes, self.cost, self.mult, self.budget, self.loops, self.spent)
        self.scopes = [[Var(n, t, form={"val": "own", "ref": "ref", "mref": "mref"}[m]) for n, m, t in params]]
        self.cost, self.mult, self.loops, self.spent = 0, 1, [], 0
        self.ret, self.tries, self.jumps, self.nested = ret, tries, False, 0

    def leave(self):
        spent = self.cost + self.spent
        self.scopes, self.cost, self.mult, self.budget, self.loops, self.spent = self.held
        self.ret, self.tries = None, None
        return spent

    def signature(self, name, params, ret):
        mode = {"val": "", "ref": "&", "mref": "&mut "}
        text = ", ".join(f"{n}: {mode[m]}{type_text(t)}" for n, m, t in params)
        return f"{name}({text})" + ("" if ret == ("nothing",) else f" -> {type_text(ret)}")

    def clauses(self, params, ret):
        """Contracts that hold."""
        lines = []
        for n, m, t in params:
            if t[0] == "int" and m == "val" and self.chance(3 * self.risk):
                lines.append(self.pick([f"requires 100 / ({n} - 3) < 1000", f"requires {n} != {self.rng.randint(0, 9)}", f"requires {n} + {MAX - 50} > 0"]))
            if t[0] == "int" and m == "val" and t != FULL and self.chance(0.5):
                lines.append(self.pick([f"requires {n} >= {t[1]}", f"requires {n} <= {t[2]} && {n} > {t[1] - 1}"]))
        if ret[0] == "int" and ret != FULL and self.chance(0.6):
            lines.append(f"ensures result >= {ret[1]} && result <= {ret[2]}")
        return lines

    def function(self):
        """One function, of one of these kinds."""
        kind = self.weigh([
            ("small", 9), ("body", 5), ("loop", 4), ("again", 3), ("lent", 5), ("change", 5), ("try", 2.5),
            ("takes", 2), ("gives", 1.5), ("nothing", 1.5), ("other", 2),
        ])  # fmt: skip
        name = self.fresh("g")
        params = [(self.fresh("n"), "val", self.plain_type()) for _ in range(self.pick([1, 1, 2, 2, 3, 4]))]
        ret, tries, self_calls = self.plain_type(), None, False
        brief = False  # one expression, short enough to be put in its caller
        lines, clauses = [], []
        if self.big and self.chance(0.3):
            params += [(self.fresh("n"), "val", MID) for _ in range(12)]
        if kind == "small" and self.chance(0.45):
            brief = True
            params = [(self.fresh("n"), "val", MID) for _ in range(self.pick([1, 2]))]
            ret = self.pick([BIG, BOOL, MID])
        lent = [MID, BIG, BOOL, REAL, WORD, XS, XS, WIDE_XS, FS, BS, GRID, BY_KEY, BY_NAME, SEEN, NAMES, PAIRS, PAIR]
        lent += [("struct", s) for s in self.structs] + [("enum", e) for e in self.enums]
        if kind == "lent":
            params.insert(self.rng.randint(0, len(params)), (self.fresh("n"), "ref", self.pick(lent)))
        if kind in ("change", "nothing"):
            what = self.pick([MID, MID, SUM, BIG, REAL, BOOL, XS, XS, FS, GRID, BY_KEY, SEEN] + [("struct", s) for s in self.structs])
            params.insert(0, (self.fresh("n"), "mref", what))
        if kind == "try":
            ret, tries = MAYBE, "option"
        if kind == "takes":
            params.append((self.fresh("h"), "val", self.pick([TO_INT, TO_INT, TO_BOOL])))
        if kind == "gives":
            ret = self.pick([TO_INT, TO_BOOL])
        if kind == "nothing":
            ret = ("nothing",)
        if kind == "other":
            ret = self.pick([XS, WORD, PAIR, TRIPLE, DEC, CASH, BY_KEY, MAYBE] + [("enum", e) for e in self.enums])
        if kind == "again":
            self_calls = True
            ret = self.pick([MID, BIG, SUM, BOOL, REAL])
            params.insert(0, (self.fresh("n"), "val", ("int", 0, self.pick([4, 6, 12]))))
        self.enter(params, ret, tries)
        self.lean = self.chance(0.5)
        self.budget = {"loop": 1500, "again": 400}.get(kind, 250)
        failing, self.failing = self.failing, self.failing if self.chance(0.3) else 0
        if brief:
            lines += self.brief(params, ret)
        count = {"small": self.pick([0, 0, 1, 1, 2]) if not brief else 0, "body": self.pick([2, 3, 4])}.get(kind, self.pick([0, 1, 1, 2]))
        if self.big and self.chance(0.4) and not brief:
            count += 25
        if self_calls:
            lines += self.recursion(name, params, ret)
        else:
            for _ in range(count):
                lines += self.statement(small=kind != "loop" or self.chance(0.4))
                if self.chance(0.2) and ret != ("nothing",):
                    lines += [f"if {self.truth(1)} {{", self.give(), "}"]
            if kind == "loop":
                lines += self.do_loop() or []
            if ret != ("nothing",) and not brief:
                lines.append(self.give())
        self.failing = min(failing, self.failing) if self.failing else failing
        spent, self.lean = self.leave(), False
        if self.chance(0.25) and kind not in ("gives",):
            clauses = self.clauses(params, ret)
        text = [self.signature(name, params, ret), *clauses, "{", *lines, "}"]
        if not clauses:
            text = [text[0] + " {", *lines, "}"]
        self.funcs.append(Func(name, params, ret, spent + 12, brief))
        return text

    def brief(self, params, ret):
        self.room = 6
        text = None
        small = [f for f in self.funcs if f.brief and f.ret[0] == ret[0]]
        if small and self.chance(0.75):
            text = self.call_any(small, 1)
        if text and ret[0] == "int":
            a, op = self.whole(MID, 1), self.pick("+-")
            low, high = text[1].ret[1:]
            parts = [text[0], a] if self.chance(0.5) else [a, text[0]]
            if self.chance(0.4):
                again = self.call_any(small, 0)
                if again:
                    parts[parts.index(a)], low, high = again[0], min(low, again[1].ret[1]), max(high, again[1].ret[2])
            most = max(abs(low), abs(high), 1000) * 2
            if most < MAX:
                return [f"return {self.fit(f'({parts[0]} {op} {parts[1]})', -most, most, ret)}"]
        if text and ret == BOOL:
            return [f"return {text[0]} {self.pick(['==', '&&', '||'])} {self.truth(0)}"]
        return [self.give()]

    def recursion(self, name, params, ret):
        """A function that calls itself, with something waiting on both sides
        of the calls."""
        n = params[0][0]
        lines = [f"if {n} <= {self.pick([0, 0, 1])} {{", self.give(), "}"]
        lines += self.statement(small=True)
        self.jumps = False
        less = Var(f"{n}", ("int", 0, params[0][2][2]))

        def again():
            first = self.pick([f"{less.name} - 1", f"{less.name} / 2"])
            rest = [self.arguments([t], 1) for _, _, t in params[1:]]
            return f"{name}({', '.join([first, *rest])})"

        twice = params[0][2][2] <= 6 and self.chance(0.6)
        self.cost *= 2 ** params[0][2][2] if twice else params[0][2][2]
        if ret[0] == "bool":
            other = again() if twice else self.truth(1)
            text = f"{self.truth(0)} {self.pick(['&&', '||', '==', '!='])} {self.pick([again(), '!' + again()])} == ({other})"
            return [*lines, f"return {text}"] if "&&" in text or "||" in text else [*lines, f"return ({self.truth(0)}) != {again()}"]
        if ret[0] == "float":
            other = again() if twice else self.real(REAL, 1)
            return [*lines, f"return ({self.real(REAL, 1)} - {again()} * 0.5 + {other}) % 1000.0"]
        waits = self.whole(MID, 1)
        op = self.pick("+-")
        other = again() if twice else self.whole(MID, 1)
        text = f"{waits} {op} {again()} {self.pick('+-')} {self.pick(['', '3 * ', '-7 * '])}{other}"
        if self.chance(0.3):
            lines += [f"q := {again()} % 97"]
            text = f"q * {self.whole(SMALL, 0)} - ({text})"
        return [*lines, f"return {self.fit(f'({text})', MIN + 1, MAX, ret)}"]

    # -------------------------------------------- the whole

    def generic(self):
        """Functions for any type, called with several in one program, and a
        trait with two types of its own."""
        r = self.rng
        lines = [
            "cut(s: string) -> string {",
            "if len(s) > 12 {",
            "return slice(s, 0, 12)",
            "}",
            "return s",
            "}",
            "no_value() -> Option[int] {",
            "return Option.None",
            "}",
        ]
        if self.chance(0.6):
            lines += [
                "bump(v: &mut int, by: int) -> int {",
                "v = (v + by) % 1000",
                "return v",
                "}",
                "flip(b: &mut bool, too: bool) -> bool {",
                "b = b != too",
                "return !b",
                "}",
            ]
            lines += [
                "nudge(v: &mut int, by: int) -> int {",
                "before := v",
                "v = abs((v - by) % 41)",
                "return before - v",
                "}",
                "sure(n: int) -> int {",
                "mut ok := n <= 5000",
                "flip(&mut ok, false)",
                "assert(ok)",
                "mut left := n",
                "left = left - bump(&mut left, 3)",
                "return left % 1000",
                "}",
            ]
            self.funcs.append(Func("nudge", [("v", "mref", IDX), ("by", "val", MID)], ("int", -41, 41), 16))
            self.funcs.append(Func("sure", [("n", "val", MID)], MID, 50))
            self.funcs.append(Func("bump", [("v", "mref", MID), ("by", "val", MID)], MID, 12))
            self.funcs.append(Func("flip", [("b", "mref", BOOL), ("too", "val", BOOL)], BOOL, 12))
        if self.chance(0.5):
            lines += [
                "each(n: int, h: fn(int) -> int) -> int {",
                "mut t := 0",
                "for i in 0..n {",
                self.pick(["t = (t * 3 + h(i) % 1000) % 100003", "t = h(t % 1000) % 500 - i", "t = (t - h(i - t % 9)) % 7919"]),
                "}",
                "return t",
                "}",
            ]
            self.funcs.append(Func("each", [("n", "val", IDX), ("h", "val", TO_INT)], ("int", -10**6, 10**6), 700))
        if self.chance(0.4):
            lines += [
                "slow(n: int) -> int {",
                "mut t := n",
                "mut i := 0",
                "while i < 4 {",
                f"t = (t * 7 - i) % {self.pick([1000, 99991])}",
                "i = i + 1",
                "}",
                "return t - n",
                "}",
                "walked(r: range, by: int) -> int {",
                "mut t := by",
                "for i in r {",
                "t = (t * 3 + i - by) % 997",
                "}",
                "return t",
                "}",
                "walks(n: int, by: int) -> int {",
                "return walked(by..n, by) * 2 - walked(step(n..0, -3), 1) + walked(0..=n, n)",
                "}",
            ]
            self.funcs.append(Func("slow", [("n", "val", MID)], BIG, 60, True))
            self.funcs.append(Func("walks", [("n", "val", IDX), ("by", "val", SMALL)], ("int", -4000, 4000), 700))
        if self.chance(0.35):
            last = self.pick(["k", "k % 7 - 3", "100 / (k - 5)"])
            step = self.pick(["deep(n - 1, (k * 3 + n) % 1000) - n", "(k % 5 + deep(n - 1, (n - k) % 100)) % 5000", "(if n % 2 == 0 { deep(n - 1, k) } else { k - deep(n - 1, n % 50) }) % 3000 + 1"])
            most = self.pick([90, 90, 300, 1100])
            lines += ["deep(n: int, k: int) -> int {", "if n < 1 {", f"return {last}", "}", f"return {step}", "}"]
            self.funcs.append(Func("deep", [("n", "val", ("int", 0, most)), ("k", "val", MID)], ("int", -(10**6) * 4, 4 * 10**6), 6 * most))
        if self.chance(0.5):
            lines += [
                "either[T](c: bool, a: T, b: T) -> T {",
                "if c {",
                "return a",
                "}",
                "return b",
                "}",
                "last_of[T](xs: &[T], other: T, upto: int) -> T {",
                "mut found := other",
                "for i, x in &xs {",
                "if i > upto {",
                "break",
                "}",
                "found = clone(x)",
                "}",
                "return found",
                "}",
                "turn_round[T](xs: &mut [T]) -> int {",
                "mut i := 0",
                "mut j := len(xs) - 1",
                "while i < j {",
                "held := clone(xs[i])",
                "xs[i] = clone(xs[j])",
                "xs[j] = held",
                "i = i + 1",
                "j = j - 1",
                "}",
                "return i",
                "}",
                "both_ways[T, U](a: T, b: U, n: int) -> int {",
                "mut kept := [clone(a)]",
                "mut others := [b]",
                "mut t := 0",
                "for i in 0..n {",
                "c := clone(a)",
                "if c == kept[0] {",
                "t = t + i",
                "}",
                "d := clone(others[0])",
                "if i % 9 == 1 {",
                "push(&mut others, d)",
                "}",
                "}",
                "return t + len(others) + len(kept)",
                "}",
                "like[T](xs: &[T], x: T) -> int {",
                "same := fn(y: T) -> bool { y == x }",
                "mut n := 0",
                "for y in &xs {",
                "if same(clone(y)) {",
                "n = n + 1",
                "}",
                "}",
                "return n",
                "}",
            ]
            lines += [
                "of_all(a: int, b: bool, c: float, n: int) -> int {",
                "return both_ways(a, b, n) + both_ways(b, a, n) - both_ways(c, a, n) + both_ways(a, c, n) - both_ways(\"k\", b, n) + both_ways(b, c, n)",
                "}",
            ]
            all_kinds = [("a", "val", MID), ("b", "val", BOOL), ("c", "val", REAL), ("n", "val", IDX)]
            self.funcs.append(Func("of_all", all_kinds, ("int", -20000, 20000), 4000))
            kinds = [MID, BOOL, REAL, WORD]
            for a in kinds:
                for b in self.rng.sample(kinds, 2):
                    self.funcs.append(Func("both_ways", [("a", "val", a), ("b", "val", b), ("n", "val", IDX)], ("int", 0, 2000), 600))
            for type, many in [(MID, XS), (BOOL, BS), (REAL, FS), (WORD, NAMES)]:
                self.funcs.append(Func("either", [("c", "val", BOOL), ("a", "val", type), ("b", "val", type)], type, 9))
                self.funcs.append(Func("like", [("x", "ref", many), ("o", "val", type)], ("int", 0, 1 << 20), 90))
                self.funcs.append(Func("last_of", [("x", "ref", many), ("o", "val", type), ("u", "val", IDX)], type, 90))
                self.funcs.append(Func("turn_round", [("x", "mref", many)], ("int", 0, 1 << 20), 150))
        if self.structs and self.chance(0.5):
            for i, name in enumerate(self.structs):
                field = next((f for f, t in self.structs[name] if t[0] == "int"), None)
                read = f"self.{field} % 1000" if field else str(i + 5)
                lines += [
                    f"impl Sized for {name} {{",
                    f"size(self: &{name}, k: int) -> int {{",
                    f"return ({read} + k) % 1000",
                    "}",
                    f"twice(self: &{name}) -> int {{",
                    "return (self.size(1) * 2) % 1000",
                    "}",
                    "}",
                ]
                me = ("s", "ref", ("struct", name))
                self.funcs.append(Func(f"{name}.size", [me, ("k", "val", MID)], MID, 14))
                self.funcs.append(Func("sized", [me], MID, 40))
                self.funcs.append(Func("shown", [me, ("k", "val", SMALL)], MID, 40))
            lines = [
                "trait Sized {",
                "size(self: &Self, k: int) -> int",
                "twice(self: &Self) -> int",
                "}",
                *lines,
                "sized[T: Sized](x: &T) -> int {",
                "return (x.size(2) - x.twice()) % 1000",
                "}",
                "shown(x: &dyn Sized, k: int) -> int {",
                "return (x.size(k) + x.twice() * 3) % 1000",
                "}",
            ]
        r.random()
        return lines

    def types(self):
        lines = []
        if self.chance(0.75):
            for name in ["Item", "Box"][: self.pick([1, 1, 2])]:
                pool = [MID, BIG, BOOL, REAL, WORD, XS, FULL, DEC, BY_KEY, SEEN]
                if "Item" in self.structs:
                    pool.append(("struct", "Item"))
                fields = [(f"m{i}", self.pick(pool)) for i in range(self.rng.randint(2, 4))]
                self.structs[name] = fields
                body = [f"{f}: {type_text(t)}," for f, t in fields]
                body[-1] = body[-1][:-1]
                whole = [(f, t) for f, t in fields if t[0] == "int"]
                if whole and self.chance(0.2):
                    f, t = self.pick(whole)
                    body.append(f"invariant {f} >= {t[1]}")
                    self.guarded = True
                lines += [f"struct {name} {{", *body, "}"]
        if self.chance(0.6):
            fields = [("A", [("a1", MID), ("a2", REAL)]), ("B", [("b1", self.pick([BOOL, BIG]))]), ("C", [])]
            if self.chance(0.4):
                fields.append(("D", [("d1", WORD), ("d2", MID)]))
            self.enums["Kind"] = fields
            rows = [f"{n}({', '.join(f'{f}: {type_text(t)}' for f, t in fs)})" if fs else n for n, fs in fields]
            lines += ["enum Kind {", *[row + "," for row in rows[:-1]], rows[-1], "}"]
        for i in range(self.rng.randint(0, 4)):
            type = self.pick([MID, BIG, FULL, BOOL, REAL, WORD, XS])
            name = f"K{i}"
            if type[0] == "int":
                text, low, high = self.literal(type)
                type = ("int", low, high)
            elif type == XS:
                text = "[4, -9, 77, 1000, 0, 3, 12]"
            elif type == REAL:
                text = self.pick(REALS)
            elif type == BOOL:
                text = self.pick(["true", "false"])
            else:
                text = f'"{self.pick(WORDS_USED)}"'
            lines.append(f"const {name} := {text}")
            if type != XS:
                self.consts.append((name, type))
        return lines

    def program(self):
        lines = self.types()
        lines += self.generic()
        for _ in range(self.rng.randint(2, 8)):
            lines += self.function()
        # Long functions of their own, called once or twice.
        parts = []
        for _ in range(self.pick([0, 1, 1, 2])):
            params = [(self.fresh("n"), "val", self.pick([MID, BIG, REAL, BOOL])) for _ in range(2)]
            name = self.fresh("part")
            self.enter(params, SUM)
            self.budget = 8_000
            self.scopes[-1].append(Var("total", SUM, mutable=True, fixed=False))
            body = ["mut total := 7"]
            for _ in range(self.rng.randint(2, 5) + (self.pick([0, 45, 110]) if self.big else 0)):
                body += self.do_let(self.plain_type() if self.big else None)
            if self.big and self.chance(0.3):
                counter = Var(self.fresh("i"), ("int", 0, 60), fixed=True)
                body += [f"for {counter.name} in 0..60 {{", *self.body([counter], 60, counter, 55, count=self.pick([40, 160])), "}"]
            for _ in range(self.rng.randint(1, 3)):
                body += self.do_loop() or []
                if self.chance(0.4):
                    body += self.statement()
            body.append("return total")
            self.leave()
            lines += [self.signature(name, params, SUM) + " {", *body, "}"]
            parts.append((name, params))
        self.scopes, self.cost, self.mult, self.loops = [[]], 0, 1, []
        self.ret, self.tries, self.jumps, self.nested = "none", None, False, 0
        body = ["mut total := 1"]
        self.add(Var("total", SUM, mutable=True))
        for _ in range(self.rng.randint(5, 12) + (self.pick([60, 230]) if self.big and self.chance(0.5) else 0)):
            body += self.do_let()
        for _ in range(self.rng.randint(2, 5)):
            body += self.do_loop() or []
            for _ in range(self.rng.randint(0, 2)):
                body += self.statement()
            if parts and self.chance(0.6):
                name, params = self.pick(parts)
                body.append(f"echo({name}({self.arguments([t for _, _, t in params], 1)}))")
            if self.spent > 3 * self.budget:
                break
        body.append(self.dump())
        return layout([*lines, "main {", *body, "}"])


def layout(lines):
    """The program's text, indented by its braces."""
    out, depth = [], 0
    for line in "\n".join(lines).split("\n"):
        line = line.strip()
        bare = re.sub(r'"(?:[^"\\]|\\.)*"', '""', line)
        closes = len(re.match(r"[}\s]*", bare)[0].replace(" ", ""))
        out.append("    " * max(depth - closes, 0) + line)
        depth += bare.count("{") - bare.count("}")
    return "\n".join(out) + "\n"


# ---------------------------------------------------------------- runs


STEPS, MEMORY = 3_000_000, 256 << 20


class Mode(compare_runs.Mode):
    pass


def modes_for(rng, end, limits):
    """What to run besides the first two runs, from what the first one took."""
    steps, peak = max(end["steps"], 1), max(end["memory_peak"], 1)
    modes = []

    def limited(name, options, env=None):
        way = rng.randrange(4)
        if way == 3:
            options = [*options, "--output", "json"]
        modes.append(Mode(name, "run", options, audit=way < 2, env=env))

    for i in range(limits):
        n = steps - rng.randint(0, 3) if i == 0 else rng.randint(1, steps)
        limited("--max-steps", ["--max-steps", str(max(n, 1))])
    for i in range(limits // 2):
        n = peak - rng.choice([1, rng.randint(0, 300)]) if i == 0 else rng.randint(max(peak // 3, 1), peak)
        limited("--max-memory", ["--max-memory", str(max(n, 1)), "--max-steps", str(STEPS)])
    if limits:
        both = ["--max-steps", str(rng.randint(1, steps)), "--max-memory", str(rng.randint(max(peak // 2, 1), 2 * peak))]
        limited("both limits", both)
        few = {"SARFAR_RECURSION_LIMIT": str(rng.randint(3, 14))}
        limited("few calls", ["--max-steps", str(STEPS)], few)
        if rng.random() < 0.15:
            limited("--max-output", ["--max-output", str(rng.randint(1, 4000))])
        if rng.random() < 0.3:
            modes.append(Mode("few calls, no limit", "run", [], env=few))
    return modes


class Tester:
    def __init__(self, args, scratch):
        self.args, self.scratch = args, scratch
        self.lock = threading.Lock()
        self.old, self.new = args.old, args.new
        self.pairs, self.ends, self.allowed = Counter(), Counter(), Counter()
        self.made = self.refused = 0
        self.why = Counter()
        self.found = []

    def run(self, binary, where, mode):
        command = [binary, "run", "p.sfr", *mode.options]
        log = where / "p.jsonl"
        if mode.audit:
            command += ["--audit", "p.jsonl"]
        env = {**compare_runs.ENV, **mode.env, **{k: v for k, v in os.environ.items() if k.startswith(("LLVM_", "SARFAR_COUNT"))}}
        try:
            done = subprocess.run(command, cwd=where, env=env, stdin=subprocess.DEVNULL, capture_output=True, timeout=self.args.timeout)
        except subprocess.TimeoutExpired:
            return compare_runs.Outcome(None, None, None, None, {})
        written = None
        if mode.audit and log.exists():
            written = log.read_bytes()
            log.unlink()
        return compare_runs.Outcome(done.returncode, done.stdout, done.stderr, written, {})

    def later_stop(self, where, mode):
        """Whether the memory limit stops the new binary at a later step than the
        old one. Without an audit log the outcome does not tell the step, so the
        old one runs again with a log, and the new one with a step limit that
        ends just after."""
        if mode.audit:
            return False
        told = self.run(self.old, where, Mode(mode.name, "run", mode.options, audit=True, env=mode.env))
        end = compare_runs.end_record(told.parts["audit log"] or b"")
        if not end or b"SFR-E0109" not in b"".join(told.parts[part] or b"" for part in ("stdout", "stderr")):
            return False

        def stops(binary, steps):
            options = list(mode.options)
            options[options.index("--max-steps") + 1] = str(max(steps, 1))
            done = self.run(binary, where, Mode(mode.name, "run", options, env=mode.env))
            return b"SFR-E0109" in b"".join(done.parts[part] or b"" for part in ("stdout", "stderr"))

        # What the op costs is looked at before the memory: the least limit with
        # which the old one stops for its memory is a little above its steps.
        low, high = end["steps"] - 1, end["steps"]
        while not stops(self.old, high):
            low, high = high, high + 2 * (high - low)
            if high > end["steps"] + 100_000:
                return False
        while high - low > 1:
            middle = (low + high) // 2
            low, high = (low, middle) if stops(self.old, middle) else (middle, high)
        return not stops(self.new, high)

    def pair(self, where, mode, count=True):
        """Run both. The old one's outcome, and what differs or None."""
        old, new = self.run(self.old, where, mode), self.run(self.new, where, mode)
        kept = old.parts["audit log"]
        end = compare_runs.end_record(kept) if kept else None
        note = None
        if self.versions[0] != self.versions[1] or old.parts["audit log"] != new.parts["audit log"]:
            compare_runs.without_version(old, self.versions[0])
            compare_runs.without_version(new, self.versions[1])
            note = compare_runs.without_peak(old, new)
        differs = None
        if old.code != new.code or old.parts != new.parts:
            if "--max-memory" in mode.options and compare_runs.earlier_stop(old, new, mode):
                note = "earlier stop"
                if self.later_stop(where, mode):
                    differs = ["(the new one passed the step at which the memory limit stopped the old one)", *compare_runs.difference(old, new)]
            else:
                differs = compare_runs.difference(old, new)
        if count:
            with self.lock:
                self.pairs[mode.name] += 1
                if note:
                    self.allowed[note] += 1
        return old, end, differs

    def least_memory(self, where, peak):
        """The least memory limit under which the old binary runs the program
        without an audit log. The new one may need more, and never less."""
        def fits(limit):
            mode = Mode("--max-memory", "run", ["--max-memory", str(limit), "--max-steps", str(STEPS)])
            return self.run(self.old, where, mode).code == 0

        step = max(peak // 20, 64)
        low, high = 0, peak
        while not fits(high):
            low, high = high, high + step
        while high - low > 1:
            middle = max((low + high) // 2, high - step)
            low, high = (low, middle) if fits(middle) else (middle, high)
        return high

    def first(self):
        return Mode("audit, limits out of reach", "run", ["--max-steps", str(STEPS), "--max-memory", str(MEMORY)], audit=True)

    def one(self, number):
        seed = f"{self.args.seed}:{number}"
        text = Maker(seed).program()
        rng = random.Random("runs " + seed)
        with tempfile.TemporaryDirectory(dir=self.scratch) as where:
            where = Path(where)
            (where / "p.sfr").write_text(text, encoding="utf-8")
            old, end, differs = self.pair(where, self.first(), count=False)
            with self.lock:
                self.made += 1
                if end is None:
                    self.refused += 1
                    first = (old.parts["stderr"] or b"timeout").decode().split("\n")[0]
                    self.why[re.sub(r"`[^`]*`", "`_`", first)] += 1
                    if self.args.unchecked and self.refused <= self.args.unchecked:
                        print(f"---- {seed}\n{(old.parts['stderr'] or b'').decode()[:1500]}")
                        if self.args.source:
                            print(text)
                else:
                    self.pairs["audit, limits out of reach"] += 1
                    self.ends[end["diagnostic"] or "finished"] += 1
            if differs and end is not None:
                self.report(seed, text, self.first(), differs)
                return
            if end is None:
                return
            modes = [Mode("plain", "run", [])] if end["diagnostic"] != "SFR-E0064" else []
            if self.args.limits and not end["diagnostic"] and rng.random() < 0.25:
                least = self.least_memory(where, max(end["memory_peak"], 1))
                for n in (least - 1, least - rng.randint(2, 60)):
                    options = ["--max-memory", str(max(n, 1)), "--max-steps", str(STEPS)]
                    modes.append(Mode("--max-memory", "run", options))
            for mode in modes + modes_for(rng, end, self.args.limits):
                differs = self.pair(where, mode)[2]
                if differs:
                    self.report(seed, text, mode, differs)
                    return

    def report(self, seed, text, mode, differs):
        with self.lock:
            self.found.append(seed)
            if len(self.found) > self.args.show:
                return
        small, small_mode = self.smaller(text, mode)
        with self.lock:
            print(f"==== program {seed} differs [{mode.name}] {' '.join(mode.options)} {mode.env or ''}")
            print("\n".join(differs[:24]))
            print(f"---- smaller, with {' '.join(small_mode.options)}:\n{small}", flush=True)

    # -------------------------------------------- making it smaller

    def differs(self, where, text, mode):
        """Whether the program still differs; with a step limit, at any of a
        few hundred limits. The mode it differs in, or None."""
        (where / "p.sfr").write_text(text, encoding="utf-8")
        old, end, first = self.pair(where, self.first(), count=False)
        if end is None:
            return None
        if mode.name in ("audit, limits out of reach", "plain"):
            return mode if self.pair(where, mode, count=False)[2] else None
        if first:
            return self.first()
        flag = {"--max-steps": "steps", "--max-memory": "memory_peak"}.get(mode.name)
        if not flag:
            return mode if self.pair(where, mode, count=False)[2] else None
        most = max(end[flag], 1)
        rng = random.Random(text)
        for i in range(60):
            n = most - i if i < 5 else rng.randint(1, most)
            options = [str(max(n, 1)) if o.isdigit() and mode.options[at - 1] == mode.name else o for at, o in enumerate(mode.options)]
            trial = Mode(mode.name, "run", options, audit=mode.audit, env=mode.env)
            if self.pair(where, trial, count=False)[2]:
                return trial
        return None

    def smaller(self, text, mode):
        until = time.monotonic() + self.args.shrink
        lines = text.split("\n")
        with tempfile.TemporaryDirectory(dir=self.scratch) as where:
            where = Path(where)
            changed = True
            while changed and time.monotonic() < until:
                changed = False
                at = len(lines) - 1
                while at >= 0 and time.monotonic() < until:
                    for trial in self.without(lines, at):
                        found = self.differs(where, "\n".join(trial), mode)
                        if found:
                            lines, mode, changed = trial, found, True
                            break
                    at = min(at, len(lines)) - 1
        return "\n".join(lines), mode

    @staticmethod
    def without(lines, at):
        """The program without line `at`: with the block it begins, or with only
        its first and last line gone."""
        bare = [re.sub(r'"(?:[^"\\]|\\.)*"', '""', line) for line in lines]
        depth = bare[at].count("{") - bare[at].count("}")
        if bare[at].strip().startswith("}"):
            return []
        if depth <= 0:
            return [lines[:at] + lines[at + 1 :]] if lines[at].strip() else []
        end = at
        while depth > 0 and end + 1 < len(lines):
            end += 1
            depth += bare[end].count("{") - bare[end].count("}")
        return [lines[:at] + lines[end + 1 :], lines[:at] + lines[at + 1 : end] + lines[end + 1 :]]

    # -------------------------------------------- all of it

    def all(self):
        self.versions = [
            subprocess.run([b, "--version"], capture_output=True, text=True, check=True).stdout.split()[1]
            for b in (self.old, self.new)
        ]
        started = time.monotonic()
        deadline = started + self.args.time if self.args.time else None
        numbers = iter([self.args.only] if self.args.only is not None else range(self.args.count if not deadline else sys.maxsize))

        def work():
            while deadline is None or time.monotonic() < deadline:
                with self.lock:
                    number = next(numbers, None)
                    if number is None or self.found and self.args.first:
                        return
                self.one(number)

        with ThreadPoolExecutor(self.args.jobs) as pool:
            for done in [pool.submit(work) for _ in range(self.args.jobs)]:
                done.result()
        self.summary(time.monotonic() - started)
        return 1 if self.found else 0

    def summary(self, seconds):
        checked = self.made - self.refused
        print(f"programs: {self.made} in {seconds:.0f} s, seed {self.args.seed}; {checked} check ({100 * checked / max(self.made, 1):.1f}%)")
        for why, count in self.why.most_common(12):
            print(f"  {count:6d}  {why}")
        print("how they ended: " + ", ".join(f"{k} {v}" for k, v in self.ends.most_common()))
        print(f"runs compared: {sum(self.pairs.values())} pairs")
        for name, count in sorted(self.pairs.items()):
            print(f"  {count:6d}  {name}")
        print("allowed: " + (", ".join(f"{k} {v}" for k, v in self.allowed.items()) or "nothing"))
        print(f"differences: {len(self.found)} programs {' '.join(self.found[:30])}")


def main():
    parser = argparse.ArgumentParser(description="Compare two sarfar binaries on well-typed random programs.")
    parser.add_argument("old", metavar="OLD_BINARY", help="the binary whose behaviour is right")
    parser.add_argument("new", metavar="NEW_BINARY", help="the binary to test")
    parser.add_argument("--seed", type=int, default=0, metavar="N", help="which programs to make")
    size = parser.add_mutually_exclusive_group()
    size.add_argument("--count", type=int, default=500, metavar="N", help="how many; default 500")
    size.add_argument("--time", type=float, metavar="S", help="make programs for S seconds")
    size.add_argument("--only", type=int, metavar="I", help="only program I of the seed")
    parser.add_argument("--print", type=int, metavar="I", dest="shown", help="print program I and run nothing")
    parser.add_argument("--jobs", type=int, default=2, metavar="N", help="threads; default 2")
    parser.add_argument("--limits", type=int, default=6, metavar="N", help="step limits for each program, and half as many memory limits; default 6")
    parser.add_argument("--timeout", type=float, default=30, metavar="S", help="seconds for one run")
    parser.add_argument("--shrink", type=float, default=60, metavar="S", help="seconds to make one smaller")
    parser.add_argument("--show", type=int, default=3, metavar="N", help="differences to print; default 3")
    parser.add_argument("--first", action="store_true", help="stop at the first difference")
    parser.add_argument("--unchecked", type=int, default=0, metavar="N", help="print why N do not check")
    parser.add_argument("--source", action="store_true", help="with --unchecked: the programs too")
    args = parser.parse_args()
    if args.shown is not None:
        print(Maker(f"{args.seed}:{args.shown}").program(), end="")
        return 0
    try:
        args.old, args.new = str(Path(args.old).resolve(strict=True)), str(Path(args.new).resolve(strict=True))
        with tempfile.TemporaryDirectory(prefix="sarfar-typed-") as scratch:
            return Tester(args, Path(scratch)).all()
    except (OSError, subprocess.SubprocessError, compare_runs.Setup) as err:
        print(f"fuzz_typed.py: {err}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
