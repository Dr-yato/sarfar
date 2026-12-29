#!/usr/bin/env python3
"""Attack hot code with the values that business programs are made of, and
compare two `sarfar` binaries.

Usage:
    python3 scripts/fuzz_business.py OLD_BINARY NEW_BINARY [the options of
        scripts/fuzz_typed.py]

A third generator beside scripts/fuzz_runs.py and scripts/fuzz_typed.py, which
know mostly numbers (v0.93). Its programs have orders with lines, amounts, rates,
days, a status, and a rule; accounts in maps; and texts that are built part by
part. They read and write fields at any depth, through loans of loans, match
rules by value and by loan with guards, round in every way, and now and then
meet a number that is just too large for a register, an amount in another
currency, or a value that a variable was moved out of.

How a program is run, compared, and made smaller is as in fuzz_typed.py: with an
audit log, plain, and at step limits, memory limits, and recursion limits.
"""

import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import fuzz_typed  # noqa: E402

MODES = ["HalfUp", "HalfEven", "Up", "Down", "Ceiling", "Floor", "HalfDown"]
# Half of an odd number of cents is a tie.
HALVES = ["0.5d", "0.5d", "0.25d", "0.05d", "0.15d", "0.005d", "-0.5d", "2.5d", "0.125d"]
RATES = ["0d", "1d", "0.19d", "0.07d", "1.5d", "-0.25d", "0.333333d", "12.5d", "100d", "0.005d", "2.675d"]
# At the edges of a number that fits in a register, and far past them.
WIDE = [
    "288230376151711743d", "288230376151711744d", "-288230376151711744d", "-288230376151711745d",
    "2.88230376151711743d", "0.288230376151711744d", "0.000000000000000001d", "28823037615171174.4d",
    "99999999999999999999.999999999999999999d", "9007199254740993d", "123456789012345678.901234567890123456d",
]
AMOUNTS = ["0d", "0.01d", "1.25d", "-3.10d", "19.99d", "250d", "999.95d", "-0.05d", "42d"]
WIDE_AMOUNTS = [
    "1441151880758558.71d", "1441151880758558.72d", "-1441151880758558.72d", "-1441151880758558.73d",
    "9007199254740.93d", "99999999999999999999.99d",
]
WORDS = ["", "a", "DE", "FR", "XX", "acme", "Zoë", "k1", "k2", "a longer name of a customer"]
DAYS = ["date(2024, 2, 29)", "date(2023, 12, 31)", "date(2026, 1, 1)", "date(1999, 7, 15)"]

TYPES = {
    "int": "int", "bool": "bool", "dec": "decimal", "eur": "money[EUR]", "any": "money", "text": "string",
    "day": "date", "mode": "Rounding", "status": "Status", "rule": "Rule", "line": "Line", "order": "Order",
    "account": "Account", "maybe": "Option[int]", "maybe_eur": "Option[money[EUR]]",
    "lines": "[Line]", "orders": "[Order]", "rules": "[Rule]", "amounts": "[money[EUR]]", "words": "[string]",
    "sums": "Map[string, money[EUR]]", "counts": "Map[string, int]", "accounts": "Map[string, Account]",
    "rates": "Map[int, decimal]", "states": "Map[int, Status]", "seen": "Set[int]",
}
FIELDS = {
    "line": {"sku": "text", "count": "int", "price": "eur", "rate": "dec", "mode": "mode"},
    "order": {
        "id": "int", "customer": "text", "status": "status", "lines": "lines", "rule": "rule",
        "due": "day", "total": "eur", "open": "bool", "best": "line",
    },
    "account": {"name": "text", "balance": "eur", "moves": "int", "last": "day"},
}
ITEMS = {"lines": "line", "orders": "order", "rules": "rule", "amounts": "eur", "words": "text"}
VALUES = {"sums": "eur", "counts": "int", "accounts": "account", "rates": "dec", "states": "status"}
KEYS = {"sums": "text", "counts": "text", "accounts": "text", "rates": "int", "states": "int"}
COPIED = ["int", "bool", "dec", "eur", "any", "day"]
PLAIN = ["int", "bool", "dec", "eur", "any", "day", "mode", "status"]
STATUSES = ["New", "Open", "Paid", "Void"]
RULES = {
    "Percent": [("rate", "dec"), ("cap", "eur")],
    "Flat": [("amount", "eur")],
    "Units": [("price", "eur"), ("free", "int"), ("how", "mode")],
    "Named": [("code", "text"), ("weight", "int")],
    "Both": [("line", "line"), ("state", "status")],
    "Free": [],
}


class Var:
    def __init__(self, name, type, mutable, lent=False):
        self.name, self.type, self.mutable, self.lent = name, type, mutable, lent


