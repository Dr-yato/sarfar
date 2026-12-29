#!/usr/bin/env python3
"""Change the programs of the repository, and compare two `sarfar` binaries on
what comes out.

Usage:
    python3 scripts/mutate_programs.py OLD_BINARY NEW_BINARY [--changes N]
        [--from TEXT] [the options of scripts/fuzz_typed.py]

The three generators make what their authors thought of. This starts from
programs that people and models wrote for other reasons (v0.93): the examples,
the benchmarks, the programs inside the tests of the compiler, those of the
documentation, and the solutions of the accounting tasks under
bench/accounting, each with a `main` that calls it with a case of its task. As
they are, most of their code runs once or twice, and never as compiled code.

One program gets a few changes, one after another, and each is kept only when
both binaries still check the program:

- `main`, or some statements, go in a loop that turns often enough to be
  compiled, and what a loop reads is printed or added to a text that grows;
- an expression gets a name first, goes through a function, a closure, a struct,
  an array, a tuple, a map, an `if`, a `match`, or an `Option`, or is worked
  out twice;
- a value becomes an equal one: `1.50d` is `(1.50d + 0.00d)`, or a constant;
  now and then it becomes another one, at a tie or at the edge of what a
  register holds, and a rounding another rounding;
- a variable becomes a field of a struct, an element, or an entry of a map;
- a `for` is written as a `while`; a call is replaced by the function's body;
- a loan is put between a variable and those who read it, and a name is used
  again in an inner block.

What the program means may change with that: both binaries run the same text.
How it is run, compared, and made smaller is as in fuzz_typed.py: with an audit
log, plain, and at step, memory, and recursion limits.
"""

import argparse
import importlib.util
import random
import re
import shutil
import subprocess
import sys
import tempfile
import threading
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

# The modules of the accounting tasks are imported from the tree.
sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare_runs  # noqa: E402
import fuzz_typed  # noqa: E402

ROOT = compare_runs.ROOT
HELPERS = {
    "Held_": "struct Held_[T] {\n    value: T\n}",
    "Pair_": "struct Pair_[A, B] {\n    left: A,\n    held: Held_[B]\n}",
    "same_": "same_[T](x: T) -> T {\n    return x\n}",
    "lent_": "lent_[T](x: &T) -> T {\n    return clone(x)\n}",
    "size_": "size_(x: &string) -> string {\n    return \"{len(x)};\"\n}",
    "set_": "set_[T](x: &mut T, to: T) -> T {\n    before := clone(x)\n    x = to\n    return before\n}",
}
# A program that asks the host for something is left out.
ASKS = re.compile(r"\b(?:read_file|write_file|read_line|read_input|env|env_secret|args|db_\w+|import|approve\w*)\b\s*[(\"]|^\s*import\b", re.M)
STRING = re.compile(r'"(?:[^"\\]|\\.)*"')
TOKEN = re.compile(r'"(?:[^"\\]|\\.)*"|\d+(?:\.\d+)?(?:e-?\d+)?d?|\w+|:=|\.\.=|[=!<>]=|&&|\|\||\.\.|\S')
# What a program may take as it is, and changed.
FIRST_STEPS, STEPS = 12_000, 500_000
TURNS = [3, 3, 7, 45, 45, 60, 90]
ROUNDINGS = ["HalfUp", "HalfEven", "HalfDown", "Up", "Down", "Floor", "Ceiling"]
EDGES = {
    "int": ["0", "1", "-1", "2", "3", "7", "100", "4611686018427387903", "4611686018427387904", "-9223372036854775807"],
    "dec": [
        "0d", "0.00d", "1d", "-1d", "0.5d", "2.5d", "0.005d", "0.125d", "0.015d", "288230376151711743d", "288230376151711744d",
        "-2882303761517117.44d", "0.000000000000000001d", "99999999999999999999999d", "1.000000000000000000d", "1441151880758558.72d",
    ],
}  # fmt: skip


# ---------------------------------------------------------------- the corpus


