Python 3.12. The standard library is available; nothing else is installed.

## Basics
- Functions with type hints: `def square(n: int) -> int: return n * n`.
- `@dataclass` classes from `dataclasses`; `list`, `dict`, `tuple`, comprehensions, `sorted(xs, key=...)` (stable), `sum`, `enumerate`, `zip`, `range`, `all`, `any`.
- Errors: `raise ValueError("message")`; callers use `try` / `except ValueError`.
- `int` has arbitrary precision. `//` rounds toward negative infinity and `%` follows it (`-7 // 2 == -4`); use `divmod`, or work with absolute values, when signs matter. `%` of a `Decimal` takes the sign of the left side.
- Lists, dicts and dataclass instances are passed and assigned by reference: `ys = xs` is the same list, and a function that changes its argument changes the caller's. `list(xs)` copies the list, `copy.deepcopy(v)` everything in it. A `dict` keeps the order of insertion; `sorted(d)` gives its keys in order.
- Never use `float` for money: `0.1 + 0.2 != 0.3`.

## decimal: exact base-10 numbers
```python
from decimal import Decimal, ROUND_HALF_UP, ROUND_HALF_EVEN, ROUND_DOWN, localcontext

price = Decimal("19.99")          # build from a string, never from a float
qty = 3
total = price * qty               # Decimal * int is fine: Decimal('59.97')
rate = Decimal("0.085")
tax = (total * rate).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)   # 5.10
print(Decimal("2.345").quantize(Decimal("0.01"), rounding=ROUND_HALF_UP))    # 2.35
print(Decimal("-2.345").quantize(Decimal("0.01"), rounding=ROUND_HALF_UP))   # -2.35 (away from zero)
print(Decimal("0.025").quantize(Decimal("0.01")))                              # 0.02 (default is ROUND_HALF_EVEN)
print(Decimal("1234.5").quantize(Decimal("1"), rounding=ROUND_HALF_UP))      # 1235
print(Decimal("1").scaleb(-2))    # 0.01 (a quantum for 2 places)
print(Decimal("10.20") == Decimal("10.2"))   # True (comparison is numeric)
print(Decimal("0.1") + Decimal("0.2") == Decimal("0.3"))   # True
```
- `+ - *` are exact as long as the result fits the context precision (28 significant digits by default; raise it with `with localcontext() as ctx: ctx.prec = 50`). `/` rounds to the context precision.
- `quantize(q, rounding=...)` rounds to the exponent of `q`. Rounding modes: `ROUND_HALF_UP` (halves away from zero), `ROUND_HALF_EVEN` (banker's rounding, the default), `ROUND_HALF_DOWN`, `ROUND_DOWN` (toward zero), `ROUND_FLOOR`, `ROUND_CEILING`, `ROUND_UP` (away from zero).
- A Decimal keeps its exponent: `Decimal("3.40") * 3` is `Decimal('10.20')`. `str(d)` shows it.
- `Decimal(int)` is exact; `int(d)` truncates toward zero. `d.as_tuple().exponent` gives the exponent. `abs`, `min`, `max`, `sum(xs, Decimal(0))` work.
- Mixing `Decimal` with `float` raises `TypeError`; mixing with `int` is fine.
- Division by zero raises `ZeroDivisionError` (`decimal.InvalidOperation` for `Decimal(0) / 0`), and `quantize` raises `decimal.InvalidOperation` when the result has more digits than the context precision. None of them is a `ValueError`.

## Amounts of money
- Python has no money type: track currencies and their minor units yourself (EUR, USD, GBP: 2 places; JPY: 0; KWD: 3). Adding a EUR amount to a USD amount is not an error unless you check it.
- A rate or a percentage of an amount: `(m * rate).quantize(CENT, rounding=...)`, rounded once. A fraction of an amount: `(m * part / whole).quantize(CENT, rounding=...)`, multiplied first, divided last, rounded once, and not a quotient computed first.
- Another currency: multiply by the rate (units of the new currency per unit of the old) or divide by it (units of the old per unit of the new), then `quantize` to the places of the new currency.
- There is no function that splits an amount into parts that add up to it. For equal parts, round each toward zero and give the left-over cents one each to the first parts, all to the first, or all to the last. In proportion to weights, with the largest-remainder method:
```python
from decimal import Decimal, ROUND_DOWN

CENT = Decimal("0.01")

def allocate(amount: Decimal, weights: list) -> list[Decimal]:
    whole = sum(weights)
    exact = [amount * w / whole for w in weights]
    parts = [x.quantize(CENT, rounding=ROUND_DOWN) for x in exact]
    left = int((amount - sum(parts)) / CENT)            # negative for a negative amount
    order = sorted(range(len(parts)), key=lambda i: abs(exact[i] - parts[i]), reverse=True)   # ties: the earlier part
    for i in order[:abs(left)]:
        parts[i] += CENT if left > 0 else -CENT
    return parts

print([str(p) for p in allocate(Decimal("100.00"), [1, 1, 1])])    # ['33.34', '33.33', '33.33']
```

## Dates
```python
from calendar import monthrange
from datetime import date, timedelta

def add_months(d: date, n: int) -> date:      # the last day when the month is too short
    y, m = divmod(d.year * 12 + d.month - 1 + n, 12)
    return date(y, m + 1, min(d.day, monthrange(y, m + 1)[1]))

print(add_months(date(2026, 1, 31), 1))       # 2026-02-28
print(date(2026, 12, 15) + timedelta(days=30))              # 2027-01-14
print((date(2026, 3, 1) - date(2026, 2, 1)).days)           # 28
```
- `date(2026, 2, 30)` raises `ValueError`. Dates compare with `==`, `<`, `<=` and can be dict keys. `d.year`, `d.month`, `d.day`, `d.isoweekday()` (1 Monday to 7 Sunday), `monthrange(y, m)[1]` (days in the month), `calendar.isleap(y)`, `d.replace(day=1)`.
- The standard library adds no months or years: use a function like `add_months` (a year is 12 months). The whole months from `a` to a later `b` are the largest `n` with `add_months(a, n) <= b`.
- Interest days: actual days are `(b - a).days`. 30E/360 is `360 * (b.year - a.year) + 30 * (b.month - a.month) + min(b.day, 30) - min(a.day, 30)`; the 30/360 bond basis caps `b.day` at 30 only when `a.day` is 30 or 31. Then `m * days / 360`, rounded once.

## Checks: rules in given declarations
```python
from dataclasses import dataclass, replace

@dataclass
class Loan:
    title: str
    days: int

    def __post_init__(self):
        if not self.days > 0:
            raise ValueError("days > 0 does not hold")

class CheckFailed(Exception):
    pass

def check_request(titles: list[str], limit: int) -> None:
    if not limit > 0:
        raise ValueError("limit > 0 does not hold")

def check_result(result: list[Loan], limit: int) -> None:
    if not len(result) <= limit:
        raise CheckFailed("len(result) <= limit does not hold")
    if not all(l.days <= 28 for l in result):
        raise CheckFailed("every days <= 28 does not hold")

def plan(titles: list[str], limit: int) -> list[Loan]:
    check_request(titles, limit)
    if len(titles) > limit:
        raise ValueError(f"more than {limit} titles")
    result = [Loan(title=t, days=28) for t in titles]
    check_result(result, limit)
    return result
```
- `__post_init__` runs whenever a value of the class is built, by a call or by `dataclasses.replace(loan, days=7)`, and raises the same `ValueError` for a value from the document as for one your code computed. It does not run when a field is assigned (`loan.days = 0` is not checked; with `@dataclass(frozen=True)` an assignment raises `FrozenInstanceError`) or when a list in a field is changed.
- A dataclass does not check the types of its fields: `Loan(title=1, days=2.5)` is built. `Loan(**d)` raises `TypeError`, not `ValueError`, for an unknown or a missing field.
- A check runs where it is called: a request check before the computation, a result check on the value that is about to be returned. Several checks run in the order written, and the first that fails raises.
- To refuse a request, raise `ValueError`. A check of the result that fails is an error of the program, not a refusal: it is a different exception (here `CheckFailed`) and is not caught or turned into a `ValueError`. An `assert` raises `AssertionError`, which is not a `ValueError` either, and does nothing under `python -O`.
- Keep given checks and their calls exactly as they are. Your own functions and classes may have checks too.

## json: reading and writing documents
```python
import json, re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")

@dataclass
class Line:
    article: str
    quantity: int
    net: Decimal                 # EUR
    tax_rate: Decimal            # "0.19" in the document
    delivered: date | None       # null or left out in the document: None

    def __post_init__(self):
        if not self.quantity > 0:
            raise ValueError("quantity > 0 does not hold")

def unique(pairs):               # refuses a key written twice
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a key is written twice")
    return d

def fields(v, required, optional=()):      # an object with these keys and no others
    if type(v) is not dict:
        raise ValueError(f"expected an object, found {v!r}")
    for k in v:
        if k not in required and k not in optional:
            raise ValueError(f"unknown field {k}")
    for k in required:
        if k not in v:
            raise ValueError(f"missing field {k}")
    return v

def typed(v, kind):              # `type` and not `isinstance`: True is an int for `isinstance`
    if type(v) is not kind:
        raise ValueError(f"expected {kind.__name__}, found {v!r}")
    return v

def read_decimal(v, places=18):  # a string such as "19.99"; a JSON number is refused
    if not re.fullmatch(r"-?(0|[1-9][0-9]*)(\.[0-9]{1,%d}0*)?" % places, typed(v, str)):
        raise ValueError(f"not a decimal with at most {places} places: {v}")
    return Decimal(v)

def read_eur(v):                 # {"amount": "19.99", "currency": "EUR"}
    fields(v, ("amount", "currency"))
    if v["currency"] != "EUR":
        raise ValueError("expected an amount in EUR")
    return read_decimal(v["amount"], 2)

def read_date(v):                # exactly YYYY-MM-DD
    d = date.fromisoformat(typed(v, str))
    if d.isoformat() != v:
        raise ValueError(f"not YYYY-MM-DD: {v}")
    return d

def read_line(v):
    fields(v, ("article", "quantity", "net", "tax_rate"), ("delivered",))
    delivered = v.get("delivered")
    return Line(typed(v["article"], str), typed(v["quantity"], int), read_eur(v["net"]),
                read_decimal(v["tax_rate"]), None if delivered is None else read_date(delivered))

def write_eur(d):
    return {"amount": str(d.quantize(CENT)), "currency": "EUR"}

def invoice_totals(text: str) -> str:
    doc = fields(json.loads(text, object_pairs_hook=unique, parse_float=Decimal), ("number", "issued", "lines"))
    number, issued = typed(doc["number"], str), read_date(doc["issued"])
    lines = [read_line(v) for v in typed(doc["lines"], list)]
    if not lines:
        raise ValueError(f"invoice {number} has no lines")
    net = sum((l.net for l in lines), Decimal(0))
    tax = sum(((l.net * l.tax_rate).quantize(CENT, rounding=ROUND_HALF_UP) for l in lines), Decimal(0))
    last = max((l.delivered for l in lines if l.delivered is not None), default=None)
    return json.dumps({"net": write_eur(net), "tax": write_eur(tax),
                       "last_delivery": None if last is None else last.isoformat(), "items": len(lines)})
```
- `json.loads(text)` gives `dict`, `list`, `str`, `int`, `float`, `bool` and `None`. A number without a point or an exponent is an `int`. By default a number with one becomes a binary `float` (`0.1` and `1234567.89` are then not exact); with `parse_float=Decimal` it becomes a `Decimal` with every digit as written. `NaN` and `Infinity` in the text become a `float` all the same.
- `json.loads` checks only that the text is JSON (it raises `json.JSONDecodeError`, a `ValueError`, when it is not). It knows nothing of your dataclasses: an unknown key stays in the dict unnoticed; a missing key is a `KeyError` when you read it (`d.get(k)` returns `None`); a key written twice keeps the last value (`object_pairs_hook=f` gives `f` every pair of an object as a list, and `f` returns what stands for the object); `null` is `None`; and a value of another type than you expect is passed on as it is (`"2"`, `2.0` or `True` where you expect an `int`; `isinstance(True, int)` is true); a string outside a fixed set of values is a string like any other. Check all of it and raise `ValueError`: `KeyError`, `TypeError`, `IndexError` and `AttributeError` are not `ValueError`s.
- A number where the document declares a string is not noticed by `Decimal(v)`: `Decimal(12)` and `Decimal(Decimal("12.5"))` are built like `Decimal("12.5")`. Check `type(v) is str` first. `Decimal(0.1)` built from a float is `0.1000000000000000055511151231257827…`.
- `Decimal("abc")` raises `decimal.InvalidOperation`, which is not a `ValueError`. `Decimal` also accepts `"1e2"` (`100`), `"NaN"`, `"Infinity"`, `" 1"`, `"+1"`, `"01"` and `"1_000"`: a regular expression keeps them out. Comparing a NaN with `<` raises `InvalidOperation`.
- `Decimal("12.505")` is accepted as it is: `d.as_tuple().exponent` gives the places (`-3`), and `d == d.quantize(Decimal("0.01"))` is false for it and true for `Decimal("12.500")`.
- `date.fromisoformat("2026-02-30")` raises `ValueError`; it also accepts `"20261215"` and `"2026-W01-1"`, whose `isoformat()` is another text.
- `json.dumps` writes `dict`, `list`, `str`, `int`, `float`, `bool` and `None`. It raises `TypeError` for a `Decimal`, a `date` or a dataclass instance: write an amount as `str(d)` (after `quantize`, so that 5 euros is `"5.00"` and not `"5"`), a date as `d.isoformat()`, and a dataclass through `dataclasses.asdict(obj)` (then convert its values). Do not write an amount with `float(d)`.
- `str(d)` may use an exponent (`str(Decimal("1E+2"))` is `"1E+2"`; `format(d, "f")` gives `"100"`), and there is a negative zero: `Decimal("-0.001").quantize(CENT)` is `-0.00`, and adding `0` makes it `0.00`.
- A text that must not be shown, such as an account number, is an ordinary `str`: keep it out of results and of error messages, or show its end only, `"****" + s[-4:]`.
