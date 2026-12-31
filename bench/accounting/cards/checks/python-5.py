"""Runs every code sample and every checked statement of cards/python-5.md on this Python:

  python3 -I cards/checks/python-5.py

1. Every ```python block is executed, each on its own; a line `print(...)   # X` must print X (words in
   brackets after it are a remark).
2. Every entry of CHECKS: (words of the card, code with asserts). The words must be in the card, whitespace
   aside. The code sees the names of the card's samples and `raises(error, text or function)`, which says
   whether exactly that kind of error is raised.
Prints one line per failure and a summary; exit code 1 on any failure."""
import contextlib, io, re, subprocess, sys
from pathlib import Path

CARD = Path(__file__).resolve().parent.parent / "python-5.md"

CHECKS = [
    ("Python 3.12.", "import sys; assert sys.version_info[:2] == (3, 12)"),
    # ---- basics
    ("`def square(n: int) -> int: return n * n`", "def square(n: int) -> int: return n * n\nassert square(7) == 49"),
    ("`sorted(xs, key=...)` (stable), `sum`, `enumerate`, `zip`, `range`, `all`, `any`.",
     "assert sorted([(1, 'b'), (0, 'z'), (1, 'a')], key=lambda t: t[0]) == [(0, 'z'), (1, 'b'), (1, 'a')]\nassert sum([1, 2]) == 3 and list(enumerate('a')) == [(0, 'a')] and list(zip([1], [2])) == [(1, 2)] and list(range(2)) == [0, 1] and all([1]) and any([0, 1])"),
    ('Errors: `raise ValueError("message")`; callers use `try` / `except ValueError`.', "try:\n    raise ValueError('m')\nexcept ValueError as e:\n    assert str(e) == 'm'"),
    ("`int` has arbitrary precision. `//` rounds toward negative infinity and `%` follows it (`-7 // 2 == -4`);", "assert 2 ** 100 == 1267650600228229401496703205376 and -7 // 2 == -4 and -7 % 2 == 1 and divmod(7, 2) == (3, 1)"),
    ("`%` of a `Decimal` takes the sign of the left side.", "assert Decimal(-7) % 2 == -1 and Decimal(7) % -2 == 1"),
    ("`ys = xs` is the same list, and a function that changes its argument changes the caller's. `list(xs)` copies the list, `copy.deepcopy(v)` everything in it.",
     "import copy\nxs = [[1]]\nys = xs\nys.append([2])\nassert len(xs) == 2\ndef f(v): v.append([3])\nf(xs)\nassert len(xs) == 3\nzs = list(xs)\nzs.append(0)\nassert len(xs) == 3\nzs[0].append(9)\nassert xs[0] == [1, 9]\nw = copy.deepcopy(xs)\nw[0].append(1)\nassert xs[0] == [1, 9]"),
    ("A `dict` keeps the order of insertion; `sorted(d)` gives its keys in order.", "d = {'z': 1, 'a': 2}\nassert list(d) == ['z', 'a'] and sorted(d) == ['a', 'z']"),
    ("Never use `float` for money: `0.1 + 0.2 != 0.3`.", "assert 0.1 + 0.2 != 0.3"),
    # ---- decimal
    ("`+ - *` are exact as long as the result fits the context precision (28 significant digits by default; raise it with `with localcontext() as ctx: ctx.prec = 50`). `/` rounds to the context precision.",
     "assert Decimal('1.1') * Decimal('1.1') == Decimal('1.21')\na = Decimal('1' * 28)\nassert a * 10 + 1 != Decimal('1' * 29)\nwith localcontext() as ctx:\n    ctx.prec = 50\n    assert a * 10 + 1 == Decimal('1' * 29)\n    assert len(str(Decimal(1) / 3)) == 52\nassert str(Decimal(1) / 3) == '0.' + '3' * 28"),
    ("`quantize(q, rounding=...)` rounds to the exponent of `q`.", "assert str(Decimal('12.3456').quantize(Decimal('0.001'), rounding=ROUND_DOWN)) == '12.345'"),
    ("Rounding modes: `ROUND_HALF_UP` (halves away from zero), `ROUND_HALF_EVEN` (banker's rounding, the default), `ROUND_HALF_DOWN`, `ROUND_DOWN` (toward zero), `ROUND_FLOOR`, `ROUND_CEILING`, `ROUND_UP` (away from zero).",
     "import decimal\nq = lambda v, r: str(Decimal(v).quantize(Decimal('1'), rounding=getattr(decimal, r)))\n"
     "for r, want in {'ROUND_HALF_UP': '3 -3 2', 'ROUND_HALF_EVEN': '2 -2 2', 'ROUND_HALF_DOWN': '2 -2 2', 'ROUND_DOWN': '2 -2 2', 'ROUND_FLOOR': '2 -3 2', 'ROUND_CEILING': '3 -2 3', 'ROUND_UP': '3 -3 3'}.items():\n    assert ' '.join(q(v, r) for v in ('2.5', '-2.5', '2.1')) == want, r\nassert str(Decimal('2.5').quantize(Decimal('1'))) == '2'"),
    ("A Decimal keeps its exponent: `Decimal(\"3.40\") * 3` is `Decimal('10.20')`. `str(d)` shows it.", "assert repr(Decimal('3.40') * 3) == \"Decimal('10.20')\" and str(Decimal('3.40')) == '3.40'"),
    ("`Decimal(int)` is exact; `int(d)` truncates toward zero. `d.as_tuple().exponent` gives the exponent. `abs`, `min`, `max`, `sum(xs, Decimal(0))` work.",
     "assert Decimal(10 ** 40) == 10 ** 40 and int(Decimal('-2.7')) == -2 and Decimal('1.250').as_tuple().exponent == -3\na, b = Decimal('-1.5'), Decimal('2')\nassert abs(a) == Decimal('1.5') and min(a, b) == a and max(a, b) == b and sum([a, b], Decimal(0)) == Decimal('0.5') and type(sum([], Decimal(0))) is Decimal"),
    ("Mixing `Decimal` with `float` raises `TypeError`; mixing with `int` is fine.", "assert raises(TypeError, 'Decimal(1) + 0.5') and Decimal(1) + 1 == 2"),
    ("Division by zero raises `ZeroDivisionError` (`decimal.InvalidOperation` for `Decimal(0) / 0`), and `quantize` raises `decimal.InvalidOperation` when the result has more digits than the context precision. None of them is a `ValueError`.",
     "for t in ('1 / 0', '1 // 0', 'Decimal(1) / 0'):\n    assert raises(ZeroDivisionError, t)\nassert raises(InvalidOperation, 'Decimal(0) / 0') and raises(InvalidOperation, 'Decimal(\"1e27\").quantize(CENT)')\nassert not issubclass(InvalidOperation, ValueError) and not issubclass(ZeroDivisionError, ValueError)"),
    # ---- money
    ("A rate or a percentage of an amount: `(m * rate).quantize(CENT, rounding=...)`, rounded once.", "assert str((Decimal('19.90') * Decimal('0.19')).quantize(CENT, rounding=ROUND_HALF_UP)) == '3.78'"),
    ("A fraction of an amount: `(m * part / whole).quantize(CENT, rounding=...)`, multiplied first, divided last, rounded once, and not a quotient computed first.",
     "assert (Decimal('1.62') * 7 / 12).quantize(CENT, rounding=ROUND_HALF_UP) == Decimal('0.95')          # 0.945\nassert (Decimal('1.62') * (Decimal(7) / 12)).quantize(CENT, rounding=ROUND_HALF_UP) == Decimal('0.94')"),
    ("Another currency: multiply by the rate (units of the new currency per unit of the old) or divide by it (units of the old per unit of the new), then `quantize` to the places of the new currency.",
     "assert (Decimal('10.00') * Decimal('162.55')).quantize(Decimal('1'), rounding=ROUND_HALF_UP) == 1626 and str((Decimal('10.00') / Decimal('1.0825')).quantize(CENT, rounding=ROUND_HALF_UP)) == '9.24'"),
    ("For equal parts, round each toward zero and give the left-over cents one each to the first parts, all to the first, or all to the last. In proportion to weights, with the largest-remainder method:",
     "for m in ('100.00', '-100.00', '0.05', '0.00', '-0.01'):\n    p = allocate(Decimal(m), [1, 1, 1])\n    assert sum(p) == Decimal(m) and max(p) - min(p) <= CENT\nassert [str(x) for x in allocate(Decimal('10.00'), [0, 1, 2])] == ['0.00', '3.33', '6.67']\nassert [str(x) for x in allocate(Decimal('-0.05'), [Decimal('1.5'), Decimal('1.5')])] == ['-0.03', '-0.02']"),
    # ---- dates
    ("`date(2026, 2, 30)` raises `ValueError`. Dates compare with `==`, `<`, `<=` and can be dict keys. `d.year`, `d.month`, `d.day`, `d.isoweekday()` (1 Monday to 7 Sunday), `monthrange(y, m)[1]` (days in the month), `calendar.isleap(y)`, `d.replace(day=1)`.",
     "import calendar\nassert raises(ValueError, 'date(2026, 2, 30)')\nd = date(2026, 12, 13)\nassert d == date(2026, 12, 13) and d < date(2026, 12, 14) and d <= d and {d: 1}[d] == 1 and (d.year, d.month, d.day) == (2026, 12, 13)\nassert d.isoweekday() == 7 and date(2026, 12, 14).isoweekday() == 1 and monthrange(2026, 2)[1] == 28 and calendar.isleap(2028) and not calendar.isleap(2026) and d.replace(day=1) == date(2026, 12, 1)"),
    ("The standard library adds no months or years: use a function like `add_months` (a year is 12 months).", "assert raises(TypeError, 'timedelta(months=1)') and add_months(date(2028, 2, 29), 12) == date(2029, 2, 28) and add_months(date(2026, 1, 31), -2) == date(2025, 11, 30)"),
    ("The whole months from `a` to a later `b` are the largest `n` with `add_months(a, n) <= b`.", "a = date(2026, 1, 31)\nassert add_months(a, 1) <= date(2026, 2, 28) < add_months(a, 2)"),
    ("Interest days: actual days are `(b - a).days`. 30E/360 is `360 * (b.year - a.year) + 30 * (b.month - a.month) + min(b.day, 30) - min(a.day, 30)`; the 30/360 bond basis caps `b.day` at 30 only when `a.day` is 30 or 31. Then `m * days / 360`, rounded once.",
     "a, b = date(2026, 1, 15), date(2026, 3, 31)\nassert (b - a).days == 75\nassert 360 * (b.year - a.year) + 30 * (b.month - a.month) + min(b.day, 30) - min(a.day, 30) == 75\n# against the four day counts of SARFAR: cards/checks/across.py"),
    # ---- checks
    ("`__post_init__` runs whenever a value of the class is built, by a call or by `dataclasses.replace(loan, days=7)`, and raises the same `ValueError` for a value from the document as for one your code computed.", "import dataclasses\nloan = Loan('a', 3)\nassert dataclasses.replace(loan, days=7) == Loan('a', 7)\nassert raises(ValueError, lambda: Loan('a', 0)) and raises(ValueError, lambda: dataclasses.replace(loan, days=0))"),
    ("It does not run when a field is assigned (`loan.days = 0` is not checked; with `@dataclass(frozen=True)` an assignment raises `FrozenInstanceError`) or when a list in a field is changed.",
     "import dataclasses\nloan = Loan('a', 3)\nloan.days = 0\nassert loan.days == 0\n@dataclass(frozen=True)\nclass F:\n    xs: list\n    def __post_init__(self):\n        if len(self.xs) > 1: raise ValueError('len')\nf = F([1])\ndef put(): f.xs = []\nassert raises(dataclasses.FrozenInstanceError, put)\nf.xs.append(2)\nassert len(f.xs) == 2"),
    ("A dataclass does not check the types of its fields: `Loan(title=1, days=2.5)` is built. `Loan(**d)` raises `TypeError`, not `ValueError`, for an unknown or a missing field.",
     "assert Loan(title=1, days=2.5).days == 2.5\nassert raises(TypeError, lambda: Loan(**{'title': 'a', 'days': 1, 'x': 2})) and raises(TypeError, lambda: Loan(**{'title': 'a'}))"),
    ("A check runs where it is called: a request check before the computation, a result check on the value that is about to be returned. Several checks run in the order written, and the first that fails raises.",
     "assert plan(['a'], 2) == [Loan('a', 28)]\nassert raises(ValueError, lambda: plan([], 0)) and raises(CheckFailed, lambda: check_result([Loan('a', 28)] * 2, 1)) and raises(CheckFailed, lambda: check_result([Loan('a', 29)], 1))"),
    ("To refuse a request, raise `ValueError`. A check of the result that fails is an error of the program, not a refusal: it is a different exception (here `CheckFailed`)", "assert raises(ValueError, lambda: plan(['a', 'b'], 1)) and not issubclass(CheckFailed, ValueError)"),
    ("An `assert` raises `AssertionError`, which is not a `ValueError` either, and does nothing under `python -O`.",
     "import subprocess, sys\ndef f(): assert False\nassert raises(AssertionError, f)\nassert subprocess.run([sys.executable, '-O', '-c', 'assert False']).returncode == 0"),
    ("Your own functions and classes may have checks too.", "pass"),
    # ---- json
    ("`json.loads(text)` gives `dict`, `list`, `str`, `int`, `float`, `bool` and `None`. A number without a point or an exponent is an `int`.",
     "assert [type(v) for v in json.loads('[{}, [], \"a\", 1, 1.0, 1e2, true, null]')] == [dict, list, str, int, float, float, bool, type(None)]"),
    ("By default a number with one becomes a binary `float` (`0.1` and `1234567.89` are then not exact); with `parse_float=Decimal` it becomes a `Decimal` with every digit as written.",
     "a, b = json.loads('[0.1, 1234567.89]')\nassert Decimal(a) != Decimal('0.1') and Decimal(b) != Decimal('1234567.89')\nassert repr(json.loads('[0.10, 1234567.89, 1e2]', parse_float=Decimal)) == \"[Decimal('0.10'), Decimal('1234567.89'), Decimal('1E+2')]\""),
    ("`NaN` and `Infinity` in the text become a `float` all the same.", "assert [type(v) for v in json.loads('[NaN, Infinity]', parse_float=Decimal)] == [float, float]"),
    ("`json.loads` checks only that the text is JSON (it raises `json.JSONDecodeError`, a `ValueError`, when it is not).", "assert raises(json.JSONDecodeError, 'json.loads(\"{not json}\")') and issubclass(json.JSONDecodeError, ValueError)"),
    ("an unknown key stays in the dict unnoticed; a missing key is a `KeyError` when you read it (`d.get(k)` returns `None`); a key written twice keeps the last value (`object_pairs_hook=f` gives `f` every pair of an object as a list, and `f` returns what stands for the object); `null` is `None`; and a value of another type than you expect is passed on as it is (`\"2\"`, `2.0` or `True` where you expect an `int`; `isinstance(True, int)` is true); a string outside a fixed set of values is a string like any other.",
     "d = json.loads('{\"extra\": true, \"a\": 1, \"a\": 2, \"z\": null, \"s\": \"2\", \"f\": 2.0}')\nassert 'extra' in d and raises(KeyError, lambda: d['missing']) and d.get('missing') is None and d['a'] == 2 and d['z'] is None\nassert d['s'] == '2' and type(d['f']) is float and d['extra'] is True and isinstance(True, int)\nassert json.loads('{\"a\": 1, \"a\": 2}', object_pairs_hook=lambda pairs: pairs) == [('a', 1), ('a', 2)]"),
    ("Check all of it and raise `ValueError`: `KeyError`, `TypeError`, `IndexError` and `AttributeError` are not `ValueError`s.", "assert not any(issubclass(e, ValueError) for e in (KeyError, TypeError, IndexError, AttributeError))"),
    ("`Decimal(12)` and `Decimal(Decimal(\"12.5\"))` are built like `Decimal(\"12.5\")`. Check `type(v) is str` first. `Decimal(0.1)` built from a float is `0.1000000000000000055511151231257827…`.",
     "assert Decimal(12) == 12 and Decimal(Decimal('12.5')) == Decimal('12.5') and str(Decimal(0.1)).startswith('0.1000000000000000055511151231257827')"),
    ("`Decimal(\"abc\")` raises `decimal.InvalidOperation`, which is not a `ValueError`. `Decimal` also accepts `\"1e2\"` (`100`), `\"NaN\"`, `\"Infinity\"`, `\" 1\"`, `\"+1\"`, `\"01\"` and `\"1_000\"`: a regular expression keeps them out. Comparing a NaN with `<` raises `InvalidOperation`.",
     "assert raises(InvalidOperation, 'Decimal(\"abc\")') and not issubclass(InvalidOperation, ValueError)\nassert Decimal('1e2') == 100 and Decimal('NaN').is_nan() and Decimal('Infinity').is_infinite() and [Decimal(v) for v in (' 1', '+1', '01', '1_000')] == [1, 1, 1, 1000]\nfor v in ('1e2', 'NaN', 'Infinity', ' 1', '+1', '01', '1_000', '1\\n', '.5', '1.', '', '\\u0661', 'abc'):\n    assert raises(ValueError, lambda: read_decimal(v)), v\nassert raises(InvalidOperation, 'Decimal(\"NaN\") < 1')"),
    ("`Decimal(\"12.505\")` is accepted as it is: `d.as_tuple().exponent` gives the places (`-3`), and `d == d.quantize(Decimal(\"0.01\"))` is false for it and true for `Decimal(\"12.500\")`.",
     "d, e = Decimal('12.505'), Decimal('12.500')\nassert d.as_tuple().exponent == -3 and d != d.quantize(CENT) and e == e.quantize(CENT)"),
    ("`date.fromisoformat(\"2026-02-30\")` raises `ValueError`; it also accepts `\"20261215\"` and `\"2026-W01-1\"`, whose `isoformat()` is another text.",
     "assert raises(ValueError, 'date.fromisoformat(\"2026-02-30\")')\nfor v in ('20261215', '2026-W01-1'):\n    assert date.fromisoformat(v).isoformat() != v and raises(ValueError, lambda: read_date(v))\nassert read_date('2026-12-15') == date(2026, 12, 15)"),
    ("`json.dumps` writes `dict`, `list`, `str`, `int`, `float`, `bool` and `None`. It raises `TypeError` for a `Decimal`, a `date` or a dataclass instance:",
     "assert json.dumps({'a': [1, 'x', 1.5, True, None]}) == '{\"a\": [1, \"x\", 1.5, true, null]}'\nfor v in (Decimal('1.0'), date(2026, 1, 1), Loan('a', 1)):\n    assert raises(TypeError, lambda: json.dumps(v))"),
    ("write an amount as `str(d)` (after `quantize`, so that 5 euros is `\"5.00\"` and not `\"5\"`), a date as `d.isoformat()`, and a dataclass through `dataclasses.asdict(obj)` (then convert its values). Do not write an amount with `float(d)`.",
     "import dataclasses\nassert str(Decimal('5')) == '5' and str(Decimal('5').quantize(CENT)) == '5.00' and date(2026, 1, 5).isoformat() == '2026-01-05'\nassert dataclasses.asdict(Loan('a', Decimal(2))) == {'title': 'a', 'days': Decimal(2)} and json.dumps(float(Decimal('0.10'))) == '0.1'"),
    ("`str(d)` may use an exponent (`str(Decimal(\"1E+2\"))` is `\"1E+2\"`; `format(d, \"f\")` gives `\"100\"`), and there is a negative zero: `Decimal(\"-0.001\").quantize(CENT)` is `-0.00`, and adding `0` makes it `0.00`.",
     "assert str(Decimal('1E+2')) == '1E+2' and format(Decimal('1E+2'), 'f') == '100'\nz = Decimal('-0.001').quantize(CENT)\nassert str(z) == '-0.00' and str(z + 0) == '0.00' and z == 0"),
    ("is an ordinary `str`: keep it out of results and of error messages, or show its end only, `\"****\" + s[-4:]`.", "s = 'DE89370400440532013000'\nassert '****' + s[-4:] == '****3000'"),
]

