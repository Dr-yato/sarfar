Python 3.12. The standard library is available; nothing else is installed.

## Basics
- Functions with type hints: `def square(n: int) -> int: return n * n`.
- `@dataclass` classes from `dataclasses`; `list`, `dict`, `tuple`, comprehensions, `sorted(xs, key=...)`, `sum`, `enumerate`, `zip`, `range`.
- Errors: `raise ValueError("message")`; callers use `try` / `except ValueError`.
- `int` has arbitrary precision. `//` rounds toward negative infinity and `%` follows it (`-7 // 2 == -4`); use `divmod`, or work with absolute values, when signs matter.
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
print(Decimal("1").scaleb(-2))    # Decimal('0.01'): a quantum for 2 places
print(Decimal("10.20") == Decimal("10.2"))   # True: comparison is numeric
print(Decimal("0.1") + Decimal("0.2") == Decimal("0.3"))   # True
```
- `+ - *` are exact as long as the result fits the context precision (28 significant digits by default; raise it with `with localcontext() as ctx: ctx.prec = 50`). `/` rounds to the context precision.
- `quantize(q, rounding=...)` rounds to the exponent of `q`. Rounding modes: `ROUND_HALF_UP` (halves away from zero), `ROUND_HALF_EVEN` (banker's rounding, the default), `ROUND_HALF_DOWN`, `ROUND_DOWN` (toward zero), `ROUND_FLOOR`, `ROUND_CEILING`, `ROUND_UP` (away from zero).
- A Decimal keeps its exponent: `Decimal("3.40") * 3` is `Decimal('10.20')`. `str(d)` shows it.
- `Decimal(int)` is exact; `int(d)` truncates toward zero. `d.as_tuple().exponent` gives the exponent. `abs`, `min`, `max`, `sum(xs, Decimal(0))` work.
- Mixing `Decimal` with `float` raises `TypeError`; mixing with `int` is fine.
- Python has no money type: track currencies and their minor units yourself (EUR, USD, GBP: 2 places; JPY: 0; KWD: 3).
