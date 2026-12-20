import calendar
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class MonthRevenue:
    month: str        # "YYYY-MM"
    revenue: Decimal


@dataclass
class Schedule:
    months: list[MonthRevenue]   # in calendar order
    refund: Decimal


CENT = Decimal("0.01")


def _round_cent(value: Decimal) -> Decimal:
    return value.quantize(CENT, rounding=ROUND_HALF_UP)


def _share(invoice: Decimal, part: int, total: int) -> Decimal:
    """Commercially rounded share of `invoice` for `part` out of `total` days."""
    with localcontext() as ctx:
        ctx.prec = 60
        return _round_cent(invoice * part / total)


def _month_key(d: date) -> str:
    return f"{d.year:04d}-{d.month:02d}"


def _month_days(first: date, last: date) -> list[tuple[str, int]]:
    """For each calendar month touching [first, last], return (YYYY-MM, days of the range in that month)."""
    result: list[tuple[str, int]] = []
    y, m = first.year, first.month
    while (y, m) <= (last.year, last.month):
        last_day = calendar.monthrange(y, m)[1]
        m_first = date(y, m, 1)
        m_last = date(y, m, last_day)
        lo = max(first, m_first)
        hi = min(last, m_last)
        result.append((f"{y:04d}-{m:02d}", (hi - lo).days + 1))
        m += 1
        if m > 12:
            m = 1
            y += 1
    return result


def revenue_schedule(invoice: Decimal, period_start: str, period_end: str, last_service_day: str) -> Schedule:
    """`invoice` is the net invoice amount in EUR, always positive. Dates are "YYYY-MM-DD";
    `period_end` is the last day of the service period. `last_service_day` is "" when the
    customer did not cancel."""
    if invoice <= 0:
        raise ValueError("invoice must be positive")

    start = date.fromisoformat(period_start)
    end = date.fromisoformat(period_end)
    if start > end:
        raise ValueError("period start must not be after period end")

    total = (end - start).days + 1
    entries = _month_days(start, end)

    if last_service_day:
        last_day = date.fromisoformat(last_service_day)
        if not (start <= last_day <= end):
            raise ValueError("last service day must lie within the service period")
        unused = (end - last_day).days
        refund = _share(invoice, unused, total)
        revenue_total = invoice - refund
        last_key = _month_key(last_day)
        entries = [e for e in entries if e[0] <= last_key]
    else:
        refund = Decimal("0.00")
        revenue_total = invoice

    months: list[MonthRevenue] = []
    running = Decimal("0")
    for key, days in entries[:-1]:
        amount = _share(invoice, days, total)
        months.append(MonthRevenue(key, amount))
        running += amount

    final_key = entries[-1][0]
    months.append(MonthRevenue(final_key, _round_cent(revenue_total - running)))

    return Schedule(months=months, refund=refund)
