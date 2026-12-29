#!/usr/bin/env python3
"""Check amounts against an oracle that is not SARFAR.

Usage:
    python3 scripts/check_money.py BINARY [--count N | --time SECONDS] [--seed N]
        [--jobs N] [--keep DIR] [--short] [--first] [--show SEED]

The other scripts compare two versions of `sarfar`, so they cannot see a fault
that both have. This one makes programs with `decimal`, `money`, `date`, and
`Rounding` in hot loops, works out what each must print, and runs one binary
(v0.93). What is right comes from docs/grammar.md ("Decimals", "Money",
"Dates") and docs/types.md, done here with Python's whole numbers, which have no
limit; the seven roundings are checked against Python's `decimal` module first.
Nothing here was copied from the interpreter.

A program goes through tables of cases: decimals of 0 to 18 places, amounts of
currencies with 0, 2, and 3 places, `int`s, days, roundings, many of them ties
or beside a power of two or ten where a representation could end. The body of a
loop reads the case (through a loan, by index, in a function, in a closure),
calculates, writes to variables, to fields of structs in variables, arrays, and
maps, and prints. A case that would stop the program is taken out of its table,
or, now and then, left in: then the program must print what comes before, and
stop with the documented diagnostic.

Each program runs plain and in one more way: under limits that are out of reach,
with an audit log, or strict. --short makes shorter tables, for a binary that
compiles hot code early (`--cfg sarfar_eager`, CONTRIBUTING.md).

Exit status: 0 when every program did what it must, 1 when one did not, 2 for a
usage problem.
"""

import argparse
import datetime
import decimal
import functools
import math
import os
import random
import re
import subprocess
import sys
import tempfile
import time
from collections import Counter
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

ROUNDINGS = ["HalfUp", "HalfEven", "HalfDown", "Up", "Down", "Floor", "Ceiling"]
LEFTOVERS = ["Spread", "First", "Last"]
# docs/grammar.md, "Money": the codes with other than two places, and some with two.
PLACES = {
    "AED": 2, "AUD": 2, "BHD": 3, "CHF": 2, "EUR": 2, "GBP": 2, "JOD": 3, "JPY": 0, "KRW": 0,
    "KWD": 3, "OMR": 3, "TND": 3, "USD": 2, "ZAR": 2,
}  # fmt: skip
INT_MIN, INT_MAX = -(1 << 63), (1 << 63) - 1
# "about 38 digits": both hold a signed whole number of 128 bits.
MOST = (1 << 127) - 1
LEAST = -(1 << 127)


class Stop(Exception):
    """The program stops with one of these diagnostics."""

    def __init__(self, *ids):
        super().__init__(ids)
        self.ids = ids


# ---------------------------------------------------------------- the rules


class Dec(tuple):
    """(digits as a whole number, places)."""

    __slots__ = ()


class Amount(tuple):
    """(minor units, currency)."""

    __slots__ = ()


def rounded(n, d, mode):
    """The whole number that the exact `n / d` rounds to."""
    if d < 0:
        n, d = -n, -d
    low = n // d  # toward negative infinity
    rest = n - low * d
    if rest == 0:
        return low
    high = low + 1
    near, far = (low, high) if n > 0 else (high, low)  # `near` zero
    if mode == "Floor":
        return low
    if mode == "Ceiling":
        return high
    if mode == "Down":
        return near
    if mode == "Up":
        return far
    if 2 * rest != d:
        return low if 2 * rest < d else high
    if mode == "HalfEven":
        return low if low % 2 == 0 else high
    return far if mode == "HalfUp" else near


def dec(n, places):
    if not LEAST <= n <= MOST:
        raise Stop("SFR-E0020")
    return Dec((n, places))


def amount(units, code):
    if not LEAST <= units <= MOST:
        raise Stop("SFR-E0020")
    return Amount((units, code))


def whole(n):
    if not INT_MIN <= n <= INT_MAX:
        raise Stop("SFR-E0020")
    return n


def aligned(a, b):
    places = max(a[1], b[1])
    return a[0] * 10 ** (places - a[1]), b[0] * 10 ** (places - b[1]), places


def dec_add(a, b):
    x, y, places = aligned(a, b)
    return dec(x + y, places)


def dec_sub(a, b):
    x, y, places = aligned(a, b)
    return dec(x - y, places)


def dec_mul(a, b):
    n, places = a[0] * b[0], a[1] + b[1]
    if places > 18:
        # Places past the 18th that are zeros are dropped.
        if n % 10 ** (places - 18):
            raise Stop("SFR-E0100")
        n, places = n // 10 ** (places - 18), 18
    return dec(n, places)


def dec_div(a, b):
    """`/`, whose divisor is a literal that divides exactly: written without
    zeros at its end."""
    n, d = a[0] * 10 ** (18 + b[1]), b[0] * 10 ** a[1]
    if n % d:
        raise Stop("SFR-E0100")
    n, places = n // d, 18
    while places and n % 10 == 0:
        n, places = n // 10, places - 1
    return dec(n, places)


def dec_rem(a, b):
    x, y, places = aligned(a, b)
    if y == 0:
        raise Stop("SFR-E0019")
    rest = abs(x) % abs(y)
    return dec(-rest if x < 0 else rest, places)


def in_places(places):
    if not 0 <= places <= 18:
        raise Stop("SFR-E0047")


def dec_round(a, places, mode="HalfUp"):
    in_places(places)
    return dec(rounded(a[0] * 10**places, 10 ** a[1], mode), places)


def dec_mul_round(a, b, places, mode):
    in_places(places)
    return dec(rounded(a[0] * b[0] * 10**places, 10 ** (a[1] + b[1]), mode), places)


def dec_div_round(a, b, places, mode):
    in_places(places)
    if b[0] == 0:
        raise Stop("SFR-E0019")
    return dec(rounded(a[0] * 10 ** (b[1] + places), b[0] * 10 ** a[1], mode), places)


def to_fixed(a, places, mode="HalfUp"):
    """A text, which has room for any number."""
    in_places(places)
    return show(Dec((rounded(a[0] * 10**places, 10 ** a[1], mode), places)))


def read_fixed(a, places, mode):
    """What `parse_decimal` makes of it: 7 for one that is too large."""
    in_places(places)
    n = rounded(a[0] * 10**places, 10 ** a[1], mode)
    return Dec((n, places)) if abs(n) <= MOST else Dec((7, 0))


def to_int(a, mode="Down"):
    return whole(rounded(a[0], 10 ** a[1], mode))


def compare(a, b):
    """-1, 0, or 1, for two values of one type."""
    if isinstance(a, Dec):
        a, b, _ = aligned(a, b)
    elif isinstance(a, Amount):
        one_currency(a, b)
        a, b = a[0], b[0]
    return (a > b) - (a < b)


def equal(a, b):
    """`==` of two values: of structs, part by part up to one that differs."""
    if isinstance(a, Record):
        return a.type == b.type and all(equal(v, b.fields[k]) for k, v in a.fields.items())
    if type(a) is str or isinstance(a, Mode):
        return a == b
    return compare(a, b) == 0


def one_currency(a, b):
    if a[1] != b[1]:
        raise Stop("SFR-E0070")


def money_add(a, b):
    one_currency(a, b)
    return amount(a[0] + b[0], a[1])


def money_sub(a, b):
    one_currency(a, b)
    return amount(a[0] - b[0], a[1])


