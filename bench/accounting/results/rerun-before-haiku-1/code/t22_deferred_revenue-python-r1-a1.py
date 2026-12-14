from calendar import monthrange
from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from fractions import Fraction


@dataclass
class MonthRevenue:
    month: str        # "YYYY-MM"
    revenue: Decimal


@dataclass
class Schedule:
    months: list[MonthRevenue]   # in calendar order
    refund: Decimal


def _round_cents(value: Fraction) -> Decimal:
    """Round a non-negative exact fraction to the cent, halves away from zero."""
    scaled = value * 100
    n, d = scaled.numerator, scaled.denominator
    cents = (2 * n + d) // (2 * d)
    return Decimal(cents).scaleb(-2)


def _days_in_month(year: int, month: int, start: date, end: date) -> int:
    """Number of days of the given calendar month that fall within [start, end]."""
    first = date(year, month, 1)
    last = date(year, month, monthrange(year, month)[1])
    lo = max(first, start)
    hi = min(last, end)
    return (hi - lo).days + 1


def revenue_schedule(invoice: Decimal, period_start: str, period_end: str, last_service_day: str) -> Schedule:
    """`invoice` is the net invoice amount in EUR, always positive. Dates are "YYYY-MM-DD";
    `period_end` is the last day of the service period. `last_service_day` is "" when the
    customer did not cancel."""
    start = date.fromisoformat(period_start)
    end = date.fromisoformat(period_end)
    if end < start:
        raise ValueError("period_end is before period_start")

    total_days = (end - start).days + 1
    invoice_f = Fraction(invoice)

    if last_service_day == "":
        stop = end
        refund = Decimal("0.00")
    else:
        last = date.fromisoformat(last_service_day)
        if not (start <= last <= end):
            raise ValueError("last_service_day is outside the service period")
        stop = last
        unused_days = (end - last).days
        refund = _round_cents(invoice_f * unused_days / total_days)

    revenue_total = invoice - refund

    months: list[MonthRevenue] = []
    prior = Decimal("0")
    y, m = start.year, start.month
    while (y, m) <= (stop.year, stop.month):
        key = f"{y:04d}-{m:02d}"
        if (y, m) == (stop.year, stop.month):
            # The final month of the schedule takes whatever revenue is left.
            rev = revenue_total - prior
        else:
            days = _days_in_month(y, m, start, end)
            rev = _round_cents(invoice_f * days / total_days)
        months.append(MonthRevenue(key, rev))
        prior += rev
        m += 1
        if m == 13:
            m = 1
            y += 1

    return Schedule(months=months, refund=refund)
