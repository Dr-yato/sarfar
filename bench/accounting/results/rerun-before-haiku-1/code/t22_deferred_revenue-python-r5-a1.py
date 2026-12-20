from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class MonthRevenue:
    month: str        # "YYYY-MM"
    revenue: Decimal


@dataclass
class Schedule:
    months: list[MonthRevenue]   # in calendar order
    refund: Decimal


_CENT = Decimal("0.01")


def _month_key(d: date) -> str:
    return f"{d.year:04d}-{d.month:02d}"


def _segments(first: date, last: date) -> list[tuple[str, int]]:
    """Return (YYYY-MM, number of days of [first, last] falling in that month), in order."""
    result: list[tuple[str, int]] = []
    y, m = first.year, first.month
    while (y, m) <= (last.year, last.month):
        month_start = date(y, m, 1)
        next_year = y + (1 if m == 12 else 0)
        next_month = m % 12 + 1
        month_end = date(next_year, next_month, 1) - timedelta(days=1)
        seg_start = max(first, month_start)
        seg_end = min(last, month_end)
        result.append((f"{y:04d}-{m:02d}", (seg_end - seg_start).days + 1))
        m += 1
        if m == 13:
            m = 1
            y += 1
    return result


def _share(amount: Decimal, days: int, total: int) -> Decimal:
    """amount * days / total, rounded commercially (half up) to the cent."""
    with localcontext() as ctx:
        ctx.prec = 50
        raw = amount * Decimal(days) / Decimal(total)
        return raw.quantize(_CENT, rounding=ROUND_HALF_UP)


@dataclass
class _Unused:
    pass


def revenue_schedule(invoice: Decimal, period_start: str, period_end: str, last_service_day: str) -> Schedule:
    """`invoice` is the net invoice amount in EUR, always positive. Dates are "YYYY-MM-DD";
    `period_end` is the last day of the service period. `last_service_day` is "" when the
    customer did not cancel."""
    start = date.fromisoformat(period_start)
    end = date.fromisoformat(period_end)
    if end < start:
        raise ValueError("period_end is before period_start")

    total_days = (end - start).days + 1
    segments = _segments(start, end)

    if last_service_day == "":
        refund = Decimal("0.00")
        revenue_total = invoice
        kept = segments
    else:
        last = date.fromisoformat(last_service_day)
        if last < start or last > end:
            raise ValueError("last_service_day is outside the service period")
        unused_days = (end - last).days
        refund = _share(invoice, unused_days, total_days)
        revenue_total = invoice - refund
        last_key = _month_key(last)
        kept = [(k, d) for k, d in segments if k <= last_key]

    months: list[MonthRevenue] = []
    running = Decimal("0.00")
    for i, (key, days) in enumerate(kept):
        if i == len(kept) - 1:
            revenue = revenue_total - running
        else:
            revenue = _share(invoice, days, total_days)
        months.append(MonthRevenue(key, revenue))
        running += revenue

    return Schedule(months=months, refund=refund)