class Maker:
    def __init__(self, seed):
        self.rng = random.Random(seed)
        self.names = 0
        self.scopes = [[]]
        self.wide = self.rng.random() < 0.25
        self.funcs = []
        self.turn = None
        self.ret = None
        self.loops = 0

    def chance(self, p):
        return self.rng.random() < p

    def pick(self, options):
        return self.rng.choice(options)

    def fresh(self, stem="v"):
        self.names += 1
        return f"{stem}{self.names}"

    def visible(self):
        return [var for scope in self.scopes for var in scope]

    def add(self, name, type, mutable, lent=False):
        var = Var(name, type, mutable, lent)
        self.scopes[-1].append(var)
        return var

    # ------------------------------------------------ places

    def places(self, type, change=False, deep=3):
        """The texts of the places of that type: variables, fields, elements."""
        found = []

        def walk(text, have, depth):
            if have == type:
                found.append(text)
            if depth == 0:
                return
            for field, inner in FIELDS.get(have, {}).items():
                walk(f"{text}.{field}", inner, depth - 1)
            # The first arrays never get empty.
            if have in ("lines", "orders") and ITEMS.get(have) and self.chance(0.7):
                walk(f"{text}[{self.index(text)}]", ITEMS[have], depth - 1)

        for var in self.visible():
            if var.mutable or not change:
                walk(var.name, var.type, deep)
        return found

    def index(self, text):
        if self.turn and self.chance(0.6):
            return f"{self.turn} % len({text})"
        return "0"

    # ------------------------------------------------ expressions

    def value(self, type, depth=2):
        """An expression that gives a value of its own."""
        simple = type in COPIED
        if self.chance(0.55 if depth > 0 else 0.8):
            places = self.places(type)
            if places:
                text = self.pick(places)
                return text if simple else f"clone({text})"
        if type in ("int", "dec", "eur") and depth > 0 and self.chance(0.06):
            # What is read first is not what the call leaves there.
            changes = [(f, i) for f in self.funcs if f[2] == type for i, p in enumerate(f[1]) if p[0] == "mut"]
            if changes:
                (name, params, _), _ = self.pick(changes)
                args = self.arguments(params, 0)
                lent = [a[5:] for a in args or [] if a.startswith("&mut ")]
                roots = [a.split(".")[0].split("[")[0] for a in lent]
                read = [p for p in self.places(type) if p.split(".")[0].split("[")[0] in roots]
                if read:
                    return f"({self.pick(read)} - {name}({', '.join(args)}))"
        if depth > 0 and self.chance(0.15):
            called = self.call(type, depth - 1)
            if called:
                return called
        if depth > 0 and simple and self.chance(0.08):
            return f"(if {self.value('bool', depth - 1)} {{ {self.value(type, depth - 1)} }} else {{ {self.value(type, depth - 1)} }})"
        return getattr(self, "make_" + type)(depth)

    def call(self, type, depth):
        fit = [f for f in self.funcs if f[2] == type]
        if not fit:
            return None
        name, params, _ = self.pick(fit)
        args = self.arguments(params, depth)
        return args and f"{name}({', '.join(args)})"

    def arguments(self, params, depth):
        args, used = [], []
        for mode, type in params:
            if mode == "val":
                args.append(self.value(type, depth))
                continue
            places = self.places(type, change=mode == "mut")
            # One value is lent once in a call.
            places = [p for p in places if not any(p.split(".")[0].split("[")[0] == u for u in used)]
            if not places:
                return None
            place = self.pick(places)
            used.append(place.split(".")[0].split("[")[0])
            args.append(f"&{'mut ' if mode == 'mut' else ''}{place}")
        changed = [u for (mode, _), u in zip([p for p in params if p[0] != "val"], used) if mode == "mut"]
        for arg, (mode, _) in zip(args, params):
            if mode == "val" and any(u in arg for u in changed):
                return None
        return args

    def make_int(self, depth):
        if depth <= 0:
            return self.pick(["0", "1", "2", "3", "7", "12", "100", "-4", self.turn or "5"])
        v = lambda type="int": self.value(type, depth - 1)
        kind = self.rng.randrange(12)
        if kind < 4:
            return f"({v()} {self.pick(['+', '-'])} {v()})"
        if kind == 4:
            return f"(({v()} % 100) * ({v()} % 100))"
        if kind == 5:
            return f"({v()} {self.pick(['/', '%'])} {self.pick(['3', '7', '10', f'(abs({v()} % 50) + 1)'])})"
        if kind == 6:
            return f"sign({v(self.pick(['dec', 'eur']))})"
        if kind == 7:
            return f"days_between({v('day')}, {v('day')})"
        if kind == 8:
            return f"{self.pick(['year', 'month', 'day', 'weekday'])}({v('day')})"
        if kind == 9:
            places = self.places("counts")
            if places:
                return f"{self.pick(places)}.get({v('text')}).unwrap_or({v()})"
        if kind == 10:
            places = [] if self.chance(0.3) else self.places("lines") + self.places("text") + self.places("words")
            if places:
                return f"len({self.pick(places)})"
            maps = [place for kind in KEYS for place in self.places(kind)]
            if maps:
                return f"len({self.pick(maps)}.{self.pick(['keys', 'values'])}())"
        return f"{v('maybe')}.unwrap_or({v()})"

    def make_bool(self, depth):
        if depth <= 0:
            return self.pick(["true", "false", *([f"{self.turn} % 3 == 0"] if self.turn else [])])
        type = self.pick(["int", "dec", "eur", "eur", "any", "day", "status", "mode", "text", "text", "both", "both", "has", "rule"])
        if type == "both":
            return f"({self.value('bool', depth - 1)} {self.pick(['&&', '||'])} {self.value('bool', depth - 1)})"
        if type == "has":
            maps = [(p, t) for t in KEYS for p in self.places(t)]
            if maps:
                place, kind = self.pick(maps)
                return f"{place}.has({self.value(KEYS[kind], depth - 1)})"
            type = "int"
        op = self.pick(["==", "!="] if type in ("status", "mode", "rule") else ["<", "<=", ">", ">=", "==", "!="])
        words = self.places("words") if type == "text" else []
        if words and self.chance(0.4):
            return f"contains({self.pick(['', '&'])}{self.pick(words)}, {self.value('text', 0)})"
        if type == "text":
            places = self.places("text")
            if places:
                other = self.pick([self.pick(places), f'"{self.pick(WORDS)}"', self.value("text", 0)])
                return f"({self.pick(places)} {op} {other})"
        places = self.places(type)
        if places and self.chance(0.6):
            return f"({self.pick(places)} {op} {self.value(type, depth - 1)})"
        return f"({self.value(type, depth - 1)} {op} {self.value(type, depth - 1)})"

    def make_dec(self, depth):
        if depth <= 0:
            return self.pick(WIDE) if self.wide and self.chance(0.15) else self.pick(RATES)
        v = lambda type="dec": self.value(type, depth - 1)
        kind = self.rng.randrange(12)
        if kind < 3:
            return f"({v()} {self.pick(['+', '-'])} {v()})"
        if kind == 3:
            if self.chance(0.4):
                return f"mul({v()}, {self.pick(HALVES)}, {self.rng.randrange(4)}, {v('mode')})"
            return f"mul({v()}, {v()}, {self.rng.randrange(8)}, {v('mode')})"
        if kind == 4:
            return f"div({v()}, abs({v()}) + 1d, {self.rng.randrange(10)}, {v('mode')})"
        if kind == 5:
            return f"round_to({v()}, {self.rng.randrange(6)}{', ' + v('mode') if self.chance(0.7) else ''})"
        if kind == 6:
            return f"amount({v(self.pick(['eur', 'any']))})"
        if kind == 7:
            return f"to_decimal({v('int')})"
        if kind == 8:
            return f"{self.pick(['abs', '-'])}({v()})"
        if kind == 9:
            return f"{self.pick(['min', 'max'])}({v()}, {v()})"
        if kind == 10:
            places = self.places("rates")
            if places:
                return f"{self.pick(places)}.get({v('int')}).unwrap_or({v()})"
        return f"(round_to({v()}, 4) {self.pick(['*', '%'])} {self.pick(['1.25d', '3d', '0.5d'])})"

    def make_eur(self, depth):
        if depth <= 0:
            if self.wide and self.chance(0.15):
                return f'money({self.pick(WIDE_AMOUNTS)}, "EUR")'
            return f'money({self.pick(AMOUNTS)}, "EUR")'
        v = lambda type="eur": self.value(type, depth - 1)
        kind = self.rng.randrange(13)
        if kind < 3:
            return f"({v()} {self.pick(['+', '-'])} {v()})"
        if kind == 3:
            by = self.pick(HALVES) if self.chance(0.5) else v(self.pick(["dec", "dec", "int"]))
            return f"mul({v()}, {by}, {v('mode')})"
        if kind == 4:
            return f"div({v()}, {self.pick(['3d', '7d', f'(abs({v(chr(100) + chr(101) + chr(99))}) + 1d)'])}, {v('mode')})"
        if kind == 5:
            return f"({v()} * ({v('int')} % 20))"
        if kind == 6:
            return f"prorate({v()}, {v('int')} % 31, 31, {v('mode')})"
        if kind == 7:
            return f"{self.pick(['abs', '-'])}({v()})"
        if kind == 8:
            return f"{self.pick(['min', 'max'])}({v()}, {v()})"
        if kind == 9:
            return f'money(round_to({v("dec")}, 2), "EUR")'
        if kind == 10:
            return f'money({v("dec")}, "EUR", {v("mode")})'
        if kind == 11:
            places = self.places("sums")
            if places:
                return f"{self.pick(places)}.get({v('text')}).unwrap_or({v()})"
        return f"{v('maybe_eur')}.unwrap_or({v()})"

    def make_any(self, depth):
        other = self.value("eur", max(depth - 1, 0))
        if self.turn and self.chance(0.15):
            # Late, when the loop is hot, or never.
            other = f'(if {self.turn} == {self.pick([44, 58, 88, 128])} {{ money(2.5d, "USD") }} else {{ {other} }})'
        return f"({other} + {self.value('any', depth - 1)})" if depth > 0 and self.chance(0.3) else other

    def make_text(self, depth):
        if depth <= 0:
            return f'"{self.pick(WORDS)}"'
        words = self.places("words")
        if words and self.chance(0.2):
            return f'brief(join({self.pick(["", "&"])}{self.pick(words)}, "{self.pick(["-", ", ", ""])}"))'
        if self.chance(0.7):
            holes = "".join(self.pick(["-", " ", "/", ""]) + "{" + self.shown(depth - 1) + "}" for _ in range(self.rng.randint(1, 3)))
            return f'brief("{self.pick(["", "k", "no "])}{holes}{self.pick(["", "!"])}")'
        return f"brief({self.value('text', depth - 1)} + {self.value('text', depth - 1)})"

    def shown(self, depth):
        """An expression inside a text, which may hold no text of its own."""
        for _ in range(9):
            type = self.pick(["int", "int", "eur", "dec", "bool", "day", "status", "text"])
            places = self.places(type)
            text = self.pick(places) if places and self.chance(0.8) else self.value(type, 0)
            if '"' not in text and "{" not in text:
                return text
        return "1"

    def make_day(self, depth):
        return f"add_days({self.value('day', depth - 1)}, {self.value('int', depth - 1)} % 400)" if depth > 0 and self.chance(0.5) else self.pick(DAYS)

    def make_mode(self, depth):
        return f"Rounding.{self.pick([*MODES, 'HalfEven', 'HalfEven', 'HalfUp'])}"

    def make_status(self, depth):
        return f"Status.{self.pick(STATUSES)}"

    def make_rule(self, depth):
        name = self.pick(["Percent", "Flat", "Units", "Named", "Both", "Free"])
        if depth <= 0:
            name = self.pick(["Percent", "Flat", "Units", "Named", "Free"])
        fields = ", ".join(f"{f}: {self.value(t, depth - 1)}" for f, t in RULES[name])
        return f"Rule.{name}({fields})" if fields else f"Rule.{name}"

    def struct(self, name, type, depth):
        fields = list(FIELDS[type].items())
        base = self.places(type)
        if base and self.chance(0.25):
            some = self.rng.sample(fields, self.rng.randint(1, 2))
            return f"{name}({', '.join(f'{f}: {self.value(t, depth - 1)}' for f, t in some)}, ..clone({self.pick(base)}))"
        if self.chance(0.3):
            self.rng.shuffle(fields)
        return f"{name}({', '.join(f'{f}: {self.value(t, depth - 1)}' for f, t in fields)})"

    def make_line(self, depth):
        return self.struct("Line", "line", depth)

    def make_order(self, depth):
        return self.struct("Order", "order", depth)

    def make_account(self, depth):
        return self.struct("Account", "account", depth)

    def make_maybe(self, depth):
        return self.pick([f"Option.Some(value: {self.value('int', depth - 1)})", "none_of()", f"some_if({self.value('bool', depth - 1)}, {self.value('int', depth - 1)})"])

    def make_maybe_eur(self, depth):
        maps = self.places("sums")
        if maps and self.chance(0.7):
            return f"{self.pick(maps)}.get({self.value('text', depth - 1)})"
        return f"Option.Some(value: {self.value('eur', depth - 1)})"

    def array(self, type, depth, least=1):
        return f"[{', '.join(self.value(ITEMS[type], depth - 1) for _ in range(self.rng.randint(least, 3)))}]"

    make_lines = lambda self, depth: self.array("lines", depth)
    make_orders = lambda self, depth: self.array("orders", depth)
    make_rules = lambda self, depth: self.array("rules", depth)
    make_amounts = lambda self, depth: self.array("amounts", depth)
    make_words = lambda self, depth: self.array("words", depth)

    def mapped(self, type, depth):
        keys = {self.pick(WORDS) if KEYS[type] == "text" else str(self.rng.randint(-2, 9)) for _ in range(self.rng.randint(1, 3))}
        show = (lambda k: f'"{k}"') if KEYS[type] == "text" else str
        return "{" + ", ".join(f"{show(k)}: {self.value(VALUES[type], depth - 1)}" for k in sorted(keys)) + "}"

    make_sums = lambda self, depth: self.mapped("sums", depth)
    make_counts = lambda self, depth: self.mapped("counts", depth)
    make_accounts = lambda self, depth: self.mapped("accounts", depth)
    make_rates = lambda self, depth: self.mapped("rates", depth)
    make_states = lambda self, depth: self.mapped("states", depth)

    def make_seen(self, depth):
        return "{1, 5, 9}"

    # ------------------------------------------------ statements

    def tamed(self, type, text):
        """So that a variable that is written in each turn stays small, mostly."""
        if type == "int":
            return f"({text}) % 9973"
        if self.chance(0.06):
            return text
        if type == "eur":
            return f"small({text})"
        if type == "any":
            return f"small_any({text})"
        if type == "dec":
            return f"near({text})"
        if type == "text":
            return f"brief({text})"
        return text

    def let(self, type=None):
        type = type or self.pick([*PLAIN, "int", "eur", "dec", "eur", "text", "rule", "line", "order", "account", "maybe", "maybe_eur"])
        text = self.tamed(type, self.value(type)) if type in (*PLAIN, "text") else self.value(type)
        name = self.fresh()
        mutable = self.chance(0.75)
        self.add(name, type, mutable)
        return [f"{'mut ' if mutable else ''}{name}: {TYPES[type]} := {text}"]

    def statement(self, room=2):
        kinds = ["assign"] * 7 + ["let"] * 3 + ["map"] * 4 + ["text"] * 3 + ["push", "push", "call", "call", "swap", "show", "tie", "guard", "closure"]
        if room > 0:
            kinds += ["tried"] + ["if"] * 3 + ["match"] * 5 + ["loop"] * 3 + ["jump"]
        return getattr(self, "do_" + self.pick(kinds))(room) or self.do_assign(room) or self.let()

    def block(self, count, room, first=()):
        self.scopes.append(list(first))
        lines = []
        for _ in range(count):
            lines += self.statement(room)
        self.scopes.pop()
        return lines

    def do_let(self, room):
        type = self.pick(["order", "line", "rule", "lines", "account"])
        places = self.places(type, change=True)
        if places and self.chance(0.25):
            # A loan with a name, to read: what it lends stays as it is.
            place = self.pick(places)
            root = place.split(".")[0].split("[")[0]
            for held in self.visible():
                if held.name == root:
                    held.mutable = False
            name = self.fresh("l")
            self.add(name, type, False, lent=True)
            return [f"{name} := &{place}"]
        return self.let()

    def do_assign(self, room):
        type = self.pick([*PLAIN, "eur", "eur", "any", "dec", "int", "status", "text", "rule", "line", "order"])
        places = self.places(type, change=True)
        if not places:
            return None
        place = self.pick(places)
        text = self.value(type)
        if type in ("int", "dec", "eur") and self.chance(0.4):
            text = f"({place} {self.pick(['+', '-'])} {text})"
        return [f"{place} = {self.tamed(type, text)}"]

    def do_closure(self, room):
        """A closure over numbers, amounts, texts, and days, some of which it
        lends: called by its name, or by the prelude for each number of a list,
        each line, or each order."""
        gives = self.pick(["int", "eur", "dec", "text"])
        places = self.places(gives, change=True)
        found = [v for v in self.visible() if v.type in ("int", "dec", "eur", "day", "text", "bool", "status") and not v.lent]
        if not places or not found or not self.turn:
            return None
        place, turn, scopes = self.pick(places), self.turn, self.scopes
        # A text that holds itself many times would soon be all there is.
        tamed = lambda text: f"brief({text})" if gives == "text" else self.tamed(gives, text)
        way = self.pick(["name", "name", "map", "fold", "count", "sort"])
        type, items, lines = "int", None, []
        if way == "sort" or way != "name" and self.chance(0.6):
            type = self.pick(["line", "line", "order"])
            lists = self.places(f"{type}s", change=way == "sort")
            if not lists:
                return None
            items = self.pick(lists)
        elif way != "name":
            items = self.fresh("w")
            lines = [f"{items} := [{', '.join(self.pick(['1', '7', turn, '-3', '20']) for _ in range(self.pick([3, 5, 60])))}]"]
        held = self.rng.sample(found, min(len(found), self.rng.randint(1, 3)))
        n = Var(self.fresh("n"), type, False)
        self.turn, self.scopes = None, [[*held, n]]
        lent = []
        for var in held:
            if self.chance(0.4):
                loan, own = self.fresh("l"), Var(self.fresh("o"), var.type, False)
                lent += [f"{loan} := &{var.name}", f"{own.name} := clone({loan})"]
                self.scopes[0].append(own)
        text = tamed(self.value(gives, 1))
        test = self.value("bool", 1)
        key = self.pick(self.places("eur") + self.places("dec") + self.places("int")) if type != "int" else "0"
        self.turn, self.scopes = turn, scopes
        body, total = "\n".join([*lent, text]), tamed(f"{place} + {{}}")
        given = f"{n.name}: {TYPES[type]}"
        if way == "name":
            name, each = self.fresh("f"), self.fresh("i")
            return [f"{name} := fn({given}) -> {TYPES[gives]} {{", body, "}",
                    f"for {each} in 0..{self.pick([1, 3, 6])} {{", f"{place} = {total.format(f'{name}({each} + {turn})')}", "}"]
        if way == "map":
            each, list = self.fresh("x"), self.fresh("m")
            return [*lines, f"{list} := map(&{items}, fn({given}) -> {TYPES[gives]} {{", body, "})",
                    f"for {each} in {list} {{", f"{place} = {total.format(each)}", "}"]
        if way == "count":
            counts = self.places("int", change=True)
            what = self.pick(["count", "filter", "position"])
            call = f"{what}(&{items}, fn({given}) -> bool {{\n" + "\n".join([*lent, test]) + "\n})"
            call = {"count": call, "filter": f"len({call})", "position": f"{call}.unwrap_or(7)"}[what]
            return [*lines, f"{self.pick(counts)} = {call}"] if counts else None
        if way == "sort":
            a, b = self.fresh("a"), self.fresh("b")
            one, other = (key.replace(n.name, x) for x in (a, b))
            if one == other:
                return None
            return [f"sort_by(&mut {items}, fn({a}: {TYPES[type]}, {b}: {TYPES[type]}) -> bool {{", *lent, f"{one} < {other}", "})"]
        sum = self.fresh("s")
        return [*lines, f"{place} = fold(&{items}, {place}, fn({sum}: {TYPES[gives]}, {given}) -> {TYPES[gives]} {{",
                *lent, tamed(f"{sum} + {text}"), "})"]

    def do_tie(self, room):
        """Something rounded at just half of its last place, up in one turn and
        down in the next where the rounding looks at what is even."""
        type = self.pick(["eur", "eur", "dec"])
        places = self.places(type, change=True)
        if not self.turn or not places:
            return None
        place, mode = self.pick(places), self.value("mode", 0)
        n = self.pick([self.turn, f"(-{self.turn})", f"({self.turn} - 30)"])
        cents = f'money(to_decimal({n}) * 0.01d, "EUR")'
        by = self.pick(["0.5d", "0.05d", "2.5d", "-0.5d"])
        if type == "eur":
            text = self.pick([
                f"mul({cents}, {by}, {mode})",
                f"div({cents}, {self.pick(['2d', '4d', '0.4d'])}, {mode})",
                f"prorate({cents}, {self.pick([1, 3])}, 2, {mode})",
                f'money(to_decimal({n}) * 0.005d, "EUR", {mode})',
            ])
        else:
            text = self.pick([
                f"round_to(to_decimal({n}) * {by}, 0, {mode})",
                f"mul(to_decimal({n}), {by}, 0, {mode})",
                f"div(to_decimal({n}), {self.pick(['2d', '-2d', '0.4d'])}, 0, {mode})",
            ])
        return [f"{place} = {self.tamed(type, f'{place} + {text}')}"]

    def do_guard(self, room):
        """A rule that a guard changes: the arms after it look at the one from
        before, and so do the names that they bind."""
        counts = self.places("int", change=True)
        names = ("rate", "cap", "amount", "price", "free", "how", "code", "weight", "line", "state")
        if not self.turn or not counts or any(v.name in names for v in self.visible()):
            return None
        count, rule = self.pick(counts), self.fresh("r")
        first, second = self.rng.sample([name for name in RULES if name != "Free"], 2)
        # What it is after the guard.
        other = self.pick(["Rule.Free", self.make_rule(0)])
        write = self.pick([f" if freed(&mut {rule}, true)", f" if (if {self.turn} % 3 != 0 {{\n{rule} = {other}\nfalse }} else {{ {self.value('bool', 0)} }})"])
        lines = []
        for name in (first, second, first, second, "Free"):
            bound = [Var(f, t, False) for f, t in RULES[name]]
            self.scopes.append(bound)
            more = self.pick([v.name for v in bound if v.type == "int"] or ["1"])
            self.scopes.pop()
            guard = write if len(lines) < 6 else ""
            head = f"{name}({', '.join(v.name for v in bound)})" if bound else name
            lines += [f"{head}{guard} {{", f"{count} = {self.tamed('int', f'{count} * 3 + {more} + {self.rng.randrange(9)}')}", "}"]
        made = [f"Rule.{name}({', '.join(f'{f}: {self.value(t, 0)}' for f, t in RULES[name])})" for name in (first, second)]
        return [f"mut {rule} := if {self.turn} % 2 == 0 {{ {made[0]} }} else {{ {made[1]} }}", f"match {rule} {{", *lines, "else {", f"{count} = 0", "}", "}"]

    def do_map(self, room):
        type = self.pick([*VALUES, "sums", "accounts", "seen"])
        places = self.places(type, change=True)
        if not places:
            return None
        place = self.pick(places)
        if type == "seen":
            return [f"{place}.insert({self.value('int')} % 50)"]
        key, value = KEYS[type], VALUES[type]
        name = self.value(key) if key == "text" else f"({self.value(key)}) % 40"
        if key == "text" and self.chance(0.6):
            name = f'"k{{{self.pick(self.places("int") or ["3"])} % 7}}"'
        if self.chance(0.1):
            return [f"{place}.remove({name})"]
        if value in ("eur", "int", "dec") and self.chance(0.6):
            held = self.fresh("key")
            text = self.tamed(value, f"{place}.get(clone({held})).unwrap_or({self.value(value, 0)}) + {self.value(value)}")
            return [f"{held} := {name}", f"{place}.insert({held}, {text})"]
        return [f"{place}.insert({name if key != 'text' else f'brief({name})'}, {self.tamed(value, self.value(value))})"]

    def do_text(self, room):
        places = self.places("text", change=True)
        if not places:
            return None
        place = self.pick(places)
        more = " + ".join(self.value("text", 1) for _ in range(self.rng.randint(1, 3)))
        way = self.pick(["add", "add", "add", "shown", "keep"])
        if way == "shown":
            text = '"{' + place + "}" + self.pick(["", "-", "{" + self.shown(0) + "}"]) + '"'
        else:
            text = f"{place} + {more}"
        reset = f'"{self.pick(WORDS)}"'
        if self.chance(0.2):
            # Most of what the program holds, for the memory limits.
            plain = [p for p in places if "." not in p and "[" not in p]
            if plain and self.chance(0.7):
                place = self.pick(plain)
                text = self.pick([place, place, place, f"{place} + {more}", f"{place} + {self.pick(places)}"])
            text += f' + repeated("{self.pick(["ab", "é", "0123456789"])}", {self.pick([90, 700, 2500])})'
            return [f"{place} = {text}", f"if len({place}) > {self.pick([9000, 30000, 30000])} {{", f"{place} = {reset}", "}"]
        return [f"{place} = {text}", f"if len({place}) > {self.pick([20, 60, 300])} {{", f"{place} = {reset}", "}"]

    def do_tried(self, room):
        places = self.places("text", change=True)
        if not places:
            return None
        place = self.pick(places)
        var = Var(self.fresh("f"), "int", False)
        lines = [f"match added(&mut {place}, {self.value('int', 1)}) {{", f"Ok({var.name}) {{", *self.block(1, room - 1, [var]), "}", f"Err(error) {{", *self.block(1, room - 1), "}", "}"]
        return [*lines, f"if len({place}) > 60 {{", f'{place} = "{self.pick(WORDS)}"', "}"]

    def do_push(self, room):
        type = self.pick(["lines", "orders", "rules", "amounts", "words"])
        places = self.places(type, change=True)
        if not places:
            return None
        place = self.pick(places)
        item = self.value(ITEMS[type])
        return [f"if len({place}) < 6 {{", f"push(&mut {place}, {f'brief({item})' if type == 'words' else item})", "}"]

    def do_call(self, room):
        fit = [f for f in self.funcs if any(mode == "mut" for mode, _ in f[1])] or self.funcs
        if not fit:
            return None
        name, params, gives = self.pick(fit)
        args = self.arguments(params, 1)
        if not args:
            return None
        call = f"{name}({', '.join(args)})"
        if gives is None:
            return [call]
        var = self.fresh()
        self.add(var, gives, False)
        return [f"{var} := {call}"]

    def do_swap(self, room):
        """A value moved out of its variable, which gets another one."""
        found = [v for v in self.scopes[-1] if v.mutable and not v.lent and v.type in ("order", "line", "text", "rule", "account")]
        if not found:
            return None
        var = self.pick(found)
        name = self.fresh()
        lines = [f"mut {name} := {var.name}"]
        self.scopes[-1] = [v for v in self.scopes[-1]]
        new = self.fresh_value(var)
        self.add(name, var.type, True)
        return [*lines, f"{var.name} = {new}"]

    def fresh_value(self, var):
        type, var.type = var.type, "gone"
        text = self.value(type)
        var.type = type
        return text

    def do_show(self, room):
        found = [v for v in self.visible() if v.type in ("int", "eur", "dec", "status", "line", "rule")]
        if not found or not self.turn:
            return None
        return [f"if {self.turn} % 23 == {self.rng.randrange(23)} {{", f'echo("{{{self.pick(found).name}}}")', "}"]

    def do_if(self, room):
        lines = [f"if {self.value('bool')} {{", *self.block(self.rng.randint(1, 3), room - 1)]
        if self.chance(0.5):
            lines += ["} else {", *self.block(self.rng.randint(1, 2), room - 1)]
        return [*lines, "}"]

    def do_jump(self, room):
        if not self.loops:
            return None
        return [f"if {self.value('bool', 1)} && {self.value('int', 1)} % 11 == 3 {{", self.pick(["continue", "break"]), "}"]

    def do_match(self, room):
        kind = self.pick(["rule", "rule", "rule", "status", "maybe", "mode", "int", "text"])
        small = lambda first=(): self.block(self.rng.randint(1, 2), room - 1, first)
        if kind == "rule":
            places = self.places("rule")
            # The names of the fields are not bound twice.
            if not places or any(v.name in ("rate", "cap", "amount", "price", "free", "how", "code", "weight", "line", "state") for v in self.visible()):
                return None
            text = place = self.pick(places)
            text = self.pick([text, text, text, f"clone({text})"])
            changes = place in self.places("rule", change=True)
            names = self.rng.sample(list(RULES), self.rng.randint(2, 5))
            lines = [f"match {text} {{"]
            for name in names:
                bound = [Var(f, t, False) for f, t in RULES[name]]
                shown = f"{name}({', '.join(v.name for v in bound)})" if bound else name
                guard = ""
                if self.chance(0.35):
                    self.scopes.append(bound)
                    guard = f" if {self.value('bool', 1)}"
                    if changes and self.chance(0.4):
                        # A guard that changes what is matched.
                        guard = f" if freed(&mut {place}, {self.value('bool', 0)})"
                    self.scopes.pop()
                lines += [f"{shown}{guard} {{", *small(bound), "}"]
            return [*lines, "else {", *small(), "}", "}"]
        if kind in ("status", "mode"):
            names = self.rng.sample(STATUSES if kind == "status" else MODES, 3)
            arms = [f"{names[0]} {{", *small(), "}", f"{names[1]} | {names[2]} {{", *small(), "}"]
            return [f"match {self.value(kind)} {{", *arms, "else {", *small(), "}", "}"]
        if kind == "maybe":
            type = self.pick(["maybe", "maybe_eur"])
            var = Var(self.fresh("f"), "int" if type == "maybe" else "eur", False)
            return [f"match {self.value(type)} {{", f"Some({var.name}) {{", *small([var]), "}", "None {", *small(), "}", "}"]
        if kind == "text":
            places = self.places("text")
            if not places:
                return None
            return [f"match clone({self.pick(places)}) {{", '"k1" | "DE" {', *small(), "}", '"" {', *small(), "}", "else {", *small(), "}", "}"]
        return [f"match {self.value('int')} {{", "0 {", *small(), "}", "1..5 {", *small(), "}", "else {", *small(), "}", "}"]

    def do_loop(self, room):
        kind = self.pick(["lines", "lines", "rules", "amounts", "count", "sums", "accounts", "orders"])
        before, self.turn = self.turn, self.turn
        self.loops += 1
        lines = None
        if kind == "count":
            turn = self.fresh("i")
            self.turn = turn
            lines = [f"for {turn} in 0..{self.pick(['4', '9'])} {{", *self.block(self.rng.randint(1, 3), room - 1, [Var(turn, "int", False)]), "}"]
        else:
            places = self.places(kind)
            if places:
                place = self.pick(places)
                root = place.split(".")[0].split("[")[0]
                # What is walked is not changed in the body.
                held = next(v for v in self.visible() if v.name == root)
                was, held.mutable = held.mutable, False
                name, other = self.fresh("x"), self.fresh("k")
                if kind in KEYS:
                    first = [Var(other, KEYS[kind], False), Var(name, VALUES[kind], False)]
                    head = f"for {other}, {name} in &{place} {{"
                else:
                    first = [Var(name, ITEMS[kind], False)]
                    head = f"for {name} in &{place} {{"
                    if self.chance(0.3):
                        first.append(Var(other, "int", False))
                        head = f"for {other}, {name} in &{place} {{"
                lines = [head, *self.block(self.rng.randint(1, 3), room - 1, first), "}"]
                held.mutable = was
        self.loops -= 1
        self.turn = before
        return lines

    # ------------------------------------------------ the whole program

    def function(self):
        name = self.fresh("work")
        params = []
        pool = [
            ("ref", "order"), ("ref", "line"), ("ref", "rule"), ("mut", "order"), ("mut", "line"), ("mut", "account"),
            ("mut", "lines"), ("ref", "lines"), ("mut", "sums"), ("mut", "text"), ("mut", "eur"), ("ref", "orders"),
            ("val", "eur"), ("val", "dec"), ("val", "int"), ("val", "text"), ("val", "line"), ("val", "rule"), ("val", "status"), ("val", "mode"),
        ]
        for _ in range(self.rng.randint(1, 4)):
            params.append(self.pick(pool))
        gives = self.pick([*PLAIN, "eur", "eur", "dec", "text", "rule", "line", "maybe", None])
        kept, self.scopes = self.scopes, [[]]
        turn, self.turn, loops, self.loops = self.turn, None, self.loops, 0
        head = []
        for mode, type in params:
            var = self.fresh("p")
            self.add(var, type, mode == "mut", lent=True)
            head.append(f"{var}: {({'val': '', 'ref': '&', 'mut': '&mut '})[mode]}{TYPES[type]}")
        body = []
        for _ in range(self.rng.randint(0, 3)):
            body += self.statement(1)
        if gives:
            if self.chance(0.4):
                body += [f"if {self.value('bool')} {{", f"return {self.value(gives)}", "}"]
            body.append(f"return {self.value(gives)}")
        self.scopes, self.turn, self.loops = kept, turn, loops
        self.funcs.append((name, params, gives))
        return [f"{name}({', '.join(head)}){f' -> {TYPES[gives]}' if gives else ''} {{", *body, "}"]

    def program(self):
        lines = ["enum Status {", ",\n".join(STATUSES), "}", "enum Rule {"]
        lines.append(",\n".join(f"{n}({', '.join(f'{f}: {TYPES[t]}' for f, t in fs)})" if fs else n for n, fs in RULES.items()))
        lines.append("}")
        for name, type in [("Line", "line"), ("Order", "order"), ("Account", "account")]:
            lines += [f"struct {name} {{", ",\n".join(f"{f}: {TYPES[t]}" for f, t in FIELDS[type].items())]
            if self.chance(0.08) and type != "order":
                lines.append("invariant " + ("count < 100000" if type == "line" else "moves > -100000"))
            lines.append("}")
        lines += [
            "small(m: money[EUR]) -> money[EUR] {", 'if abs(m) > money(50000d, "EUR") {', 'return money(7.77d, "EUR")', "}", "return m", "}",
            "small_any(m: money) -> money {", "if abs(amount(m)) > 50000d {", 'return money(7.77d, "EUR")', "}", "return m", "}",
            "near(d: decimal) -> decimal {", "if abs(d) > 100000d {", "return 1.5d", "}", f"return round_to(d, {self.pick([4, 6, 9])})", "}",
            "brief(t: string) -> string {", "if len(t) > 90 {", "return slice(t, 1, 9)", "}", "return t", "}",
            "freed(rule: &mut Rule, keeps: bool) -> bool {", "if keeps {", "rule = Rule.Free", "}", "return !keeps", "}",
            "digits(n: int) -> Result[string, string] {", f"if n % {self.pick([3, 7, 20])} == 1 {{", 'return Result.Err(error: "no {n}")', "}", 'return Result.Ok(value: "{n % 100}")', "}",
            "added(out: &mut string, n: int) -> Result[int, string] {",
            self.pick(['out = out + "<" + digits(n)? + ">"', 'out = "{out}{digits(n)?}."', 'mut own := clone(out)\nown = own + digits(n)? + digits(n + 1)?\nout = own']),
            "return Result.Ok(value: len(out))", "}",
            "none_of() -> Option[int] {", "return Option.None", "}",
            "some_if(c: bool, n: int) -> Option[int] {", "if c {", "return Option.Some(value: n)", "}", "return Option.None", "}",
        ]
        self.funcs += [("small", [("val", "eur")], "eur"), ("near", [("val", "dec")], "dec")]
        for _ in range(self.rng.randint(1, 5)):
            lines += self.function()
        self.scopes = [[]]
        body = []
        for type in ["lines", "orders", "sums", "accounts", "eur", "any", "dec", "text", "words", *self.rng.sample(["rules", "amounts", "counts", "rates", "states", "seen"], 4)]:
            name = self.fresh()
            depth = 1 if type in ("orders", "accounts") else 2
            text = self.value(type, depth)
            self.add(name, type, True)
            body.append(f"mut {name}: {TYPES[type]} := {text}")
        for _ in range(self.rng.randint(1, 4)):
            body += self.let()
        for _ in range(self.rng.randint(1, 3)):
            self.turn = self.fresh("i")
            self.loops = 1
            many = self.pick([45, 60, 90, 130])
            inner = self.block(self.rng.randint(2, 7), 2, [Var(self.turn, "int", False)])
            body += [f"for {self.turn} in 0..{many} {{", *inner, "}"]
            self.turn, self.loops = None, 0
            body.append(self.dump())
        return fuzz_typed.layout([*lines, "main {", *body, "}"])

    def dump(self):
        return "echo(\"" + " ".join(f"{v.name}={{{v.name}}}" for v in self.visible()) + '")'


if __name__ == "__main__":
    fuzz_typed.Maker = Maker
    sys.exit(fuzz_typed.main())
