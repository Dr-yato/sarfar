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


def _round(x: Decimal) -> Decimal:
    return x.quantize(CENT, rounding=ROUND_HALF_UP)


def revenue_schedule(invoice: Decimal, period_start: str, period_end: str, last_service_day: str) -> Schedule:
    """`invoice` is the net invoice amount in EUR, always positive. Dates are "YYYY-MM-DD";
    `period_end` is the last day of the service period. `last_service_day` is "" when the
    customer did not cancel."""
    start = date.fromisoformat(period_start)
    end = date.fromisoformat(period_end)
    if end < start:
        raise ValueError("period_end before period_start")
    total_days = (end - start).days + 1

    # days per month within the service period
    months: list[tuple[int, int, int]] = []
    y, m = start.year, start.month
    while (y, m) <= (end.year, end.month):
        first = max(start, date(y, m, 1))
        last = min(end, date(y, m, calendar.monthrange(y, m)[1]))
        months.append((y, m, (last - first).days + 1))
        m += 1
        if m == 13:
            y, m = y + 1, 1

    invoice = Decimal(invoice)
    refund = Decimal("0.00")
    cancel_key = None
    if last_service_day:
        last_day = date.fromisoformat(last_service_day)
        if last_day < start or last_day > end:
            raise ValueError("last_service_day outside service period")
        unused = (end - last_day).days
        refund = _round(invoice * unused / total_days)
        cancel_key = (last_day.year, last_day.month)

    revenue_total = invoice - refund
    result: list[MonthRevenue] = []
    allocated = Decimal("0.00")
    n = len(months)
    for i, (yy, mm, days) in enumerate(months):
        key = (yy, mm)
        is_last = (i == n - 1) or (cancel_key is not None and key == cancel_key)
        if is_last:
            rev = revenue_total - allocated
        else:
            rev = _round(invoice * days / total_days)
        rev = rev.quantize(CENT)
        result.append(MonthRevenue(f"{yy:04d}-{mm:02d}", rev))
        allocated += rev
        if is_last:
            break

    return Schedule(months=result, refund=refund.quantize(CENT))
