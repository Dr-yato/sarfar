#!/usr/bin/env python3
"""Compare SARFAR's `from_json` (v0.77) with Python's `json` module.

Two uses:

    python3 scripts/json_vectors.py > crates/sarfarc/tests/data/json-vectors.txt

writes the committed vectors, which `crates/sarfarc/tests/json.rs` replays:
each line is a type, a tab, a document (its UTF-8 bytes in hex), a tab, and
what `from_json` must do with it, `err` or `ok ` and the text `to_json`
writes for the decoded value.

    python3 scripts/json_vectors.py --run target/release/sarfar --count 200000

generates that many more documents from another seed, runs the given
binary on them, and prints how many both sides read, how many both
refused, and every document on which they disagree (exit status 1 then).

The oracle is `json.loads` with `parse_float` and `parse_int` keeping the
literal as written (so no number ever passes through a float, and `1`,
`1.0`, and `1e0` stay apart), `parse_constant` refusing `NaN` and
`Infinity`, and an `object_pairs_hook` that keeps repeated keys so they can
be refused. On top of it, `check` applies the rules of docs/json.md to the
parsed document for a type. It is written from that page, with `decimal`
and `datetime`, and shares no code with SARFAR: the decoded value is
compared through the text `to_json` writes, which `check` builds itself.

Where Python's parser is not strict RFC 8259 the script says so and
refuses the document itself: a lone surrogate in a `\\u` escape, which
Python reads. Documents nested more than a few levels and numbers of more
than 1000 characters are not generated: Python's limits there are its own.
Standard library only; a fixed seed, so the output is the same on every run.
"""

import argparse
import datetime
import json
import os
import random
import re
import subprocess
import sys
import tempfile
from decimal import Decimal, InvalidOperation

# ISO 4217 codes and minor-unit places: the table of docs/grammar.md.
CURRENCIES = {
    "AED": 2, "AUD": 2, "BHD": 3, "BRL": 2, "CAD": 2, "CHF": 2, "CNY": 2,
    "CZK": 2, "DKK": 2, "EGP": 2, "EUR": 2, "GBP": 2, "HKD": 2, "ILS": 2,
    "INR": 2, "JOD": 3, "JPY": 0, "KRW": 0, "KWD": 3, "MAD": 2, "MXN": 2,
    "NOK": 2, "NZD": 2, "OMR": 3, "PLN": 2, "QAR": 2, "SAR": 2, "SEK": 2,
    "SGD": 2, "TND": 3, "TRY": 2, "USD": 2, "ZAR": 2,
}

I64_MIN, I64_MAX = -(2 ** 63), 2 ** 63 - 1
I128_MAX = 2 ** 127 - 1
NUMBER = re.compile(r"-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?")
DATE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")


class Refused(Exception):
    """The document is not a value of the type."""


class Num:
    """A number as the document writes it."""

    def __init__(self, text, whole):
        self.text = text
        self.whole = whole  # no point and no exponent


class Pairs(list):
    """The members of an object, in order, repeated keys kept."""


# --------------------------------------------------------------- the types

LINE = ("struct", "Line", [
    ("account", ("string",), None),
    ("amount", ("money", "EUR"), None),
    ("note", ("option", ("string",)), None),
    ("qty", ("decimal",), None),
    ("n", ("int",), "1"),
])
STATUS = ("enum", "Status", [
    ("Draft", []),
    ("Posted", [("on", ("date",))]),
    ("Reversed", [("on", ("date",)), ("by", ("int",))]),
])
ENTRY = ("struct", "Entry", [
    ("id", ("int",), None),
    ("date", ("date",), None),
    ("status", STATUS, None),
    ("lines", ("array", LINE), None),
    ("tags", ("set", ("string",)), None),
    ("rates", ("map", ("decimal",)), None),
    ("flag", ("bool",), "false"),
])

# The SARFAR declarations of the same types.
DECLARATIONS = """struct Line {
    account: string,
    amount: money[EUR],
    note: Option[string],
    qty: decimal,
    n: int := 1
}

enum Status {
    Draft,
    Posted(on: date),
    Reversed(on: date, by: int)
}

struct Entry {
    id: int,
    date: date,
    status: Status,
    lines: [Line],
    tags: Set[string],
    rates: Map[string, decimal],
    flag: bool := false
}
"""

