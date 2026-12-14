import calendar
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class Payment:
    due_date: str   # "YYYY-MM-DD"
    amount: Decimal  # EUR


_MIN_INSTALMENT_CENTS = 2500
_MAX_INSTALMENTS = 60
_DATE_RE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")


def _parse_date(text: str) -> date:
    if not isinstance(text, str) or _DATE_RE.fullmatch(text) is None:
        raise ValueError(f"invalid date: {text!r}")
    try:
        return date.fromisoformat(text)
    except ValueError as exc:
        raise ValueError(f"invalid date: {text!r}") from exc


def _add_months(start: date, months: int) -> date:
    """Return the date `months` months after `start`, on the same day of the month
    as `start` where possible, otherwise on the last day of that month."""
    index = start.month - 1 + months
    year = start.year + index // 12
    month = index % 12 + 1
    last_day = calendar.monthrange(year, month)[1]
    return date(year, month, min(start.day, last_day))


def _cents_to_amount(cents: int) -> Decimal:
    return Decimal(cents).scaleb(-2)


def payment_plan(total: Decimal, start_date: str, instalments: int, down_payment_pct: Decimal) -> list[Payment]:
    """`total` is the invoice total in EUR. `start_date` is "YYYY-MM-DD". `instalments` is the number
    of monthly instalments. `down_payment_pct` is a percentage of the total (0 for no down payment).
    Raise ValueError for an error."""
    with localcontext() as ctx:
        ctx.prec = 100

        # Validate the invoice total.
        if not isinstance(total, Decimal) or not total.is_finite() or total <= 0:
            raise ValueError("total must be a positive finite Decimal")
        total_cents_exact = total * 100
        if total_cents_exact != total_cents_exact.to_integral_value():
            raise ValueError("total must be an amount in whole cents")
        total_cents = int(total_cents_exact)

        # Validate the start date.
        start = _parse_date(start_date)

        # Validate the number of instalments.
        if isinstance(instalments, bool) or not isinstance(instalments, int):
            raise ValueError("instalments must be an integer")
        if not 1 <= instalments <= _MAX_INSTALMENTS:
            raise ValueError("instalments must be between 1 and 60")

        # Validate the down payment percentage.
        if isinstance(down_payment_pct, bool) or not isinstance(down_payment_pct, (Decimal, int)):
            raise ValueError("down payment percentage must be a Decimal")
        pct = Decimal(down_payment_pct)
        if not pct.is_finite() or pct < 0 or pct > 100:
            raise ValueError("down payment percentage must be between 0 and 100")

        # Down payment: percentage of total, rounded commercially (half up) to the cent.
        down = (total * pct / Decimal(100)).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        down_cents = int(down * 100)

        # Split the remainder into equal whole-cent instalments, rounded down,
        # with the leftover cents added to the first instalment.
        remaining_cents = total_cents - down_cents
        base_cents = remaining_cents // instalments
        if base_cents < _MIN_INSTALMENT_CENTS:
            raise ValueError("every monthly instalment must be at least 25.00")
        first_cents = remaining_cents - base_cents * (instalments - 1)

        payments: list[Payment] = []

        if down_cents > 0:
            payments.append(Payment(start.isoformat(), _cents_to_amount(down_cents)))

        for k in range(1, instalments + 1):
            cents = first_cents if k == 1 else base_cents
            due = _add_months(start, k)
            payments.append(Payment(due.isoformat(), _cents_to_amount(cents)))

        return payments
