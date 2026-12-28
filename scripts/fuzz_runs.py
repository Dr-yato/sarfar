#!/usr/bin/env python3
"""Look for a program that two `sarfar` binaries run differently.

Usage:
    python3 scripts/fuzz_runs.py OLD_BINARY NEW_BINARY [--seed N]
        [--count N | --time SECONDS] [--jobs N] [--limits N] [--keep DIR]
        [--only I] [--show N] [--shrink SECONDS] [--unchecked N]

compare_runs.py compares the programs of the repository; this script makes
its own. Each is well typed, ends (its loops and recursions are bounded), and
is made at random from a seed: numbers, texts, amounts, arrays, tuples,
structs, enums, maps, and sets; every form of loop, with `break`, `continue`,
`return`, and `?` out of nested blocks, and loops over a copy of what their
body changes; names that shadow others; patterns
with guards, alternatives that bind in another order, ranges, and `@`;
closures that copy, take, and change what is outside; loans of variables and
of parts of them, lent on through calls; methods, `dyn` calls, constants,
contracts, and the prelude's functions. One program in five may also stop
with an error (an overflow, a division by zero, an index out of bounds, a
broken contract). Half of the programs also have loops that turn often and
functions over plain values that are called often, which run in registers
once they are warm (v0.89).

A program runs on both binaries as in compare_runs.py, whose normalisation
and comparison this script uses: plain, in JSON, with an audit log, under
--strict, with --max-steps and --max-memory at --limits limits each (default
6) spread over the program's own steps and peak, with both, and with a
recursion limit of 50. --limits 0 compares only runs that count nothing, which
take other paths than the rest (v0.84), and so many more programs. Every byte
of what they print, their exit codes, and their audit logs must be equal.

The same seed makes the same programs. Program I of a seed is made again,
alone, with --only I. --keep DIR leaves every program there. --unchecked N
prints N of the programs that do not check, with the reason: for work on the
generator.

A difference is made smaller, by leaving out statements for as long as the
two still differ, and printed. Standard library only, and it builds nothing.

Exit status: 0 when no run differs, 1 when any does, 2 for a usage or setup
problem.
"""

import argparse
import random
import re
import shutil
import sys
import tempfile
import threading
import time
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.dont_write_bytecode = True  # leave no __pycache__ beside the scripts

import compare_runs
from compare_runs import Binary, Mode, Program, Runner, Setup, end_record, evenly, limited, spread

INT, BOOL, STR, DEC, MONEY, FLOAT = ("int",), ("bool",), ("string",), ("decimal",), ("money",), ("float",)
COPIED = {INT, BOOL, STR, DEC, MONEY, FLOAT, ("range",)}
CURRENCY = "EUR"

# What a run may take before it is run with limits only.
STEPS = 400_000
MEMORY = 64 << 20


def shown(ty):
    """A type as the program writes it."""
    kind = ty[0]
    if kind == "array":
        return f"[{shown(ty[1])}]"
    if kind == "tuple":
        return "(" + ", ".join(map(shown, ty[1:])) + ")"
    if kind in ("struct", "enum"):
        return ty[1]
    if kind == "option":
        return f"Option[{shown(ty[1])}]"
    if kind == "result":
        return f"Result[{shown(ty[1])}, string]"
    if kind == "map":
        return f"Map[{shown(ty[1])}, {shown(ty[2])}]"
    if kind == "set":
        return f"Set[{shown(ty[1])}]"
    if kind == "fn":
        return f"fn({', '.join(map(shown, ty[1]))}) -> {shown(ty[2])}"
    if kind == "dyn":
        return "dyn Sized"
    return kind


class Stmt:
    """A statement: its text, with the blocks inside it as lists."""

    def __init__(self, *parts):
        self.parts = list(parts)

    def lines(self, indent):
        out, open_line = [], ""
        for part in self.parts:
            if isinstance(part, str):
                open_line += part
                continue
            out.append("    " * indent + open_line)
            open_line = ""
            for inner in part:
                out += inner.lines(indent + 1)
        out.append("    " * indent + open_line)
        return out


def render(items):
    return "\n\n".join("\n".join(item.lines(0)) for item in items) + "\n"


class Var:
    def __init__(self, name, ty, mut=False, ref=None, level=0, least=0):
        self.name = name
        self.ty = ty
        self.mut = mut  # may be assigned
        self.ref = ref  # None, "&", or "&mut"
        self.level = level  # of loops and closures, where it was made
        self.least = least  # an array holds at least this many
        self.moved = False
        self.hidden = 0  # lent out to be changed
        self.held = 0  # lent out to be read
        self.used = self.changed = False

    @property
    def writable(self):
        return (self.mut if self.ref is None else self.ref == "&mut") and not self.held


class Func:
    def __init__(self, name, params, ret, recursive=False, deep=False, method=None):
        self.name = name
        self.params = params  # [(name, type, ref)]
        self.ret = ret
        self.recursive = recursive
        self.deep = deep
        self.method = method