# name -> (the type as SARFAR writes it, the type as `check` reads it)
TYPES = {
    "int": ("int", ("int",)),
    "float": ("float", ("float",)),
    "decimal": ("decimal", ("decimal",)),
    "money": ("money", ("money", None)),
    "eur": ("money[EUR]", ("money", "EUR")),
    "date": ("date", ("date",)),
    "string": ("string", ("string",)),
    "bool": ("bool", ("bool",)),
    "ints": ("[int]", ("array", ("int",))),
    "names": ("Set[string]", ("set", ("string",))),
    "pair": ("(int, string)", ("tuple", [("int",), ("string",)])),
    "rates": ("Map[string, decimal]", ("map", ("decimal",))),
    "maybe": ("Option[int]", ("option", ("int",))),
    "line": ("Line", LINE),
    "status": ("Status", STATUS),
    "entry": ("Entry", ENTRY),
}


# -------------------------------------------------------------- the oracle

def parse(text):
    """`text` as JSON, or Refused. Numbers stay as written."""
    def constant(name):
        raise Refused(name)

    try:
        value = json.loads(
            text,
            parse_float=lambda s: Num(s, False),
            parse_int=lambda s: Num(s, True),
            parse_constant=constant,
            object_pairs_hook=Pairs,
        )
    except (ValueError, RecursionError) as error:
        raise Refused(str(error))
    return value


def quote(text):
    """A string as `to_json` writes it: `"` and `\\` escaped, control
    characters as their short escape or `\\u00xx`, the rest as it is."""
    if any(0xD800 <= ord(c) <= 0xDFFF for c in text):
        # Python reads `\\ud83d` on its own; RFC 8259 read strictly, and
        # SARFAR, do not: it is no character.
        raise Refused("lone surrogate")
    return json.dumps(text, ensure_ascii=False)


def exact(text):
    """The decimal a number literal stands for, as (coefficient, places),
    or Refused when a `decimal` does not hold it."""
    if not NUMBER.fullmatch(text):
        raise Refused("not a number")
    try:
        sign, digits, exponent = Decimal(text).as_tuple()
    except InvalidOperation:
        # An exponent beyond what Python's `decimal` holds (10^18 digits).
        # By the rule of docs/json.md the point moves that far, so only a
        # zero whose point moves to the right is still a decimal.
        mantissa, power = re.split("[eE]", text)
        if set(mantissa) <= set("-0.") and not power.startswith("-"):
            return 0, 0
        raise Refused("does not fit a decimal")
    coefficient = int("".join(map(str, digits)))
    if exponent > 0:
        # 10^39 is already more than a decimal holds: no need to write
        # out a number with a million zeros to see that it does not fit.
        if coefficient != 0 and exponent > 40:
            raise Refused("does not fit a decimal")
        coefficient *= 10 ** min(exponent, 40)
        places = 0
    else:
        places = -exponent
    if places > 18 or coefficient > I128_MAX:
        raise Refused("does not fit a decimal")
    return (-coefficient if sign else coefficient), places


def written(coefficient, places):
    """A decimal with every place it has, as `to_json` writes its digits."""
    sign = "-" if coefficient < 0 else ""
    digits = str(abs(coefficient)).rjust(places + 1, "0")
    if places == 0:
        return sign + digits
    return f"{sign}{digits[:-places]}.{digits[-places:]}"


def decimal_of(value):
    if isinstance(value, Num):
        return exact(value.text)
    if isinstance(value, str):
        quote(value)
        return exact(value)
    raise Refused("not a decimal")


def members(value, known):
    """The members of an object by key: every key once, and in `known`."""
    if not isinstance(value, Pairs):
        raise Refused("not an object")
    found = {}
    for key, item in value:
        quote(key)
        if key in found or (known is not None and key not in known):
            raise Refused("repeated or unknown key")
        found[key] = item
    return found


def record(value, fields):
    """The fields of a struct or a variant, as `to_json` writes them."""
    found = members(value, [name for name, _, _ in fields])
    parts = []
    for name, ty, default in fields:
        if name in found:
            text = check(found[name], ty)
        elif default is not None:
            text = default
        elif ty[0] == "option":
            text = "null"
        else:
            raise Refused("missing field")
        parts.append(f"{quote(name)}:{text}")
    return "{" + ",".join(parts) + "}"


