#!/usr/bin/env python3
"""Attack what hot code knows of the currency of an amount, and compare two
`sarfar` binaries.

Usage:
    python3 scripts/fuzz_currencies.py OLD_BINARY NEW_BINARY [the options of
        scripts/fuzz_typed.py]

Code in registers leaves out a look at a currency when it knows the answer
(crates/sarfarc/src/interpreter/flat/build/amounts.rs). The other generators
have few places where plain `money` enters `money[EUR]`. These programs have
little else: variables, captured amounts, fields, elements, and values of a map
that are plain `money`, nearly always in euros, and now and then, late in the
loop, in dollars. They go to places that take euros, dollars, or any currency.
Some variables are lent, some have a long name and are soon gone, and some
amounts do not fit in a register.

Most programs run to their end; the others stop with `SFR-E0070` or `SFR-E0108`,
which must be the same one at the same place, or with an overflow.
"""

import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import fuzz_typed  # noqa: E402

FUNCTIONS = """struct Box {
    a: money,
    b: money[EUR],
    n: int
}
eur(m: money[EUR]) -> decimal {
    return amount(m)
}
usd(m: money[USD]) -> decimal {
    return amount(m) * 2d
}
whole(m: money) -> decimal {
    return amount(m)
}
twice(m: money) -> money {
    return m + m
}
in_euros(m: money) -> money[EUR] {
    x: money[EUR] := m
    return x
}
keep(m: money, looks: bool) -> money {
    if looks {
        return in_euros(m)
    }
    return m
}
maybe(m: money, which: int) -> decimal {
    if which == 0 {
        return eur(m)
    }
    if which == 1 {
        return usd(m)
    }
    return amount(m)
}
add_to(m: &mut money, more: money) -> decimal {
    m = m + more
    return amount(m)
}
seen(m: &money) -> decimal {
    return amount(m) + 1d
}
fields(box: &mut Box, m: money, i: int) -> decimal {
    if i % 5 == 0 {
        box.b = m
    }
    box.a = m
    if i % 7 == 0 {
        return eur(box.a)
    }
    return amount(box.a) + eur(box.b)
}
"""
LONG = "_a_long_name" * 16
WIDE = ["1441151880758558.71d", "1441151880758558.72d", "700000000000000d"]


