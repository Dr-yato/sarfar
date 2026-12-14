import calendar
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class Payment:
    due_date: str   # "YYYY-MM-DD"
    amount: Decimal  # EUR


_MAX_INSTALMENTS = 60
_MIN_INSTALMENT_CENTS = 2500  # 25.00 EUR
_DATE_PATTERN = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")


def _parse_date(value: str) -> date:
    if not isinstance(value, str) or not _DATE_PATTERN.fullmatch(value):
        raise ValueError(f"invalid date: {value!r}")
    try:
        return date.fromisoformat(value)
    except ValueError as exc:
        raise ValueError(f"invalid date: {value!r}") from exc


def _add_months(d: date, months: int) -> date:
    """Return the date `months` months after `d`, on the same day of the month
    where possible, otherwise on the last day of the target month."""
    index = d.month - 1 + months
    year = d.year + index // 12
    month = index % 12 + 1
    day = min(d.day, calendar.monthrange(year, month)[1])
    return date(year, month, day)


def _total_to_cents(total) -> int:
    if isinstance(total, bool):
        raise ValueError("total must be a number")
    if isinstance(total, int):
        value = Decimal(total)
    elif isinstance(total, Decimal):
        value = total
    else:
        raise ValueError("total must be a Decimal")
    if not value.is_finite():
        raise ValueError("total must be finite")
    scaled = value.scaleb(2)
    if scaled != scaled.to_integral_value():
        raise ValueError("total must not have more than two decimal places")
    return int(scaled)


def _cents_to_amount(cents: int) -> Decimal:
    return Decimal(cents).scaleb(-2)


def payment_plan(total: Decimal, start_date: str, instalments: int, down_payment_pct: Decimal) -> list[Payment]:
    """`total` is the invoice total in EUR. `start_date` is "YYYY-MM-DD". `instalments` is the number
    of monthly instalments. `down_payment_pct` is a percentage of the total (0 for no down payment).
    Raise ValueError for an error."""
    if isinstance(instalments, bool) or not isinstance(instalments, int):
        raise ValueError("instalments must be an integer")
    if not 1 <= instalments <= _MAX_INSTALMENTS:
        raise ValueError("instalments must be between 1 and 60")

    total_cents = _total_to_cents(total)
    if total_cents <= 0:
        raise ValueError("total must be positive")

    if isinstance(down_payment_pct, bool) or not isinstance(down_payment_pct, (Decimal, int)):
        raise ValueError("down payment percentage must be a number")
    pct = Decimal(down_payment_pct)
    if not pct.is_finite() or pct < 0 or pct >= 100:
        raise ValueError("down payment percentage must be at least 0 and less than 100")

    start = _parse_date(start_date)

    with localcontext() as ctx:
        ctx.prec = 80
        down_cents = int(
            (Decimal(total_cents) * pct / Decimal(100)).quantize(Decimal(1), rounding=ROUND_HALF_UP)
        )

    rest_cents = total_cents - down_cents
    base, extra = divmod(rest_cents, instalments)
    if base < _MIN_INSTALMENT_CENTS:
        raise ValueError("each monthly instalment must be at least 25.00 EUR")

    payments: list[Payment] = []
    if down_cents > 0:
        payments.append(Payment(start.isoformat(), _cents_to_amount(down_cents)))

    for i in range(1, instalments + 1):
        cents = base + extra if i == 1 else base
        due = _add_months(start, i)
        payments.append(Payment(due.isoformat(), _cents_to_amount(cents)))

    return payments