class Gen:
    """Makes one program."""

    def __init__(self, seed):
        self.rng = random.Random(seed)
        self.risky = self.rng.random() < 0.2
        self.structs = {}  # name -> [(field, type, default)]
        self.checked = set()  # structs with an invariant
        self.enums = {}  # name -> [(variant, [(field, type)])]
        self.funcs = []
        self.sized = []  # types that have the trait
        self.consts = []
        self.fresh = 0
        self.reset(None, main=True)

    # ------------------------------------------------ small helpers

    def chance(self, p):
        return self.rng.random() < p

    def pick(self, options):
        return self.rng.choice(options)

    def reset(self, ret, main=False):
        self.scopes = [{}]
        self.level = 0
        self.loops = 0  # loops of this function around the statement
        self.sealed = 0  # those of them that a `break` here cannot leave
        self.still = 0  # moving is not allowed
        self.ret = ret
        self.main = main
        self.closure = 0
        self.changing = False  # inside a closure that may change what is outside
        self.me = None  # the recursive function being made, and calls left
        self.left = 0

    def number(self):
        return str(self.pick([0, 1, 1, 2, 2, 3, 4, 5, 7, 10, 12, 100, 255, 1000]))

    def new_name(self, taken=()):
        if self.chance(0.6):
            for _ in range(4):
                name = self.pick(["a", "b", "c", "d", "x", "y", "n", "i", "item", "total"])
                if name not in self.scopes[-1] and name not in taken:
                    return name
        self.fresh += 1
        return self.pick(["v", "w", "long_name_"]) + str(self.fresh)

    def declare(self, var):
        var.level = self.level
        self.scopes[-1][var.name] = var
        return var

    def visible(self):
        seen, out = set(), []
        for scope in reversed(self.scopes):
            for name, var in scope.items():
                if name not in seen:
                    seen.add(name)
                    if not var.moved and not var.hidden:
                        out.append(var)
        return out

    def owned(self, var):
        return var.ref is None and not var.held and var.level == self.level and not self.still

    def places(self, wanted, change=False, least=0, lent=False):
        """The places that hold a `wanted`: [(text, variable, bare)]. No part
        of a struct with an invariant may be lent to be changed."""
        out = []

        def walk(text, ty, depth, var, room):
            if ty == wanted and room >= least:
                out.append((text, var, depth == 0))
            if depth == 3:
                return
            if ty[0] == "struct" and not (lent and change and ty[1] in self.checked):
                for field, inner, _ in self.structs[ty[1]]:
                    walk(f"{text}.{field}", inner, depth + 1, var, 0)
            elif ty[0] == "tuple":
                for i, inner in enumerate(ty[1:]):
                    walk(f"{text}.{i}", inner, depth + 1, var, 0)
            elif ty[0] == "array" and room > 0:
                walk(f"{text}[{self.index(room)}]", ty[1], depth + 1, var, 0)

        for var in self.visible():
            if not change or (var.writable and var.name != "depth"):
                walk(var.name, var.ty, 0, var, var.least)
        return out

    def index(self, room):
        if self.risky and self.chance(0.05):
            return str(room + self.rng.randint(0, 2))
        ints = [v for v in self.visible() if v.ty == INT]
        if ints and self.chance(0.4):
            var = self.pick(ints)
            var.used = True
            return f"wrap({'clone(' + var.name + ')' if var.ref else var.name}, {room})"
        return str(self.rng.randrange(room))

    def touch(self, var, change=False):
        var.used = True
        var.changed = var.changed or change

    # ------------------------------------------------ types

    def scalar(self):
        return self.pick([INT, INT, INT, INT, BOOL, STR, STR, DEC, MONEY, FLOAT])

    def type(self, depth=0):
        roll = self.rng.random()
        if depth >= 2 or roll < 0.45:
            return self.scalar()
        if roll < 0.62:
            return ("array", self.type(depth + 1))
        if roll < 0.72:
            return ("tuple", *(self.type(depth + 1) for _ in range(self.rng.randint(2, 3))))
        if roll < 0.82 and self.structs:
            return ("struct", self.pick(list(self.structs)))
        if roll < 0.89 and self.enums:
            return ("enum", self.pick(list(self.enums)))
        if roll < 0.94:
            return ("option", self.type(depth + 1))
        if roll < 0.98:
            return ("map", self.pick([INT, STR]), self.type(depth + 1))
        return ("set", self.pick([INT, STR]))

    # ------------------------------------------------ expressions

    def read(self, ty):
        """A value of `ty` out of a variable, or None."""
        found = self.places(ty)
        if not found:
            return None
        text, var, bare = self.pick(found)
        self.touch(var)
        if ty in COPIED:
            return f"clone({text})" if bare and var.ref else text
        if bare and self.owned(var) and self.chance(0.4):
            var.moved = True
            return text
        return f"clone({text})"

    def lend(self, ty, change=False, least=0):
        """(a loan of a place that holds a `ty`, its variable), or None."""
        found = [p for p in self.places(ty, change, least, True) if not (p[1].ref == "&" and change)]
        if self.closure and not self.changing:
            found = [p for p in found if not change or p[1].level == self.level]
        if not found:
            return None
        text, var, _ = self.pick(found)
        self.touch(var, change)
        return ("&mut " if change else "&") + text, var

    def expr(self, ty, depth=0):
        if depth < 4:
            choices = [self.read, self.read, self.literal]
            if depth < 3:
                choices += [self.build, self.build, self.call, self.choose]
            for _ in range(3):
                make = self.pick(choices)
                text = make(ty) if make == self.read else make(ty, depth)
                if text is not None:
                    return text
        return self.literal(ty, depth)

    def literal(self, ty, depth=0):
        kind = ty[0]
        inner = lambda part: self.expr(part, depth + 2) if depth < 3 else self.literal(part, depth + 1)
        if ty == INT:
            if self.risky and self.chance(0.03):
                return self.pick(["9223372036854775807", "(-9223372036854775807 - 1)", "0"])
            const = [c for c, t in self.consts if t == INT]
            if const and self.chance(0.15):
                return self.pick(const)
            return self.number() if self.chance(0.8) else f"(-{self.number()})"
        if ty == BOOL:
            left = self.read(INT) if self.chance(0.8) else None
            if left:
                return f"{left} {self.pick(['<', '<=', '>', '>=', '==', '!='])} {self.number()}"
            return self.pick(["true", "false"])
        if ty == STR:
            const = [c for c, t in self.consts if t == STR]
            if const and self.chance(0.15):
                return self.pick(const)
            if self.chance(0.03):
                return '"' + "long text " * self.pick([13, 103, 150, 210]) + '"'
            return self.pick(['""', '"a"', '"b"', '"key"', '"héllo"', '"some words here"', '"x,y,z"'])
        if ty == DEC:
            return self.pick(["0d", "1d", "2.5d", "0.10d", "12.345d", "(-3.7d)"])
        if ty == MONEY:
            return f'money({self.pick(["0d", "1d", "2.50d", "19.99d", "1000d"])}, "{CURRENCY}")'
        if ty == FLOAT:
            return self.pick(["0.0", "1.5", "2.25", "(-0.5)", "1e3"])
        if kind == "array":
            count = self.pick([0, 1, 2, 2, 3, 4]) if depth else self.rng.randint(1, 5)
            if not count and depth < 3:
                count = 1  # an empty one needs a type written beside it
            return "[" + ", ".join(inner(ty[1]) for _ in range(max(count, 1))) + "]"
        if kind == "tuple":
            return "(" + ", ".join(inner(part) for part in ty[1:]) + ")"
        if kind == "struct":
            return self.built(ty[1], self.structs[ty[1]], inner)
        if kind == "enum":
            variant, fields = self.pick(self.enums[ty[1]])
            name = f"{ty[1]}.{variant}"
            return self.built(name, [(*f, None) for f in fields], inner) if fields else name
        if kind == "option":
            if self.chance(0.25) and depth == 0:
                return "Option.None"
            return f"Option.Some(value: {inner(ty[1])})"
        if kind == "result":
            return f"Result.Ok(value: {inner(ty[1])})"
        if kind == "map":
            keys = self.rng.sample([1, 2, 3, 5, 8, 13], self.rng.randint(1, 4))
            # A long key costs steps to compare: a loan through it, too.
            long = "k" * 1030 if self.chance(0.05) else "k"
            keys = [str(k) if ty[1] == INT else f'"{long}{k}"' for k in keys]
            return "{" + ", ".join(f"{k}: {inner(ty[2])}" for k in keys) + "}"
        if kind == "set":
            keys = self.rng.sample([1, 2, 3, 5, 8, 13], self.rng.randint(1, 4))
            return "{" + ", ".join(str(k) if ty[1] == INT else f'"k{k}"' for k in keys) + "}"
        if kind == "fn":
            return self.closure_text(ty[1], ty[2], depth)
        if kind == "dyn":
            return inner(self.pick(self.sized))
        raise AssertionError(ty)

    def built(self, name, fields, inner):
        """A struct or variant literal, its fields in some order."""
        given = [f for f in fields if f[2] is None or self.chance(0.5)]
        if self.chance(0.4):
            self.rng.shuffle(given)
        text = ", ".join(f"{field}: {inner(ty)}" for field, ty, _ in given)
        if len(given) > 1 and name in self.structs and self.chance(0.25):
            base = self.read(("struct", name))
            if base:
                keep = given[: self.rng.randint(1, len(given) - 1)]
                parts = [f"{f}: {self.literal(t, 3)}" for f, t, _ in keep]
                return f"{name}({', '.join(parts)}, ..{base})"
        return f"{name}({text})"

    def build(self, ty, depth):
        """An operator, or a built-in that gives a `ty`."""
        sub = lambda part: self.expr(part, depth + 1)
        if self.chance(0.25):
            made = self.reader(ty, sub)
            if made:
                return made
        if ty == INT:
            pick = self.rng.randrange(14)
            if pick < 4:
                return f"({sub(INT)} {self.pick(['+', '-'])} {sub(INT)})"
            if pick == 4:
                return f"({sub(INT)} * {self.number() if not self.risky else sub(INT)})"
            if pick == 5:
                by = sub(INT) if self.risky and self.chance(0.3) else self.pick(["2", "3", "7", "(-2)"])
                return f"({sub(INT)} {self.pick(['/', '%'])} {by})"
            if pick == 6:
                return f"(-{sub(INT)})"
            if pick < 9:
                lists = self.places(("array", INT)) + self.places(STR)
                if lists:
                    text, var, _ = self.pick(lists)
                    self.touch(var)
                    return f"len({text})"
                return None
            if pick == 9:
                return self.over(("array", INT), lambda xs: f"sum({xs})")
            if pick == 10:
                return f"{self.pick(['min', 'max'])}({sub(INT)}, {sub(INT)})"
            if pick == 11:
                return self.over(("array", self.scalar()), lambda xs: f"len({xs})")
            return self.higher(ty, depth)
        if ty == BOOL:
            pick = self.rng.randrange(8)
            if pick < 3:
                kind = self.pick([INT, INT, STR, DEC, MONEY, FLOAT])
                op = self.pick(["<", "<=", ">", ">=", "==", "!="])
                return f"({sub(kind)} {op} {sub(kind)})"
            if pick == 3:
                return f"!({sub(BOOL)})"
            if pick < 6:
                return f"({sub(BOOL)} {self.pick(['&&', '||'])} {sub(BOOL)})"
            if pick == 6:
                other = self.type(1)
                left = self.read(other)
                return left and f"({left} {self.pick(['==', '!='])} {self.expr(other, depth + 1)})"
            return self.higher(ty, depth)
        if ty == STR:
            pick = self.rng.randrange(6)
            if pick == 0:
                return f"({sub(STR)} + {sub(STR)})"
            if pick < 4:
                return self.interpolated(depth)
            if pick == 4:
                return f"to_string({sub(self.pick([INT, BOOL, DEC, MONEY]))})"
            return f"{self.pick(['upper', 'trim'])}({sub(STR)})"
        if ty == DEC:
            if self.chance(0.3):
                return f"({sub(DEC)} * {self.pick(['2d', '0.5d', '3d'])})"
            return f"({sub(DEC)} {self.pick(['+', '-'])} {sub(DEC)})"
        if ty == MONEY:
            if self.chance(0.3):
                return f"({sub(MONEY)} * {self.pick(['2', '3', '(-1)'])})"
            return f"({sub(MONEY)} {self.pick(['+', '-'])} {sub(MONEY)})"
        if ty == FLOAT:
            return f"({sub(FLOAT)} {self.pick(['+', '-', '*'])} {self.pick(['1.5', '0.5', sub(FLOAT)])})"
        if ty[0] in ("array", "option"):
            return self.higher(ty, depth)
        return None

    def reader(self, ty, sub):
        """A built-in that only reads its arguments, most of them parts of a
        variable (v0.84: they are read where they are)."""
        text = lambda: self.read(STR) or sub(STR)
        some = lambda: self.pick(['"a"', '"b"', '","', '"é"', '"ey"', '"w"', sub(STR)])
        elem = self.scalar()
        key = lambda: self.pick([INT, STR])

        def method(value, make):
            kind = key()
            return self.over(("map", kind, value), lambda m: make(m, sub(kind)))

        if ty == INT:
            return self.pick([
                lambda: f"parse_int({text()}).unwrap_or({sub(INT)})",
                lambda: f"find({text()}, {some()}).unwrap_or(-1)",
                lambda: f"len(split({text()}, {self.pick(['","', '" "', '"a"', '"ey"'])}))",
                lambda: f"abs({sub(INT)} / 2)",
                lambda: method(INT, lambda m, k: f"{m}.get({k}).unwrap_or({sub(INT)})"),
                lambda: method(INT, lambda m, k: f"{m}.len()"),
                lambda: self.over(("set", INT), lambda s: f"{s}.len()"),
                lambda: self.over(("array", STR), lambda xs: f"len(join({xs}, {some()}))"),
            ])()
        if ty == BOOL:
            return self.pick([
                lambda: f"{self.pick(['contains', 'starts_with', 'ends_with'])}({text()}, {some()})",
                lambda: self.over(("array", elem), lambda xs: f"contains({xs}, {sub(elem)})"),
                lambda: method(elem, lambda m, k: f"{m}.has({k})"),
                lambda: self.over(("set", INT), lambda s: f"{s}.has({sub(INT)})"),
                lambda: f"({text()} {self.pick(['==', '!=', '<', '>='])} {some()})",
            ])()
        if ty == STR:
            return self.pick([
                lambda: f"{self.pick(['lower', 'upper', 'trim', 'trim_start', 'trim_end'])}({text()})",
                lambda: f'replace({text()}, {self.pick([chr(34) + "a" + chr(34), chr(34) + "ey" + chr(34)])}, {some()})',
                lambda: self.over(("array", STR), lambda xs: f"join({xs}, {some()})"),
                lambda: method(STR, lambda m, k: f"{m}.get({k}).unwrap_or({sub(STR)})"),
                lambda: f"slice({text()} + \"abc\", 0, {self.pick(['0', '1', '3'])})",
            ])()
        if ty == DEC:
            return self.pick([
                lambda: f"round_to({sub(DEC)}, {self.pick(['0', '1', '2'])})",
                lambda: f"amount({sub(MONEY)})",
                lambda: f"to_decimal({sub(INT)} % 1000)",
                lambda: f"parse_decimal({text()}).unwrap_or({sub(DEC)})",
            ])()
        if ty == MONEY:
            zero = f'money(0d, "{CURRENCY}")'
            return self.pick([
                lambda: f'money(round_to({sub(DEC)}, 2), "{CURRENCY}")',
                lambda: f"mul({sub(MONEY)}, {self.pick(['0.5d', '1.21d', '3'])}, Rounding.{self.pick(['HalfUp', 'HalfEven', 'Down'])})",
                lambda: self.over(("array", MONEY), lambda xs: f"sum({xs}, {zero})"),
            ])()
        if ty == ("array", STR) and self.chance(0.6):
            return f"split({text()}, {self.pick([chr(34) + ',' + chr(34), chr(34) + 'ey' + chr(34)])})"
        if ty[0] == "array" and ty[1] in (INT, STR):
            return self.over(("map", ty[1], elem), lambda m: f"{m}.keys()")
        if ty[0] == "array":
            return self.over(("map", key(), ty[1]), lambda m: f"{m}.values()")
        return None

    def interpolated(self, depth):
        out = '"'
        for _ in range(self.rng.randint(1, 3)):
            out += self.pick(["", "", "a ", "= ", "; ", "é"])
            ty = self.pick([INT, INT, STR, BOOL, DEC, MONEY, self.type(1)])
            out += "{" + (self.read(ty) or self.literal(self.pick([INT, BOOL]))) + "}"
        return out + self.pick(["", "!", " end"]) + '"'

    def over(self, ty, make):
        found = self.places(ty)
        if not found:
            return None
        text, var, _ = self.pick(found)
        self.touch(var)
        return make(text)

    def higher(self, ty, depth):
        """A prelude function that takes a closure."""
        if depth > 2 or self.closure > 1:
            return None
        for source in (self.type(1), INT, STR):
            lent = self.lend(("array", source))
            if lent:
                break
        else:
            return None
        text, var = lent
        var.held += 1
        try:
            if ty == INT:
                if self.chance(0.4):
                    test = self.closure_text([source], BOOL, depth + 1, True)
                    return f"count({text}, {test})"
                first = self.expr(INT, 3)
                return f"fold({text}, {first}, {self.closure_text([INT, source], INT, depth + 1, True)})"
            if ty == BOOL:
                test = self.closure_text([source], BOOL, depth + 1, True)
                return f"{self.pick(['any', 'all'])}({text}, {test})"
            if ty == ("option", INT):
                return f"position({text}, {self.closure_text([source], BOOL, depth + 1, True)})"
            if ty[0] == "array":
                if ty[1] == source and self.chance(0.5):
                    return f"filter({text}, {self.closure_text([source], BOOL, depth + 1, True)})"
                return f"map({text}, {self.closure_text([source], ty[1], depth + 1, True)})"
        finally:
            var.held -= 1
        return None

    def call(self, ty, depth):
        if ty[0] in ("struct", "enum", "tuple", "option", "map", "array") and self.chance(0.3):
            return None
        options = [f for f in self.funcs if f.ret == ty]
        if self.me and self.me.ret == ty and self.left > 0 and self.loops == 0 and not self.closure:
            options += [self.me] * 3
        fns = [v for v in self.visible() if v.ty[0] == "fn" and v.ty[2] == ty and v.ref is None]
        fns = [v for v in fns if v.level == self.level or not self.closure]
        if fns and self.chance(0.6):
            var = self.pick(fns)
            self.touch(var)
            return f"{var.name}({', '.join(self.expr(p, depth + 2) for p in var.ty[1])})"
        if not options:
            return None
        return self.called(self.pick(options), depth)

    def called(self, func, depth):
        """A call of `func`, or None when nothing can be lent to it."""
        if func is self.me:
            self.left -= 1
        args, taken = {}, []
        # The loans first, so that no other argument uses what is lent.
        for name, ty, ref in func.params:
            if ref is None:
                continue
            lent = self.lend(ty, ref == "&mut")
            if lent is None:
                break
            args[name], var = lent
            taken.append((var, ref))
            self.keep(var, ref)
        else:
            for name, ty, ref in func.params:
                if name == "depth":
                    deep = func.deep and self.loops == 0 and not self.closure and self.chance(0.2)
                    most = 900 if deep else 5
                    args[name] = "depth - 1" if func is self.me else str(self.rng.randint(0, most))
                elif ref is None:
                    args[name] = self.expr(ty, depth + 1)
        for var, ref in taken:
            self.free(var, ref)
        if len(args) < len(func.params):
            return None
        given = [args[name] for name, _, _ in func.params]
        if func.method:
            receiver = given.pop(0).removeprefix("&mut ").removeprefix("&")
            return f"{receiver}.{func.method}({', '.join(given)})"
        return f"{func.name}({', '.join(given)})"

    def keep(self, var, ref):
        """`var` is lent out: to be changed, or to be read."""
        if ref == "&mut":
            var.hidden += 1
        else:
            var.held += 1

    def free(self, var, ref):
        if ref == "&mut":
            var.hidden -= 1
        else:
            var.held -= 1

    def choose(self, ty, depth):
        """`if` or `match` as a value, in parentheses inside another."""
        text = self.chosen(ty, depth)
        return f"({text})" if text and depth else text

    def chosen(self, ty, depth):
        if self.chance(0.6):
            cond = self.condition(depth + 1)
            yes, no = (tail(self.expr(ty, depth + 1)) for _ in range(2))
            return f"if {cond} {{ {yes} }} else {{ {no} }}"
        subject = self.subject()
        if subject is None:
            return None
        text, kind = subject
        arms = []
        for pattern in self.patterns(kind):
            head, names, guard = pattern
            self.scopes.append({})
            for name, part in names:
                self.declare(Var(name, part))
            when = f" if {self.guard(depth + 2)}" if guard else ""
            arms.append(f"{head}{when} {{ {tail(self.expr(ty, depth + 1))} }}")
            self.scopes.pop()
        arms.append(f"else {{ {tail(self.expr(ty, depth + 1))} }}")
        return f"match {text} {{ {' '.join(arms)} }}"

    def guard(self, depth):
        return "true" if self.chance(0.4) else self.condition(depth)

    def condition(self, depth):
        self.still += 1
        text = self.expr(BOOL, min(depth, 3))
        self.still -= 1
        return text

    def closure_text(self, params, ret, depth, direct=False):
        """A closure on one line. `direct`: it is an argument, and may
        change what is outside."""
        done = self.enter_closure(params, direct)
        body = self.expr(ret, min(depth + 1, 3))
        self.leave_closure(done)
        inner = ", ".join(f"{name}: {shown(ty)}" for name, ty in done[0])
        return f"fn({inner}) -> {shown(ret)} {{ {tail(body)} }}"

    def enter_closure(self, params, direct):
        """The names of the parameters, and what `leave_closure` needs. A
        variable that is not copied goes into the closure, so only one that
        may move is seen inside."""
        outside = []
        for var in self.visible():
            stays = var.ty in COPIED and var.ref is None
            if not stays and not (self.owned(var) and self.chance(0.3) and var.ty[0] != "fn"):
                var.hidden += 1
                outside.append(var)
            elif not stays:
                var.moved = "inside"
        watched = [v for v in self.all_vars() if v.moved == "inside"]
        for var in watched:
            var.moved = var.used = var.changed = False
        self.scopes.append({})
        self.level += 1
        self.closure += 1
        before = (self.ret, self.main, self.loops, self.sealed, self.changing)
        self.loops = self.sealed = 0
        self.changing = direct
        names = []
        for ty in params:
            name = self.new_name()
            self.declare(Var(name, ty))
            names.append((name, ty))
        return names, outside, watched, before

    def leave_closure(self, done):
        _, outside, watched, before = done
        self.scopes.pop()
        self.level -= 1
        self.closure -= 1
        self.ret, self.main, self.loops, self.sealed, self.changing = before
        for var in outside:
            var.hidden -= 1
        for var in watched:
            if var.used and not var.changed:
                var.moved = True

    def all_vars(self):
        return [var for scope in self.scopes for var in scope.values()]

    # ------------------------------------------------ patterns

    def subject(self):
        """(what a `match` looks at, its type)"""
        kinds = [INT, ("tuple", INT, INT), ("tuple", INT, BOOL)]
        kinds += [("enum", e) for e in self.enums] * 2
        kinds += [("option", INT), ("option", STR)]
        self.rng.shuffle(kinds)
        for kind in kinds:
            found = self.places(kind)
            if found:
                text, var, _ = self.pick(found)
                self.touch(var)
                return text, kind
            if kind == INT:
                return self.expr(INT, 2), INT
            if kind == ("tuple", INT, INT) and self.chance(0.5):
                return f"({self.expr(INT, 3)}, {self.expr(INT, 3)})", kind
        return None

    def patterns(self, kind):
        """[(pattern, [(name, type)], guarded)], none of which covers
        everything the ones after it could take."""
        out = []
        for _ in range(self.rng.randint(1, 3)):
            if kind == INT:
                name = self.new_name()
                out.append(
                    self.pick(
                        [
                            (name, [(name, INT)], True),
                            (f"{name} @ 1..=9", [(name, INT)], True),
                            ("0 | 3..5", [], True),
                            ("..0", [], True),
                        ]
                    )
                )
            elif kind[0] == "tuple":
                out.append(self.tuple_pattern(kind))
            elif kind[0] == "option":
                name = self.new_name()
                whole = self.new_name((name,))
                some = (f"Some(value: {name})", [(name, kind[1])], True)
                both = (f"{whole} @ Some(value: {name})", [(name, kind[1]), (whole, kind)], True)
                out.append(self.pick([some, both, ("None", [], True)]))
            else:
                out.append(self.enum_pattern(kind))
        return out

    def tuple_pattern(self, kind):
        a = self.new_name()
        b = self.new_name((a,))
        if kind[2] == INT and self.chance(0.6):
            return self.pick(
                [
                    (f"({a}, 1..=3) | (1..=3, {a})", [(a, INT)], True),
                    (f"({a}, {b} @ ..5) | ({b} @ 5.., {a})", [(a, INT), (b, INT)], True),
                    (f"{b} @ ({a}, 2)", [(a, INT), (b, kind)], True),
                ]
            )
        return f"({a}, {b})", [(a, INT), (b, kind[2])], True

    def enum_pattern(self, kind):
        """The first two variants of every enum hold two `int`s each."""
        variants = self.enums[kind[1]]
        (first, (one, two, *_)), (second, (three, four, *_)) = variants[0], variants[1]
        a = self.new_name()
        b = self.new_name((a,))
        c = self.new_name((a, b))
        ints = [(a, INT), (b, INT)]
        swapped = (
            f"{first}({one[0]}: {a}, {two[0]}: {b}) | {second}({three[0]}: {b}, {four[0]}: {a})",
            ints,
            True,
        )
        part_way = (
            f"{first}({one[0]}: {a}, {two[0]}: {b} @ ..4) | {first}({two[0]}: {a}, {one[0]}: {b})"
            f" | {second}({four[0]}: {b}, {three[0]}: {a})",
            ints,
            True,
        )
        whole = (f"{c} @ {first}({one[0]}: {a}, {two[0]}: 1 | 2)", [(a, INT), (c, kind)], True)
        name, fields = self.pick(variants)
        names, seen = [], []
        for field, ty in fields:
            bound = self.new_name(seen)
            seen.append(bound)
            names.append((f"{field}: {bound}", ty, bound))
        plain = (
            name + (f"({', '.join(n for n, _, _ in names)})" if names else ""),
            [(bound, ty) for _, ty, bound in names],
            True,
        )
        return self.pick([swapped, part_way, whole, plain, plain])

    # ------------------------------------------------ statements

    def block(self, size, names=()):
        """The statements of a new block, in which `names` are bound."""
        self.scopes.append({})
        for var in names:
            self.declare(var)
        out = self.statements(size)
        self.scopes.pop()
        return out

    def statements(self, size):
        out = []
        for _ in range(self.rng.randint(1, max(size, 1))):
            out += self.statement(size)
        return out

    def statement(self, size):
        makers = [self.let] * 6 + [self.assign] * 6 + [self.echo] * 3 + [self.change] * 5
        makers += [self.lend_out] * 3
        if size > 1:
            makers += [self.branch] * 3 + [self.for_loop] * 4 + [self.while_loop, self.repeat]
            makers += [self.nested] * 2 + [self.match] * 3 + [self.let_closure, self.borrow, self.order]
            makers += [self.worked_out] * 2 + [self.through_json, self.grid]
        if self.loops or (self.ret and not self.main):
            makers += [self.jump] * 2
        for _ in range(6):
            made = self.pick(makers)(size)
            if made:
                return made
        return self.echo(size)

    def let(self, size):
        ty = self.type()
        if self.chance(0.12):
            return self.take_apart()
        fallible = [f for f in self.funcs if f.ret[0] in ("option", "result")]
        if self.ret and not self.main and not self.closure and self.ret[0] in ("option", "result"):
            fallible = [f for f in fallible if f.ret[0] == self.ret[0]]
            if fallible and self.chance(0.4):
                func = self.pick(fallible)
                text = self.called(func, 1)
                if text:
                    return self.bind(func.ret[1], text + "?")
        return self.bind(ty, self.expr(ty))

    def bind(self, ty, text, least=0):
        name = self.new_name()
        mut = self.chance(0.55)
        if text.startswith("[") and ty[0] == "array":
            least = top_level_parts(text)
        needs = ty[0] in ("map", "set", "array", "option", "result", "dyn")
        kind = f": {shown(ty)}" if needs or self.chance(0.15) else ""
        self.declare(Var(name, ty, mut, least=least))
        return [Stmt(f"{'mut ' if mut else ''}{name}{kind} := {text}")]

    def take_apart(self):
        kind = ("tuple", INT, self.scalar(), ("tuple", INT, self.type(1)))
        text = self.expr(kind)
        names = []
        for _ in range(3):
            names.append(self.new_name(names))
        a, b, c = names
        mut = self.chance(0.4)
        self.declare(Var(a, INT, mut))
        self.declare(Var(b, kind[2], mut))
        self.declare(Var(c, kind[3][2], mut))
        return [Stmt(f"{'mut ' if mut else ''}({a}, {b}, (_, {c})) := {text}")]

    def assign(self, size):
        ty = self.pick([INT, INT, INT, STR, BOOL, DEC, MONEY, self.type(), self.type()])
        found = self.places(ty, change=True)
        if self.closure:
            found = [p for p in found if self.changing or p[1].level == self.level]
        revived = [v for v in self.scopes[-1].values() if v.moved is True and v.mut and v.level == self.level]
        if revived and not self.closure and self.chance(0.5):
            var = self.pick(revived)
            text = self.literal(var.ty)
            if var.ty[0] == "array":
                var.least = 0
            var.moved = False
            return [Stmt(f"{var.name} = {text}")]
        if not found:
            return None
        text, var, bare = self.pick(found)
        if ty == INT:
            value = self.expr(INT, 1)
            if not self.risky or self.chance(0.7):
                value = f"({value}) % {self.pick(['97', '1009', '50'])}"
        elif ty == STR:
            grown = f"{text} + " if self.chance(0.3) and self.loops < 2 else ""
            value = grown + self.expr(STR, 2)
            if self.loops:
                value = grown + self.literal(STR)
        elif ty in (DEC, MONEY, FLOAT):
            grown = f"{text} + " if self.chance(0.5) else ""
            value = grown + self.literal(ty)
        elif bare and ty[0] == "array":
            value = "[" + ", ".join(self.expr(ty[1], 3) for _ in range(max(var.least, 1))) + "]"
        else:
            value = self.expr(ty, 1)
        if var.moved:
            return None
        self.touch(var, True)
        return [Stmt(f"{text} = {value}")]

    def echo(self, size):
        text = self.read(self.type()) or self.expr(self.scalar())
        return [Stmt(f"echo({text})")]

    def change(self, size):
        """`push`, `pop`, and the methods of maps and sets."""
        kind = self.type()
        kind = self.pick(
            [("array", INT), ("array", kind), ("map", INT, INT), ("map", STR, kind), ("set", INT)]
        )
        lent = self.lend(kind, change=True)
        if lent is None:
            return None
        text, var = lent
        place = text.removeprefix("&mut ")
        var.hidden += 1
        try:
            if kind[0] == "array":
                if self.chance(0.3):
                    least = var.least if place == var.name else 0
                    return [Stmt(f"if len({place}) > {least} {{", [Stmt(f"echo(pop(&mut {place}))")], "}")]
                value = self.expr(kind[1], 1)
                return [Stmt(f"push(&mut {place}, {value})")]
            key = self.expr(kind[1], 3)
            if kind[0] == "set":
                return [Stmt(f"{place}.{self.pick(['insert', 'insert', 'remove'])}({key})")]
            if self.chance(0.7):
                return [Stmt(f"{place}.insert({key}, {self.expr(kind[2], 2)})")]
            return [Stmt(f"echo({place}.{self.pick(['get', 'remove'])}({key}))")]
        finally:
            var.hidden -= 1

    def lend_out(self, size):
        """A call of a function that changes what it is lent."""
        funcs = [f for f in self.funcs if any(ref for _, _, ref in f.params)]
        if not funcs:
            return None
        text = self.called(self.pick(funcs), 1)
        return text and [Stmt(f"echo({text})")]

    def branch(self, size):
        cond = self.condition(1)
        parts = [f"if {cond} {{", self.block(size - 1)]
        if self.chance(0.3):
            parts += [f"}} else if {self.condition(2)} {{", self.block(size - 1)]
        if self.chance(0.5):
            parts += ["} else {", self.block(size - 1)]
        return [Stmt(*parts, "}")]

    def loop(self, head, size, names=(), before=()):
        self.loops += 1
        self.level += 1
        self.scopes.append({})
        for var in names:
            self.declare(var)
        body = [*before, *self.statements(size - 1)]
        self.scopes.pop()
        self.level -= 1
        self.loops -= 1
        return Stmt(head + " {", body, "}")

    def repeat(self, size):
        if self.loops > 2:
            return None
        return [self.loop(f"repeat {self.rng.randint(0, 4)}", size)]

    def while_loop(self, size):
        if self.loops > 2:
            return None
        self.fresh += 1
        count = f"round{self.fresh}"
        self.level += 1
        also = f" && {self.condition(2)}" if self.chance(0.5) else ""
        self.level -= 1
        turns = self.rng.randint(1, 5)
        self.declare(Var(count, INT)).held = 1  # read only
        body = self.loop(f"while {count} < {turns}{also}", size, before=[Stmt(f"{count} = {count} + 1")])
        return [Stmt(f"mut {count} := 0"), body]

    def for_loop(self, size):
        if self.loops > 2:
            return None
        if self.chance(0.2):
            made = self.changed_loop(size)
            if made:
                return made
        name = self.new_name()
        roll = self.rng.random()
        if roll < 0.3:
            start = self.rng.randint(-2, 2)
            bound = f"{start}..{self.pick(['', '='])}{start + self.rng.randint(0, 6)}"
            if self.chance(0.2):
                bound = f"step({bound}, {self.pick(['2', '3', '(-1)'])})"
            return [self.loop(f"for {name} in {bound}", size, [Var(name, INT)])]
        if roll < 0.42:
            kind = ("map", self.pick([INT, STR]), self.scalar())
            value = self.new_name((name,))
            change = self.chance(0.5)
            lent = self.lend(kind, change)
            if lent:
                text, var = lent
                names = [Var(name, kind[1]), Var(value, kind[2], ref="&mut" if change else "&")]
                return [self.held_loop(f"for {name}, {value} in {text}", size, names, var, change)]
        if roll < 0.5:
            text = self.expr(("set", INT), 1)
            return [self.loop(f"for {name} in {text}", size, [Var(name, INT)])]
        elem = self.type(1)
        kind = ("array", elem)
        index = self.new_name((name,)) if self.chance(0.4) else None
        names = [Var(index, INT)] if index else []
        head = f"for {index}, {name}" if index else f"for {name}"
        change = self.chance(0.5)
        lent = self.lend(kind, change) if self.chance(0.7) else None
        if lent:
            text, var = lent
            names.append(Var(name, elem, ref="&mut" if change else "&"))
            return [self.held_loop(f"{head} in {text}", size, names, var, change)]
        text = self.expr(kind, 1)
        if elem[0] == "tuple" and self.chance(0.6):
            parts = []
            for ty in elem[1:]:
                parts.append(Var(self.new_name([p.name for p in parts] + [index]), ty))
            head = head[: -len(name)] + f"({', '.join(p.name for p in parts)})"
            return [self.loop(f"{head} in {text}", size, names + parts)]
        return [self.loop(f"{head} in {text}", size, [*names, Var(name, elem)])]

    def changed_loop(self, size):
        """A loop over a copy of a place, whose body changes the place: the
        loop must not see it (v0.84: a loop that only reads makes no copy)."""
        elem = self.type(1)
        key = self.pick([INT, STR])
        kinds = [("array", elem), ("array", INT), ("map", key, elem), ("set", INT)]
        found = [(p, kind) for kind in kinds for p in self.places(kind, True, 0, True)]
        if self.closure:
            found = [(p, k) for p, k in found if self.changing or p[1].level == self.level]
        if not found:
            return None
        (text, var, bare), kind = self.pick(found)
        self.touch(var, True)
        new = lambda ty: self.literal(ty, 3)
        name = self.new_name()
        names = [Var(name, kind[1])]
        head = name
        if kind[0] == "array":
            least = max(var.least, 1) if bare else self.rng.randint(1, 3)
            whole = "[" + ", ".join(new(kind[1]) for _ in range(least)) + "]"
            writes = [
                Stmt(f"if len({text}) < 12 {{", [Stmt(f"push(&mut {text}, {new(kind[1])})")], "}"),
                Stmt(f"reverse(&mut {text})"),
                Stmt(f"{text} = {whole}"),
                Stmt(f"for part in &mut {text} {{", [Stmt(f"part = {new(kind[1])}")], "}"),
            ]
            if bare and var.least:
                writes.append(Stmt(f"{text}[{self.rng.randrange(var.least)}] = {new(kind[1])}"))
            if self.chance(0.4):
                index = self.new_name((name,))
                names.insert(0, Var(index, INT))
                head = f"{index}, {name}"
        elif kind[0] == "map":
            first = new(key)
            writes = [
                Stmt(f"{text}.insert({first}, {new(elem)})"),
                Stmt(f"{text}.remove({first})"),
                Stmt(f"{text} = {self.literal(kind, 1)}"),
            ]
            if self.chance(0.6):
                value = self.new_name((name,))
                names.append(Var(value, elem))
                head = f"{name}, {value}"
        else:
            writes = [Stmt(f"{text}.insert({new(INT)})"), Stmt(f"{text} = {self.literal(kind, 1)}")]
        writes = self.rng.sample(writes, self.rng.randint(1, 2))
        early = self.rng.randint(0, len(writes))
        made = self.loop(f"for {head} in clone({text})", size, names, writes[:early])
        if not var.moved and self.chance(0.7):
            shown_too = f"echo(clone({names[-1].name}))" if names[-1].moved is False else "echo(0)"
            made.parts[1] += [*writes[early:], Stmt(shown_too)]
        return [made]

    def held_loop(self, head, size, names, var, change):
        self.keep(var, "&mut" if change else "&")
        made = self.loop(head, size, names)
        self.free(var, "&mut" if change else "&")
        return made

    def nested(self, size):
        return [Stmt("{", self.block(size - 1), "}")]

    def match(self, size):
        subject = self.subject()
        if subject is None:
            return None
        text, kind = subject
        arms = []
        for head, names, guard in self.patterns(kind):
            self.scopes.append({})
            for name, ty in names:
                self.declare(Var(name, ty))
            when = f" if {self.guard(2)}" if guard else ""
            arms.append(Stmt(f"{head}{when} {{", self.statements(size - 1), "}"))
            self.scopes.pop()
        arms.append(Stmt("else {", self.block(size - 1), "}"))
        parts = [f"match {text} {{", arms, "}"]
        return [Stmt(*parts)]

    def jump(self, size):
        """Leave a loop or the function, on some condition."""
        cond = self.condition(1)
        # What a branch that leaves moved is not gone after it, but the
        # generator says so: it only makes fewer programs.
        self.scopes.append({})
        body = self.statements(1) if self.chance(0.5) else []
        if self.loops > self.sealed and self.chance(0.7):
            body.append(Stmt(self.pick(["break", "continue"])))
        elif self.ret and not self.main:
            body.append(Stmt(f"return {self.result()}"))
        self.scopes.pop()
        return [Stmt(f"if {cond} {{", body, "}")] if body else None

    def result(self):
        if self.ret == INT and not self.risky:
            return f"({self.expr(INT, 1)}) % 10007"
        if self.ret[0] == "result" and self.chance(0.3):
            return f"Result.Err(error: {self.expr(STR, 3)})"
        if self.ret[0] == "option" and self.chance(0.2):
            return "Option.None"
        return self.expr(self.ret, 1)

    def let_closure(self, size):
        """A closure of several statements, bound to a name."""
        if self.closure:
            return None
        params = [self.pick([INT, STR, self.type(1)]) for _ in range(self.rng.randint(0, 2))]
        ret = self.pick([INT, INT, STR, BOOL, self.type(1)])
        done = self.enter_closure(params, False)
        self.ret, self.main = ret, False
        body = self.statements(size - 1)
        if self.chance(0.3):
            body += self.worked_out(2)
        last = self.result()
        self.leave_closure(done)
        body.append(Stmt(f"return {last}" if self.chance(0.5) else tail(last)))
        inner = ", ".join(f"{name}: {shown(ty)}" for name, ty in done[0])
        name = self.new_name()
        self.declare(Var(name, ("fn", tuple(params), ret)))
        made = [Stmt(f"{name} := fn({inner}) -> {shown(ret)} {{", body, "}")]
        first = {INT: "1000 + ", STR: '"<" + '}.get(ret, "")
        for _ in range(self.rng.randint(0, 2)):
            args = ", ".join(self.expr(ty, 2) for ty in params)
            made.append(Stmt(f"echo({first}{name}({args}))"))
        return made

    def through_json(self, size):
        """A struct written as JSON and read back, which checks its
        invariants where the decoded value lies."""

        def written(ty):
            if ty[0] == "struct":
                return all(written(part) for _, part, _ in self.structs[ty[1]])
            if ty[0] in ("array", "option"):
                return ty[1][0] != "option" and written(ty[1])
            return ty in (INT, BOOL, STR, DEC)

        found = [name for name in self.structs if written(("struct", name)) and self.places(("struct", name))]
        if not found:
            return None
        ty = ("struct", self.pick(found))
        text, var, _ = self.pick(self.places(ty))
        self.touch(var)
        return self.bind(("result", ty), f"from_json(to_json({text}))")

    def worked_out(self, size):
        """A value from an `if` or a closure of several statements, which may
        leave a loop or the function with half of an expression done."""
        ty = self.pick([INT, INT, STR])
        first = [self.expr(ty, 3) for _ in range(self.rng.choice([1, 1, 2, 3, 6, 7]))]
        cond = self.condition(2)
        blocks = []
        sealed, self.sealed = self.sealed, self.loops
        for _ in range(2):
            self.scopes.append({})
            block = self.statements(size - 1)
            if self.chance(0.4):
                block += self.jump(1) or []
            block.append(Stmt(tail(self.expr(ty, 2))))
            self.scopes.pop()
            blocks.append(block)
        self.sealed = sealed
        opened = "(".join(f"{text} + " for text in first)
        text = [f"{opened}(if {cond} {{", blocks[0], "} else {", blocks[1], "}" + ")" * len(first)]
        name = self.new_name()
        self.declare(Var(name, ty))
        text[0] = f"{name} := {text[0]}"
        return [Stmt(*text)]

    def order(self, size):
        """`sort_by`, or a closure that changes what is outside."""
        elem = self.pick([INT, INT, STR])
        lent = self.lend(("array", elem), change=True)
        if lent is None or self.closure:
            return None
        text, var = lent
        if self.chance(0.4):
            return [Stmt(f"sort_by({text}, fn(a, b) {{ a {self.pick('<>')} b }})")]
        var.held += 1
        done = self.enter_closure([elem], True)
        self.ret, self.main = INT, False
        body = self.statements(size - 1)
        last = self.result()
        self.leave_closure(done)
        var.held -= 1
        name = done[0][0][0]
        head = f"echo(map({text.replace('&mut ', '&')}, fn({name}: {shown(elem)}) -> int {{"
        return [Stmt(head, [*body, Stmt(tail(last))], "}))")]

    def grid(self, size):
        """A block with a list of lists of pairs, whose parts are read, lent,
        and written by places of several indexes, some of them worked out."""
        elem = self.pick([INT, STR, ("tuple", INT, STR)])
        name = self.new_name()
        self.scopes.append({})
        self.declare(Var(name, ("fn", (), INT))).hidden = 1  # not for others

        def index(room):
            if self.chance(0.5):
                return f"wrap({self.expr(INT, 3)}, {room})"
            return self.pick([self.index(room), str(self.rng.randrange(room)), "0 + 1", "2 - 1"])

        new = lambda: self.literal(elem, 3)
        cell = lambda: f"({self.number()}, [{new()}, {new()}])"
        rows = ", ".join("[" + ", ".join(cell() for _ in range(3)) + "]" for _ in range(2))
        body = [Stmt(f"mut {name} := [{rows}]")]
        for _ in range(self.rng.randint(2, 5)):
            pair = f"{name}[{index(2)}][{index(3)}]"
            part = f"{pair}.1[{index(2)}]"
            body.append(
                self.pick(
                    [
                        Stmt(f"echo(clone({part}))"),
                        Stmt(f"echo(len({pair}.1) + {pair}.0)"),
                        Stmt(f"echo(contains({pair}.1, clone({part})))"),
                        Stmt(f"{part} = {new()}"),
                        Stmt(f"{pair}.0 = {pair}.0 + 1"),
                        Stmt(f"push(&mut {pair}.1, {new()})"),
                        Stmt(f"for part in &{pair}.1 {{", [Stmt("echo(clone(part))")], "}"),
                        Stmt(f"for part in &mut {pair}.1 {{", [Stmt(f"part = {new()}")], "}"),
                        Stmt(f"for part in clone({pair}.1) {{", [Stmt(f"{part} = part")], "}"),
                    ]
                )
            )
        body.append(Stmt(f"echo({name})"))
        self.scopes.pop()
        return [Stmt("{", body, "}")]

    def borrow(self, size):
        """A block with a loan in a variable."""
        change = self.chance(0.6)
        ty = self.pick([INT, STR, ("array", INT), self.type()])
        lent = self.lend(ty, change)
        if lent is None:
            return None
        text, var = lent
        name = self.new_name()
        kind = "&mut" if change else "&"
        self.scopes.append({})
        loan = self.declare(Var(name, ty, ref=kind))
        var.hidden += 1
        body = [Stmt(f"{name} := {text}"), *self.statements(size - 1)]
        if change and ty == INT and not loan.held:
            body.append(Stmt(f"{name} = {name} + 1"))
        var.hidden -= 1
        self.scopes.pop()
        return [Stmt("{", body, "}")]

    # ------------------------------------------------ declarations

    def clause(self, names, own=()):
        """A condition of a contract over `names`: true, unless the program
        may stop."""
        name, ty = self.pick(names)
        tight = self.risky and self.chance(0.4)
        if ty == INT:
            return f"{name} < {60 if tight else 1000000000000}"
        if ty[0] == "array" or ty == STR:
            return f"len({name}) < {4 if tight else 100000}"
        if ty == BOOL:
            return f"{name} || !{name}"
        return f"{name} == {name}"

    def program(self):
        items = []
        rng = self.rng
        for i in range(rng.randint(1, 4)):
            ty = self.pick([INT, INT, STR, ("array", INT), ("tuple", INT, STR), ("array", STR)])
            items.append(Stmt(f"const C{i}: {shown(ty)} := {self.fixed(ty)}"))
            self.consts.append((f"C{i}", ty))
        for i in range(rng.randint(1, 3)):
            fields = [("size", INT, None)]
            for name in rng.sample(["a", "b", "kind", "rest", "n"], rng.randint(1, 4)):
                ty = self.type(1)
                default = self.fixed(ty) if ty in (INT, STR, BOOL) and self.chance(0.4) else None
                fields.append((name, ty, default))
            self.rng.shuffle(fields)
            body = [
                Stmt(f"{n}: {shown(t)}{f' := {d}' if d else ''}{',' if k + 1 < len(fields) else ''}")
                for k, (n, t, d) in enumerate(fields)
            ]
            if self.chance(0.4):
                self.checked.add(f"S{i}")
                usable = [(n, t) for n, t, _ in fields if t in COPIED or t[0] == "array"]
                body += [Stmt(f"invariant {self.clause(usable)}") for _ in range(rng.randint(1, 2))]
            items.append(Stmt(f"struct S{i} {{", body, "}"))
            self.structs[f"S{i}"] = fields
        for i in range(rng.randint(1, 2)):
            variants = [
                ("First", [("x", INT), ("y", INT)]),
                ("Second", [("p", INT), ("q", INT), ("r", self.type(1))]),
            ]
            if self.chance(0.7):
                variants.append(("Third", [("only", self.type(1))]))
            if self.chance(0.7):
                variants.append(("Last", []))
            body = []
            for k, (name, fields) in enumerate(variants):
                inside = ", ".join(f"{n}: {shown(t)}" for n, t in fields)
                comma = "," if k + 1 < len(variants) else ""
                body.append(Stmt(f"{name}{f'({inside})' if fields else ''}{comma}"))
            items.append(Stmt(f"enum E{i} {{", body, "}"))
            self.enums[f"E{i}"] = variants
        items.append(
            Stmt(
                "wrap(i: int, n: int) -> int {",
                [Stmt("r := i % n"), Stmt("if r < 0 {", [Stmt("return r + n")], "}"), Stmt("return r")],
                "}",
            )
        )
        items += self.traits()
        for i in range(rng.randint(2, 5)):
            items.append(self.function(f"f{i}"))
        for name in list(self.structs):
            if self.chance(0.6):
                items.append(self.methods(name))
        self.reset(None, main=True)
        body = []
        for ty in [INT, STR, ("array", INT), ("struct", "S0"), ("enum", "E0"), self.type(), self.type()]:
            body += self.bind(ty, self.literal(ty))
        body += self.dyn_calls()
        if self.chance(0.2):
            body += self.chain(items)
        # The memory is measured when the count has grown by an eighth: with
        # a list that is large, or grows, a count one byte off moves the peak.
        growing = self.chance(0.4)
        if self.chance(0.4):
            body.append(Stmt(f"ballast := to_array(0..{rng.choice([50, 400, 3000])})"))
        if growing:
            body.append(Stmt('mut log := [""]'))
            before = [Stmt('push(&mut log, "tick {tick}")')]
            body.append(
                self.loop(f"for tick in 0..{rng.choice([20, 60, 200])}", 3, [Var("tick", INT)], before)
            )
            if self.chance(0.6):
                # Then the peak is what the last measure in the loop saw.
                body.append(Stmt("log = []"))
        for _ in range(rng.randint(3, 9)):
            body += self.statement(3)
        if self.chance(0.5):
            body += Busy(self).add(items)
        for var in self.visible():
            if var.ty[0] != "fn":
                body.append(Stmt(f"echo({var.name})"))
        items.append(Stmt("main {", body, "}"))
        return items

    def chain(self, items):
        """A list of nodes, and functions that lend each node's child on:
        following a loan with a path of 16 parts or more costs steps."""
        items.append(Stmt("struct Node {", [Stmt("n: int,"), Stmt("kids: [Node]")], "}"))
        items.append(
            Stmt(
                "chained(n: int) -> Node {",
                [
                    Stmt("mut held := [Node(n: 0, kids: [])]"),
                    Stmt(
                        "for i in 1..=n {",
                        [Stmt("one := pop(&mut held)"), Stmt("push(&mut held, Node(n: i, kids: [one]))")],
                        "}",
                    ),
                    Stmt("return pop(&mut held)"),
                ],
                "}",
            )
        )
        lines = ["total = total + node.n", "total = total + len(node.kids)", "echo(node.kids[0].n)"]
        lines += [
            "again := &node",
            "for kid in &node.kids {\n        total = total + kid.n\n    }",
            "same := node.n < 3",
        ]
        writes = [
            "node.n = node.n + 1",
            "node.kids[0].n = total",
            "push(&mut node.kids, Node(n: 7, kids: []))",
        ]
        writes += ["n := &mut node.kids[0].n\n    n = n + 1"]
        for name, ref, may in [("follow", "&", lines), ("mark", "&mut ", lines + writes)]:
            body = [Stmt("if len(node.kids) == 0 {", [Stmt("return 1")], "}"), Stmt("mut total := 0")]
            body += [Stmt(line) for line in self.rng.sample(may, self.rng.randint(1, 3))]
            body.append(Stmt(f"return (total + {name}({ref}node.kids[0])) % 1009"))
            items.append(Stmt(f"{name}(node: {ref}Node) -> int {{", body, "}"))
        return [
            Stmt(f"mut root := chained({self.pick([3, 15, 18, 33, 50])})"),
            Stmt("echo(follow(&root))"),
            Stmt("echo(mark(&mut root))"),
            Stmt("echo(root.kids[0].n)"),
        ]

    def fixed(self, ty):
        """A value of literals only."""
        if ty == INT:
            return self.pick(["1", "2", "5", "40", "3 * 4 + 1"])
        if ty == STR:
            return self.pick(['""', '"const"', '"a" + "b"', '"n{1 + 2}"'])
        if ty == BOOL:
            return self.pick(["true", "false"])
        if ty[0] == "array":
            return "[" + ", ".join(self.fixed(ty[1]) for _ in range(self.rng.randint(1, 4))) + "]"
        return "(" + ", ".join(self.fixed(part) for part in ty[1:]) + ")"

    def traits(self):
        self.sized = [("struct", "S0"), INT]
        rules = [""] * 2
        for i in range(2):
            if self.chance(0.4):
                rules[i] = f" ensures {self.clause([('result', INT)])}"
        out = [
            Stmt(
                "trait Sized {",
                [
                    Stmt(f"measure(self: &Self, by: int) -> int{rules[0]}"),
                    Stmt(
                        f"twice(self: &Self) -> int{rules[1]} {{", [Stmt("return self.measure(2) * 2")], "}"
                    ),
                ],
                "}",
            )
        ]
        for ty in self.sized:
            self.reset(INT)
            self.scopes[-1]["self"] = Var("self", ty, ref="&")
            self.scopes[-1]["by"] = Var("by", INT)
            self.scopes.append({})
            body = [*self.statements(2), Stmt(f"return {self.result()}")]
            name = shown(ty)
            method = Stmt(f"measure(self: &{name}, by: int) -> int {{", body, "}")
            out.append(Stmt(f"impl Sized for {name} {{", [method], "}"))
        return out

    def dyn_calls(self):
        if not self.chance(0.5):
            return []
        self.fresh += 1
        name = f"things{self.fresh}"
        values = ", ".join(self.literal(("dyn",), 1) for _ in range(self.rng.randint(1, 4)))
        return [
            Stmt(f"{name}: [dyn Sized] := [{values}]"),
            Stmt(f"for t in &{name} {{", [Stmt("echo(t.twice() + t.measure(3))")], "}"),
        ]

    def function(self, name):
        rng = self.rng
        ret = self.pick(
            [INT, INT, STR, BOOL, self.type(), self.type(), ("option", INT), ("result", self.scalar())]
        )
        recursive = self.chance(0.35)
        self.reset(ret)
        params = [("depth", INT, None)] if recursive else []
        for _ in range(rng.randint(0 if recursive else 1, 4)):
            ty, ref = self.type(), self.pick([None, None, "&", "&mut", "&mut"])
            pname = self.new_name([p[0] for p in params])
            params.append((pname, ty, ref))
            self.scopes[-1][pname] = Var(pname, ty, ref=ref)
        func = Func(name, params, ret, recursive)
        contracts = []
        plain = [(n, t) for n, t, ref in params if t in COPIED or t[0] in ("array", "struct", "enum")]
        for _ in range(rng.randint(0, 2)):
            if plain and self.chance(0.4):
                contracts.append(f"requires {self.clause(plain)}")
        if self.chance(0.3):
            inner = ret[1] if ret[0] == "result" else ret
            can = [("result", inner)] if inner in COPIED or inner[0] == "array" else []
            for part in rng.sample(can + plain, min(2, len(can + plain))):
                contracts.append(f"ensures {self.clause([part])}")
        body = []
        if recursive:
            depth = self.scopes[-1]["depth"] = Var("depth", INT)
            depth.held = 1
            body.append(Stmt("if depth <= 0 {", [Stmt(f"return {self.expr(ret, 2)}")], "}"))
            # What the branch moved is there after it.
            for var in self.all_vars():
                var.moved = False
            self.me = func
            self.left = self.pick([1, 1, 2])
            func.deep = self.left == 1
        self.scopes.append({})
        body += self.statements(3)
        if recursive and self.left and self.chance(0.9):
            text = self.called(func, 1)
            if text:
                body += self.bind(ret, text)
        body.append(Stmt(f"return {self.result()}"))
        self.reset(None)
        self.funcs.append(func)
        written = {None: "", "&": "&", "&mut": "&mut "}
        head = ", ".join(f"{n}: {written[ref]}{shown(t)}" for n, t, ref in params)
        lines = f"{name}({head}) -> {shown(ret)}"
        if contracts:
            return Stmt(lines + "".join(f"\n    {c}" for c in contracts) + "\n{", body, "}")
        return Stmt(lines + " {", body, "}")

    def methods(self, name):
        ty = ("struct", name)
        out = []
        for method, ref in [("look", "&"), ("change", "&mut")]:
            ret = self.pick([INT, STR, self.type(1)])
            self.reset(ret)
            other = self.new_name(("self",))
            extra = self.type()
            self.scopes[-1]["self"] = Var("self", ty, ref=ref)
            self.scopes[-1][other] = Var(other, extra)
            self.scopes.append({})
            body = self.statements(2)
            if ref == "&mut":
                body += self.assign(2) or []
            body.append(Stmt(f"return {self.result()}"))
            head = f"{method}(self: {ref}{' ' if ref == '&mut' else ''}{name}, {other}: {shown(extra)})"
            out.append(Stmt(f"{head} -> {shown(ret)} {{", body, "}"))
            self.reset(None)
            params = [("self", ty, ref), (other, extra, None)]
            self.funcs.append(Func(f"{name}.{method}", params, ret, method=method))
        return Stmt(f"impl {name} {{", out, "}")


