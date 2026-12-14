import re
from calendar import monthrange
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class Payment:
    due_date: str   # "YYYY-MM-DD"
    amount: Decimal  # EUR


_CENT = Decimal("0.01")


def _to_amount(cents: int) -> Decimal:
    return Decimal(cents).scaleb(-2).quantize(_CENT)


def _parse_date(s: str) -> date:
    if not isinstance(s, str) or not re.fullmatch(r"\d{4}-\d{2}-\d{2}", s):
        raise ValueError("invalid start date")
    try:
        return date(int(s[0:4]), int(s[5:7]), int(s[8:10]))
    except ValueError:
        raise ValueError("invalid start date")


def _add_months(start: date, k: int) -> date:
    idx = start.year * 12 + (start.month - 1) + k
    year, month = divmod(idx, 12)
    month += 1
    if year > 9999:
        raise ValueError("date out of range")
    day = min(start.day, monthrange(year, month)[1])
    return date(year, month, day)


def payment_plan(total: Decimal, start_date: str, instalments: int, down_payment_pct: Decimal) -> list[Payment]:
    """`total` is the invoice total in EUR. `start_date` is "YYYY-MM-DD". `instalments` is the number
    of monthly instalments. `down_payment_pct` is a percentage of the total (0 for no down payment).
    Raise ValueError for an error."""
    if not isinstance(total, Decimal) or not total.is_finite():
        raise ValueError("invalid total")
    if not isinstance(down_payment_pct, Decimal) or not down_payment_pct.is_finite():
        raise ValueError("invalid down payment percentage")
    if isinstance(instalments, bool) or not isinstance(instalments, int):
        raise ValueError("invalid number of instalments")
    if instalments < 1 or instalments > 60:
        raise ValueError("instalments must be between 1 and 60")
    if total <= 0:
        raise ValueError("total must be positive")
    if down_payment_pct < 0 or down_payment_pct >= 100:
        raise ValueError("invalid down payment percentage")

    start = _parse_date(start_date)

    with localcontext() as ctx:
        ctx.prec = 100
        total_cents_d = total.scaleb(2)
        if total_cents_d != total_cents_d.to_integral_value():
            raise ValueError("total must be a whole number of cents")
        total_cents = int(total_cents_d)
        down_d = (total * down_payment_pct).scaleb(-2).quantize(_CENT, rounding=ROUND_HALF_UP)
        down_cents = int(down_d.scaleb(2))

    remaining = total_cents - down_cents
    base, extra = divmod(remaining, instalments)
    if base < 2500:
        raise ValueError("each instalment must be at least 25.00")

    result: list[Payment] = []
    if down_cents > 0:
        result.append(Payment(start.isoformat(), _to_amount(down_cents)))
    for i in range(1, instalments + 1):
        cents = base + (extra if i == 1 else 0)
        result.append(Payment(_add_months(start, i).isoformat(), _to_amount(cents)))
    return result