def accounting():
    """(label, program) of each solution of an accounting task, with a `main`
    that calls it, for every case of the task that is small."""
    here = ROOT / "bench" / "accounting"
    spec = importlib.util.spec_from_file_location("harness", here / "harness.py")
    harness = importlib.util.module_from_spec(spec)
    sys.path.insert(0, str(here))
    spec.loader.exec_module(harness)
    drivers = {}
    for path in sorted((here / "tasks").iterdir()):
        try:
            cases = harness.json.loads((path / "cases.json").read_text(encoding="utf-8"))
            inputs = [case["input"] for part in cases.values() for case in part]
            texts = [harness.sfr_driver(path.name, given).split("\n", 2)[2] for given in inputs[:40]]
        except Exception:  # noqa: BLE001 - a task that is called with JSON has no such driver
            continue
        drivers[path.name] = [t for t in texts if len(t) < 6000][:12]
    found = []
    paths = sorted((here / "tasks").glob("*/ref.sfr")) + sorted((here / "results").glob("*/code/*.sfr"))
    for path in paths:
        task = path.parent.name if path.name == "ref.sfr" else path.name.split("-sarfar")[0]
        for i, driver in enumerate(drivers.get(task, [])):
            found.append((f"{path.relative_to(ROOT).as_posix()}#{i}", path, driver))
    return found


def corpus(checker, pool, wanted):
    """[(label, text)] of the programs that check, run without a grant, and
    are one file."""
    found, seen = [], set()

    def add(label, text):
        if text not in seen and re.search(r"^main \{", text, re.M) and not ASKS.search(STRING.sub('""', text)):
            seen.add(text)
            found.append((label, text))

    for program in compare_runs.repository(wanted):
        add(program.label, program.source)
    for made in (compare_runs.embedded, compare_runs.documented):
        for program in made(checker, pool, False, wanted):
            if len(program.files) == 1:
                add(program.label, program.files[program.main])
    texts, solved = {}, []
    for label, path, driver in accounting():
        if wanted(label):
            if path not in texts:
                texts[path] = path.read_text(encoding="utf-8")
            if not re.search(r"^main \{", texts[path], re.M):
                solved.append((label, texts[path].rstrip() + "\n\n" + driver))
    return found, solved


# ---------------------------------------------------------------- text


def bare(line):
    """The line without its texts and its comment."""
    return re.sub(r"//.*", "", STRING.sub('""', line))


def depth_of(line):
    line = bare(line)
    return sum(map(line.count, "{([")) - sum(map(line.count, "})]"))


def statement_end(lines, at):
    """The last line of the statement that begins at `at`, or None."""
    depth = 0
    for i in range(at, len(lines)):
        depth += depth_of(lines[i])
        if depth < 0:
            return None
        if depth == 0:
            return i
    return None


def block_end(lines, at):
    """Where the block that line `at` is in ends: the line of its brace."""
    depth = 0
    for i in range(at, len(lines)):
        for c in bare(lines[i]):
            depth += (c in "{([") - (c in "})]")
            if depth < 0:
                return i
    return len(lines)


def in_strings(line, change):
    """`change` on the code of the line, and on what texts show in braces."""

    def shown(match):
        return re.sub(r"(?<!\\)\{([^{}]*)\}", lambda m: "{" + change(m[1]) + "}", match[0])

    out, at = [], 0
    for match in STRING.finditer(line):
        out += [change(line[at : match.start()]), shown(match)]
        at = match.end()
    return "".join(out) + change(line[at:])


def renamed(line, name, to):
    """The variable `name` replaced where it is read or written, and not where
    a field or a parameter has the same name."""
    return in_strings(line, lambda code: re.sub(rf"(?<![\w.]){name}(?!\w)(?!\s*:(?!=))(?!\s*\()", lambda _: to, code))


def spans(line):
    """(start, end) of the expressions that can be seen in one line: what a
    variable gets, arguments, values of fields, elements, conditions, and
    literals."""
    found, stack = [], []
    marks = [(m.start(), m.end(), m[0]) for m in TOKEN.finditer(line)]
    text = "".join(m[2] for m in marks)
    if "//" in bare(line) or "/*" in text or "(*" in text:
        return []
    head = re.match(r"\s*(?:mut )?[\w.\[\]% ]+(?:: [^=]+?)? :?= |\s*return |\s*(?:\} else )?if |\s*while ", line)
    if head:
        end = len(line) - 2 if line.endswith(" {") else len(line)
        if end > head.end() and depth_of(line[head.end() : end]) == 0:
            found.append((head.end(), end))
    for i, (start, end, token) in enumerate(marks):
        if token in "([{" and len(token) == 1:
            stack.append((token, end))
        elif token in (")", "]", "}") and stack:
            opened, begin = stack.pop()
            if opened != "{":
                found.append((begin, start))
        elif token == "," and stack:
            opened, begin = stack.pop()
            if opened != "{":
                found.append((begin, start))
            stack.append((opened, end))
        elif token[0].isdigit() or token[0] == '"' or token in ("true", "false"):
            found.append((start, end))
    whole = []
    for start, end in found:
        while start < end and line[start] == " ":
            start += 1
        named = re.match(r"\w+: ", line[start:end])
        if named:
            start += named.end()
        part = line[start:end].rstrip()
        if part and not re.match(r"&|fn\(|mut |_$", part) and depth_of(part) == 0 and not re.search(r"\w: \w", bare(part).split("(")[0]):
            whole.append((start, start + len(part)))
    return sorted(set(whole))