def check(value, ty):
    """The text `to_json` writes for `value` read as `ty`, or Refused."""
    kind = ty[0]
    if kind == "option":
        return "null" if value is None else check(value, ty[1])
    if kind == "int":
        if not (isinstance(value, Num) and value.whole):
            raise Refused("not an int")
        n = int(value.text)
        if not I64_MIN <= n <= I64_MAX:
            raise Refused("int out of range")
        return str(n)
    if kind == "float":
        if not isinstance(value, Num):
            raise Refused("not a number")
        x = float(value.text)
        if x in (float("inf"), float("-inf")):
            raise Refused("float out of range")
        # A number that is not zero may not become zero.
        if x == 0 and set(re.split("[eE]", value.text)[0]) - set("-0."):
            raise Refused("float too small")
        return repr(x)
    if kind == "decimal":
        return quote(written(*decimal_of(value)))
    if kind == "money":
        found = members(value, ["amount", "currency"])
        if len(found) != 2:
            raise Refused("missing field")
        coefficient, places = decimal_of(found["amount"])
        code = found["currency"]
        if not isinstance(code, str) or code not in CURRENCIES:
            raise Refused("unknown currency")
        if ty[1] is not None and code != ty[1]:
            raise Refused("another currency")
        minor = CURRENCIES[code]
        if places > minor:
            if coefficient % 10 ** (places - minor) != 0:
                raise Refused("finer than the minor unit")
            units = coefficient // 10 ** (places - minor)
        else:
            units = coefficient * 10 ** (minor - places)
        if abs(units) > I128_MAX:
            raise Refused("too large")
        return f'{{"amount":{quote(written(units, minor))},"currency":{quote(code)}}}'
    if kind == "date":
        if not (isinstance(value, str) and DATE.fullmatch(value)):
            raise Refused("not a date")
        try:
            datetime.date(int(value[:4]), int(value[5:7]), int(value[8:]))
        except ValueError:
            raise Refused("no such day")
        return quote(value)
    if kind == "string":
        if not isinstance(value, str):
            raise Refused("not a string")
        return quote(value)
    if kind == "bool":
        if value is True:
            return "true"
        if value is False:
            return "false"
        raise Refused("not a bool")
    if kind == "array":
        if not isinstance(value, list) or isinstance(value, Pairs):
            raise Refused("not an array")
        return "[" + ",".join(check(item, ty[1]) for item in value) + "]"
    if kind == "set":
        if not isinstance(value, list) or isinstance(value, Pairs):
            raise Refused("not an array")
        items = [check(item, ty[1]) for item in value]
        if len(set(items)) != len(items):
            raise Refused("repeated element")
        # A set of strings is in the order of the strings themselves.
        order = sorted(range(len(items)), key=lambda i: value[i])
        return "[" + ",".join(items[i] for i in order) + "]"
    if kind == "tuple":
        if not isinstance(value, list) or isinstance(value, Pairs) or len(value) != len(ty[1]):
            raise Refused("not an array of that length")
        return "[" + ",".join(check(item, part) for item, part in zip(value, ty[1])) + "]"
    if kind == "map":
        found = members(value, None)
        return "{" + ",".join(
            f"{quote(key)}:{check(found[key], ty[1])}" for key in sorted(found)
        ) + "}"
    if kind == "struct":
        return record(value, ty[2])
    if kind == "enum":
        variants = dict(ty[2])
        if isinstance(value, str):
            quote(value)
            if variants.get(value) != []:
                raise Refused("not a variant without fields")
            return quote(value)
        if isinstance(value, Pairs) and len(value) == 1:
            name, inner = value[0]
            quote(name)
            if not variants.get(name):
                raise Refused("not a variant with fields")
            fields = [(field, t, None) for field, t in variants[name]]
            return "{" + quote(name) + ":" + record(inner, fields) + "}"
        raise Refused("not a variant")
    raise AssertionError(kind)


def expected(name, text):
    """What `from_json` must do with `text` for the type `name`."""
    try:
        return "ok " + check(parse(text), TYPES[name][1])
    except Refused:
        return "err"


# ------------------------------------------------------- making documents

