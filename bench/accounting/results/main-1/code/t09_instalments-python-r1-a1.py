import re
import calendar
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class Payment:
    due_date: str   # "YYYY-MM-DD"
    amount: Decimal  # EUR


_DATE_RE = re.compile(r"^(\d{4})-(\d{2})-(\d{2})$")


def _parse_date(s: str) -> date:
    if not isinstance(s, str):
        raise ValueError("invalid start date")
    m = _DATE_RE.match(s)
    if not m:
        raise ValueError("invalid start date")
    try:
        return date(int(m.group(1)), int(m.group(2)), int(m.group(3)))
    except ValueError:
        raise ValueError("invalid start date")


def _add_months(start: date, months: int) -> date:
    idx = start.year * 12 + (start.month - 1) + months
    year, month0 = divmod(idx, 12)
    month = month0 + 1
    if year > 9999:
        raise ValueError("date out of range")
    day = min(start.day, calendar.monthrange(year, month)[1])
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
    if down_payment_pct < 0 or down_payment_pct > 100:
        raise ValueError("down payment percentage must be between 0 and 100")

    start = _parse_date(start_date)

    cent = Decimal("0.01")
    with localcontext() as ctx:
        ctx.prec = 60
        if total != total.quantize(cent):
            raise ValueError("total must be in whole cents")
        total_cents = int(total.scaleb(2).to_integral_value())
        down = (total * down_payment_pct / Decimal(100)).quantize(cent, rounding=ROUND_HALF_UP)
        down_cents = int(down.scaleb(2).to_integral_value())

    remaining = total_cents - down_cents
    if remaining < 0:
        raise ValueError("invalid down payment")
    base = remaining // instalments
    extra = remaining - base * instalments
    if base < 2500:
        raise ValueError("each instalment must be at least 25.00")

    def money(c: int) -> Decimal:
        return Decimal(c).scaleb(-2)

    result: list[Payment] = []
    if down_cents > 0:
        result.append(Payment(start.isoformat(), money(down_cents)))
    for i in range(1, instalments + 1):
        amt = base + (extra if i == 1 else 0)
        result.append(Payment(_add_months(start, i).isoformat(), money(amt)))
    return result
