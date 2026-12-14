import calendar
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class Payment:
    due_date: str   # "YYYY-MM-DD"
    amount: Decimal  # EUR


def _cents(c: int) -> Decimal:
    return Decimal(c).scaleb(-2)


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
    if not (1 <= instalments <= 60):
        raise ValueError("instalments must be between 1 and 60")
    if total <= 0:
        raise ValueError("total must be positive")
    if not (0 <= down_payment_pct <= 100):
        raise ValueError("down payment percentage out of range")
    if not isinstance(start_date, str) or not re.fullmatch(r"\d{4}-\d{2}-\d{2}", start_date):
        raise ValueError("invalid start date")
    try:
        start = date(int(start_date[:4]), int(start_date[5:7]), int(start_date[8:10]))
    except ValueError:
        raise ValueError("invalid start date")

    total_c = total * 100
    if total_c != total_c.to_integral_value():
        raise ValueError("total must be in whole cents")
    total_cents = int(total_c)

    down = (total * down_payment_pct / 100).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
    down_cents = int(down * 100)
    rem = total_cents - down_cents
    if rem <= 0:
        raise ValueError("nothing left to pay in instalments")

    base, left = divmod(rem, instalments)
    if base < 2500:
        raise ValueError("each instalment must be at least 25.00")

    result: list[Payment] = []
    if down_cents > 0:
        result.append(Payment(start.isoformat(), _cents(down_cents)))

    for k in range(1, instalments + 1):
        idx = start.year * 12 + (start.month - 1) + k
        y, m = divmod(idx, 12)
        m += 1
        d = min(start.day, calendar.monthrange(y, m)[1])
        amt = base + left if k == 1 else base
        result.append(Payment(date(y, m, d).isoformat(), _cents(amt)))

    return result