CHARS = list("abXY 019_-.,:;/'") + [
    '"', "\\", "\n", "\t", "\r", "\b", "\f", "\x00", "\x01", "\x1f", "\x7f",
    "é", "ß", "€", "😀", "\u2028", "\ufeff", "{", "}", "[", "]",
]
PIECES = [
    "{", "}", "[", "]", ":", ",", '"', "\\", " ", "\n", "\t", "0", "1", "7", "9",
    "-", "+", ".", "e", "E", "true", "false", "null", '"amount"', '"currency"',
    '"EUR"', '"USD"', '"JPY"', "\\u", "\\ud83d", "\\ude00", "\\u0041", "a",
    "é", "😀", "\x00", "/", "//", "/*", "'", "NaN", "Infinity", "00", "1e5",
    "1.5", "1E-2", '"2026-12-15"', '"19.99"', '"Draft"', '"Posted"', '"on"',
    '"id"', '"lines"', '"n"', '"qty"', '"note"', '"account"', '"tags"',
    '"rates"', '"flag"', '"status"', '"date"', '"by"', "0.10", "-0", "1.0",
    "19.999", "9223372036854775807", "9223372036854775808", "\ufeff",
]


def gap(rng):
    return rng.choice(["", "", "", " ", "\n", "\t", "  ", "\r\n"])


def text_of(rng):
    return "".join(rng.choice(CHARS) for _ in range(rng.randrange(6)))


def string_json(rng, text):
    """`text` as a JSON string, with escapes chosen at random."""
    out = ['"']
    for c in text:
        code = ord(c)
        if c in '"\\':
            out.append("\\" + c)
        elif code < 0x20:
            short = {"\n": "\\n", "\t": "\\t", "\r": "\\r", "\b": "\\b", "\f": "\\f"}
            if c in short and rng.random() < 0.7:
                out.append(short[c])
            else:
                out.append(f"\\u{code:04x}")
        elif rng.random() < 0.15:
            if code > 0xFFFF:
                high = 0xD800 + ((code - 0x10000) >> 10)
                low = 0xDC00 + ((code - 0x10000) & 0x3FF)
                out.append(f"\\u{high:04X}\\u{low:04x}")
            else:
                out.append(f"\\u{code:04x}")
        elif c == "/" and rng.random() < 0.3:
            out.append("\\/")
        else:
            out.append(c)
    out.append('"')
    return "".join(out)


def decimal_json(rng, noisy):
    """A decimal as a document may write it: digits, with or without an
    exponent, as a number or as a string."""
    places = rng.choice([0, 0, 1, 2, 2, 2, 3, 6, 18, 19 if noisy else 18])
    coefficient = rng.choice([
        0, 1, -1, 5, 1999, -1999, 10 ** 17, I128_MAX, -I128_MAX,
        rng.randrange(-10 ** 6, 10 ** 6), rng.randrange(-10 ** 30, 10 ** 30),
    ])
    if noisy and rng.random() < 0.05:
        coefficient = rng.choice([I128_MAX + 1, -I128_MAX - 1, 10 ** 40])
    text = written(coefficient, places)
    if rng.random() < 0.2:
        # The same number written with an exponent: the digits, and how
        # far the point moves.
        sign, digits, exponent = Decimal(text).as_tuple()
        mantissa = ("-" if sign else "") + "".join(map(str, digits))
        moved = rng.randrange(0, 4)
        if moved and len(mantissa.lstrip("-")) > moved:
            mantissa = mantissa[:-moved] + "." + mantissa[-moved:]
            exponent += moved
        plus = rng.choice(["", "+"]) if exponent >= 0 else ""
        zero = rng.choice(["", "0"])
        text = f"{mantissa}{rng.choice('eE')}{plus}{'-' if exponent < 0 else ''}{zero}{abs(exponent)}"
    if rng.random() < 0.4:
        return '"' + text + '"'
    return text


def money_json(rng, code, noisy):
    code = code or rng.choice(list(CURRENCIES))
    places = rng.choice([0, 1, 2, 3, 4]) if noisy and rng.random() < 0.3 else CURRENCIES[code]
    units = rng.choice([0, 1, -1, 1999, -5, rng.randrange(-10 ** 9, 10 ** 9)])
    amount = written(units, places)
    if rng.random() < 0.5:
        amount = '"' + amount + '"'
    if noisy and rng.random() < 0.15:
        code = rng.choice(["EUR", "USD", "eur", "EURO", "XXX", ""])
    parts = [f'"amount":{gap(rng)}{amount}', f'"currency":{gap(rng)}"{code}"']
    rng.shuffle(parts)
    return "{" + gap(rng) + ("," + gap(rng)).join(parts) + gap(rng) + "}"