LET = re.compile(r"\s*(mut )?(\w+)(: [^=]+?)? := (.+)$")
FOR_RANGE = re.compile(r"\s*for (\w+) in ([^{]+?)\.\.(=?)([^{]+) \{$")
FOR_EACH = re.compile(r"\s*for (?:(\w+), )?(\w+) in (&?)([\w.]+) \{$")
FUNCTION = re.compile(r"(?:pub )?(\w+)\(([^()]*(?:\([^()]*\)[^()]*)*)\)(?: -> (.+?))? \{$")


class Changer:
    """The changes of one program."""

    def __init__(self, rng, text):
        self.rng, self.lines, self.names = rng, text.rstrip("\n").split("\n"), 0

    def fresh(self, stem):
        self.names += 1
        name = f"{stem}{self.names}_"
        return self.fresh(stem) if any(name in line for line in self.lines) else name

    def pick(self, options):
        return self.rng.choice(options)

    def main(self):
        """The lines of `main`, first and last without its braces."""
        at = next(i for i, line in enumerate(self.lines) if line.startswith("main {"))
        return at + 1, statement_end(self.lines, at)

    def bodies(self):
        """The lines that are statements: in `main`, functions, and methods."""
        found, i = [], 0
        while i < len(self.lines):
            line = self.lines[i]
            if line.startswith("main {") and line != "main {}" or FUNCTION.match(line.strip()) and not line.strip().startswith(("if ", "while ", "for ")):
                end = statement_end(self.lines, i)
                if end and end > i:
                    found += range(i + 1, end)
                    i = end
            i += 1
        return found

    def starts(self):
        """Where statements begin that end in a line of their own."""
        found, until = [], -1
        for i in self.bodies():
            if i <= until and depth_of(self.lines[until]) >= 0:
                continue
            line = self.lines[i].strip()
            end = statement_end(self.lines, i)
            if end is None or not line or line.startswith(("}", "//", "else", ")", "]", "(*", "requires", "ensures")):
                continue
            if re.match(r"(?:[A-Z_\d-]|\"|true|false).* \{$", line) and ":=" not in line:
                continue  # an arm of a `match`
            if end > i and re.match(r"(?:mut )?\w.*[\[(]$", line):
                until = end  # an expression over several lines
            found.append((i, end))
        return found

    def place(self, code):
        return re.fullmatch(r"[a-z]\w*(?:\.\w+|\[\w+\])*", code) is not None

    # ------------------------------------------------ changes

    def loop_main(self):
        first, last = self.main()
        name = self.fresh("t")
        self.lines[last:last] = ["}"]
        self.lines[first:first] = [f"for {name} in 0..{self.pick(TURNS)} {{"]

    def loop_statements(self):
        found = self.starts()
        at = self.rng.randrange(len(found))
        start, end = found[at]
        name = self.fresh("t")
        head = f"for {name} in 0..{self.pick(TURNS)} {{"
        let = LET.match(self.lines[start])
        if let and self.rng.random() < 0.7:
            if let[1]:
                rest = self.lines[start : end + 1]
            else:
                rest = [self.lines[start].replace(f"{let[2]}", f"mut {let[2]}", 1), *self.lines[start + 1 : end + 1]]
            again = [f"{let[2]} = {let[4]}", *self.lines[start + 1 : end + 1]]
            self.lines[start : end + 1] = [*rest, head, *again, "}"]
            return
        for more_start, more_end in found[at + 1 : at + self.rng.randint(1, 4)]:
            if more_start == end + 1 and not LET.match(self.lines[more_start]):
                end = more_end
        self.lines[start : end + 1] = [head, *self.lines[start : end + 1], "}"]

    def one_span(self, most=None):
        """A line in a body with an expression in it."""
        for _ in range(20):
            at = self.pick(self.bodies())
            found = spans(self.lines[at])
            if most:
                found = [(a, b) for a, b in found if b - a <= most]
            if found:
                start, end = self.pick(found)
                return at, start, end, self.lines[at][start:end]
        raise ValueError("no expression")

    def through(self):
        """An expression goes a longer way to where it is used."""
        at, start, end, code = self.one_span(160)
        again = code if len(code) < 60 else None
        ways = [f"same_({code})", f"Held_(value: {code}).value", f"[{code}][0]", f"({code}, 0).0", f"(fn() {{ {code} }})()", f"clone({code})", f"Pair_(left: 1, held: Held_(value: {code})).held.value", f"clone(Held_(value: {code}).value)", f"clone([{code}][0])"]
        if again:
            ways += [
                f"(if true {{ {code} }} else {{ {code} }})", f"{{1: {code}}}.get(1).unwrap_or({code})", f"({code}, {code}).1",
                f"Option.Some(value: {code}).unwrap_or({code})", f"(if {self.flag(at)} {{ {code} }} else {{ {code} }})", f"[{code}, {code}][len(\"a\")]",
            ]  # fmt: skip
        if self.place(code):
            ways += [f"lent_(&{code})"] * 3
        self.lines[at] = self.lines[at][:start] + self.pick(ways) + self.lines[at][end:]

    def changed_beside(self):
        """A variable is read, and changed by a call in the next part of the same
        value."""
        lets = [(a, b, LET.match(self.lines[a])) for a, b in self.starts()]
        start, end, let = self.pick([x for x in lets if x[2] and x[2][1]])
        name, held = let[2], self.fresh("b")
        value = self.pick([f"Pair_(left: {name}, held: Held_(value: set_(&mut {name}, {let[4]})))", f"Pair_(left: {name}, held: Held_(value: len([set_(&mut {name}, {let[4]})])))", f"({name}, len([set_(&mut {name}, {let[4]})]))"])
        at = self.pick([i for i in range(end + 1, block_end(self.lines, start) + 1) if statement_end(self.lines, i) is not None or i == end + 1])
        self.lines[at:at] = [f"{held} := {value}", f'echo("{{{held}}}")']

    def written_between(self):
        """What an operand before it has read is changed before the value of an
        expression is there."""
        writes = [a for a, b in self.starts() if a == b and re.match(r"\s*[a-z]\w*(?:\.\w+|\[\w+\])* = ", self.lines[a])]
        write = self.pick(writes)
        for _ in range(30):
            at, start, end, code = self.one_span(100)
            if abs(at - write) < 25 and at != write and end > start:
                line = self.lines[at]
                inner = f"(if true {{\n{self.lines[write].strip()}\n{code}\n}} else {{ {code} }})"
                self.lines[at : at + 1] = (line[:start] + inner + line[end:]).split("\n")
                return

    def flag(self, at):
        """A condition that changes from turn to turn, where a loop counts."""
        for i in range(at - 1, max(at - 30, -1), -1):
            match = re.match(r"\s*for (\w+) in \S*\.\.", self.lines[i])
            if match:
                return f"{match[1]} % 2 == 0"
        return "1 > 2"

    def equal_value(self):
        """A literal becomes an expression that gives the same."""
        for _ in range(30):
            at, start, end, code = self.one_span(60)
            if re.fullmatch(r"-?\d+", code):
                ways = [f"({code} + 0)", f"({code} * 1)", f"to_int({code}d)", f"(0 - (0 - {code}))", f"min({code}, {code})"]
            elif re.fullmatch(r"-?[\d.]+d", code):
                places = len(code.rstrip("d").partition(".")[2])
                zero = "0." + "0" * places + "d" if places else "0d"
                ways = [f"({code} + {zero})", f"({code} * 1d)", f"round_to({code}, {places})", f"round_to({code}, {places}, Rounding.HalfEven)", f"abs({code})", f'parse_decimal("{code[:-1]}").unwrap_or(0d)', f"(-(-{code}))", f"mul({code}, 1d, {places}, Rounding.Up)", f"max({code}, {code})"]
            elif code.startswith("money(") and code.count("money(") == 1:
                ways = [f"({code} * 1)", f"abs({code})", f"mul({code}, 1.00d, Rounding.Down)", f"div({code}, 1, Rounding.Up)", f"({code} + {code} - {code})", f"(-(-{code}))", f"prorate({code}, 3, 3, Rounding.HalfUp)", f"sum([{code}])"]
            elif code.startswith('"') and "{" not in code:
                ways = [f'({code} + "")', f'("" + {code})', f"to_string({code})", f'join([{code}], "")']
            elif re.search(r" (?:[<>]=?|[!=]=|&&|\|\|) ", bare(code)) or code in ("true", "false"):
                ways = [f"(({code}) && true)", f"(!(!({code})))", f"(if {code} {{ true }} else {{ false }})", f"(false || ({code}))"]
            else:
                continue
            self.lines[at] = self.lines[at][:start] + self.pick(ways) + self.lines[at][end:]
            return

    def other_value(self):
        for _ in range(30):
            at, start, end, code = self.one_span(40)
            kind = "int" if re.fullmatch(r"-?\d+", code) else "dec" if re.fullmatch(r"-?[\d.]+d", code) else None
            if kind:
                self.lines[at] = self.lines[at][:start] + self.pick(EDGES[kind]) + self.lines[at][end:]
                return

    def other_values(self):
        """All over the program: numbers with more digits than a register has,
        numbers at a tie, and other roundings."""
        how = self.pick(["wide", "wide", "tie", "rounding", "rounding"])
        for at in self.bodies():
            if how == "rounding":
                for name in set(re.findall(r"Rounding\.\w+", self.lines[at])):
                    self.lines[at] = self.lines[at].replace(name, f"Rounding.{self.pick(ROUNDINGS)}")
                continue
            for start, end in reversed(spans(self.lines[at])):
                code = self.lines[at][start:end]
                if re.fullmatch(r"-?\d[\d.]*d", code) and self.rng.random() < 0.4:
                    whole, _, part = code[:-1].partition(".")
                    if how == "tie":
                        # As many places as before, for `money(d, code)`.
                        code = f"{whole}.{part[:-1]}5d" if part else f"{whole}d"
                    else:
                        more = self.pick(["9", "4611", "2882303761517", "99999999999999", "28823037615171174"])
                        code = f"{whole}{more}{'.' + part if part else ''}d"
                    self.lines[at] = self.lines[at][:start] + code + self.lines[at][end:]

    def as_constant(self):
        for _ in range(30):
            at, start, end, code = self.one_span(60)
            if re.fullmatch(r'-?[\d.]+d?|"[^"{]*"', code):
                name = self.fresh("C")
                self.lines[at] = self.lines[at][:start] + name + self.lines[at][end:]
                self.lines[0:0] = [f"const {name} := {code}", ""]
                return

    def named_first(self):
        """An expression in a statement gets a variable before it."""
        found = [(a, b) for a, b in self.starts() if not self.lines[a].strip().startswith(("while", "}"))]
        start, _ = self.pick(found)
        parts = spans(self.lines[start])
        if not parts:
            raise ValueError("no expression")
        a, b = self.pick(parts)
        name, code = self.fresh("h"), self.lines[start][a:b]
        use = self.pick([name, name, f"clone({name})"])
        self.lines[start] = self.lines[start][:a] + use + self.lines[start][b:]
        self.lines[start:start] = [f"{self.pick(['', 'mut '])}{name} := {code}"]

    def moved_in(self):
        """A variable lives in a struct, an array, or a map from now on."""
        lets = [(a, b, LET.match(self.lines[a])) for a, b in self.starts()]
        lets = [(a, b, m) for a, b, m in lets if m and m[2] != "_" and not m[4].startswith("&")]
        start, end, let = self.pick(lets)
        mutable, name, type, value = let[1], let[2], let[3], let[4]
        value = "\n".join([value, *self.lines[start + 1 : end + 1]])
        if type:
            # The type written goes on holding.
            first = self.fresh("w")
            head, value = [f"{first}{type} := {value}"], first
        else:
            head = []
        until = block_end(self.lines, start)
        held = self.fresh(name if name[0].islower() else "v")
        way = self.pick(["struct", "struct", "deep", "array", "tuple", "map"])
        made, use = {
            "struct": (f"Held_(value: {value})", f"{held}.value"),
            "deep": (f"Pair_(left: [1], held: Held_(value: {value}))", f"{held}.held.value"),
            "array": (f"[{value}]", f"{held}[0]"),
            "tuple": (f"({value}, 1)", f"{held}.0"),
            "map": (f"{{7: {value}}}", None),
        }[way]
        lines = []
        if way == "map":
            first = self.fresh("w")
            head += [f"{first} := {value}"]
            made, use = f"{{7: {first}}}", f"{held}.get(7).unwrap_or({first})"
            for line in self.lines[end + 1 : until]:
                written = re.match(rf"(\s*){name} = (.+)$", line)
                if written and depth_of(line) == 0:
                    lines.append(f"{held}.insert(7, {renamed(written[2], name, use)})")
                else:
                    lines.append(renamed(line, name, use))
            mutable = "mut " if any(f"{held}.insert" in line for line in lines) else ""
        else:
            lines = [renamed(line, name, use) for line in self.lines[end + 1 : until]]
        self.lines[start:until] = [*"\n".join([*head, f"{mutable or ''}{held} := {made}"]).split("\n"), *lines]

    def as_while(self):
        loops = [(i, FOR_RANGE.match(self.lines[i]), FOR_EACH.match(self.lines[i])) for i in self.bodies()]
        loops = [(i, r, e) for i, r, e in loops if r or e]
        at, range_, each = self.pick(loops)
        k, last = self.fresh("k"), self.fresh("n")
        if range_:
            name, low, closed, high = range_.groups()
            head = [f"{last} := {high}", f"mut {k} := {low} - 1", f"while {k} < {last}{'' if closed else ' - 1'} {{", f"{k} = {k} + 1", f"{name} := {k}"]
        else:
            index, name, lent, items = each.groups()
            item = f"&{items}[{k}]" if lent else self.pick([f"clone({items}[{k}])", f"&{items}[{k}]"])
            head = [f"mut {k} := -1", f"while {k} < len({items}) - 1 {{", f"{k} = {k} + 1", f"{name} := {item}"]
            if index:
                head.append(f"{index} := {k}")
        self.lines[at : at + 1] = head

    def lend(self):
        """Another name, lent, for some of those who read a variable."""
        lets = [(a, b, LET.match(self.lines[a])) for a, b in self.starts()]
        start, end, let = self.pick([x for x in lets if x[2] and x[2][2] != "_"])
        name, loan = let[2], self.fresh("l")
        until = min(block_end(self.lines, start), end + 1 + self.rng.randint(1, 12))
        # Nothing is written while it is lent.
        for i in range(end + 1, until):
            if re.search(rf"(?<![\w.]){name}(?:[.\[][^=]*)? = |&mut {name}\b", self.lines[i]):
                until = i
                break
        for i in range(end + 1, until):
            if self.rng.random() < 0.8:
                self.lines[i] = renamed(self.lines[i], name, self.pick([loan, loan, f"clone({loan})"]))
        self.lines[end + 1 : end + 1] = [f"{loan} := {'' if let[4].startswith('&') else '&'}{name}"]

    def shadow(self):
        """A name used again: in the same block, or in one inside it."""
        lets = [(a, b, LET.match(self.lines[a])) for a, b in self.starts()]
        start, end, let = self.pick([x for x in lets if x[2] and x[2][2] != "_"])
        name = let[2]
        until = block_end(self.lines, start)
        inside = [i for i in range(end + 1, until) if self.lines[i].endswith(" {") and re.match(r"\s*(?:for|while|if|\} else)", self.lines[i])]
        again = f"{self.pick(['', 'mut '])}{name} := {self.pick([name, f'clone({name})', f'clone({name})'])}"
        if inside and self.rng.random() < 0.7:
            at = self.pick(inside)
            self.lines[at + 1 : at + 1] = [again]
        else:
            self.lines[end + 1 : end + 1] = [again]

    def inline(self):
        """A call becomes the body of the function it calls."""
        functions = {}
        for i, line in enumerate(self.lines):
            match = FUNCTION.fullmatch(line)
            end = match and match[3] and statement_end(self.lines, i)
            if not end:
                continue
            body = [text.strip() for text in self.lines[i + 1 : end] if text.strip() and not text.strip().startswith("//")]
            if body and body[-1].startswith("return ") and sum(text.count("return ") for text in body) == 1:
                params = [p.split(": ", 1) for p in re.split(r", (?=\w+: )", match[2]) if p]
                functions[match[1]] = params, [*body[:-1], body[-1][7:]]
        calls = []
        for i in self.bodies():
            for match in re.finditer(r"(?<![\w.])(\w+)\(", STRING.sub(lambda m: '"' * len(m[0]), self.lines[i])):
                if match[1] in functions:
                    calls.append((i, match.start(), match.end(), match[1]))
        at, start, opened, name = self.pick(calls)
        line, depth, end, args, begin = self.lines[at], 1, opened, [], opened
        while depth:
            c = line[end]
            depth += (c in "([{") - (c in ")]}")
            if depth == 1 and c == "," or depth == 0:
                args.append(line[begin:end].strip())
                begin = end + 1
            end += 1
        params, body = functions[name]
        args = [a for a in args if a]
        if len(args) != len(params):
            raise ValueError("a text in an argument")
        sets, first = [], []
        for (param, type), arg in zip(params, args):
            held = self.fresh("a")
            first.append(f"{held} := {arg}" if type.startswith("&") else f"{held}: {type} := {arg}")
            sets.append(f"{param} := {held}")
        call = line[start:end]
        inner = "\n".join([*first, *sets, *body])
        self.lines[at : at + 1] = (line[:start] + f"(if true {{\n{inner}\n}} else {{ {call} }})" + line[end:]).split("\n")

    def shown(self):
        """What a statement made is printed, or added to a text that grows."""
        lets = [(a, b, LET.match(self.lines[a])) for a, b in self.starts()]
        start, end, let = self.pick([x for x in lets if x[2] and x[2][2] != "_"])
        name = let[2]
        loops = [i for i in range(start) if re.match(r"\s*(?:for|while) .*\{$", self.lines[i]) and (statement_end(self.lines, i) or 0) > end]
        if not loops or self.rng.random() < 0.4:
            self.lines[end + 1 : end + 1] = [f'echo("{{{name}}}")']
            return
        log, loop = self.fresh("log"), self.pick(loops)
        after = statement_end(self.lines, loop)
        if after is None:
            raise ValueError("a loop without an end")
        add = self.pick([f'"{{{name}}};"', f'to_string({name}) + ","', f'"{{{name}}}" + "-" + "{{{name}}}"', f"to_string({name}) + size_(&{log})"])
        self.lines[after + 1 : after + 1] = [self.pick([f"echo({log})", f"echo(len({log}))"])]
        self.lines[end + 1 : end + 1] = [f"{log} = {log} + {add}"]
        self.lines[loop:loop] = [f'mut {log} := ""']

    def left_early(self):
        loops = [(i, FOR_RANGE.match(self.lines[i])) for i in self.bodies()]
        at, loop = self.pick([x for x in loops if x[1]])
        end = statement_end(self.lines, at)
        way = self.pick([f"{loop[1]} % 5 == 3 {{\ncontinue", f"{loop[1]} == 57 {{\nbreak", f"{loop[1]} == 47 {{\ncontinue"])
        where = self.pick([at + 1, end])
        self.lines[where:where] = f"if {way}\n}}".split("\n")

    def swapped(self):
        """A variable gets its value through a loan that writes."""
        found = [(a, re.match(r"\s*([a-z]\w*(?:\.\w+|\[\w+\])*) = (.+)$", self.lines[a])) for a, b in self.starts() if a == b]
        at, match = self.pick([x for x in found if x[1]])
        name = self.fresh("o")
        self.lines[at : at + 1] = [f"{name} := {match[2]}", f"{self.fresh('p')} := set_(&mut {match[1]}, {name})"]

    CHANGES = [
        (loop_main, 3), (loop_statements, 4), (through, 6), (equal_value, 4), (other_value, 1.5), (other_values, 2), (as_constant, 1),
        (named_first, 3), (moved_in, 5), (as_while, 3), (lend, 3), (shadow, 2), (inline, 3), (shown, 4), (left_early, 1), (swapped, 2), (written_between, 2), (changed_beside, 2),
    ]  # fmt: skip


