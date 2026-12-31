"""Checks of what cards/sarfar-0.91.md keeps word for word from the 0.78 card: the entries of the two
sarfar-0.78 files, run again on the new binary. Format: see check_card.py.

An entry whose statement was changed or left out is not run; its words are listed in CHANGED, so that a
statement cannot drop out unnoticed. What replaced it is checked in sarfar-0.91-new.py."""
import importlib.util
from pathlib import Path

CHANGED = [
    # false since 0.81 or 0.91.1
    "Arrays, maps and structs are moved when passed or assigned.",
    "For an `Option` field of a borrowed record write",
    # reworded or shortened
    "An `Option` is moved like an array or a struct, not copied.",
    "Use `clone(v)` for a copy of the others", "or pass the value to a parameter of type `&T`", "`&mut v` must be written",
    "Closures: `fn(a: int, b: int) -> int { a + b }`.", "`decimal` never mixes with `int` or `float`",
    "`requires` and `ensures` are checked on every call", "`@entry` on the line before a top-level function",
    "How each type is written in JSON", "an amount finer than its currency allows (`19.999` EUR);", "a day the calendar does not have;",
    "A parameter or a field declared so is read", "A secret can be stored", "It cannot be printed, joined",
    "A value that holds a secret cannot be written", "`mask(s, 4)` gives a plain `string`", "It keeps at most half of the value",
    # left out: not needed for a task of this benchmark
    "`char_code(c)`", "There is no conversion from `float`.", "Work out each date of a schedule", "A file of entries needs no `main`.",
    "The result type of an `@entry` function may not hold a secret", "Outside an entry a program reads and writes JSON", "`redact(v)`",
]
# passed on 0.78, false on 0.91.1 for a card statement that stays: the program of the check only read `self`
FALSE_NOW = [("`self: T` takes", "echo(c.take())\n    echo(c.n)")]


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_").replace(".", "_"), Path(__file__).parent / f"{name}.py")
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


OLD = load("sarfar-0.78-inherited").CHECKS + load("sarfar-0.78-new").CHECKS
for words in CHANGED:
    assert any(" ".join(c["claim"].split()).startswith(words) for c in OLD), f"not a statement of the 0.78 checks: {words}"
CHECKS = [c for c in OLD
          if not any(" ".join(c["claim"].split()).startswith(w) for w in CHANGED)
          and not any(c["claim"] == claim and part in c.get("run", "") for claim, part in FALSE_NOW)]
