from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext
import calendar


@dataclass
class MonthRevenue:
    month: str        # "YYYY-MM"
    revenue: Decimal


@dataclass
class Schedule:
    months: list[MonthRevenue]   # in calendar order
    refund: Decimal


_CENT = Decimal("0.01")


def _round_cent(amount: Decimal) -> Decimal:
    return amount.quantize(_CENT, rounding=ROUND_HALF_UP)


def _month_key(year: int, month: int) -> str:
    return f"{year:04d}-{month:02d}"


def _next_month(year: int, month: int) -> tuple[int, int]:
    if month == 12:
        return year + 1, 1
    return year, month + 1


def revenue_schedule(invoice: Decimal, period_start: str, period_end: str, last_service_day: str) -> Schedule:
    """`invoice` is the net invoice amount in EUR, always positive. Dates are "YYYY-MM-DD";
    `period_end` is the last day of the service period. `last_service_day` is "" when the
    customer did not cancel."""
    start = date.fromisoformat(period_start)
    end = date.fromisoformat(period_end)
    if end < start:
        raise ValueError("period_end is before period_start")
    total_days = (end - start).days + 1
    cancelled = last_service_day != ""

    with localcontext() as ctx:
        ctx.prec = 50

        if cancelled:
            last = date.fromisoformat(last_service_day)
            if last < start or last > end:
                raise ValueError("last_service_day is outside the service period")
            unused_days = (end - last).days
            refund = _round_cent(invoice * unused_days / total_days)
            stop = (last.year, last.month)
        else:
            refund = Decimal("0.00")
            stop = (end.year, end.month)

        revenue_total = invoice - refund

        months: list[MonthRevenue] = []
        accumulated = Decimal("0")
        year, month = start.year, start.month

        while True:
            first_day = max(start, date(year, month, 1))
            last_of_month = date(year, month, calendar.monthrange(year, month)[1])
            last_day = min(end, last_of_month)

            if (year, month) == stop:
                amount = revenue_total - accumulated
                months.append(MonthRevenue(_month_key(year, month), amount))
                break

            days = (last_day - first_day).days + 1
            amount = _round_cent(invoice * days / total_days)
            accumulated += amount
            months.append(MonthRevenue(_month_key(year, month), amount))
            year, month = _next_month(year, month)

    return Schedule(months=months, refund=refund)