def with_helpers(text):
    """The declarations that a changed program uses, once."""
    need = [name for name in HELPERS if re.search(rf"\b{name}(?!\w)", text)]
    if "Pair_" in need and "Held_" not in need:
        need.append("Held_")
    return "\n\n".join([text.rstrip("\n"), *(HELPERS[name] for name in need)]) + "\n"


# ---------------------------------------------------------------- programs


class Maker:
    """Stands in for the generator of fuzz_typed.py."""

    programs, solved = [], []
    binaries, scratch, changes = [], None, 6
    lock = threading.Lock()
    kept, tried = Counter(), Counter()
    formatted = {}

    def __init__(self, seed):
        self.rng = random.Random(seed)

    def call(self, binary, text, *command):
        with tempfile.TemporaryDirectory(dir=self.scratch) as where:
            (Path(where) / "p.sfr").write_text(text, encoding="utf-8")
            return subprocess.run([binary, *command, "p.sfr"], cwd=where, stdin=subprocess.DEVNULL, capture_output=True, timeout=60)

    def checks(self, text):
        return all(self.call(binary, text, "check").returncode == 0 for binary in self.binaries)

    def base(self):
        for _ in range(60):
            label, text = self.rng.choice(self.solved if self.solved and (not self.programs or self.rng.random() < 0.4) else self.programs)
            with self.lock:
                known = self.formatted.get(label)
            if known is None:
                known = ""
                done = self.call(self.binaries[0], text, "run", "--max-steps", str(FIRST_STEPS), "--max-memory", "100000000")
                if done.returncode == 0 and self.checks(text):
                    shaped = self.call(self.binaries[0], text, "fmt")
                    known = shaped.stdout.decode() if shaped.returncode == 0 else ""
                with self.lock:
                    self.formatted[label] = known
            if known:
                return label, known
        raise SystemExit("mutate_programs.py: no program to begin with")

    def program(self):
        label, text = self.base()
        turns = self.rng.random() < 0.7
        ways, weights = zip(*Changer.CHANGES)
        wanted = self.rng.randint(1, self.changes)
        for step in range(4 * wanted):
            changer = Changer(self.rng, text)
            # A loop first, mostly: what comes later is in it.
            way = Changer.loop_main if turns and step == 0 else self.rng.choices(ways, weights)[0]
            try:
                way(changer)
            except (IndexError, ValueError, StopIteration, TypeError):
                continue
            changed = fuzz_typed.layout("\n".join(changer.lines).split("\n"))
            ok = changed != text and len(changed) < 60_000 and self.checks(with_helpers(changed))
            with self.lock:
                self.tried[way.__name__] += 1
                self.kept[way.__name__] += ok
            if ok:
                text, wanted = changed, wanted - 1
                if wanted == 0:
                    break
        return f"// From {label}\n" + with_helpers(text)