def date_json(rng, noisy):
    if noisy and rng.random() < 0.25:
        return rng.choice([
            '"2026-02-30"', '"2026-13-01"', '"2026-1-5"', '"0000-01-01"', '"2026-12-15T00:00:00"',
            '"15.12.2026"', '"2025-02-29"', '"2024-02-29"', '"9999-12-31"', '"0001-01-01"', '20261215',
        ])
    day = datetime.date.fromordinal(rng.randrange(1, 3652060))
    return f'"{day.year:04d}-{day.month:02d}-{day.day:02d}"'


def int_json(rng, noisy):
    if noisy and rng.random() < 0.25:
        return rng.choice([
            "1.0", "1e3", "01", "+1", "0x10", "1.", "١", str(I64_MAX + 1), str(I64_MIN - 1),
            str(rng.randrange(-10 ** 25, 10 ** 25)),
        ])
    return str(rng.choice([
        0, 1, -1, 7, I64_MAX, I64_MIN, 2 ** 53, rng.randrange(-1000, 1000),
        rng.randrange(I64_MIN, I64_MAX),
    ])) if rng.random() < 0.95 else "-0"


def float_json(rng, noisy):
    if rng.random() < 0.3:
        return int_json(rng, noisy)
    return rng.choice([
        "0.1", "-0.0", "1.5e300", "1e-400", "1e400", "-1E+3", "2.5", "1e308", "1.8e308",
        "4.9e-324", "0.30000000000000004", "123456789012345678901234567890.5", "1e",
        repr(rng.uniform(-1e6, 1e6)), repr(rng.random() * 10 ** rng.randrange(-320, 308)),
    ])


def members_json(rng, parts, noisy):
    """An object of `parts`, its members in a random order, now and then
    with one left out, one written twice, or one that no type declares."""
    parts = list(parts)
    roll = rng.random() if noisy else 1.0
    if roll < 0.06 and parts:
        parts.pop(rng.randrange(len(parts)))
    elif roll < 0.10 and parts:
        parts.append(rng.choice(parts))
    elif roll < 0.14:
        parts.append(f'{string_json(rng, text_of(rng) or "extra")}:{gap(rng)}1')
    rng.shuffle(parts)
    return "{" + gap(rng) + ("," + gap(rng)).join(parts) + gap(rng) + "}"


def make(rng, ty, noisy):
    """A document for `ty`. With `noisy`, a part of it is now and then
    something the type does not allow; without, only the way it is
    written varies."""
    kind = ty[0]
    if noisy and rng.random() < 0.02:
        return rng.choice(["null", "true", "1", '"x"', "[]", "{}", "1.5", ""])
    if kind == "option":
        return "null" if rng.random() < 0.3 else make(rng, ty[1], noisy)
    if kind == "int":
        return int_json(rng, noisy)
    if kind == "float":
        return float_json(rng, noisy)
    if kind == "decimal":
        return decimal_json(rng, noisy)
    if kind == "money":
        return money_json(rng, None if noisy and rng.random() < 0.1 else ty[1], noisy)
    if kind == "date":
        return date_json(rng, noisy)
    if kind == "string":
        return string_json(rng, text_of(rng))
    if kind == "bool":
        if noisy and rng.random() < 0.2:
            return rng.choice(["1", '"true"', "True", "0"])
        return rng.choice(["true", "false"])
    if kind in ("array", "set"):
        items = [make(rng, ty[1], noisy) for _ in range(rng.randrange(4))]
        if kind == "set":
            if noisy and items and rng.random() < 0.3:
                items.append(rng.choice(items))
            elif not noisy:
                items = list(dict.fromkeys(items))
        return "[" + gap(rng) + ("," + gap(rng)).join(items) + gap(rng) + "]"
    if kind == "tuple":
        items = [make(rng, part, noisy) for part in ty[1]]
        if noisy and rng.random() < 0.15:
            items = items[:-1] if rng.random() < 0.5 else items + ["1"]
        return "[" + ("," + gap(rng)).join(items) + "]"
    if kind == "map":
        keys = [text_of(rng) for _ in range(rng.randrange(4))]
        if not noisy or rng.random() < 0.8:
            keys = list(dict.fromkeys(keys))
        parts = [f"{string_json(rng, key)}:{gap(rng)}{make(rng, ty[1], noisy)}" for key in keys]
        return "{" + gap(rng) + ("," + gap(rng)).join(parts) + gap(rng) + "}"
    if kind == "struct":
        parts = []
        for name, field, default in ty[2]:
            if (default is not None or field[0] == "option") and rng.random() < 0.4:
                continue
            parts.append(f'"{name}"{gap(rng)}:{gap(rng)}{make(rng, field, noisy)}')
        return members_json(rng, parts, noisy)
    if kind == "enum":
        name, fields = rng.choice(ty[2])
        if noisy and rng.random() < 0.1:
            name = rng.choice(["draft", "Paid", "", "Status.Draft"])
        if not fields and (not noisy or rng.random() < 0.9):
            return f'"{name}"'
        parts = [f'"{field}":{gap(rng)}{make(rng, t, noisy)}' for field, t in fields]
        inner = members_json(rng, parts, noisy)
        return "{" + gap(rng) + f'"{name}":{gap(rng)}' + inner + gap(rng) + "}"
    raise AssertionError(kind)