class Busy:
    """Makes functions whose loops turn often and that are called often
    (v0.89): over numbers, `bool`s, `float`s, and arrays, maps, and texts of
    them, which run in registers once they are warm, and whatever makes them
    leave: an overflow or an index out of bounds after some turns, a `return`
    out of a loop, contracts, amounts, structs, and texts between them."""

    def __init__(self, gen):
        self.gen = gen
        self.rng = gen.rng
        self.quick = []  # (name, count of int parameters, "int", "bool", or "float")
        self.names = 0
        self.reset([])

    def reset(self, ints):
        self.ints = list(ints)  # readable
        self.free = []  # those that may be written
        self.closures = []
        self.own = set()  # declared in the innermost scope
        self.inside = False  # a quick function or a closure: no arrays there
        self.loops = 0
        self.depth = 0

    def pick(self, options):
        return self.rng.choice(options)

    def chance(self, p):
        return self.rng.random() < p

    def name(self, stem):
        self.names += 1
        return f"{stem}{self.names}"

    def int(self, depth=0):
        """An expression for an `int`, which rarely overflows."""
        roll = self.rng.random()
        if depth > 2 or roll < 0.35:
            return self.pick(self.ints) if self.ints and self.chance(0.75) else self.gen.number()
        a, b = self.int(depth + 1), self.int(depth + 1)
        if roll < 0.6:
            return f"({a} {self.pick('+-+-*')} {b})"
        if roll < 0.68:
            return f"({a} {self.pick('%/%')} {self.pick(['2', '3', '8', '64', '1009', '(-3)', '(abs(' + b + ') + 1)'])})"
        if roll < 0.74:
            return self.pick([f"min({a}, {b})", f"max({a}, {b})", f"abs({a})", f"(-{a})"])
        if roll < 0.82:
            return f"(if {self.bool(depth + 1)} {{ {a} }} else {{ {b} }})"
        if roll < 0.87 and self.quick:
            return self.call("int", depth) or a
        if roll < 0.9 and self.closures:
            return f"{self.pick(self.closures)}({a})"
        if self.inside:
            return a
        return self.pick(
            [
                f"xs[wrap({a}, 6)]",
                f"xs[wrap({a}, 6)]",
                f"grid[wrap({a}, 2)][wrap({b}, 3)]",
                f"seen.get({a}).unwrap_or({self.plain()})",
                f"seen.get({a}).unwrap_or(0)",
                f'names.get("k{{{self.plain()}}}").unwrap_or(1)',
                f"names.get(word).unwrap_or({self.pick(['0', self.plain()])})",
                "(if names.has(word) { 1 } else { 0 })",
                "len(text)",
                "pair.0",
                "spot.size",
            ]
        )

    def plain(self):
        """A number whose text has no braces."""
        return self.pick(self.ints) if self.ints else "7"

    def call(self, gives, depth):
        found = [q for q in self.quick if q[2] == gives]
        if not found:
            return None
        name, count, _ = self.pick(found)
        args = [self.int(depth + 1) for _ in range(count)]
        if name.startswith("deep"):
            most = [3, 5, 8] if name.startswith("deeper") else [5, 30, 80]
            args[0] = f"wrap({args[0]}, {self.pick(most)})"
        return f"{name}({', '.join(args)})"

    def bool(self, depth=0):
        roll = self.rng.random()
        a, b = self.int(depth + 1), self.int(depth + 1)
        if roll < 0.6 or depth > 2:
            return f"{a} {self.pick(['<', '<=', '>', '>=', '==', '!='])} {b}"
        if roll < 0.75:
            return f"({self.bool(depth + 1)} {self.pick(['&&', '||'])} {self.bool(depth + 1)})"
        if roll < 0.8:
            return f"!({self.bool(depth + 1)})"
        if roll < 0.87:
            return self.call("bool", depth) or "true"
        if self.inside:
            return f"{a} < 40"
        return self.pick(
            ["ok", "ok", f"some.has({a})", f"seen.has({a})", 'text < "m"', "f < 9.5", "g >= f"]
        )

    def float(self):
        call = self.call("float", 1)
        return self.pick(["f", "g", "1.5", "0.1", f"to_float({self.int(2)})", "f * 0.5", "g - f", call or "2.0"])

    def bounded(self, text):
        """A number that stays small, or in some programs one that does not."""
        if self.gen.risky and self.chance(0.1):
            return text
        return f"({text}) % {self.pick(['97', '1009', '10007', '1000003'])}"

    def body(self, size, own=(), least=1):
        """Statements, in a scope of their own, where `own` are declared."""
        ints, free, closures = list(self.ints), list(self.free), list(self.closures)
        outer, self.own = self.own, set(own)
        self.depth += 1
        out = []
        for _ in range(self.rng.randint(least, least + size - 1)):
            out += self.statement(size)
        self.depth -= 1
        self.ints, self.free, self.closures, self.own = ints, free, closures, outer
        return out

    def let(self):
        text = self.int()
        # Some shadow another.
        name = self.name("n")
        old = [n for n in self.ints if n not in self.own and re.fullmatch(r"\w+", n)]
        if old and self.chance(0.2):
            name = self.pick(old)
        self.own.add(name)
        mut = self.chance(0.6)
        self.ints.append(name)
        if mut and name not in self.free:
            self.free.append(name)
        elif not mut:
            self.free = [free for free in self.free if free != name]
        return [Stmt(f"{'mut ' if mut else ''}{name} := {self.bounded(text)}")]

    def loop(self, size):
        i, x = self.name("i"), self.name("x")
        self.loops += 1
        turns = self.rng.randint(0, 5)
        roll = self.rng.random()
        ints, free = list(self.ints), list(self.free)
        before, after = [], []
        if roll < 0.35 or self.inside and roll < 0.7:
            head = f"for {i} in {self.pick(['0', '(-2)', '1'])}{self.pick(['..', '..='])}{turns}"
            self.ints.append(i)
        elif roll < 0.5 or self.inside:
            before = [Stmt(f"mut {i} := 0")]
            head = f"while {i} < {turns}" + (f" && {self.bool(2)}" if self.chance(0.4) else "")
            self.ints.append(i)
            after = [Stmt(f"{i} = {i} + 1")]
        elif roll < 0.6:
            head = f"repeat {turns}"
        elif roll < 0.8:
            head = self.pick([f"for {x} in &xs", f"for {i}, {x} in &xs", f"for {x} in clone(xs)"])
            self.ints += [x if x + " " not in head + " " or "&" not in head else f"clone({x})"]
            self.ints += [i] if f"{i}," in head else []
        elif roll < 0.9:
            inner = Stmt(f"{x} = {self.bounded(f'{x} + 1')}")
            self.loops -= 1
            return [Stmt(f"for {x} in &mut xs {{", [inner], "}")]
        else:
            head = self.pick([f"for {i} in clone(some)", f"for {i}, _ in clone(seen)"])
            self.ints.append(i)
        held = self.free
        # First, so that no `continue` passes the step of a `while`.
        body = after + self.body(max(size - 1, 1), (i, x))
        self.free = held
        self.loops -= 1
        self.ints, self.free = ints, free
        return [*before, Stmt(head + " {", body, "}")]

    def statement(self, size):
        rng, roll = self.rng, self.rng.random()
        if roll < 0.18 or not self.free:
            return self.let()
        n = self.pick(self.free)
        if roll < 0.42:
            return [Stmt(f"{n} = {self.bounded(self.int())}")]
        if roll < 0.6 and size > 1:
            parts = [f"if {self.bool()} {{", self.body(size - 1)]
            if self.chance(0.5):
                parts += ["} else {", self.body(size - 1)]
            return [Stmt(*parts, "}")]
        if roll < 0.7 and size > 1 and self.loops < 2:
            return self.loop(size)
        if roll < 0.75 and self.loops:
            return [Stmt(f"if {self.bool(1)} {{", [Stmt(self.pick(["break", "continue"]))], "}")]
        if roll < 0.77:
            return [Stmt(f"if {self.bool(1)} {{", [Stmt(f"return {self.answer()}")], "}")]
        if self.inside:
            return [Stmt(f"{n} = {self.bounded(self.int())}")]
        a, b = self.int(1), self.bounded(self.int(1))
        if self.chance(0.12) and self.depth < 3:
            name, taken = self.name("add"), self.name("y")
            ints, free, inside = self.ints, self.free, self.inside
            self.ints, self.free, self.inside = [*ints, taken], [], True
            self.ints = [n for n in self.ints if not n.startswith("clone")]
            text = self.pick([self.int(1), self.bounded(self.int(1))])
            self.ints, self.free, self.inside = ints, free, inside
            self.closures.append(name)
            return [Stmt(f"{name} := fn({taken}: int) -> int {{ {tail(text)} }}")]
        key = self.pick([f"wrap({a}, 30)", self.gen.number(), n, a])
        words = [
            [f"seen.insert({key}, {b})", f"seen.insert({key}, {n})"],
            [f"some.insert({key})", "some.insert(n)"],
            [f"names.insert(word, {b})", f"names.insert(word, names.get(word).unwrap_or(0) + 1)"],
            ['word = "k{wrap(%s, 9)}"' % self.plain()],
            [f'notes.insert(wrap({a}, 9), "n{{{n}}}")', f"notes.insert({key}, clone(word))"],
            [f'echo(notes.get({n}).unwrap_or("none"))'],
        ]
        if self.chance(0.5):
            return [Stmt(self.pick(self.pick(words)))]
        others = [
            [f"xs[wrap({a}, 6)] = {b}"],
            [f"xs[wrap({a}, 6)] = {b}"],
            [f"xs[wrap({a}, 6)] = xs[wrap({b}, 6)]"],
            [f"grid[wrap({a}, 2)][wrap({b}, 3)] = {b}"],
            [f"if len(xs) < 40 {{\n        push(&mut xs, {b})\n    }}"],
            [f"if len(xs) > 6 {{\n        echo(pop(&mut xs))\n    }}"],
            [f"seen.insert(wrap({a}, 30), {b})", f"seen.remove({a})"],
            [f"some.insert(wrap({a}, 30))", f"some.remove({a})"],
            [f'names.insert("k{{wrap({self.plain()}, 9)}}", {b})'],
            [f'if len(text) < 200 {{\n        text = text + "{{{n}}},{{ok}}"\n    }}', 'text = "a{f}"'],
            [f"f = {self.float()}", f"g = {self.float()} + 0.25"],
            [f"ok = {self.bool()}"],
            [f"pair.0 = {b}", f"spot.size = {b}"],
            [f"cost = cost + cost", f'cost = money({self.pick(["1d", "2.50d"])}, "EUR") + cost'],
            [f"loan := &mut xs\n    loan[wrap({a}, 6)] = {b}"],
            [self.call("int", 1) or "abs(n)"],
            [f"echo({a})", 'echo("{%s} {f}")' % n],
            [f"spare: [int] := map(&xs, fn(e: int) -> int {{ e % 9 }})\n    {n} = fold(&spare, 0, fn(s: int, e: int) -> int {{ s + e }})"],
            [f"sort_by(&mut xs, fn(a, b) {{ a {self.pick('<>')} b }})"],
        ]
        return [Stmt(self.pick(self.pick(others)))]

    def answer(self):
        if self.gives == "bool":
            return self.bool(1)
        if self.gives == "float":
            return f"to_float({self.bounded(self.int(1))}) * 0.5"
        return self.bounded(self.int(1))

    def quick_function(self):
        """A function over plain values, some of which call themselves."""
        self.reset([])
        deep = self.chance(0.4)
        self.gives = "int" if deep else self.pick(["int", "int", "bool", "float"])
        # One that calls itself once may go far down.
        times = self.rng.randint(1, 2)
        name = self.name(["", "deep", "deeper"][times] if deep else "quick")
        params = [f"p{i}" for i in range(self.rng.randint(1, 3))]
        self.reset(params)
        self.inside = True
        body = []
        if deep:
            body.append(Stmt("if p0 < 1 {", [Stmt(f"return {self.answer()}")], "}"))
        body += self.body(3)
        rest = ", ".join(["", *(self.int(1) for _ in params[1:])])
        if deep:
            calls = [f"{name}(p0 - {k}{rest})" for k in range(1, times + 1)]
            body.append(Stmt(f"return ({' + '.join(calls)} + {self.int(1)}) % 10007"))
        else:
            body.append(Stmt(f"return {self.answer()}"))
        self.quick.append((name, len(params), self.gives))
        head = f"{name}({', '.join(p + ': int' for p in params)}) -> {self.gives}"
        rule = self.pick(["", "", "", " requires p0 < 1000000000000", " ensures result == result"])
        return Stmt(f"{head}{rule} {{", body, "}")

    def function(self):
        self.gives = "int"
        self.reset(["k"])
        name = self.name("busy")
        numbers = ", ".join(self.gen.number() for _ in range(6))
        body = [
            Stmt(line)
            for line in [
                "mut n := k",
                f"mut m := {self.gen.number()}",
                "mut f := 0.5",
                "mut g := 1.25",
                "mut ok := k > 2",
                f"mut own: [int] := [{numbers}]",
                "mut grid: [[int]] := [[1, 2, 3], [4, 5, 6]]",
                "mut seen: Map[int, int] := {1: 2, 5: 7}",
                'mut names: Map[string, int] := {"k1": 3}',
                'mut word := "k1"',
                'mut notes: Map[int, string] := {1: "one"}',
                "mut some: Set[int] := {1, 2, 3}",
                'mut text := "t"',
                "mut pair := (1, 2)",
                "mut spot := Spot(size: 3)",
                'mut cost := money(1.10d, "EUR")',
            ]
        ]
        self.free = ["n", "m"]
        self.ints = ["n", "m", "k"]
        turns = self.pick([5, 45, 60, 130])
        limit = None
        if self.gen.risky and self.chance(0.6):
            # An error after some turns.
            limit = self.rng.randint(1, turns)
            body.append(Stmt(f"mut near := {(1 << 63) - 1 - limit}"))
        self.loops = 1
        ints = list(self.ints)
        self.ints.append("i")
        inner = self.body(3, ("i",), 4)
        if limit is not None:
            line = self.pick(["near = near + 1", f"n = n + xs[i - {turns - limit}]", f"n = n / ({limit} - i)"])
            inner.insert(self.rng.randint(0, len(inner)), Stmt(line))
        self.loops = 0
        self.ints = ints
        body.append(Stmt(f"for i in 0..{turns} {{", inner, "}"))
        for line in ["n + m", "f", "g", "ok", "own", "grid", "seen", "names", "some", "text", "notes", "pair", "cost"]:
            body.append(Stmt(f"echo({line})"))
        body.append(Stmt("return (n + spot.size) % 10007"))
        return name, Stmt(f"{name}(xs: &mut [int], k: int) -> int {{", body, "}")

    def add(self, items):
        """Put functions into `items`, and give the statements that call them."""
        items.append(Stmt("struct Spot {", [Stmt("size: int")], "}"))
        for _ in range(self.rng.randint(1, 4)):
            items.append(self.quick_function())
        out = [Stmt("mut numbers: [int] := [3, 1, 2, 9, 5, 4, 7]")]
        for _ in range(self.rng.randint(1, 2)):
            name, function = self.function()
            items.append(function)
            out.append(Stmt(f"echo({name}(&mut numbers, {self.gen.number()}))"))
        out.append(Stmt("echo(numbers)"))
        return out