def money_of(d, code, mode=None):
    n, step = d[0] * 10 ** PLACES[code], 10 ** d[1]
    if mode is None:
        if n % step:
            raise Stop("SFR-E0071")
        return amount(n // step, code)
    return amount(rounded(n, step, mode), code)


def fraction(x):
    """A number, or the units of an amount, as (above, below)."""
    if isinstance(x, Dec):
        return x[0], 10 ** x[1]
    return (x[0], 1) if isinstance(x, Amount) else (x, 1)


def money_mul(m, by, mode):
    n, d = fraction(by)
    return amount(rounded(m[0] * n, d, mode), m[1])


def money_div(m, by, mode):
    n, d = fraction(by)
    if n == 0:
        raise Stop("SFR-E0019")
    return amount(rounded(m[0] * d, n, mode), m[1])


def prorate(m, part, all, mode):
    if isinstance(part, Amount):
        one_currency(part, all)
    (a, b), (c, d) = fraction(part), fraction(all)
    if c == 0:
        raise Stop("SFR-E0019")
    return amount(rounded(m[0] * a * d, b * c, mode), m[1])


def ratio(a, b, places, mode):
    one_currency(a, b)
    in_places(places)
    if b[0] == 0:
        raise Stop("SFR-E0019")
    return dec(rounded(a[0] * 10**places, b[0], mode), places)


def convert(m, code, rate, mode):
    if rate[0] <= 0:
        raise Stop("SFR-E0047")
    n = m[0] * rate[0] * 10 ** PLACES[code]
    return amount(rounded(n, 10 ** (rate[1] + PLACES[m[1]]), mode), code)


def convert_div(m, code, rate, mode):
    if rate[0] <= 0:
        raise Stop("SFR-E0047")
    n = m[0] * 10 ** (rate[1] + PLACES[code])
    return amount(rounded(n, rate[0] * 10 ** PLACES[m[1]], mode), code)


def money_round(m, places, mode):
    if not 0 <= places <= PLACES[m[1]]:
        raise Stop("SFR-E0047")
    step = 10 ** (PLACES[m[1]] - places)
    return amount(rounded(m[0], step, mode) * step, m[1])


def split(m, n, leftover):
    if not 1 <= n <= 1_000_000:
        raise Stop("SFR-E0047")
    part = rounded(m[0], n, "Down")
    left = m[0] - part * n
    parts = [part] * n
    if leftover == "First":
        parts[0] += left
    elif leftover == "Last":
        parts[-1] += left
    else:
        for i in range(abs(left)):
            parts[i] += 1 if left > 0 else -1
    return [amount(units, m[1]) for units in parts]


def allocate(m, weights):
    if isinstance(weights[0], Amount):
        if any(other[1] != weights[0][1] for other in weights):
            raise Stop("SFR-E0070", "SFR-E0108")
    below = 1
    for weight in weights:
        below = max(below, fraction(weight)[1])
    # Whole numbers in the same proportion.
    weights = [n * (below // d) for n, d in map(fraction, weights)]
    if min(weights) < 0 or sum(weights) == 0:
        raise Stop("SFR-E0047")
    size, all = abs(m[0]), sum(weights)
    if all // math.gcd(*weights) > MOST or max(weights) > MOST:
        # They must fit with the same number of places, and their sum
        # without the common factor.
        raise Stop("SFR-E0020")
    parts = [size * weight // all for weight in weights]
    rests = [size * weight % all for weight in weights]
    order = sorted(range(len(parts)), key=lambda i: (-rests[i], i))
    for i in order[: size - sum(parts)]:
        parts[i] += 1
    return [amount(-part if m[0] < 0 else part, m[1]) for part in parts]


def add_up(values, zero=None):
    if zero is None:
        if not values:
            raise Stop("SFR-E0047")
        zero, values = values[0], values[1:]
    add = money_add if isinstance(zero, Amount) else dec_add if isinstance(zero, Dec) else lambda a, b: whole(a + b)
    for value in values:
        try:
            zero = add(zero, value)
        except Stop as stop:
            # In a list whose first amount is written with its code, a plain one
            # is looked at when it gets there.
            raise Stop(*stop.ids, "SFR-E0108") if "SFR-E0070" in stop.ids else stop
    return zero


def add_days(day, n):
    try:
        return day + datetime.timedelta(days=n)
    except OverflowError:
        raise Stop("SFR-E0103") from None


def show(value):
    """What `echo` writes."""
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, Dec):
        n, places = value
        digits = str(abs(n)).rjust(places + 1, "0")
        point = f"{digits[:-places]}.{digits[-places:]}" if places else digits
        return f"-{point}" if n < 0 else point
    if isinstance(value, Amount):
        return f"{value[1]} {show(Dec((value[0], PLACES[value[1]])))}"
    if isinstance(value, list):
        return "[" + ", ".join(map(show, value)) + "]"
    if isinstance(value, datetime.date):
        return value.isoformat()
    if isinstance(value, Record) and not value.fields:
        return value.type
    if isinstance(value, Record):
        return value.type + "(" + ", ".join(f"{k}: {inside(v)}" for k, v in value.fields.items()) + ")"
    return str(value)


def inside(value):
    """A value in a struct: a text has its quotes there."""
    return f'"{value}"' if type(value) is str else show(value)


def grouped(text, sep):
    """`group_digits`: `sep` between each three digits before the point."""
    match = re.fullmatch(r"(\D*)(\d+)(.*)", text)
    head, tail = match[2], ""
    while len(head) > 3:
        head, tail = head[:-3], sep + head[-3:] + tail
    return match[1] + head + tail + match[3]


class Mode(str):
    """A `Rounding`."""

    def __str__(self):
        return "Rounding." + str.__str__(self)


class Record:
    """A struct. It is changed in place, so a loan is the same object."""

    __slots__ = ("type", "fields")

    def __init__(self, type, fields):
        self.type, self.fields = type, fields


def copied(value):
    if isinstance(value, Record):
        return Record(value.type, {k: copied(v) for k, v in value.fields.items()})
    if isinstance(value, list):
        return [copied(v) for v in value]
    if isinstance(value, dict):
        return {k: copied(v) for k, v in value.items()}
    return value


def check_rules():
    """The roundings here against those of Python's `decimal`."""
    decimal.getcontext().prec = 200
    names = {
        "HalfUp": decimal.ROUND_HALF_UP, "HalfEven": decimal.ROUND_HALF_EVEN, "HalfDown": decimal.ROUND_HALF_DOWN,
        "Up": decimal.ROUND_UP, "Down": decimal.ROUND_DOWN, "Floor": decimal.ROUND_FLOOR, "Ceiling": decimal.ROUND_CEILING,
    }  # fmt: skip
    rng = random.Random(1)
    for _ in range(3000):
        value = Dec((rng.choice([-1, 1]) * pool_digits(rng, 0.3), rng.randrange(19)))
        places = rng.randrange(19)
        for name, mode in names.items():
            wide = rounded(value[0] * 10**places, 10 ** value[1], name)
            exact = decimal.Decimal(value[0]).scaleb(-value[1])
            assert decimal.Decimal(wide).scaleb(-places) == exact.quantize(decimal.Decimal(1).scaleb(-places), rounding=mode)
            by = rng.randint(1, 50) * rng.choice([-1, 1])
            # 200 digits decide which side of a half a quotient is on.
            quotient = (decimal.Decimal(value[0]) / by).to_integral_value(rounding=mode)
            assert rounded(value[0], by, name) == int(quotient)


# ---------------------------------------------------------------- numbers


def pool_digits(rng, wide):
    """A whole number above zero, or zero."""
    if rng.random() < wide:
        kind = rng.randrange(6)
        near = rng.randint(-2, 2)
        if kind == 0:
            # Where 58, 59, 63, 64, and 127 bits end, with a sign or without.
            return max((1 << rng.choice([31, 32, 53, 56, 57, 58, 58, 59, 62, 63, 64])) + near, 0)
        if kind == 1:
            return max(10 ** rng.randint(1, 38) + near, 0)
        if kind == 2:
            return MOST - rng.randrange(3)
        if kind == 3:
            return rng.getrandbits(rng.randint(40, 126))
        if kind == 4:
            return rng.randrange(1, 100) * 10 ** rng.randint(8, 34)
        return rng.getrandbits(58)
    kind = rng.randrange(8)
    if kind == 0:
        return rng.choice([0, 0, 1, 2, 5])
    if kind == 1:
        return rng.randrange(1, 40) * 10 + 5
    if kind == 2:
        return rng.randrange(1, 200) * 100 + 50
    return rng.randrange(10 ** rng.randint(1, 7))


def literal(value):
    """A value as the source writes it."""
    if isinstance(value, Mode):
        return str(value)
    if isinstance(value, Dec):
        return show(value) + "d"
    if isinstance(value, Amount):
        return f'money({show(Dec((value[0], PLACES[value[1]])))}d, "{value[1]}")'
    if isinstance(value, datetime.date):
        return f"date({value.year}, {value.month}, {value.day})"
    if isinstance(value, bool):
        return show(value)
    if isinstance(value, str):
        return f'"{value}"'
    if isinstance(value, Record) and not value.fields:
        return value.type
    if isinstance(value, Record):
        return value.type + "(" + ", ".join(f"{k}: {literal(v)}" for k, v in value.fields.items()) + ")"
    if isinstance(value, list):
        return "[" + ", ".join(map(literal, value)) + "]"
    return str(value)


# ---------------------------------------------------------------- programs

TYPES = {
    "dec": "decimal", "eur": "money[EUR]", "any": "money", "int": "int", "bool": "bool", "day": "date",
    "mode": "Rounding", "text": "string", "rate": "Rate", "fee": "Fee", "case": "Case", "book": "Book", "decs": "[decimal]",
    "eurs": "[money[EUR]]", "anys": "[money]", "ints": "[int]", "books": "[Book]", "sums": "Map[string, money[EUR]]",
    "rates": "Map[int, decimal]", "cash": "Map[int, money]", "ledger": "Map[string, Book]",
}  # fmt: skip
FIELDS = {
    "rate": {"pct": "dec", "how": "mode"},
    "case": {
        "a": "dec", "b": "dec", "m": "any", "k": "any", "e": "eur", "n": "int", "w": "int", "how": "mode",
        "day": "day", "ok": "bool", "rate": "rate", "tag": "text", "fee": "fee",
    },
    "book": {
        "total": "any", "net": "eur", "sum": "dec", "best": "dec", "count": "int", "how": "mode", "rate": "rate",
        "last": "day", "seen": "bool", "note": "text", "fee": "fee",
    },
}  # fmt: skip
# The variants of `Fee`.
FEES = {"Flat": {"amount": "eur"}, "Share": {"pct": "dec", "how": "mode"}, "Units": {"each": "any", "free": "int"}, "Free": {}}
NAMES = {"rate": "Rate", "case": "Case", "book": "Book"}
ITEM = {"decs": "dec", "eurs": "eur", "anys": "any", "ints": "int", "books": "book"}
MAPS = {"sums": ("text", "eur"), "rates": ("int", "dec"), "cash": ("int", "any"), "ledger": ("text", "book")}
PLAIN = ["dec", "eur", "any", "int", "bool", "day", "mode"]
NUMBERS = ["dec", "dec", "eur", "any", "int"]
# Divisors that `/` accepts.
EXACT = ["100d", "10d", "1000d", "4d", "2d", "8d", "0.5d", "2.5d", "0.25d", "-4d", "-0.05d", "1d", "1.00d", "12.5d"]
FACTORS = ["0.5d", "0.05d", "0.005d", "2d", "3d", "1.5d", "-1d", "-0.5d", "0.19d", "1.00d", "0d", "0.00d", "0.125d", "100d", "2.675d"]
TAGS = ["a", "b", "k1", "k2", "zz"]


class Expr:
    """Source, and what gives its value from the variables."""

    __slots__ = ("text", "get")

    def __init__(self, text, get):
        self.text, self.get = text, get


class Place(Expr):
    __slots__ = ("type", "put", "root")

    def __init__(self, text, get, type, put, root):
        super().__init__(text, get)
        self.type, self.put, self.root = type, put, root


def parsed(text):
    """The value of a decimal literal."""
    digits = text.rstrip("d")
    places = len(digits.partition(".")[2])
    return Dec((int(digits.replace(".", "")), places))


def constant(text, value):
    return Expr(text, lambda env: value)


class Maker:
    def __init__(self, seed, short):
        self.rng = random.Random(seed)
        self.short = short
        self.wide = self.rng.choice([0, 0.02, 0.1, 0.4])
        self.code = self.rng.choice(["EUR", "EUR", "EUR", "JPY", "KWD", "USD", *PLACES])  # of plain amounts, mostly
        self.names = 0
        self.funcs = []  # (name, [(form, type)], type, run)
        self.out = []
        self.done = 0  # operations worked out
        self.places = [[]]
        self.fixed = set()  # variables that nothing may change now
        self.jumps = []  # what may be written: "continue", "break"
        self.made = []  # closures from before the loop
        self.between = False  # in a statement inside of an expression
        # Mostly about variables whose value fits in a register in one turn and
        # not in the next.
        self.crossing = self.rng.random() < 0.25
        self.mixed = self.rng.choice([0.005, 0.005, 0.1, 0.4])  # how many amounts are in another currency
        # Mostly about plain amounts that go to places for one currency.
        self.entering = self.rng.random() < 0.15
        if self.entering:
            self.code, self.mixed = "EUR", 0.4
        self.simple = None  # in a closure, which keeps no loan and moves no struct: what it may read all the same

    # ------------------------------------------------ choices

    def chance(self, p):
        return self.rng.random() < p

    def pick(self, options):
        return self.rng.choice(options)

    def fresh(self, stem):
        self.names += 1
        return f"{stem}{self.names}"

    # ------------------------------------------------ places

    def declare(self, name, type, writable, text=None, get=None):
        """A variable, or a place under another text, with its fields."""
        get = get or (lambda env: env[name])

        def put(env, value):
            env[name] = value

        self.reach(Place(text or name, get, type, put if writable else None, name), writable)

    def reach(self, place, writable, depth=3):
        self.places[-1].append(place)
        if depth == 0:
            return
        for field, type in FIELDS.get(place.type, {}).items():
            self.reach(self.field(place, field, type, writable), writable, depth - 1)
        if place.type in ITEM and place.type in ("books",):
            for _ in range(2):
                at = self.index(3)
                self.reach(self.element(place, at, writable), writable, depth - 1)

    def field(self, place, field, type, writable):
        outer = place.get

        def put(env, value):
            outer(env).fields[field] = value

        return Place(f"{place.text}.{field}", lambda env: outer(env).fields[field], type, put if writable else None, place.root)

    def index(self, most):
        """A position below `most`."""
        turn = [p for scope in self.places for p in scope if p.type == "int" and p.text == "i"]
        if turn and self.chance(0.7):
            return Expr(f"i % {most}", lambda env: env["i"] % most)
        n = self.rng.randrange(most)
        return constant(str(n), n)

    def element(self, place, at, writable):
        outer = place.get

        def put(env, value):
            outer(env)[at.get(env)] = value

        return Place(f"{place.text}[{at.text}]", lambda env: outer(env)[at.get(env)], ITEM[place.type], put if writable else None, place.root)

    def found(self, type, change=False):
        return [
            p for scope in self.places for p in scope
            if p.type == type and (not change or p.put and p.root not in self.fixed)
            and (self.simple is None or p.root in self.simple or type in PLAIN and p.text == p.root)
        ]  # fmt: skip

    # ------------------------------------------------ expressions

    def expr(self, type, depth=2):
        if self.chance(0.35 if depth > 0 else 0.85):
            places = self.found(type)
            if places:
                place = self.pick(places)
                if type in FIELDS or type in ITEM or type == "fee":
                    return Expr(f"clone({place.text})", lambda env: copied(place.get(env)))
                return place
        if depth > 0 and type in PLAIN:
            if self.chance(0.12):
                called = self.call(type, depth - 1)
                if called:
                    return called
            if self.chance(0.07):
                test, a, b = self.expr("bool", depth - 1), self.expr(type, depth - 1), self.expr(type, depth - 1)
                return Expr(
                    f"(if {test.text} {{ {a.text} }} else {{ {b.text} }})",
                    lambda env: a.get(env) if test.get(env) else b.get(env),
                )
            if self.chance(0.05):
                return self.chosen(type, depth - 1)
            if self.chance(0.06) and self.simple is None and not self.between:
                return self.after_a_write(type, depth - 1)
            if self.chance(0.06):
                found = self.lookup(type, depth - 1)
                if found:
                    return found
        return getattr(self, "make_" + type)(depth)

    def chosen(self, type, depth):
        """A `match` on a rounding."""
        what = self.expr("mode", 0)
        names = self.rng.sample(ROUNDINGS, 3)
        arms = [self.expr(type, depth) for _ in range(3)]
        text = (
            f"(match {what.text} {{ {names[0]} {{ {arms[0].text} }} {names[1]} | {names[2]} {{ {arms[1].text} }} "
            f"else {{ {arms[2].text} }} }})"
        )
        text = re.sub(r" (?=\w+(?: \| \w+)? \{ )", " ", text)

        def get(env):
            mode = str.__str__(what.get(env))
            arm = arms[0] if mode == names[0] else arms[1] if mode in names[1:] else arms[2]
            return arm.get(env)

        # Each arm on its own line.
        text = text.replace(f" {names[0]} {{", f"\n{names[0]} {{", 1).replace(f" {names[1]} | ", f"\n{names[1]} | ", 1)
        return Expr(text.replace(f" else {{ {arms[2].text} }} }})", f"\nelse {{ {arms[2].text} }}\n}})"), get)

    def after_a_write(self, type, depth):
        """A value after a statement that changes what the operands before it
        have read."""
        self.between = True
        wrote = self.do_assign(0)
        self.between = False
        if not wrote:
            return self.expr(type, depth)
        lines, act = wrote
        test, a, b = self.expr("bool", depth), self.expr(type, depth), self.expr(type, 0)

        def get(env):
            if not test.get(env):
                return b.get(env)
            act(env)
            return a.get(env)

        body = "\n".join([*lines, a.text])
        return Expr(f"(if {test.text} {{\n{body}\n}} else {{ {b.text} }})", get)

    def given(self, type, depth=2):
        """What goes to a place of that type: to one for euros, now and then an
        amount whose currency is looked at then."""
        if type == "eur" and self.code == "EUR" and self.chance(0.3):
            value = self.expr("any", self.pick([0, depth]))
            if ".unwrap_or(" in value.text:
                # The place says what the map's type does not: euros, and then
                # the other value has to be in euros too, needed or not.
                return self.expr(type, depth)
            return Expr(value.text, lambda env: in_euros(value.get(env)))
        return self.expr(type, depth)

    def lookup(self, type, depth):
        kinds = [k for k, (_, value) in MAPS.items() if value == type and self.found(k)]
        if not kinds:
            return None
        kind = self.pick(kinds)
        place, key, other = self.pick(self.found(kind)), self.key(MAPS[kind][0]), self.expr(type, depth)

        def get(env):
            map, k = place.get(env), key.get(env)
            otherwise = other.get(env)
            return map.get(k, otherwise)

        return Expr(f"{place.text}.get({key.text}).unwrap_or({other.text})", get)

    def key(self, type):
        if type == "int":
            n = self.expr("int", 0)
            return Expr(f"({n.text} % 7)", lambda env: remainder(n.get(env), 7))
        tags = [p for p in self.found("text") if p.text.endswith(".tag")]
        if tags and self.chance(0.7):
            place = self.pick(tags)
            return Expr(place.text, place.get)
        tag = self.pick(TAGS)
        return constant(f'"{tag}"', tag)

    def call(self, type, depth):
        fit = [f for f in self.funcs if f[2] == type]
        return self.call_of(self.pick(fit), depth) if fit else None

    def call_of(self, func, depth):
        name, params, _, run = func
        args, roots = [], set()
        for form, type in params:
            if form == "own":
                args.append(self.given(type, depth))
                continue
            places = [p for p in self.found(type, change=form == "mut") if p.root not in roots]
            if not places:
                return None
            place = self.pick(places)
            roots.add(place.root)
            args.append(Expr(f"&{'mut ' if form == 'mut' else ''}{place.text}", place.get))
        mutable = [p for p, (form, _) in zip(args, params) if form == "mut"]
        if mutable:
            # What is lent to be changed is not read by another argument.
            words = {re.match(r"&mut (\w+)", p.text)[1] for p in mutable}
            for arg, (form, _) in zip(args, params):
                if form != "mut" and words & set(re.findall(r"\w+", arg.text)):
                    return None
        return Expr(f"{name}({', '.join(a.text for a in args)})", lambda env: run([a.get(env) for a in args]))

    def op(self, text, act, *args):
        """`act` on the arguments, in `text` with a `{}` for each."""
        gets, plain = [a.get for a in args], act

        def act(*values):
            self.done += 1
            return plain(*values)

        text = text.format(*(a.text for a in args))
        if len(gets) == 1:
            one = gets[0]
            return Expr(text, lambda env: act(one(env)))
        if len(gets) == 2:
            one, two = gets
            return Expr(text, lambda env: act(one(env), two(env)))
        return Expr(text, lambda env: act(*[get(env) for get in gets]))

    def number(self, n):
        return constant(str(n), n)

    def digits(self, most=18):
        """How many places: a literal, mostly, and now and then a variable."""
        n = self.rng.randint(0, most) if self.chance(0.95) else self.pick([0, most])
        if self.chance(0.1) and self.found("int"):
            place = self.pick(self.found("int"))
            return Expr(f"abs({place.text} % {most + 1})", lambda env: abs(remainder(place.get(env), most + 1)))
        return self.number(n)

    def make_dec(self, depth):
        if depth <= 0:
            if self.chance(0.08):
                text, value = self.pick([("SMALL", "0.05"), ("SMALL", "0.05"), ("LARGE", "-288230376151711.745")])
                return constant(text, parsed(value))
            if self.chance(0.6):
                text = self.pick(FACTORS)
                return constant(text, parsed(text))
            value = self.random_dec()
            return constant(literal(value), value)
        v = lambda type="dec": self.expr(type, depth - 1)
        kind = self.rng.randrange(24)
        if kind < 3:
            return self.op("({} + {})", dec_add, v(), v())
        if kind < 5:
            return self.op("({} - {})", dec_sub, v(), v())
        if kind < 7:
            return self.op("({} * {})", dec_mul, v(), self.expr("dec", 0))
        if kind == 7:
            by = self.pick(EXACT)
            return self.op(f"({{}} / {by})", lambda a, d=parsed(by): dec_div(a, d), v())
        if kind == 8:
            return self.op("({} % {})", dec_rem, v(), v())
        if kind == 9:
            return self.op("(-{})", lambda a: dec(-a[0], a[1]), v())
        if kind == 10:
            return self.op("abs({})", lambda a: dec(abs(a[0]), a[1]), v())
        if kind == 11:
            # Of two equal ones, `1.5` and `1.50`, `min` gives the first, and
            # `max` the second.
            return self.op("min({}, {})", lambda a, b: b if compare(b, a) < 0 else a, v(), v())
        if kind == 12:
            return self.op("max({}, {})", lambda a, b: a if compare(a, b) > 0 else b, v(), v())
        if kind == 13:
            return self.op("round_to({}, {})", dec_round, v(), self.digits())
        if kind < 16:
            return self.op("round_to({}, {}, {})", dec_round, v(), self.digits(), v("mode"))
        if kind < 18:
            return self.op("mul({}, {}, {}, {})", dec_mul_round, v(), v(), self.digits(), v("mode"))
        if kind < 20:
            return self.op("div({}, {}, {}, {})", dec_div_round, v(), v(), self.digits(), v("mode"))
        if kind == 20:
            return self.op("to_decimal({})", lambda n: Dec((n, 0)), v("int"))
        if kind == 21:
            return self.op("amount({})", worth, v(self.pick(["eur", "any"])))
        if kind == 22:
            same = self.pick(["eur", "any"])
            return self.op("ratio({}, {}, {}, {})", ratio, v(same), v(same), self.digits(), v("mode"))
        way = self.rng.randrange(3)
        if way == 0:
            return self.op("parse_decimal(to_string({})).unwrap_or(7d)", lambda a: a, v())
        if way == 1:
            return self.op("parse_decimal(to_fixed({}, {}, {})).unwrap_or(7d)", read_fixed, v(), self.digits(), v("mode"))
        return self.op("sum([{}, {}, {}])", lambda *all: add_up(list(all)), v(), v(), v())

    def make_int(self, depth):
        if depth <= 0:
            return self.number(self.pick([0, 1, 2, 3, 5, 7, 12, 30, 31, 100, 360]))
        v = lambda type="int": self.expr(type, depth - 1)
        kind = self.rng.randrange(13)
        if kind == 12:
            return self.op("len({})", len, v("text"))
        if kind < 2:
            return self.op("({} + {})", lambda a, b: whole(a + b), v(), v())
        if kind == 2:
            return self.op("({} - {})", lambda a, b: whole(a - b), v(), v())
        if kind == 3:
            return self.op("({} * {})", lambda a, b: whole(a * b), v(), v())
        if kind == 4:
            return self.op("({} / {})", quotient, v(), v())
        if kind == 5:
            return self.op("({} % {})", remainder, v(), v())
        if kind == 6:
            return self.op("sign({})", lambda a: (a[0] > 0) - (a[0] < 0), v(self.pick(["dec", "eur", "any"])))
        if kind == 7:
            return self.op("to_int({})", to_int, v("dec"))
        if kind == 8:
            return self.op("to_int({}, {})", to_int, v("dec"), v("mode"))
        if kind == 9:
            return self.op("days_between({}, {})", lambda a, b: (b - a).days, v("day"), v("day"))
        if kind == 10:
            what = self.pick(["year", "month", "day", "weekday"])
            get = {"weekday": lambda d: d.isoweekday()}.get(what, lambda d: getattr(d, what))
            return self.op(what + "({})", get, v("day"))
        return self.op("len(to_string({}))", lambda x: len(show(x)), v(self.pick(["dec", "eur", "any"])))

    def make_day(self, depth):
        if depth > 0 and self.chance(0.7):
            n = self.expr("int", depth - 1)
            return self.op("add_days({}, {})", add_days, self.expr("day", depth - 1), n)
        day = datetime.date(self.pick([2024, 2025, 1999, 1, 9999]), self.pick([1, 2, 12]), self.rng.randint(1, 28))
        return constant(literal(day), day)

    def make_mode(self, depth):
        if self.chance(0.1):
            return constant("HOW", Mode("HalfEven"))
        mode = Mode(self.pick(ROUNDINGS))
        return constant(str(mode), mode)

    def make_bool(self, depth):
        if depth <= 0:
            return constant("true", True) if self.chance(0.5) else constant("false", False)
        kind = self.rng.randrange(10)
        if kind == 0:
            a, b = self.expr("bool", depth - 1), self.expr("bool", depth - 1)
            return Expr(f"({a.text} && {b.text})", lambda env: a.get(env) and b.get(env))
        if kind == 1:
            a, b = self.expr("bool", depth - 1), self.expr("bool", depth - 1)
            return Expr(f"({a.text} || {b.text})", lambda env: a.get(env) or b.get(env))
        if kind == 2:
            return self.op("(!{})", lambda a: not a, self.expr("bool", depth - 1))
        if kind == 3 and self.simple is None:
            return self.same_struct(depth)
        type = self.pick(["dec", "dec", "eur", "any", "any", "int", "day", "mode"])
        op = self.pick(["==", "!="] if type == "mode" else ["==", "!=", "<", "<=", ">", ">="])
        test = {
            "==": lambda a, b: compare(a, b) == 0, "!=": lambda a, b: compare(a, b) != 0,
            "<": lambda a, b: compare(a, b) < 0, "<=": lambda a, b: compare(a, b) <= 0,
            ">": lambda a, b: compare(a, b) > 0, ">=": lambda a, b: compare(a, b) >= 0,
        }[op]  # fmt: skip
        return self.op(f"({{}} {op} {{}})", test, self.expr(type, depth - 1), self.expr(type, depth - 1))

    def same_struct(self, depth):
        """`==` of two structs, the second one maybe made after a change of the
        first."""
        type = self.pick(["rate", "fee", "book"])
        places = [p for p in self.found(type) if p.root != "c" and p.root not in self.fixed]
        if not places:
            return self.expr("bool", 0)
        place = self.pick(places)
        other = Expr(f"clone({place.text})", lambda env: copied(place.get(env)))
        fields = [p for p in self.found("dec", change=True) + self.found("mode", change=True) if p.text.startswith(place.text + ".")]
        if fields and self.chance(0.7):
            field = self.pick(fields)
            value, same = self.expr(field.type, 0), other

            def get(env):
                field.put(env, value.get(env))
                return same.get(env)

            other = Expr(f"(if true {{\n{field.text} = {value.text}\n{same.text}\n}} else {{ {same.text} }})", get)
        op = self.pick(["==", "!="])

        def test(env):
            before = copied(place.get(env))
            return equal(before, other.get(env)) == (op == "==")

        return Expr(f"({place.text} {op} {other.text})", test)

    def make_eur(self, depth):
        return self.make_amount("eur", "EUR", depth)

    def make_any(self, depth):
        return self.make_amount("any", self.code, depth)

    def make_amount(self, type, code, depth):
        if depth <= 0:
            value = self.random_amount(code)
            return constant(literal(value), value)
        v = lambda type=type: self.expr(type, depth - 1)
        kind = self.rng.randrange(27)
        if kind < 3:
            return self.op("({} + {})", money_add, v(), v())
        if kind < 5:
            return self.op("({} - {})", money_sub, v(), v())
        if kind == 5:
            return self.op("({} * {})", lambda m, n: amount(m[0] * n, m[1]), v(), v("int"))
        if kind == 6:
            return self.op("({} * {})", lambda n, m: amount(m[0] * n, m[1]), v("int"), v())
        if kind < 9:
            return self.op("mul({}, {}, {})", money_mul, v(), v("dec"), v("mode"))
        if kind == 9:
            return self.op("mul({}, {}, {})", money_mul, v(), v("int"), v("mode"))
        if kind == 10:
            return self.op("div({}, {}, {})", money_div, v(), v("dec"), v("mode"))
        if kind == 11:
            return self.op("div({}, {}, {})", money_div, v(), v("int"), v("mode"))
        if kind < 14:
            return self.op("prorate({}, {}, {}, {})", prorate, v(), v("int"), v("int"), v("mode"))
        if kind == 14:
            same = self.pick(["dec", "eur", "any"])
            return self.op("prorate({}, {}, {}, {})", prorate, v(), v(same), v(same), v("mode"))
        if kind == 15:
            return self.op("(-{})", lambda m: amount(-m[0], m[1]), v())
        if kind == 16:
            return self.op("abs({})", lambda m: amount(abs(m[0]), m[1]), v())
        if kind == 17:
            return self.op("min({}, {})", lambda a, b: b if compare(b, a) < 0 else a, v(), v())
        if kind == 18:
            return self.op("max({}, {})", lambda a, b: a if compare(a, b) > 0 else b, v(), v())
        if kind == 19:
            return self.op("round_to({}, {}, {})", money_round, v(), self.digits(PLACES[code]), v("mode"))
        if kind == 20:
            return self.op(f'money({{}}, "{code}", {{}})', lambda d, r: money_of(d, code, r), v("dec"), v("mode"))
        if kind == 21:
            places = self.rng.randint(0, PLACES[code])
            return self.op(f'money(round_to({{}}, {places}), "{code}")', lambda d: money_of(dec_round(d, places), code), v("dec"))
        if kind == 22:
            how, name = self.pick([(convert, "convert"), (convert_div, "convert_div")])
            other, rate = self.pick(["eur", "any"]), self.expr("dec", 0)
            return self.op(f'{name}({{}}, "{code}", {{}}, {{}})', lambda m, d, r: how(m, code, d, r), v(other), rate, v("mode"))
        if kind == 23:
            n, leftover = self.rng.randint(1, 7), self.pick(LEFTOVERS)
            at = self.rng.randrange(n)
            return self.op(f"split({{}}, {n}, Leftover.{leftover})[{at}]", lambda m: split(m, n, leftover)[at], v())
        if kind == 24:
            count, same = self.rng.randint(1, 4), self.pick(["int", "dec", "eur", "any"])
            at = self.rng.randrange(count)
            weights = [self.op("abs({})", magnitude, self.expr(same, 0)) for _ in range(count)]
            holes = ", ".join(["{}"] * count)
            return self.op(f"allocate({{}}, [{holes}])[{at}]", lambda m, *w: allocate(m, list(w))[at], v(), *weights)
        if kind == 25:
            return self.op("sum([{}, {}], {})", lambda a, b, zero: add_up([a, b], zero), v(), v(), v())
        if type == "eur":
            return self.op("in_euros({})", in_euros, self.expr("any", self.pick([0, 1])) if self.code == "EUR" else v())
        return self.op("read_money(to_string({}))", lambda m: m, v())

    def make_text(self, depth):
        value = self.expr(self.pick(["dec", "eur", "any", "int"]), max(depth - 1, 0))
        way = self.rng.randrange(4)
        if way == 1:
            places = self.rng.randrange(19)
            fixed = self.op(f"to_fixed({{}}, {places}, {{}})", lambda a, r: to_fixed(a, places, r), self.expr("dec", 1), self.expr("mode", 0))
            return fixed if self.chance(0.7) else self.op(f"to_fixed({{}}, {places})", lambda a: to_fixed(a, places), self.expr("dec", 1))
        if way == 0:
            return self.op('group_digits({}, ",")', lambda x: grouped(show(x), ","), value)
        return self.op("to_string({})", show, value)

    def record(self, type, depth):
        parts = [(name, self.given(of, depth)) for name, of in FIELDS[type].items()]
        if self.chance(0.4):
            # Worked out as they are written, and kept as they are declared.
            self.rng.shuffle(parts)
        text = f"{NAMES[type]}({', '.join(f'{name}: {part.text}' for name, part in parts)})"

        def get(env):
            made = {name: part.get(env) for name, part in parts}
            return Record(NAMES[type], {name: made[name] for name in FIELDS[type]})

        return Expr(text, get)

    def make_fee(self, depth):
        name = self.pick(list(FEES))
        parts = [(field, self.given(of, max(depth - 1, 0))) for field, of in FEES[name].items()]
        text = f"Fee.{name}" + (f"({', '.join(f'{field}: {part.text}' for field, part in parts)})" if parts else "")
        return Expr(text, lambda env: Record(f"Fee.{name}", {field: part.get(env) for field, part in parts}))

    make_rate = lambda self, depth: self.record("rate", max(depth - 1, 0))
    make_book = lambda self, depth: self.record("book", max(depth - 1, 0))

    def random_dec(self):
        value = Dec((self.pick([1, 1, -1]) * pool_digits(self.rng, self.wide), self.pick([0, 1, 2, 2, 3, 4, 6, 9, 17, 18])))
        return value

    def random_amount(self, code):
        return Amount((self.pick([1, 1, -1]) * pool_digits(self.rng, self.wide), code))

    # ------------------------------------------------ statements
    #
    # A statement is (lines, what it does); what it does gives None, or how it
    # leaves: "continue", "break", or ("return", value).

    def bounded(self, type, expr):
        """What a variable that is written in each turn gets: now and then as it
        is, and else cut to size, so that a run does not end in an overflow."""
        if self.chance(0.4):
            return expr
        if type == "dec":
            return self.op("near({})", near, expr)
        if type in ("eur", "any"):
            return self.op(f"small{'_eur' if type == 'eur' else ''}({{}})", small, expr)
        if type == "int":
            return self.op("(({}) % 9973)", lambda n: remainder(n, 9973), expr)
        return expr

    def statement(self, room):
        kinds = ["over", "fee", "enter", "enter", "noted"] + ["let"] * 5 + ["assign"] * 6 + ["show"] * 3 + ["text", "map", "map", "push", "item", "call", "closure", "record"]
        if room > 0:
            kinds += ["if"] * 3 + ["loop"] * 2 + ["match", "each", "fee"]
        if self.jumps:
            kinds.append("jump")
        if self.made and self.chance(0.15):
            return self.do_made(room)
        if self.crossing and self.chance(0.45):
            return self.do_cross(room) or self.do_let(room)
        if self.entering and self.chance(0.75):
            kinds = ["swap"] * 6 + ["enter"] * 3 + ["currency"] * 5 + (["if", "loop"] if room > 0 else [])
        return getattr(self, "do_" + self.pick(kinds))(room) or self.do_let(room)

    def block(self, count, room):
        self.places.append([])
        lines, acts = [], []
        for _ in range(count):
            text, act = self.statement(room)
            lines += text
            acts.append(act)
        self.places.pop()
        return lines, sequence(acts)

    def do_let(self, room):
        type = self.pick([*PLAIN, "dec", "dec", "eur", "any"])
        value, name, mutable = self.given(type, 3), self.fresh("v"), self.chance(0.4)
        self.declare(name, type, mutable)
        shown = f": {TYPES[type]}" if type in ("any", "eur") or self.chance(0.3) else ""

        def act(env):
            env[name] = value.get(env)

        return [f"{'mut ' if mutable else ''}{name}{shown} := {value.text}"], act

    def do_enter(self, room):
        """A plain amount gets to a place for euros, where its currency is
        looked at."""
        if self.code != "EUR":
            return None
        mixed = [p for p in self.found("any") if p.text.endswith(".k") or p.put]
        value = self.pick(mixed) if mixed and self.chance(0.6) else self.expr("any", self.pick([0, 1]))
        checked = Expr(value.text, lambda env: in_euros(value.get(env)))
        places = self.found("eur", change=True)
        if places and self.chance(0.5):
            place = self.pick(places)
            return [f"{place.text} = {value.text}"], lambda env: place.put(env, checked.get(env))
        name = self.fresh("v")
        self.declare(name, "eur", False)

        def act(env):
            env[name] = checked.get(env)

        return [f"{name}: money[EUR] := {value.text}"], act

    def do_cross(self, room):
        """A variable gets a number that does not fit in a register, or one that
        does again; or it is read at the end of a block, or lent."""
        type = self.pick(["dec", "dec", "eur", "any"])
        places = self.found(type, change=True)
        if not places:
            return None
        place, way = self.pick(places), self.rng.randrange(6)
        if way < 2:
            value = self.edge(type) if self.chance(0.6) else self.expr(type, 0)
            if self.chance(0.5):
                test = self.expr("bool", 1)
                return [f"if {test.text} {{", f"{place.text} = {value.text}", "}"], lambda env: place.put(env, value.get(env)) if test.get(env) else None
            return [f"{place.text} = {value.text}"], lambda env: place.put(env, value.get(env))
        if way == 2 and type == "dec":
            return [f"larger(&mut {place.text})"], lambda env: place.put(env, near(dec_add(place.get(env), Dec((125, 2)))))
        test, other, name = self.expr("bool", 1), self.pick(self.found(type)), self.fresh("v")
        a, b = (place, other) if self.chance(0.5) else (other, place)
        if way == 3:
            inner = self.expr(type, 1)
            value = Expr(f"if {test.text} {{\n{name} := {inner.text}\nmin({name}, {a.text})\n}} else {{ {b.text} }}", lambda env: (
                (lambda one, two: two if compare(two, one) < 0 else one)(inner.get(env), a.get(env)) if test.get(env) else b.get(env)))
            name = self.fresh("v")
        else:
            value = Expr(f"if {test.text} {{ {a.text} }} else {{ {b.text} }}", lambda env: a.get(env) if test.get(env) else b.get(env))
        self.declare(name, type, False)

        def act(env):
            env[name] = value.get(env)

        return [f"{name}: {TYPES[type]} := {value.text}"], act

    def edge(self, type):
        """Beside the largest number of a register, or with places that make the
        next sum too long for one."""
        near_ = self.rng.randint(-2, 2)
        if type == "dec":
            value = self.pick([Dec((self.rng.randint(-9, 9), 18)), Dec((self.pick([1, -1]) * (1 << 58) + near_, self.pick([0, 2, 9, 18])))])
        else:
            value = Amount((self.pick([1, -1]) * (1 << 57) + near_, "EUR" if type == "eur" else self.code))
        return constant(literal(value), value)

    def do_made(self, room):
        """A closure that was made before the loop is called, mostly for its turn."""
        func = name, [(_, takes)], type, run = self.pick(self.made)
        turn = [p for p in self.found(takes) if p.text == "i"]
        arg = self.pick(turn) if turn and self.chance(0.8) else self.expr(takes, 1)
        value, held = self.bounded(type, Expr(f"{name}({arg.text})", lambda env: run([arg.get(env)]))), self.fresh("v")
        self.declare(held, type, False)

        def act(env):
            env[held] = value.get(env)

        return [f"{held}: {TYPES[type]} := {value.text}"], act

    def do_swap(self, room):
        """A plain amount gets one that may be in another currency."""
        places = self.found("any", change=True)
        if not places:
            return None
        place, other = self.pick(places), self.pick(self.found("any"))
        # Of one amount: it is in the same currency, whatever that is.
        way = self.rng.randrange(7)
        if way < 2:
            value = other
        elif way == 2:
            value = self.op("{} + {}", money_add, other, other)
        elif way == 3:
            value = self.op("{} * {}", lambda m, n: amount(m[0] * n, m[1]), other, self.number(self.pick([1, 2, -1])))
        elif way == 4:
            value = self.pick([self.op("abs({})", magnitude, other), self.op("-{}", lambda m: amount(-m[0], m[1]), other)])
        elif way == 5:
            value = self.op("{} + {}", money_add, other, self.pick(self.found("any")))
        else:
            name = self.fresh("f")
            closed = [p for p in self.found("any") if p.text == p.root]
            if closed:
                other = self.pick(closed)
                return [f"{name} := fn(n: int) -> money {{ {other.text} * n }}", f"{place.text} = {name}(1)"], lambda env: place.put(env, other.get(env))
            value = other
        return [f"{place.text} = {value.text}"], lambda env: place.put(env, value.get(env))

    def do_currency(self, room):
        """An amount goes to a function for euros or for dollars, or to one of
        them by its currency; in a closure too, in a branch that comes late."""
        whats, places = self.found("any"), self.found("dec", change=True)
        if not whats or not places:
            return None
        what = self.pick(whats)
        place, way = self.pick(places), self.rng.randrange(5)
        one, code = self.pick([("euros", "EUR"), ("dollars", "USD")])
        near_ = lambda env, value: place.put(env, near(value))
        if way == 0:
            text = f'(if currency({what.text}) == "{code}" {{ {one}({what.text}) }} else {{ 1d }})'
            return [f"{place.text} = near({text})"], lambda env: near_(env, worth(what.get(env)) if what.get(env)[1] == code else Dec((1, 0)))
        entered = lambda env: worth(in_currency(what.get(env), code))
        if way < 3:
            return [f"{place.text} = near({one}({what.text}))"], lambda env: near_(env, entered(env))
        closed = [p for p in self.found("any") if p.text == p.root]
        if not closed or not any(p.text == "i" for p in self.found("int")):
            return None
        what, name, late = self.pick(closed), self.fresh("f"), self.pick([3, 9, 30, 52])
        lines = [f"{name} := fn(n: int) -> decimal {{", "mut t := 0d", f"if n > {late} {{", f"t = t + {one}({what.text})", "}", f"t + amount({what.text})", "}"]

        def called(env):
            total = worth(in_currency(what.get(env), code)) if env["i"] > late else Dec((0, 0))
            near_(env, dec_add(total, worth(what.get(env))))

        return [*lines, f"{place.text} = near({name}(i))"], called

    def do_assign(self, room):
        type = self.pick([*NUMBERS, *PLAIN, "rate", "fee"])
        places = self.found(type, change=True)
        if not places:
            return None
        place = self.pick(places)
        value = self.expr(type)
        if type in ("dec", "eur", "any", "int") and self.chance(0.5):
            add, sub = {"dec": (dec_add, dec_sub), "int": (lambda a, b: whole(a + b), lambda a, b: whole(a - b))}.get(type, (money_add, money_sub))
            value = self.op("{} + {}", add, place, value) if self.chance(0.7) else self.op("{} - {}", sub, place, value)
        if type == "any" and self.chance(0.2 + self.mixed):
            # Whatever currency it is in: so a variable may change to another one.
            others = [p for p in self.found("any") if p.text.endswith(".k")]
            value = self.pick(others) if others and self.chance(self.mixed) else self.expr(type)
            twice = self.pick(self.found("any"))
            value = self.op("{} + {}", money_add, twice, twice) if self.chance(0.2) else value
        value = self.given(type) if type == "eur" and self.chance(0.3) else self.bounded(type, value)

        def act(env):
            place.put(env, value.get(env))

        return [f"{place.text} = {value.text}"], act

    def do_show(self, room):
        found = [self.pick(self.found(type)) for type in NUMBERS + ["day", "bool", "mode", "rate"] if self.found(type)]
        parts = self.rng.sample(found, min(len(found), self.rng.randint(1, 4)))
        out = self.out
        if self.chance(0.4):
            value = self.expr(self.pick(NUMBERS), 3)
            return [f"echo({value.text})"], lambda env: out.append(show(value.get(env)))
        gets = [p.get for p in parts]
        return [f'echo("{" ".join("{" + p.text + "}" for p in parts)}")'], lambda env: out.append(" ".join(show(get(env)) for get in gets))

    def do_text(self, room):
        places = self.found("text", change=True)
        if not places:
            return None
        place, value = self.pick(places), self.expr("text", 2)
        if self.chance(0.3):
            # What a function finds in a text that is just being added to.
            value = self.op("to_string(size(&{}))", lambda text: str(len(text)), place)

        def act(env):
            if len(place.get(env)) >= 60:
                place.put(env, "")
            place.put(env, place.get(env) + value.get(env) + ";")

        return [f"if len({place.text}) >= 60 {{", f'{place.text} = ""', "}", f'{place.text} = {place.text} + {value.text} + ";"'], act

    def do_noted(self, room):
        """A text, or an amount, is read, and then changed by a call beside it."""
        type = self.pick(["text", "text", "dec"])
        places = self.found(type, change=True)
        if not places:
            return None
        place, name, shown = self.pick(places), self.fresh("v"), self.out
        if type == "text":
            call, before, field = f"longer(&mut {place.text})", inside, "text"
        else:
            call, before, field = f"larger(&mut {place.text})", show, "worth"

        def change(env):
            old = place.get(env)
            new = old + "ab" if type == "text" else near(dec_add(old, Dec((125, 2))))
            place.put(env, new)
            return show(len(new)) if type == "text" else show(new)

        way = self.rng.randrange(4)
        kind = "Noted" if type == "text" else "Worth"
        text = [f"{kind}({field}: {place.text}, size: {call})", f"({place.text}, {call})", f"{kind}(size: {call}, {field}: {place.text})", f"({call}, {place.text})"][way]

        def act(env):
            if way < 2:
                read, size = before(place.get(env)), change(env)
            else:
                size, read = change(env), before(place.get(env))
            shown.append([f"{kind}({field}: {read}, size: {size})", f"({read}, {size})", f"{kind}({field}: {read}, size: {size})", f"({size}, {read})"][way])
            if type == "text" and len(place.get(env)) > 60:
                place.put(env, "")

        after = [f"if len({place.text}) > 60 {{", f'{place.text} = ""', "}"] if type == "text" else []
        return [f"{name} := {text}", f'echo("{{{name}}}")', *after], act

    def do_map(self, room):
        kinds = [k for k in MAPS if self.found(k, change=True)]
        if not kinds:
            return None
        kind = self.pick(kinds)
        place, key = self.pick(self.found(kind, change=True)), self.key(MAPS[kind][0])
        type = MAPS[kind][1]
        if type == "book":
            return self.booked(place, key)
        add = dec_add if type == "dec" else money_add
        value, zero = self.expr(type), self.expr(type, 0)
        total = self.op(f"{place.text}.get({key.text}).unwrap_or({{}}) + {{}}", lambda *all: all, zero, value)
        before = Expr(f"{place.text}.get({key.text}).unwrap_or({zero.text})", lambda env: place.get(env).get(key.get(env), zero.get(env)))
        total = self.bounded(type, self.op("{} + {}", add, before, value))

        def act(env):
            at = key.get(env)
            place.get(env)[at] = total.get(env)

        return [f"{place.text}.insert({key.text}, {total.text})"], act

    def booked(self, place, key):
        """The struct behind a key, changed through a loan or put in again."""
        fresh, name = self.expr("book", 0), self.fresh("b")
        field = self.pick(["total", "net", "sum", "count"])
        type = FIELDS["book"][field]
        # The struct taken out is a variable of its own.
        self.places.append([])
        self.declare(name, "book", True)
        mine = next(p for p in self.places[-1] if p.text == f"{name}.{field}")
        value = self.bounded(type, self.expr(type))
        self.places.pop()
        lines = [
            f"mut {name} := {place.text}.get({key.text}).unwrap_or({fresh.text})",
            f"{name}.{field} = {value.text}",
            f"{place.text}.insert({key.text}, {name})",
        ]

        def act(env):
            at, other = key.get(env), fresh.get(env)
            env[name] = copied(place.get(env).get(at, other))
            mine.put(env, value.get(env))
            place.get(env)[key.get(env)] = env.pop(name)

        return lines, act

    def do_push(self, room):
        kinds = [k for k in ("decs", "eurs", "anys", "ints") if self.found(k, change=True)]
        if not kinds:
            return None
        kind = self.pick(kinds)
        place, value = self.pick(self.found(kind, change=True)), self.given(ITEM[kind])

        def act(env):
            items = place.get(env)
            if len(items) < 9:
                items.append(value.get(env))
            else:
                items[0] = value.get(env)

        return [f"if len({place.text}) < 9 {{", f"push(&mut {place.text}, {value.text})", "} else {", f"{place.text}[0] = {value.text}", "}"], act

    def do_item(self, room):
        """An array of numbers read as a whole."""
        kinds = [k for k in ("decs", "eurs", "anys") if self.found(k)]
        if not kinds:
            return None
        kind = self.pick(kinds)
        type = ITEM[kind]
        place, zero, name = self.pick(self.found(kind)), self.expr(type, 0), self.fresh("v")
        if self.chance(0.25):
            # Equal ones, `1.5` and `1.50`, stay as they were.
            order = functools.cmp_to_key(compare)
            if self.chance(0.5) and place.put and place.root not in self.fixed:
                return [f"sort(&mut {place.text})"], lambda env: place.get(env).sort(key=order)
            self.declare(name, "bool", False)

            def among(env):
                # Up to the first one that is equal.
                items, value = place.get(env), zero.get(env)
                env[name] = any(compare(item, value) == 0 for item in items)

            return [f"{name} := contains({place.text}, {zero.text})"], among
        if self.chance(0.5):
            text, get = f"sum({place.text}, {zero.text})", lambda env: add_up(place.get(env), zero.get(env))
        else:
            each = self.fresh("x")
            self.places.append([])
            self.declare(each, type, False)
            held = self.fresh("s")
            self.declare(held, type, False)
            self.simple = set()
            body = self.bounded(type, self.op("{} + {}", dec_add if type == "dec" else money_add, Expr(held, lambda env: env[held]), self.expr(type, 1)))
            self.places.pop()
            self.simple = None
            text = f"fold(&{place.text}, {zero.text}, fn({held}: {TYPES[type]}, {each}: {TYPES[type]}) -> {TYPES[type]} {{ {body.text} }})"

            def get(env):
                items, env = place.get(env), Below(env)
                env[held] = zero.get(env)
                for item in items:
                    env[each] = item
                    env[held] = body.get(env)
                return env[held]

        self.declare(name, type, False)

        def act(env):
            env[name] = get(env)

        return [f"{name}: {TYPES[type]} := {text}"], act

    def do_closure(self, room):
        type, takes = self.pick(["dec", "eur", "any", "int"]), self.pick(["dec", "eur", "any", "int"])
        name, param, value = self.fresh("f"), self.fresh("p"), self.fresh("v")
        self.places.append([])
        self.declare(param, takes, False)
        self.simple = set()
        body = self.expr(type, 2)
        self.simple = None
        self.places.pop()
        args = [self.expr(takes, 1) for _ in range(self.rng.randint(1, 2))]
        self.declare(value, type, False)
        add = {"dec": dec_add, "int": lambda a, b: whole(a + b)}.get(type, money_add)

        def act(env):
            # What it captures is copied when it is made.
            inner, found = Below(dict(env)), []
            for arg in args:
                inner[param] = arg.get(env)
                found.append(body.get(inner))
            env[value] = found[0] if len(found) == 1 else add(*found)

        return [
            f"{name} := fn({param}: {TYPES[takes]}) -> {TYPES[type]} {{ {body.text} }}",
            f"{value}: {TYPES[type]} := " + " + ".join(f"{name}({arg.text})" for arg in args),
        ], act

    def do_record(self, room):
        type = self.pick(["rate", "book"])
        name, value = self.fresh("r"), self.expr(type, 1)
        self.declare(name, type, True)

        def act(env):
            env[name] = value.get(env)

        return [f"mut {name} := {value.text}"], act

    def do_call(self, room):
        fit = [f for f in self.funcs if any(form == "mut" for form, _ in f[1])] or self.funcs
        if not fit:
            return None
        func = self.pick(fit)
        called = self.call_of(func, 1)
        if not called:
            return None
        name = self.fresh("v")
        self.declare(name, func[2], False)

        def act(env):
            env[name] = called.get(env)

        return [f"{name} := {called.text}"], act

    def do_jump(self, room):
        test, way = self.expr("bool", 1), self.pick(self.jumps)
        return [f"if {test.text} {{", way, "}"], lambda env: way if test.get(env) else None

    def do_if(self, room):
        test = self.expr("bool")
        lines, then = self.block(self.rng.randint(1, 3), room - 1)
        other, otherwise = self.block(self.rng.randint(1, 2), room - 1) if self.chance(0.5) else ([], lambda env: None)
        middle = ["} else {", *other] if other else []
        return [f"if {test.text} {{", *lines, *middle, "}"], lambda env: then(env) if test.get(env) else otherwise(env)

    def do_match(self, room):
        what, names = self.expr("mode", 0), self.rng.sample(ROUNDINGS, 3)
        arms = [self.block(self.rng.randint(1, 2), room - 1) for _ in range(3)]
        lines = [f"match {what.text} {{", f"{names[0]} {{", *arms[0][0], "}", f"{names[1]} | {names[2]} {{", *arms[1][0], "}", "else {", *arms[2][0], "}", "}"]

        def act(env):
            mode = str.__str__(what.get(env))
            return arms[0 if mode == names[0] else 1 if mode in names[1:] else 2][1](env)

        return lines, act

    def do_fee(self, room):
        """A `match` on a variant, whose arms read what it has."""
        places = self.found("fee")
        if room <= 0 or not places:
            return self.do_assign(0) if places else None
        place, names = self.pick(places), self.rng.sample(list(FEES), self.rng.randint(1, 3))
        whole = place.root in ("c", "book") or place.text == place.root
        if whole and self.chance(0.6):
            self.fixed.add(place.root)
        else:
            whole = False
        lines, arms = [f"match {place.text if whole else f'clone({place.text})'} {{"], {}
        for name in names:
            bound = {field: self.fresh("f") for field in FEES[name]}
            self.places.append([])
            for field, of in FEES[name].items():
                self.declare(bound[field], of, False)
            guard = self.expr("bool", 1) if self.chance(0.3) else constant("true", True)
            inner, act = self.block(self.rng.randint(1, 2), room - 1)
            self.places.pop()
            shown = f"{name}({', '.join(f'{field}: {b}' for field, b in bound.items())})" if bound else name
            lines += [f"{shown}{'' if guard.text == 'true' else ' if ' + guard.text} {{", *inner, "}"]
            arms[f"Fee.{name}"] = bound, guard, act
        inner, otherwise = self.block(1, room - 1)
        if whole:
            self.fixed.discard(place.root)

        def act(env):
            fee = place.get(env)
            if fee.type in arms:
                bound, guard, act = arms[fee.type]
                for field, name in bound.items():
                    env[name] = fee.fields[field]
                if guard.get(env):
                    return act(env)
            return otherwise(env)

        return [*lines, "else {", *inner, "}", "}"], act

    def do_over(self, room):
        """An array of structs that a function of the prelude goes over."""
        if not self.found("books"):
            return None
        place, way = self.pick(self.found("books")), self.pick(["fold", "map", "count", "position"])
        one, name = self.fresh("b"), self.fresh("v")
        type = self.pick(["dec", "eur", "any", "int"]) if way in ("fold", "map") else "bool"
        zero = self.expr(type, 0)
        self.places.append([])
        held = self.fresh("s")
        if way == "fold":
            self.declare(held, type, False)
        self.declare(one, "book", False)
        self.simple = {one}
        body = self.expr(type, 2)
        self.simple = None
        self.places.pop()

        def results(env):
            env = Below(env)
            for book in place.get(env):
                env[one] = book
                yield body.get(env)

        shown = f"{one}: Book) -> {TYPES[type]} {{ {body.text} }}"
        if way == "fold":
            gives, text = type, f"fold(&{place.text}, {zero.text}, fn({held}: {TYPES[type]}, {shown})"

            def get(env):
                env = Below(env)
                env[held] = zero.get(env)
                for book in place.get(env):
                    env[one] = book
                    env[held] = body.get(env)
                return env[held]

        elif way == "map":
            at = self.rng.randrange(3)
            gives, text, get = type, f"map(&{place.text}, fn({shown})[{at}]", lambda env: list(results(env))[at]
        elif way == "count":
            gives, text, get = "int", f"count(&{place.text}, fn({shown})", lambda env: sum(results(env))
        else:
            gives, text = "int", f"position(&{place.text}, fn({shown}).unwrap_or(-7)"
            # It stops at the first one.
            get = lambda env: next((i for i, found in enumerate(results(env)) if found), -7)
        self.declare(name, gives, False)

        def act(env):
            env[name] = get(env)

        return [f"{name}: {TYPES[gives]} := {text}"], act

    def do_each(self, room):
        """A loop over an array of numbers."""
        kinds = [k for k in ("decs", "eurs", "anys", "ints") if self.found(k)]
        if not kinds:
            return None
        kind = self.pick(kinds)
        place, name = self.pick(self.found(kind)), self.fresh("x")
        free = place.root not in self.fixed
        self.fixed.add(place.root)
        jumps, self.jumps = self.jumps, ["continue", "break"]
        self.places.append([])
        self.declare(name, ITEM[kind], False)
        lines, body = self.block(self.rng.randint(1, 2), room - 1)
        self.places.pop()
        self.jumps = jumps
        if free:
            self.fixed.discard(place.root)

        def act(env):
            for item in place.get(env):
                env[name] = item
                left = body(env)
                if left == "break":
                    break
                if left is not None and left != "continue":
                    return left
            return None

        return [f"for {name} in &{place.text} {{", *lines, "}"], act

    def do_loop(self, room):
        name, turns = self.fresh("j"), self.rng.randint(1, 4)
        jumps, self.jumps = self.jumps, ["continue", "break"]
        self.places.append([])
        self.declare(name, "int", False)
        lines, body = self.block(self.rng.randint(1, 3), room - 1)
        self.places.pop()
        self.jumps = jumps
        if self.chance(0.3):
            # Counted by hand, first of all, for `continue`.
            head = [f"mut {name} := -1", f"while {name} < {turns - 1} {{", f"{name} = {name} + 1"]
        else:
            head = [f"for {name} in 0..{turns} {{"]

        def act(env):
            for n in range(turns):
                env[name] = n
                left = body(env)
                if left == "break":
                    break
                if left is not None and left != "continue":
                    return left
            return None

        return [*head, *lines, "}"], act

    # ------------------------------------------------ functions

    def function(self):
        name, type = self.fresh("calc"), self.pick(["dec", "dec", "eur", "any", "int"])
        forms = []
        for _ in range(self.rng.randint(1, 3)):
            of = self.pick(["dec", "dec", "eur", "any", "int", "mode", "case", "book", "rate", "text"])
            forms.append(("own", of) if of in PLAIN else (self.pick(["ref", "mut"]) if of != "case" else "ref", of))
        outer, self.places, jumps, self.jumps, funcs = self.places, [[]], self.jumps, [], self.funcs
        names = [self.fresh("p") for _ in forms]
        for param, (form, of) in zip(names, forms):
            self.declare(param, of, form == "mut")
            if form == "mut":
                # The loan itself is not written: what is in it is.
                self.places[0] = [p for p in self.places[0] if p.text != param]
        lines, acts = [], []
        for _ in range(self.rng.randint(0, 4)):
            text, act = self.statement(1)
            lines += text
            acts.append(act)
        if self.chance(0.4):
            test, value = self.expr("bool", 1), self.expr(type, 1)
            lines += [f"if {test.text} {{", f"return {value.text}", "}"]
            acts.append(lambda env: ("return", value.get(env)) if test.get(env) else None)
        last = self.expr(type)
        lines.append(f"return {last.text}")
        self.places, self.jumps = outer, jumps
        body = sequence(acts)

        def run(args):
            env = dict(zip(names, args))
            left = body(env)
            return left[1] if left else last.get(env)

        shown = {"own": "", "ref": "&", "mut": "&mut "}
        params = ", ".join(f"{n}: {shown[form]}{TYPES[of]}" for n, (form, of) in zip(names, forms))
        self.funcs = [*funcs, (name, forms, type, run)]
        return [f"{name}({params}) -> {TYPES[type]} {{", *lines, "}", ""]

    # ------------------------------------------------ the program

    def case(self):
        rng, code = self.rng, self.code
        other = code if not self.chance(self.mixed) else self.pick(["USD", "EUR", "JPY"])
        n = rng.choice([1, 1, -1]) * (pool_digits(rng, self.wide) & INT_MAX)
        day = datetime.date(self.pick([2024, 2025, 2026]), rng.randint(1, 12), rng.randint(1, 28))
        rate = Record("Rate", {"pct": self.random_dec(), "how": Mode(self.pick(ROUNDINGS))})
        return Record("Case", {
            "a": self.random_dec(), "b": self.random_dec(), "m": self.random_amount(code), "k": self.random_amount(other),
            "e": self.random_amount("EUR"), "n": n, "w": rng.randint(-3, 12), "how": Mode(self.pick(ROUNDINGS)),
            "day": day, "ok": self.chance(0.5), "rate": rate, "tag": self.pick(TAGS), "fee": self.fee(),
        })  # fmt: skip

    def fee(self):
        """As it is in a table."""
        make = {"dec": self.random_dec, "eur": lambda: self.random_amount("EUR"), "any": lambda: self.random_amount(self.code),
                "mode": lambda: Mode(self.pick(ROUNDINGS)), "int": lambda: self.rng.randint(-2, 9)}  # fmt: skip
        name = self.pick(list(FEES))
        return Record(f"Fee.{name}", {field: make[of]() for field, of in FEES[name].items()})

    def new_book(self):
        zero = Amount((0, self.code))
        rate = Record("Rate", {"pct": Dec((5, 1)), "how": Mode(self.pick(ROUNDINGS))})
        return Record("Book", {
            "total": zero, "net": Amount((0, "EUR")), "sum": Dec((0, self.pick([0, 2]))), "best": self.random_dec(), "count": 0,
            "how": Mode(self.pick(ROUNDINGS)), "rate": rate, "last": datetime.date(2026, 1, 31), "seen": False, "note": "", "fee": self.fee(),
        })  # fmt: skip

    def stage(self, number):
        """A table and the loop over it. Gives the lines before `main`, those of
        `main`, and nothing else: what is printed is in `self.out`."""
        rng = self.rng
        count = rng.choice([8, 14, 25]) if self.short else rng.choice([50, 60, 90])
        cases = [self.case() for _ in range(count)]
        env, table = {}, f"cases{number}"
        state = {
            "book": ("book", self.new_book()), "books": ("books", [self.new_book() for _ in range(3)]),
            "total": ("any", Amount((0, self.code))), "other": ("any", self.random_amount(self.code)), "net": ("eur", Amount((0, "EUR"))), "rest": ("dec", Dec((0, 0))),
            "top": ("dec", self.random_dec()), "turns": ("int", 0), "text": ("text", ""), "decs": ("decs", []),
            "eurs": ("eurs", []), "anys": ("anys", []), "sums": ("sums", {}), "rates": ("rates", {}),
            "cash": ("cash", {}), "ledger": ("ledger", {}),
        }  # fmt: skip
        kept = {n: state[n] for n in state if n in ("book", "total", "rest") or n == "other" and self.entering or self.chance(0.55)}
        form = self.pick(["each", "each", "loan", "index", "while", "step", "step"])
        self.places = [[]]
        for name, (type, value) in kept.items():
            env[name] = value
            self.declare(name, type, True)
        lent = form == "step" and {n for n, (type, _) in kept.items() if type in FIELDS or type in ITEM or type in MAPS}
        if lent:
            # In a function of its own, which is lent what it changes.
            kept = {n: v for n, v in kept.items() if n in lent}
            self.places = [[p for p in self.places[0] if p.root in lent and (p.text != p.root or p.type not in FIELDS)]]
        env = {name: value for name, (_, value) in kept.items()}
        funcs, closed = self.funcs, []
        if form != "step" and self.chance(0.4):
            if self.chance(0.4):
                other = next((p for p in self.places[0] if p.text == "total"), None)
                if other:
                    # What they keep may be in another currency.
                    kept["total"] = ("any", self.random_amount(self.pick(["USD", "EUR"])))
                    env["total"] = kept["total"][1]
            self.funcs = list(funcs)
            closed, made = self.closures(kept)
            made(env)
            self.made = self.funcs[len(funcs) :]
        self.places.append([])
        self.declare("i", "int", False)
        self.declare("c", "case", False, f"{table}[i]" if form in ("index", "while") else "c")
        self.jumps = [] if form == "step" else ["continue"] * 2 + ["break"] * (rng.random() < 0.05)
        lines, body = self.block(rng.randint(4, 10), 2)
        self.places.pop()
        self.jumps = []
        before, self.funcs, self.made = len(self.out), funcs, []
        cases, stop = self.go_through(cases, env, body, before)
        after = []
        if stop is None:
            for name, (type, _) in kept.items():
                if type in MAPS:
                    after += [f"for key, value in &{name} {{", 'echo("{key}={value}")', "}"]
                    self.out += [f"{k}={show(v)}" for k, v in sorted(env[name].items())]
                else:
                    after.append(f"echo({name})")
                    self.out.append(show(env[name]))
        start = [f"{table} := [", ",\n".join(map(literal, cases)), "]"] if cases else [f"{table}: [Case] := []"]
        for name, (type, _) in kept.items():
            value = self.first[name]
            start.append(f"mut {name}: {TYPES[type]} := {literal(value) if not isinstance(value, dict) else '{}'}")
        start += closed
        if form == "each":
            loop = [f"for i, c in &{table} {{", *lines, "}"]
        elif form == "loan":
            loop = [f"for i in 0..len({table}) {{", f"c := &{table}[i]", *lines, "}"]
        elif form == "index":
            loop = [f"for i in 0..len({table}) {{", *lines, "}"]
        elif form == "while":
            loop = ["mut i := -1", f"while i < len({table}) - 1 {{", "i = i + 1", *lines, "}"]
        else:
            name = f"step{number}"
            params = ", ".join(["i: int", "c: &Case", *(f"{n}: &mut {TYPES[t]}" for n, (t, _) in kept.items())])
            args = ", ".join(["i", "c", *(f"&mut {n}" for n in kept)])
            own = [f"{name}({params}) -> int {{", *lines, "return i", "}", ""]
            return own, [*start, f"for i, c in &{table} {{", f"last := {name}({args})", "}", *after], stop
        return [], [*start, *loop, *after], stop

    def closures(self, kept):
        """Closures made before the loop, which keep what the variables are
        then, and are called in it."""
        lines, makes = [], []
        for _ in range(self.rng.randint(1, 3)):
            name, param = self.fresh("g"), self.fresh("p")
            takes, type = self.pick(["int", "dec", "any", "eur"]), self.pick(["dec", "dec", "int", "eur", "any"])
            self.places.append([])
            self.declare(param, takes, False)
            self.simple = set()
            inner = []
            held = self.found("any")
            if held and takes == "int" and type == "dec" and self.chance(0.7):
                # One that asks for a currency where not every turn comes.
                what, (one, code) = self.pick(held), self.pick([("euros", "EUR"), ("dollars", "USD")])
                late = self.pick([2, 9, 30, 52])
                inner = ["mut t := 0d", f"if {param} > {late} {{", f"t = t + {one}({what.text})", "}"]
                last = Expr(f"t + amount({what.text})", lambda env, p=param, w=what, late=late, code=code: dec_add(
                    worth(in_currency(w.get(env), code)) if env[p] > late else Dec((0, 0)), worth(w.get(env))))
            else:
                last = self.expr(type, 2)
            self.simple = None
            self.places.pop()
            lines += [f"{name} := fn({param}: {TYPES[takes]}) -> {TYPES[type]} {{", *inner, last.text, "}"]
            makes.append((name, param, takes, type, last))

        def made(env):
            for name, param, takes, type, last in makes:
                own = {k: v for k, v in env.items() if not isinstance(v, (Record, list, dict))}

                def run(args, own=own, param=param, last=last):
                    return last.get(Below({**own, param: args[0]}))

                self.funcs.append((name, [("own", takes)], type, run))

        return lines, made

    def go_through(self, cases, env, body, before):
        """Run the loop. A case that stops the program is taken out, mostly."""
        self.first = copied(env)
        kept, stopped = [], None
        keep_stop = self.chance(0.3)
        for case in cases:
            held, printed = copied(env), len(self.out)
            env["i"], env["c"] = len(kept), case
            try:
                left = body(env)
            except Stop as stop:
                if (keep_stop or stop.ids[0] in ("SFR-E0070", "SFR-E0108") and self.chance(0.4 if self.entering else 0.1)) and len(kept) > (3 if self.short else 45):
                    kept.append(case)
                    return kept, stop
                del self.out[printed:]
                env.clear()
                env.update(held)
                continue
            kept.append(case)
            for name in [n for n in env if n not in held]:
                del env[name]
            if left == "break":
                # The cases after it are in the table all the same.
                return kept + cases[cases.index(case) + 1 :], stopped
        return kept, stopped

    def program(self):
        head = HEAD.splitlines()
        for _ in range(self.rng.randint(1, 5)):
            head += self.function()
        main, stop = [], None
        for number in range(self.rng.randint(1, 3)):
            own, lines, stop = self.stage(number)
            head += own
            main += ["if true {", *lines, "}"]
            if stop:
                break
        return "\n".join([*head, "main {", *main, "}"]) + "\n", "".join(line + "\n" for line in self.out), stop


class Below(dict):
    """Variables of a closure over those around it."""

    def __init__(self, outer):
        super().__init__(outer)


def sequence(acts):
    def run(env):
        for act in acts:
            left = act(env)
            if left is not None:
                return left
        return None

    return run


def quotient(a, b):
    if b == 0:
        raise Stop("SFR-E0019")
    return whole(rounded(a, b, "Down"))


def remainder(a, b):
    if b == 0:
        raise Stop("SFR-E0019")
    quotient(a, b)
    return a - b * rounded(a, b, "Down")


def magnitude(x):
    if isinstance(x, Dec):
        return dec(abs(x[0]), x[1])
    return amount(abs(x[0]), x[1]) if isinstance(x, Amount) else whole(abs(x))


def in_currency(m, code):
    if m[1] != code:
        raise Stop("SFR-E0108")
    return m


def in_euros(m):
    return in_currency(m, "EUR")


def worth(m):
    """`amount(m)`."""
    return Dec((m[0], PLACES[m[1]]))


# What HEAD declares.
def near(d):
    return d if compare(magnitude(d), Dec((100000, 0))) < 0 else dec_round(dec_rem(d, Dec((1000, 0))), 3, "HalfEven")


def small(m):
    limit = money_of(Dec((90000, 0)), m[1])
    return m if compare(magnitude(m), limit) < 0 else money_div(m, Dec((MOST // 10**12, 6)), "HalfEven")


HEAD = f"""\
struct Rate {{
    pct: decimal,
    how: Rounding
}}

struct Case {{
    a: decimal,
    b: decimal,
    m: money,
    k: money,
    e: money[EUR],
    n: int,
    w: int,
    how: Rounding,
    day: date,
    ok: bool,
    rate: Rate,
    tag: string,
    fee: Fee
}}

enum Fee {{
    Flat(amount: money[EUR]),
    Share(pct: decimal, how: Rounding),
    Units(each: money, free: int),
    Free
}}

const SMALL := 0.05d
const LARGE := -288230376151711.745d
const HOW := Rounding.HalfEven

struct Book {{
    total: money,
    net: money[EUR],
    sum: decimal,
    best: decimal,
    count: int,
    how: Rounding,
    rate: Rate,
    last: date,
    seen: bool,
    note: string,
    fee: Fee
}}

near(d: decimal) -> decimal {{
    if abs(d) < 100000d {{
        return d
    }}
    return round_to(d % 1000d, 3, Rounding.HalfEven)
}}

small(m: money) -> money {{
    if abs(m) < money(90000d, currency(m)) {{
        return m
    }}
    return div(m, {show(Dec((MOST // 10**12, 6)))}d, Rounding.HalfEven)
}}

small_eur(m: money[EUR]) -> money[EUR] {{
    if abs(m) < money(90000d, "EUR") {{
        return m
    }}
    return div(m, {show(Dec((MOST // 10**12, 6)))}d, Rounding.HalfEven)
}}

in_euros(m: money) -> money[EUR] {{
    return m
}}

struct Noted {{
    text: string,
    size: int
}}

struct Worth {{
    worth: decimal,
    size: decimal
}}

longer(text: &mut string) -> int {{
    text = text + "ab"
    return len(text)
}}

larger(d: &mut decimal) -> decimal {{
    d = near(d + 1.25d)
    return d
}}

euros(m: money[EUR]) -> decimal {{
    return amount(m)
}}

dollars(m: money[USD]) -> decimal {{
    return amount(m)
}}

size(text: &string) -> int {{
    return len(text)
}}

read_money(text: string) -> money {{
    return parse_money(text).unwrap_or(money(7d, "USD"))
}}
"""


# ---------------------------------------------------------------- running

WAYS = {
    "plain": [],
    "limits": ["--max-steps", "4000000000", "--max-memory", "1500000000"],
    "audit": ["--audit", "log.jsonl"],
    "strict": ["--strict", "--max-steps", "400000000", "--max-memory", "1500000000"],
}


def run(binary, text, way, where):
    path = Path(where) / "p.sfr"
    path.write_text(text, encoding="utf-8")
    done = subprocess.run([binary, "run", "p.sfr", *WAYS[way]], cwd=where, capture_output=True, timeout=120)
    for log in Path(where).glob("log.jsonl"):
        log.unlink()
    return done.returncode, done.stdout.decode(), done.stderr.decode()


def verdict(expected, stop, got):
    """None when the run did what it must, else what is wrong."""
    code, out, err = got
    found = re.search(r"error\[(SFR-\w+)\]", err)
    found = found and found[1]
    if out != expected:
        a, b = expected.splitlines(), out.splitlines()
        at = next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b)))
        want, have = a[at] if at < len(a) else "nothing", b[at] if at < len(b) else f"nothing ({found or 'its end'})"
        return f"line {at + 1} of the output must be\n    {want}\n  and is\n    {have}" + (f"\n{err[:600]}" if found else "")
    if stop is None:
        return None if code == 0 else f"it must end, and stops with {found}\n{err[:600]}"
    if found not in stop.ids:
        return f"it must stop with {' or '.join(stop.ids)}, and {'stops with ' + found if found else 'ends'}\n{err[:600]}"
    return None


def one(job):
    seed, args, deadline = job
    if deadline and time.monotonic() > deadline:
        return None
    maker = Maker(seed, args.short)
    text, expected, stop = maker.program()
    problems = []
    with tempfile.TemporaryDirectory() as where:
        for way in ("plain", random.Random(seed).choice(["limits", "audit", "strict"])):
            problem = verdict(expected, stop, run(args.binary, text, way, where))
            if problem and way == "plain":
                checked = subprocess.run([args.binary, "check", "p.sfr"], cwd=where, capture_output=True)
                if checked.returncode:
                    # A fault of the generator: a loan that meets another one.
                    return seed, text, expected, stop, None, 0
            if problem:
                problems.append((way, problem))
    return seed, text, expected, stop, problems, maker.done


def main():
    parser = argparse.ArgumentParser(description="Check amounts against an oracle that is not SARFAR.")
    parser.add_argument("binary")
    parser.add_argument("--count", type=int, default=1000)
    parser.add_argument("--time", type=float, help="seconds, in place of --count")
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--jobs", type=int, default=os.cpu_count() or 1)
    parser.add_argument("--keep", help="write programs with a difference here")
    parser.add_argument("--first", action="store_true", help="stop soon after the first program with a difference")
    parser.add_argument("--short", action="store_true", help="shorter tables")
    parser.add_argument("--show", type=int, help="print the program of this seed, and what it must print")
    args = parser.parse_args()
    args.binary = os.path.abspath(args.binary)
    check_rules()
    if args.show is not None:
        text, expected, stop = Maker(args.show, args.short).program()
        print(text, "/* prints\n", expected, f"stops: {stop and stop.ids} */", sep="")
        return 0
    if not os.access(args.binary, os.X_OK):
        print(f"{args.binary} is not an executable file", file=sys.stderr)
        return 2
    deadline = args.time and time.monotonic() + args.time
    first = args.seed * 1_000_000
    tally, bad = Counter(), 0
    with ProcessPoolExecutor(args.jobs) as pool:
        seeds = range(first, first + (10**6 if args.time else args.count))
        step = 40 * args.jobs
        for start in range(0, len(seeds), step):
            if deadline and time.monotonic() > deadline or bad and args.first:
                break
            jobs = [(seed, args, deadline) for seed in seeds[start : start + step]]
            for result in pool.map(one, jobs, chunksize=4):
                if result is None:
                    continue
                seed, text, expected, stop, problems, done = result
                if problems is None:
                    tally["not checked"] += 1
                    continue
                tally["programs"] += 1
                tally["operations"] += done
                tally["lines"] += expected.count("\n")
                tally[f"stop {stop.ids[0]}" if stop else "end"] += 1
                if problems:
                    bad += 1
                    if bad <= 12:
                        for way, problem in problems:
                            print(f"WRONG  seed {seed} [{way}]: {problem}")
                    if args.keep:
                        Path(args.keep).mkdir(parents=True, exist_ok=True)
                        (Path(args.keep) / f"{seed}.sfr").write_text(text, encoding="utf-8")
                        (Path(args.keep) / f"{seed}.txt").write_text(expected, encoding="utf-8")
                    sys.stdout.flush()
    ends = ", ".join(f"{k} {n}" for k, n in sorted(tally.items()) if k.startswith("stop "))
    print(f"{tally['programs']} programs, each run in two ways; {tally['operations']} operations and {tally['lines']} lines checked; {tally['end']} run to their end, {ends or 'none stops'}")
    print(f"made, but not accepted by `check`: {tally['not checked']}; programs that do something else: {bad}")
    if tally["not checked"] > tally["programs"] / 4:
        print("too many programs do not check: the generator does not fit this version", file=sys.stderr)
        return 2
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