# the document of the last sample: one good, and one change each
GOOD = {"number": '"R-1"', "issued": '"2026-03-01"', "article": '"A"', "quantity": "2", "amount": '"100.00"', "currency": '"EUR"', "tax_rate": '"0.19"', "delivered": '"2026-03-05"', "more": ""}
DOC = '{"number": %(number)s, "issued": %(issued)s, "lines": [{"article": %(article)s, "quantity": %(quantity)s, "net": {"amount": %(amount)s, "currency": %(currency)s}, "tax_rate": %(tax_rate)s, "delivered": %(delivered)s%(more)s}]}'
REFUSED = [("quantity", "0"), ("quantity", '"2"'), ("quantity", "2.0"), ("quantity", "true"), ("quantity", "null"), ("amount", "100.00"), ("amount", "100"),
           ("amount", '"100.005"'), ("amount", '"abc"'), ("amount", '"NaN"'), ("amount", '"1e2"'), ("amount", '" 1"'), ("amount", '"1_000"'), ("amount", "NaN"), ("currency", '"USD"'), ("tax_rate", "0.19"),
           ("issued", '"2026-02-30"'), ("issued", '"20260301"'), ("delivered", "3"), ("article", "7"), ("more", ', "colour": "red"'), ("more", ', "quantity": 3')]


