import calendar
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_FLOOR, ROUND_HALF_UP, localcontext


CENT = Decimal("0.01")
MIN_INSTALMENT = Decimal("25.00")
MAX_INSTALMENTS = 60
_DATE_RE = re.compile(r"\d{4}-\d{2}-\d{2}")


@dataclass
class Payment:
    due_date: str   # "YYYY-MM-DD"
    amount: Decimal  # EUR


def _parse_date(text: str) -> date:
    if not isinstance(text, str) or not _DATE_RE.fullmatch(text):
        raise ValueError(f"invalid start date: {text!r}")
    # date.fromisoformat raises ValueError for impossible dates such as 2025-02-30.
    return date.fromisoformat(text)


def _add_months(start: date, months: int) -> date:
    """Return the date `months` months after `start`, on the same day of the month
    if it exists, otherwise on the last day of that month."""
    index = start.month - 1 + months
    year = start.year + index // 12
    month = index % 12 + 1
    day = min(start.day, calendar.monthrange(year, month)[1])
    return date(year, month, day)


def payment_plan(total: Decimal, start_date: str, instalments: int, down_payment_pct: Decimal) -> list[Payment]:
    """`total` is the invoice total in EUR. `start_date` is "YYYY-MM-DD". `instalments` is the number
    of monthly instalments. `down_payment_pct` is a percentage of the total (0 for no down payment).
    Raise ValueError for an error."""
    if not isinstance(total, Decimal) or not total.is_finite() or total <= 0:
        raise ValueError("total must be a positive Decimal")

    start = _parse_date(start_date)

    if not isinstance(instalments, int) or isinstance(instalments, bool):
        raise ValueError("instalments must be an integer")
    if not 1 <= instalments <= MAX_INSTALMENTS:
        raise ValueError("instalments must be between 1 and 60")

    if not isinstance(down_payment_pct, Decimal) or not down_payment_pct.is_finite():
        raise ValueError("down payment percentage must be a finite Decimal")
    if down_payment_pct < 0 or down_payment_pct >= 100:
        raise ValueError("down payment percentage must be at least 0 and less than 100")

    with localcontext() as ctx:
        ctx.prec = 60

        if total != total.quantize(CENT):
            raise ValueError("total must be a whole number of cents")

        down = (total * down_payment_pct / Decimal(100)).quantize(CENT, rounding=ROUND_HALF_UP)
        remainder = total - down

        base = (remainder / instalments).quantize(CENT, rounding=ROUND_FLOOR)
        if base < MIN_INSTALMENT:
            raise ValueError("every monthly instalment must be at least 25.00")

        # Leftover cents go onto the first instalment so the rest are equal.
        first = (remainder - base * (instalments - 1)).quantize(CENT)

        payments: list[Payment] = []

        if down > 0:
            payments.append(Payment(due_date=start.isoformat(), amount=down))

        for k in range(1, instalments + 1):
            due = _add_months(start, k)
            amount = first if k == 1 else base
            payments.append(Payment(due_date=due.isoformat(), amount=amount))

    return payments