class Maker:
    def __init__(self, seed):
        self.rng = random.Random(seed)
        self.pick, self.chance = self.rng.choice, lambda p: self.rng.random() < p
        self.names = ["a", "b", "c", "d"]
        self.closure = self.chance(0.6)
        self.count = 0

    def amount(self, depth=0):
        """Of plain `money`, in any currency."""
        inner = lambda: self.amount(depth + 1)
        kind = self.rng.random()
        if kind < 0.45 or depth > 2:
            return self.pick([*self.names, "box.a", "list[i % 3]"])
        if kind < 0.55:
            return "e"
        if kind < 0.62:
            return "euro"
        if kind < 0.75:
            return f"({inner()} {self.pick('+-')} {inner()})"
        if kind < 0.8:
            return f"twice({inner()})"
        if kind < 0.84:
            return f"keep({inner()}, i % 13 == 0)"
        if kind < 0.88:
            return f"{self.pick(['min', 'max'])}({inner()}, {inner()})"
        if kind < 0.91:
            return f"abs({inner()})"
        if kind < 0.94:
            return f"mul({inner()}, 0.5d, Rounding.HalfEven)"
        if kind < 0.97:
            return f"map.get(i % 4).unwrap_or({self.pick(self.names)})"
        return f"(if i % 3 == 0 {{ {inner()} }} else {{ {inner()} }})"

    def statement(self, depth=0):
        kind = self.rng.random()
        if kind < 0.3:
            return [f"{self.pick(self.names)} = {self.amount()}"]
        if kind < 0.55:
            return [f"t = t + {self.pick(['eur', 'eur', 'eur', 'whole'])}({self.amount()})"]
        if kind < 0.6:
            return [f"t = t + maybe({self.amount()}, {self.pick(['0', '0', '2', 'i % 3 / 2'])})"]
        if kind < 0.65:
            return [f"e = {self.amount()}"]
        if kind < 0.7:
            return [f"t = t + fields(&mut box, {self.amount()}, i)"]
        if kind < 0.74:
            return [f"map.insert(i % 4, {self.amount()})"]
        if kind < 0.78:
            return [f"list[i % 3] = {self.amount()}"]
        if kind < 0.82:
            return [f"box.{self.pick('ab')} = {self.amount()}"]
        if kind < 0.86 and self.closure:
            return [f"t = t + look(i, {self.amount()})"]
        if kind < 0.9:
            # A new amount between two looks at the same variable.
            name, looks = self.pick(self.names), lambda: f"t = t + eur({name})"
            other = self.pick(self.names)
            late = [f"if i == {self.pick([47, 90])} {{", f"{other} = dollars", "}"] if self.chance(0.4) else []
            return [looks(), f"{name} = {other} {self.pick('+-')} {other}", looks(), *late]
        if depth > 1:
            return ["t = t + 1d"]
        self.count += 1
        if kind < 0.95:
            when = self.pick(["== 47", "== 90", "< 0", ">= 95", "% 9 == 4"])
            late = [f"{self.pick(self.names)} = {self.pick(['dollars', 'dollars + dollars', 'u'])}"] if self.chance(0.25) else []
            return [f"if i {when} {{", *self.statement(depth + 1), *late, "}"]
        name = f"x{self.count}{LONG if self.chance(0.4) else ''}"
        type = self.pick(["money", "money", "money[EUR]"])
        made = [f"mut {name}: {type} := {self.amount()}", f"t = t + {self.pick(['eur', 'whole'])}({name})"]
        if self.chance(0.4):
            made += [f"{name} = {self.pick(self.names)} + {self.pick(self.names)}", f"t = t + {self.pick(['eur', 'whole'])}({name})"]
        return [f"if i % {self.pick([2, 3])} == {self.pick([0, 1])} {{", *made, f"{self.pick(self.names)} = {name}", "}"]

    def program(self):
        first = lambda: f"money({self.pick(WIDE) if self.chance(0.1) else f'{self.rng.randint(1, 9)}d'}, \"EUR\")"
        lines = ["mut t := 0d", 'euro := money(1d, "EUR")', 'dollars := money(3d, "USD")']
        for name in self.names:
            lines.append(f"mut {name}: money := {'dollars' if self.chance(0.08) else first()}")
        lines += [
            'mut e: money[EUR] := money(2d, "EUR")',
            'mut u: money[USD] := money(2d, "USD")',
            'mut box := Box(a: money(1d, "EUR"), b: money(1d, "EUR"), n: 0)',
            "mut list: [money] := [euro, euro + euro, euro]",
            "mut map: Map[int, money] := {}",
        ]
        if self.closure:
            kept = self.pick([*self.names, "dollars", "dollars", "euro"])
            late = self.pick(["eur(kept)", "usd(kept)", "eur(m)", "usd(m)", "amount(kept + m)"])
            always = self.pick(["amount(kept)", "amount(m)", "whole(kept) + whole(m)"])
            lines += [f"kept: money := {kept}", "look := fn(i: int, m: money) -> decimal {", f"if i == {self.rng.randrange(120)} {{", f"return {late}", "}", f"return {always}", "}"]
        for name in self.names:
            if self.chance(0.25):
                lines.append(f"t = t + {self.pick([f'seen(&{name})', f'add_to(&mut {name}, {name} - {name})'])}")
        body = [line for _ in range(self.rng.randint(3, 8)) for line in self.statement()]
        for name in self.names:
            if self.chance(0.4):
                # What is looked for in it is not one currency.
                body += ["if i < 0 {", f"t = t + usd({name})", "}"]
        for name in [*self.names, "e", "box.a", "box.b"]:
            body += [f"if abs(amount({name})) > {self.pick(['1000000d', '2000000000000000d'])} {{", f"{name} = euro", "}"]
        shown = 'echo("' + " ".join(f"{{{name}}}" for name in ["t", *self.names, "e", "box", "list", "map"]) + '")'
        lines += ["for i in 0..120 {", *body, "if i % 40 == 7 {", shown, "}", "}", shown]
        return FUNCTIONS + fuzz_typed.layout(["main {", *lines, "}"])


if __name__ == "__main__":
    fuzz_typed.Maker = Maker
    sys.exit(fuzz_typed.main())