def main():
    text = CARD.read_text()
    flat = " ".join(text.split())
    bad, names = 0, {}

    def fail(what, detail):
        nonlocal bad
        bad += 1
        print(f"FAIL {what}\n     {detail}")

    def raises(error, what):
        try:
            eval(what, names) if isinstance(what, str) else what()
        except BaseException as e:
            return isinstance(e, error)
        return False

    blocks = re.findall(r"```python\n(.*?)```", text, re.S)
    for i, block in enumerate(blocks, 1):
        here, out = {"__name__": f"block{i}"}, io.StringIO()
        sys.modules[f"block{i}"] = sys          # dataclasses look their module up
        try:
            with contextlib.redirect_stdout(out):
                exec(compile(block, f"block {i}", "exec"), here)
        except Exception as e:
            fail(f"code block {i} of the card", repr(e))
        want = [m.group(1) for m in re.finditer(r"^print\(.*\)\s+# (.*?)(?: \([^()]*\))?$", block, re.M)]
        printed = out.getvalue().splitlines()
        if len(re.findall(r"^print\(", block, re.M)) != len(want) or printed != want:
            fail(f"what code block {i} prints", f"{printed} is not {want}")
        names.update({k: v for k, v in here.items() if not k.startswith("__")})
    assert str(names["tax"]) == "5.10" and repr(names["total"]) == "Decimal('59.97')"

    from decimal import InvalidOperation
    names.update(InvalidOperation=InvalidOperation, raises=raises)
    for claim, code in CHECKS:
        if " ".join(claim.split()) not in flat:
            fail(claim[:90], "these words are not in the card")
            continue
        here = dict(names, __name__="block1")
        try:
            exec(code, here)
        except Exception as e:
            fail(claim[:90], repr(e))

    totals = names["invoice_totals"]
    if totals(DOC % GOOD) != '{"net": {"amount": "100.00", "currency": "EUR"}, "tax": {"amount": "19.00", "currency": "EUR"}, "last_delivery": "2026-03-05", "items": 1}':
        fail("the last sample on a good document", totals(DOC % GOOD))
    if '"last_delivery": null' not in totals(DOC % dict(GOOD, delivered="null")):
        fail("the last sample without a delivery", "")
    for k, v in REFUSED:
        if not raises(ValueError, lambda: totals(DOC % {**GOOD, k: v})):
            fail(f"the last sample with {k} = {v}", "not refused with a ValueError")
    for t in ("[]", "{}", "{", '{"number": "R", "issued": "2026-03-01", "lines": []}'):
        if not raises(ValueError, lambda: totals(t)):
            fail(f"the last sample on {t}", "not refused with a ValueError")
    print(f"{CARD.name} on Python {sys.version.split()[0]}: {len(blocks)} code blocks, {len(CHECKS)} statements, {len(REFUSED) + 6} documents, {bad} failed")
    return bad


if __name__ == "__main__":
    sys.exit(1 if main() else 0)