def tail(text):
    """A value at the end of a block, where `{` would open a block."""
    return f"({text})" if text.startswith(("{", "if ", "match ")) else text


def top_level_parts(text):
    """How many elements an array literal has."""
    depth, parts, quoted = 0, 1, False
    for c in text[1:-1]:
        if c == '"':
            quoted = not quoted
        elif quoted:
            continue
        elif c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        elif c == "," and depth == 0:
            parts += 1
    return parts if "{" not in text or '"' not in text else 1


# ---------------------------------------------------------------- running


def limits_of(rng, end, count):
    """The modes with a limit, for a program whose probe ended as `end`."""
    steps, peak = max(end["steps"], 1), max(end["memory_peak"], 1)
    turn = rng.randrange(4)
    modes = limited(
        "run --max-steps", "--max-steps", spread(rng, steps, compare_runs.STEP_LADDER, count), turn
    )
    memory = limited(
        "run --max-memory", "--max-memory", spread(rng, peak, compare_runs.MEMORY_LADDER, count), turn + 1
    )
    for mode in memory:
        mode.options += ["--max-steps", str(STEPS)]
    return modes + memory


def run_modes(rng, end, count):
    """The modes a program is compared in."""
    stopped = end["diagnostic"] in ("SFR-E0064", "SFR-E0109")
    if count == 0:
        if stopped:
            return []
        # A call made without a frame counts as one: a low limit meets it.
        env = {"SARFAR_RECURSION_LIMIT": str(rng.randint(1, 12))}
        return [Mode("run", "run"), Mode("run, a low recursion limit, no other", "run", env=env)]
    modes = []
    if not stopped:
        modes += [
            Mode("run", "run"),
            Mode("run --audit", "run", audit=True),
            Mode("run --output json", "run", ["--output", "json"]),
            Mode("run --strict --audit", "run", ["--strict", "--output", "json"], audit=True),
        ]
    both = ["--max-steps", str(rng.randint(1, max(end["steps"], 1)))]
    both += ["--max-memory", str(rng.randint(1, max(end["memory_peak"], 1)))]
    modes.append(Mode("run, both limits", "run", both, audit=True))
    env = {"SARFAR_RECURSION_LIMIT": "50"}
    modes.append(Mode("run, recursion limit 50", "run", ["--max-steps", str(STEPS)], audit=True, env=env))
    return modes + limits_of(rng, end, count)