def damage(rng, text):
    """`text` with a few characters or pieces changed."""
    chars = list(text)
    for _ in range(1 + rng.randrange(2)):
        at = rng.randrange(len(chars) + 1)
        roll = rng.randrange(4)
        if roll == 0 and chars:
            del chars[min(at, len(chars) - 1)]
        elif roll == 1 and chars:
            other = rng.randrange(len(chars))
            at = min(at, len(chars) - 1)
            chars[at], chars[other] = chars[other], chars[at]
        elif roll == 2:
            chars = chars[:at]
        else:
            chars[at:at] = list(rng.choice(PIECES))
    return "".join(chars)


def soup(rng):
    return "".join(rng.choice(PIECES) for _ in range(rng.randrange(1, 12)))


# Documents every run includes, for every type.
FIXED = [
    "", " ", "null", "true", "false", "0", "-0", "1", "1.0", "1e0", "1E+2", '"1"', '""',
    "[]", "{}", "[1]", '{"a":1}', '{"a":1,"a":1}', "[1,]", '{"a":1,}', "01", "+1", ".5", "1.",
    "NaN", "Infinity", "-Infinity", "1 // one", "/* one */ 1", "1 2", '"\\ud83d"', '"\\ude00"',
    '"\\ud83d\\ude00"', '"\\u0000"', '"\\x41"', '"a\tb"', "'a'", "\ufeff1", "1\u00a0", "0x1",
    '{"amount":"19.99","currency":"EUR"}', '{"amount":19.99,"currency":"EUR"}',
    '{"amount":"19.999","currency":"EUR"}', '{"amount":"1.10","currency":"JPY"}',
    '{"amount":"1.00","currency":"JPY"}', '{"amount":1e2,"currency":"EUR"}',
    '{"amount":"19.99","currency":"USD"}', '{"amount":"19.99","currency":"EUR","x":1}',
    '{"amount":"19.99"}', '{"currency":"EUR"}', '"2026-12-15"', '"2026-02-29"', '"Draft"',
    '{"Draft":{}}', '{"Posted":{"on":"2026-12-15"}}', '"Posted"',
    '{"Posted":{"on":"2026-12-15"},"Draft":{}}', '{"Reversed":{"by":1,"on":"2026-12-15"}}',
    '{"Reversed":{"on":"2026-12-15"}}', "0.1", "0.10", '"0.10"', "1e-18", "1e-19", "1e38", "1e39",
    "170141183460469231731687303715884105727", "170141183460469231731687303715884105728",
    "-170141183460469231731687303715884105728", "9223372036854775807", "9223372036854775808",
    "-9223372036854775808", "-9223372036854775809", '"+1"', '" 1"', '"1 "', '"1_0"', '"١"',
    "1e400", "1e-400", "[1, 2]", '[1, "a"]', '[1, "a", 2]', '["a", "a"]', '["a", "\\u0061"]',
    '{"a": 1, "\\u0061": 2}', '{"": "0.5"}',
]


