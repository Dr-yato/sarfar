from calendar import monthrange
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


def _cents(value: Decimal) -> Decimal:
    return value.quantize(CENT, rounding=ROUND_HALF_UP)


def _month_key(year: int, month: int) -> str:
    return f"{year:04d}-{month:02d}"


def _days_in_month_of_period(start: date, end: date, year: int, month: int) -> int:
    first_of_month = date(year, month, 1)
    last_of_month = date(year, month, monthrange(year, month)[1])
    first = max(start, first_of_month)
    last = min(end, last_of_month)
    if last < first:
        return 0
    return (last - first).days + 1


def revenue_schedule(invoice: Decimal, period_start: str, period_end: str, last_service_day: str) -> Schedule:
    """`invoice` is the net invoice amount in EUR, always positive. Dates are "YYYY-MM-DD";
    `period_end` is the last day of the service period. `last_service_day` is "" when the
    customer did not cancel."""
    start = date.fromisoformat(period_start)
    end = date.fromisoformat(period_end)
    if end < start:
        raise ValueError("period_end is before period_start")

    with localcontext() as ctx:
        ctx.prec = 60

        total_days = (end - start).days + 1
        invoice = Decimal(invoice)

        if last_service_day != "":
            last = date.fromisoformat(last_service_day)
            if last < start or last > end:
                raise ValueError("last_service_day is outside the service period")
            served_days = (last - start).days + 1
            unused_days = total_days - served_days
            refund = _cents(invoice * unused_days / total_days)
            revenue_total = invoice - refund
            stop_year, stop_month = last.year, last.month
        else:
            refund = Decimal("0.00")
            revenue_total = invoice
            stop_year, stop_month = end.year, end.month

        months: list[MonthRevenue] = []
        allocated = Decimal("0")
        y, m = start.year, start.month

        while (y, m) <= (stop_year, stop_month):
            days = _days_in_month_of_period(start, end, y, m)
            if (y, m) == (stop_year, stop_month):
                # Last listed month takes whatever revenue is left.
                revenue = _cents(revenue_total - allocated)
            else:
                revenue = _cents(invoice * days / total_days)
            allocated += revenue
            months.append(MonthRevenue(month=_month_key(y, m), revenue=revenue))

            m += 1
            if m == 13:
                y += 1
                m = 1

        return Schedule(months=months, refund=refund)