class Fuzz:
    def __init__(self, args, old, new):
        self.args = args
        self.runner = Runner(
            old, new, args.timeout, args.peaks_may_differ, args.earlier_memory_stops
        )
        self.runner.shown = compare_runs.MAX_SHOWN  # this script prints its own
        self.lock = threading.Lock()
        self.states = Counter()
        self.reasons = Counter()
        self.unchecked = []
        self.found = []
        self.made = 0

    def plant(self, program):
        for binary in (self.runner.old, self.runner.new):
            compare_runs.write_files(binary.tree / program.cwd, program.files)

    def remove(self, program):
        for binary in (self.runner.old, self.runner.new):
            shutil.rmtree(binary.tree / program.cwd, ignore_errors=True)

    def program(self, label, items):
        text = render(items)
        program = Program(label, {"prog.sfr": text}, "prog.sfr")
        program.source = text
        program.cwd = re.sub(r"\W+", "-", label)
        return program

    def probe(self, program):
        options = ["--max-steps", str(STEPS), "--max-memory", str(MEMORY)]
        run = self.runner.run(self.runner.old, program, Mode("probe", "run", options, audit=True))
        return run, end_record(run.parts["audit log"] or b"")

    def one(self, number):
        name = f"{self.args.seed}:{number}"
        items = Gen(name).program()
        program = self.program(name, items)
        self.plant(program)
        try:
            run, end = self.probe(program)
            if end is None:
                state = "do not check"
                self.explain(program, run)
                # A program that does not run is refused in the same words.
                self.runner.compare(program, Mode("run, not checked", "run"))
            else:
                state = end["diagnostic"] or "finished"
                modes = run_modes(random.Random(f"{name}:limits"), end, self.args.limits)
                before = self.runner.differ[program.label]
                for mode in modes:
                    self.runner.compare(program, mode)
                if self.runner.differ[program.label] > before:
                    self.report(program, items)
        finally:
            if not self.args.keep:
                self.remove(program)
        with self.lock:
            self.made += 1
            self.states[state] += 1

    def explain(self, program, run):
        text = ((run.parts["stderr"] or b"") + (run.parts["stdout"] or b"")).decode("utf-8", "replace")
        found = re.search(r"^error\[(SFR-\w+)\]: (.*)", text, re.M)
        with self.lock:
            self.reasons[re.sub(r"`[^`]*`", "`_`", found[0])[:110] if found else "?" + text[-200:]] += 1
            if len(self.unchecked) < self.args.unchecked:
                self.unchecked.append((program, text))

    def report(self, program, items):
        with self.lock:
            self.found.append(program.label)
            mine = [d for d in self.runner.differences if d[0].label == program.label]
            first = len(self.found) <= self.args.show
        if not first:
            return
        small, rows, mode = self.shrink(items, program.label, mine[0][1])
        with self.lock:
            print(f"DIFF  program {program.label}: {', '.join(sorted({d[1].name for d in mine}))}")
            for row in rows or mine[0][2]:
                print("      " + row)
            print(f"made smaller, it still differs [{mode.name} {' '.join(mode.options)}]:")
            print(render(small))
            sys.stdout.flush()

    def differs(self, items, label, mode):
        """(the mode, the difference) that `items` still shows, or None."""
        program = self.program(label, items)
        self.plant(program)
        try:
            run, end = self.probe(program)
            if end is None:
                if run.code == 1:
                    return None  # it does not check
                end = {"steps": 200, "memory_peak": 4000, "diagnostic": None}
            tries = [Mode("run --audit", "run", ["--max-steps", str(STEPS)], audit=True), mode]
            tries.append(Mode("run --audit", "run", [], audit=True))
            tries += [
                Mode("run --max-steps", "run", ["--max-steps", str(n)], audit=True)
                for n in evenly(max(end["steps"], 1), 40)
            ]
            tries += [
                Mode(
                    "run --max-memory", "run", ["--max-steps", str(STEPS), "--max-memory", str(n)], audit=True
                )
                for n in evenly(max(end["memory_peak"], 1), 25)
            ]
            quiet = Runner(
                self.runner.old,
                self.runner.new,
                self.args.timeout,
                self.args.peaks_may_differ,
                self.args.earlier_memory_stops,
            )
            quiet.shown = compare_runs.MAX_SHOWN
            for each in tries:
                quiet.compare(program, each)
                if quiet.differences:
                    return each, quiet.differences[0][2]
            return None
        finally:
            self.remove(program)

    def shrink(self, items, label, mode):
        label = f"{label} smaller"
        deadline = time.monotonic() + self.args.shrink
        rows = None
        progress = True

        def holds():
            nonlocal rows, mode
            if time.monotonic() > deadline:
                return False
            found = self.differs(items, label, mode)
            if found:
                mode, rows = found
            return found is not None

        def lists(block):
            yield block
            for stmt in list(block):
                for part in stmt.parts:
                    if isinstance(part, list):
                        yield from lists(part)

        while progress and time.monotonic() < deadline:
            progress = False
            for block in list(lists(items)):
                size = max(len(block) // 2, 1)
                while size:
                    at = 0
                    while at < len(block):
                        cut = block[at : at + size]
                        del block[at : at + size]
                        if holds():
                            progress = True
                            continue
                        block[at:at] = cut
                        at += size
                    size //= 2
                # A statement for the ones inside it.
                for at, stmt in enumerate(list(block)):
                    if block is items or at >= len(block) or block[at] is not stmt:
                        continue
                    for part in stmt.parts:
                        if isinstance(part, list):
                            block[at : at + 1] = part
                            if holds():
                                progress = True
                                break
                            block[at : at + len(part)] = [stmt]
        return items, rows, mode


def fuzz(args, scratch):
    trees = [scratch / "old", scratch / "new"]
    old, new = (Binary(str(Path(path).resolve()), tree) for path, tree in zip([args.old, args.new], trees))
    work = Fuzz(args, old, new)
    print(f"old: sarfar {old.version}  {args.old}\nnew: sarfar {new.version}  {args.new}\nseed {args.seed}")
    sys.stdout.flush()
    started = time.monotonic()
    if args.only is not None:
        work.one(args.only)
    else:
        deadline = started + args.time if args.time else None
        numbers = iter(range(args.count if args.count else sys.maxsize))
        failed = []

        def worker():
            while not failed and (deadline is None or time.monotonic() < deadline):
                with work.lock:
                    number = next(numbers, None)
                if number is None:
                    return
                try:
                    work.one(number)
                except BaseException as err:
                    failed.append(f"program {args.seed}:{number}: {type(err).__name__}: {err}")
                    raise

        with ThreadPoolExecutor(args.jobs) as pool:
            for done in [pool.submit(worker) for _ in range(args.jobs)]:
                done.result()
    summary(work, time.monotonic() - started)
    if not work.runner.by_mode:
        raise Setup("nothing was compared")
    return 1 if work.found or work.runner.differences else 0


def summary(work, seconds):
    refused = work.states["do not check"]
    checked = work.made - refused
    for program, text in work.unchecked:
        print(f"---- {program.label} does not check\n{text}\n{program.source}")
    print(
        f"programs: {work.made} in {seconds:.0f} s; {checked} check ({100 * checked / max(work.made, 1):.1f}%)"
    )
    print("  " + ", ".join(f"{name}: {count}" for name, count in work.states.most_common()))
    if work.args.unchecked:
        for reason, count in work.reasons.most_common(25):
            print(f"  {count:6d}  {reason}")
    print(f"runs compared: {sum(work.runner.by_mode.values())} pairs")
    for name, count in sorted(work.runner.by_mode.items()):
        print(f"  {count:6d}  {name}")
    print(
        "  how the audited runs ended: " + ", ".join(f"{k} {v}" for k, v in work.runner.stops.most_common())
    )
    if work.runner.timeouts:
        print(f"NOT compared, no exit in time in either binary: {len(work.runner.timeouts)}")
    print(f"differences: {len(work.runner.differences)} runs of {len(work.found)} programs")
    if work.found:
        print("  programs: " + ", ".join(work.found[:40]))


def main():
    parser = argparse.ArgumentParser(
        description="Run two sarfar binaries on random programs and compare all they do."
    )
    parser.add_argument("old", metavar="OLD_BINARY", help="the binary whose behaviour is right")
    parser.add_argument("new", metavar="NEW_BINARY", help="the binary to test")
    parser.add_argument("--seed", type=int, default=0, metavar="N", help="which programs to make")
    size = parser.add_mutually_exclusive_group()
    size.add_argument("--count", type=int, metavar="N", help="how many programs; default 500")
    size.add_argument("--time", type=float, metavar="S", help="make programs for S seconds")
    size.add_argument("--only", type=int, metavar="I", help="only program I of the seed")
    parser.add_argument("--jobs", type=int, default=3, metavar="N", help="threads; default 3")
    parser.add_argument("--limits", type=int, default=6, metavar="N", help="limits of each kind; default 6; 0 for runs without any alone")
    parser.add_argument("--timeout", type=float, default=20, metavar="S", help="seconds for one run")
    parser.add_argument("--shrink", type=float, default=90, metavar="S", help="seconds to make one smaller")
    parser.add_argument("--show", type=int, default=3, metavar="N", help="differences to print; default 3")
    parser.add_argument("--unchecked", type=int, default=0, metavar="N", help="print N that do not check")
    parser.add_argument("--keep", metavar="DIR", help="leave the programs in DIR (made; must not exist)")
    parser.add_argument(
        "--peaks-may-differ", action="store_true", help="as for compare_runs.py"
    )
    parser.add_argument(
        "--earlier-memory-stops", action="store_true", help="as for compare_runs.py"
    )
    args = parser.parse_args()
    if args.jobs < 1 or args.timeout <= 0 or args.limits < 0:
        parser.error("--jobs, and --timeout must be more than 0, and --limits not less")
    if args.count is None and args.time is None and args.only is None:
        args.count = 500
    if compare_runs.resource:
        resource = compare_runs.resource
        _, most = resource.getrlimit(resource.RLIMIT_AS)
        if most == resource.RLIM_INFINITY or most > compare_runs.ADDRESS_SPACE:
            resource.setrlimit(resource.RLIMIT_AS, (compare_runs.ADDRESS_SPACE, most))
    try:
        if args.keep:
            scratch = Path(args.keep).resolve()
            scratch.mkdir(parents=True)
            return fuzz(args, scratch)
        with tempfile.TemporaryDirectory(prefix="sarfar-fuzz-") as scratch:
            return fuzz(args, Path(scratch).resolve())
    except (Setup, OSError) as err:
        print(f"fuzz_runs.py: {err}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