def main():
    parser = argparse.ArgumentParser(add_help=False)
    parser.add_argument("--changes", type=int, default=8)
    parser.add_argument("--from", dest="only_from")
    parser.add_argument("--print", type=int, dest="shown")
    parser.add_argument("--seed", default="0")
    parser.add_argument("--jobs", type=int, default=2)
    own, rest = parser.parse_known_args()
    paths = [arg for arg in rest if not arg.startswith("-") and Path(arg).is_file()]
    if len(paths) < 2 or "-h" in rest or "--help" in rest:
        print(__doc__)
        return 2
    scratch = Path(tempfile.mkdtemp(prefix="sarfar-mutate-"))
    try:
        Maker.binaries = [str(Path(p).resolve()) for p in paths[:2]]
        Maker.scratch, Maker.changes = scratch, own.changes
        with ThreadPoolExecutor(own.jobs) as pool:
            checker = compare_runs.Checker(Maker.binaries[0], scratch)
            wanted = lambda label: own.only_from is None or own.only_from in label
            Maker.programs, Maker.solved = corpus(checker, pool, wanted)
        print(f"programs to begin with: {len(Maker.programs)}, and {len(Maker.solved)} calls of solutions", flush=True)
        if own.shown is not None:
            print(Maker(f"{own.seed}:{own.shown}").program())
            return 0
        fuzz_typed.Maker, fuzz_typed.Tester, fuzz_typed.STEPS = Maker, Tester, STEPS
        sys.argv = [sys.argv[0], *rest, "--seed", own.seed, "--jobs", str(own.jobs)]
        code = fuzz_typed.main()
        print("changes kept: " + ", ".join(f"{name} {Maker.kept[name]} of {n}" for name, n in Maker.tried.most_common()))
        return code
    finally:
        shutil.rmtree(scratch, ignore_errors=True)


class Tester(fuzz_typed.Tester):
    """A text that grows was copied for each part before v0.93: where the old
    binary does not end in time and the new one does, there is nothing to compare."""

    def pair(self, where, mode, count=True):
        if mode.name == "few calls, no limit":
            # A loop around a loop around a loop may take minutes.
            limit = fuzz_typed.Mode(mode.name, "run", ["--max-steps", str(STEPS)], env=mode.env)
            if b"SFR-E0064" in (self.run(self.old, where, limit).parts["stderr"] or b""):
                return self.run(self.old, where, limit), None, None
        old, end, differs = super().pair(where, mode, count)
        if differs and old.code is None:
            with self.lock:
                self.allowed["old one not in time"] += count
            return old, end, None
        return old, end, differs


if __name__ == "__main__":
    sys.exit(main())
