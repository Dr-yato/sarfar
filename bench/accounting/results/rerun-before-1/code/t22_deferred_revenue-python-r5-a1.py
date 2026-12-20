from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP
import calendar

CENT = Decimal("0.01")


@dataclass
class MonthRevenue:
    month: str        # "YYYY-MM"
    revenue: Decimal


@dataclass
class Schedule:
    months: list[MonthRevenue]   # in calendar order
    refund: Decimal


def _r(x: Decimal) -> Decimal:
    return x.quantize(CENT, rounding=ROUND_HALF_UP)


def revenue_schedule(invoice: Decimal, period_start: str, period_end: str, last_service_day: str) -> Schedule:
    start = date.fromisoformat(period_start)
    end = date.fromisoformat(period_end)
    total = (end - start).days + 1

    # months with day counts
    months = []  # (y, m, days)
    y, m = start.year, start.month
    while (y, m) <= (end.year, end.month):
        first = date(y, m, 1)
        last = date(y, m, calendar.monthrange(y, m)[1])
        d = (min(last, end) - max(first, start)).days + 1
        months.append((y, m, d))
        m += 1
        if m > 12:
            y, m = y + 1, 1

    invoice = Decimal(invoice)
    cancel = None
    if last_service_day:
        lsd = date.fromisoformat(last_service_day)
        if lsd < end:
            cancel = lsd

    if cancel is None:
        result = []
        acc = Decimal("0.00")
        for i, (yy, mm, d) in enumerate(months):
            if i == len(months) - 1:
                rev = _r(invoice - acc)
            else:
                rev = _r(invoice * d / total)
            acc += rev
            result.append(MonthRevenue(f"{yy:04d}-{mm:02d}", rev))
        return Schedule(result, Decimal("0.00"))

    if cancel < start:
        cancel = start - timedelta(days=1)
    unused = (end - cancel).days
    refund = _r(invoice * unused / total)
    revenue = invoice - refund
    ckey = (cancel.year, cancel.month)

    result = []
    acc = Decimal("0.00")
    for (yy, mm, d) in months:
        key = (yy, mm)
        if key < ckey:
            rev = _r(invoice * d / total)
            acc += rev
            result.append(MonthRevenue(f"{yy:04d}-{mm:02d}", rev))
        elif key == ckey:
            rev = _r(revenue - acc)
            acc += rev
            result.append(MonthRevenue(f"{yy:04d}-{mm:02d}", rev))
            break
        else:
            # cancel before the start: first month gets what is left (zero)
            result.append(MonthRevenue(f"{yy:04d}-{mm:02d}", _r(revenue)))
            break
    return Schedule(result, refund)
