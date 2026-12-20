from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext
import calendar
import re


@dataclass
class Payment:
    due_date: str   # "YYYY-MM-DD"
    amount: Decimal  # EUR


_MIN_INSTALMENT_CENTS = 2500
_MAX_INSTALMENTS = 60
_DATE_RE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")


def _parse_date(text: str) -> date:
    if not isinstance(text, str) or not _DATE_RE.fullmatch(text):
        raise ValueError(f"start_date must be YYYY-MM-DD, got {text!r}")
    try:
        return date(int(text[0:4]), int(text[5:7]), int(text[8:10]))
    except ValueError as exc:
        raise ValueError(f"invalid start_date: {text!r}") from exc


def _add_months(d: date, months: int) -> date:
    """Return the date `months` months after `d`, clamped to the last day of the target month."""
    month_index = d.month - 1 + months
    year = d.year + month_index // 12
    month = month_index % 12 + 1
    day = min(d.day, calendar.monthrange(year, month)[1])
    return date(year, month, day)


def _to_cents(amount: Decimal) -> int:
    return int(amount * 100)


def _cents_to_decimal(cents: int) -> Decimal:
    return (Decimal(cents) / 100).quantize(Decimal("0.01"))


def payment_plan(total: Decimal, start_date: str, instalments: int, down_payment_pct: Decimal) -> list[Payment]:
    """`total` is the invoice total in EUR. `start_date` is "YYYY-MM-DD". `instalments` is the number
    of monthly instalments. `down_payment_pct` is a percentage of the total (0 for no down payment).
    Raise ValueError for an error."""
    with localcontext() as ctx:
        ctx.prec = 60

        if not isinstance(total, Decimal) or not total.is_finite():
            raise ValueError("total must be a finite Decimal")
        if total <= 0:
            raise ValueError("total must be positive")
        if total != total.quantize(Decimal("0.01")):
            raise ValueError("total must be an amount in whole cents")

        if isinstance(instalments, bool) or not isinstance(instalments, int):
            raise ValueError("instalments must be an integer")
        if not 1 <= instalments <= _MAX_INSTALMENTS:
            raise ValueError(f"instalments must be between 1 and {_MAX_INSTALMENTS}")

        if not isinstance(down_payment_pct, Decimal) or not down_payment_pct.is_finite():
            raise ValueError("down_payment_pct must be a finite Decimal")
        if down_payment_pct < 0 or down_payment_pct >= 100:
            raise ValueError("down_payment_pct must be at least 0 and less than 100")

        start = _parse_date(start_date)

        total_cents = _to_cents(total)
        down_cents = _to_cents(
            (total * down_payment_pct / Decimal(100)).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        )
        remaining_cents = total_cents - down_cents

        base_cents, leftover_cents = divmod(remaining_cents, instalments)
        if base_cents < _MIN_INSTALMENT_CENTS:
            raise ValueError("every monthly instalment must be at least 25.00")

        payments: list[Payment] = []
        if down_cents > 0:
            payments.append(Payment(start.isoformat(), _cents_to_decimal(down_cents)))

        for k in range(1, instalments + 1):
            amount_cents = base_cents + (leftover_cents if k == 1 else 0)
            due = _add_months(start, k)
            payments.append(Payment(due.isoformat(), _cents_to_decimal(amount_cents)))

        return payments