def documents(rng, name, count):
    ty = TYPES[name][1]
    seen = set()
    for text in FIXED:
        seen.add(text)
        yield text
    stale = 0
    # A type with few documents of its own, `bool`, runs out of new ones.
    while len(seen) < count + len(FIXED) and stale < 2000:
        stale += 1
        roll = rng.random()
        if roll < 0.4:
            text = gap(rng) + make(rng, ty, False) + gap(rng)
        elif roll < 0.65:
            text = gap(rng) + make(rng, ty, True) + gap(rng)
        elif roll < 0.9:
            text = damage(rng, make(rng, ty, rng.random() < 0.3))
        else:
            text = soup(rng)
        # Python's limits on depth and SARFAR's on a number's length are
        # their own; the hex of a document must be text.
        try:
            text.encode("utf-8")
        except UnicodeEncodeError:
            continue
        if text in seen or len(text) > 600:
            continue
        seen.add(text)
        stale = 0
        yield text


# ------------------------------------------------------------ the two uses

def write_vectors(per_type):
    rng = random.Random(78)
    for name in TYPES:
        for text in documents(rng, name, per_type):
            print(f"{name}\t{text.encode('utf-8').hex()}\t{expected(name, text)}")


def program(name):
    ty = TYPES[name][0]
    return (
        DECLARATIONS
        + "\nmain {\n    for path in args() {\n        match read_file(path) {\n"
        + "            Ok(value: text) {\n"
        + f"                decoded: Result[{ty}, string] := from_json(text)\n"
        + "                match decoded {\n"
        + '                    Ok(value) { echo("ok " + to_json(value)) }\n'
        + '                    Err(error) { echo("err") }\n'
        + "                }\n            }\n"
        + '            Err(error) { echo("unreadable") }\n'
        + "        }\n    }\n}\n"
    )


def same(name, want, got):
    if name == "float" and want.startswith("ok ") and got.startswith("ok "):
        return float(want[3:]) == float(got[3:])
    return want == got


def run(binary, count, seed):
    rng = random.Random(seed)
    per_type = count // len(TYPES)
    read = refused = 0
    wrong = []
    with tempfile.TemporaryDirectory() as tmp:
        tmp = os.path.realpath(tmp)
        for name in TYPES:
            source = os.path.join(tmp, f"{name}.sfr")
            with open(source, "w", encoding="utf-8") as out:
                out.write(program(name))
            texts = list(documents(rng, name, per_type))
            for start in range(0, len(texts), 400):
                batch = texts[start:start + 400]
                paths = []
                for i, text in enumerate(batch):
                    path = os.path.join(tmp, f"{name}-{start + i}.json")
                    with open(path, "wb") as out:
                        out.write(text.encode("utf-8"))
                    paths.append(path)
                done = subprocess.run(
                    [binary, "run", source, "--allow-read=" + tmp, "--"] + paths,
                    capture_output=True, text=True, encoding="utf-8",
                )
                lines = done.stdout.split("\n")[:-1]
                if done.returncode != 0 or len(lines) != len(batch):
                    print(done.stdout[-2000:], done.stderr[-2000:], file=sys.stderr)
                    sys.exit(f"`sarfar run` failed for the type {name}")
                for text, got in zip(batch, lines):
                    want = expected(name, text)
                    if not same(name, want, got):
                        wrong.append((name, text, want, got))
                    elif want == "err":
                        refused += 1
                    else:
                        read += 1
                for path in paths:
                    os.remove(path)
    total = read + refused + len(wrong)
    print(f"{total} documents for {len(TYPES)} types: both read {read} to the same value, "
          f"both refused {refused}, and they disagree on {len(wrong)}")
    for name, text, want, got in wrong[:40]:
        print(f"  {name}: {text!r}\n    python: {want}\n    sarfar: {got}")
    return 1 if wrong else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--run", metavar="SARFAR", help="compare this binary with the oracle")
    parser.add_argument("--count", type=int, default=200000)
    parser.add_argument("--seed", type=int, default=2026)
    parser.add_argument("--per-type", type=int, default=190,
                        help="generated documents of each type in the written vectors")
    args = parser.parse_args()
    if args.run:
        sys.exit(run(args.run, args.count, args.seed))
    write_vectors(args.per_type)


if __name__ == "__main__":
    main()
