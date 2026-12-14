import calendar
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class Payment:
    due_date: str   # "YYYY-MM-DD"
    amount: Decimal  # EUR


def _cents(n: int) -> Decimal:
    return Decimal(n).scaleb(-2)


def payment_plan(total: Decimal, start_date: str, instalments: int, down_payment_pct: Decimal) -> list[Payment]:
    """`total` is the invoice total in EUR. `start_date` is "YYYY-MM-DD". `instalments` is the number
    of monthly instalments. `down_payment_pct` is a percentage of the total (0 for no down payment).
    Raise ValueError for an error."""
    if not isinstance(total, Decimal) or not total.is_finite():
        raise ValueError("invalid total")
    if isinstance(down_payment_pct, int) and not isinstance(down_payment_pct, bool):
        down_payment_pct = Decimal(down_payment_pct)
    if not isinstance(down_payment_pct, Decimal) or not down_payment_pct.is_finite():
        raise ValueError("invalid down payment percentage")
    if isinstance(instalments, bool) or not isinstance(instalments, int):
        raise ValueError("invalid number of instalments")
    if instalments < 1 or instalments > 60:
        raise ValueError("instalments must be between 1 and 60")
    if total <= 0:
        raise ValueError("total must be positive")
    if down_payment_pct < 0 or down_payment_pct > 100:
        raise ValueError("down payment percentage must be between 0 and 100")
    if not isinstance(start_date, str) or not re.fullmatch(r"\d{4}-\d{2}-\d{2}", start_date):
        raise ValueError("invalid start date")
    try:
        start = date.fromisoformat(start_date)
    except ValueError:
        raise ValueError("invalid start date")

    with localcontext() as ctx:
        ctx.prec = 60
        total_cents_dec = total * 100
        if total_cents_dec != total_cents_dec.to_integral_value():
            raise ValueError("total must not have fractions of a cent")
        total_cents = int(total_cents_dec)
        down_dec = (total * down_payment_pct / 100).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        down_cents = int(down_dec * 100)

    remaining = total_cents - down_cents
    if remaining <= 0:
        raise ValueError("nothing left to pay in instalments")
    base, extra = divmod(remaining, instalments)
    if base < 2500:
        raise ValueError("monthly instalment below 25.00")

    result: list[Payment] = []
    if down_cents > 0:
        result.append(Payment(start.isoformat(), _cents(down_cents)))

    for k in range(1, instalments + 1):
        idx = start.year * 12 + (start.month - 1) + k
        y, m0 = divmod(idx, 12)
        m = m0 + 1
        d = min(start.day, calendar.monthrange(y, m)[1])
        amt = base + (extra if k == 1 else 0)
        result.append(Payment(date(y, m, d).isoformat(), _cents(amt)))
    return result
