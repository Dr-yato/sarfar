from dataclasses import dataclass
from decimal import Decimal
from datetime import date, timedelta
from fractions import Fraction
import calendar


@dataclass
class MonthRevenue:
    month: str        # "YYYY-MM"
    revenue: Decimal


@dataclass
class Schedule:
    months: list[MonthRevenue]   # in calendar order
    refund: Decimal


def _cents(x: Fraction) -> int:
    # commercial rounding (half up) of x*100 for non-negative x
    y = x * 100
    return (y * 2 + 1).__floor__() // 2


def _dec(c: int) -> Decimal:
    return Decimal(c).scaleb(-2)


def revenue_schedule(invoice: Decimal, period_start: str, period_end: str, last_service_day: str) -> Schedule:
    start = date.fromisoformat(period_start)
    end = date.fromisoformat(period_end)
    inv = Fraction(invoice)
    inv_c = _cents(inv)
    total_days = (end - start).days + 1

    # month list with day counts
    months: list[tuple[int, int, int]] = []
    y, m = start.year, start.month
    while (y, m) <= (end.year, end.month):
        first = max(start, date(y, m, 1))
        last = min(end, date(y, m, calendar.monthrange(y, m)[1]))
        months.append((y, m, (last - first).days + 1))
        m += 1
        if m == 13:
            y, m = y + 1, 1

    refund_c = 0
    cancel_idx = len(months) - 1  # index of month that gets the remainder
    cancelled = False
    if last_service_day:
        lsd = date.fromisoformat(last_service_day)
        if lsd < end:
            cancelled = True
            if lsd < start:
                unused = total_days
            else:
                unused = (end - lsd).days
            refund_c = _cents(inv * unused / total_days)
            if lsd < start:
                cancel_idx = -1
            else:
                cancel_idx = next(i for i, (yy, mm, _) in enumerate(months)
                                  if (yy, mm) == (lsd.year, lsd.month))

    revenue_c = inv_c - refund_c
    result: list[MonthRevenue] = []
    if cancel_idx == -1:
        for yy, mm, _ in months:
            result.append(MonthRevenue(f"{yy:04d}-{mm:02d}", _dec(0)))
        return Schedule(result, _dec(refund_c))

    allocated = 0
    for i, (yy, mm, days) in enumerate(months):
        if i > cancel_idx:
            break
        if i == cancel_idx:
            c = revenue_c - allocated
        else:
            c = _cents(inv * days / total_days)
        allocated += c
        result.append(MonthRevenue(f"{yy:04d}-{mm:02d}", _dec(c)))

    return Schedule(result, _dec(refund_c))
