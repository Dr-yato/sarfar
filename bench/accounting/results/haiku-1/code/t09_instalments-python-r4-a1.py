import calendar
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, InvalidOperation, ROUND_HALF_UP, localcontext


@dataclass
class Payment:
    due_date: str   # "YYYY-MM-DD"
    amount: Decimal  # EUR


_CENT = Decimal("0.01")
_MIN_INSTALMENT_CENTS = 2500   # 25.00 EUR
_MAX_INSTALMENTS = 60
_DATE_PATTERN = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")


def _parse_start_date(start_date: str) -> date:
    if not isinstance(start_date, str) or not _DATE_PATTERN.fullmatch(start_date):
        raise ValueError(f"start_date must be YYYY-MM-DD, got {start_date!r}")
    try:
        return date.fromisoformat(start_date)
    except ValueError as exc:
        raise ValueError(f"invalid start_date {start_date!r}") from exc


def _add_months(start: date, months: int) -> date:
    """Return the date `months` months after `start`, on the same day of the month
    if it exists, otherwise on the last day of that month."""
    index = start.month - 1 + months
    year = start.year + index // 12
    month = index % 12 + 1
    last_day = calendar.monthrange(year, month)[1]
    return date(year, month, min(start.day, last_day))


def _as_decimal(value: object, name: str) -> Decimal:
    if isinstance(value, bool) or not isinstance(value, (Decimal, int)):
        raise ValueError(f"{name} must be a Decimal")
    result = Decimal(value)
    if not result.is_finite():
        raise ValueError(f"{name} must be a finite number")
    return result


def payment_plan(total: Decimal, start_date: str, instalments: int, down_payment_pct: Decimal) -> list[Payment]:
    """`total` is the invoice total in EUR. `start_date` is "YYYY-MM-DD". `instalments` is the number
    of monthly instalments. `down_payment_pct` is a percentage of the total (0 for no down payment).
    Raise ValueError for an error."""
    total = _as_decimal(total, "total")
    pct = _as_decimal(down_payment_pct, "down_payment_pct")
    start = _parse_start_date(start_date)

    if isinstance(instalments, bool) or not isinstance(instalments, int):
        raise ValueError("instalments must be an integer")
    if not 1 <= instalments <= _MAX_INSTALMENTS:
        raise ValueError(f"instalments must be between 1 and {_MAX_INSTALMENTS}")

    if not 0 <= pct < 100:
        raise ValueError("down_payment_pct must be at least 0 and less than 100")

    try:
        with localcontext() as ctx:
            ctx.prec = 50

            if total <= 0:
                raise ValueError("total must be positive")
            if total != total.quantize(_CENT):
                raise ValueError("total must be an amount in whole cents")

            # Down payment: percentage of the total, rounded commercially to the cent.
            down = (total * pct / Decimal(100)).quantize(_CENT, rounding=ROUND_HALF_UP)
            remaining = total - down
            if remaining <= 0:
                raise ValueError("down payment leaves nothing to pay in instalments")

            remaining_cents = int(remaining.scaleb(2))
            base_cents, extra_cents = divmod(remaining_cents, instalments)

            # Every monthly instalment must be at least 25.00. The smallest is the base amount.
            if base_cents < _MIN_INSTALMENT_CENTS:
                raise ValueError("each monthly instalment must be at least 25.00 EUR")

            payments: list[Payment] = []
            if down > 0:
                payments.append(Payment(due_date=start.isoformat(), amount=down))

            for i in range(1, instalments + 1):
                cents = base_cents + (extra_cents if i == 1 else 0)
                due = _add_months(start, i)
                payments.append(
                    Payment(due_date=due.isoformat(), amount=Decimal(cents).scaleb(-2))
                )

            return payments
    except InvalidOperation as exc:
        raise ValueError("invalid numeric input") from exc
