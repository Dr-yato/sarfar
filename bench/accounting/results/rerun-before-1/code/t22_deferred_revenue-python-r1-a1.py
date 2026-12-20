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


_CENT = Decimal("0.01")


def _share(invoice: Decimal, days: int, total: int) -> Decimal:
    with localcontext() as ctx:
        ctx.prec = 60
        value = invoice * days / total
        return value.quantize(_CENT, rounding=ROUND_HALF_UP)


def revenue_schedule(invoice: Decimal, period_start: str, period_end: str, last_service_day: str) -> Schedule:
    """`invoice` is the net invoice amount in EUR, always positive. Dates are "YYYY-MM-DD";
    `period_end` is the last day of the service period. `last_service_day` is "" when the
    customer did not cancel."""
    start = date.fromisoformat(period_start)
    end = date.fromisoformat(period_end)
    total = (end - start).days + 1

    # Days per month, in calendar order.
    month_days: list[tuple[int, int, int]] = []
    y, m = start.year, start.month
    while (y, m) <= (end.year, end.month):
        first = date(y, m, 1)
        last = date(y, m, calendar.monthrange(y, m)[1])
        lo = max(start, first)
        hi = min(end, last)
        month_days.append((y, m, (hi - lo).days + 1))
        m += 1
        if m == 13:
            y, m = y + 1, 1

    invoice = Decimal(invoice)
    n = len(month_days)

    # Normal (not cancelled) schedule.
    normal: list[Decimal] = []
    running = Decimal("0.00")
    for i, (_, _, d) in enumerate(month_days):
        if i == n - 1:
            normal.append(invoice - running)
        else:
            s = _share(invoice, d, total)
            normal.append(s)
            running += s

    def label(i: int) -> str:
        return f"{month_days[i][0]:04d}-{month_days[i][1]:02d}"

    if not last_service_day:
        return Schedule(
            months=[MonthRevenue(label(i), normal[i]) for i in range(n)],
            refund=Decimal("0.00"),
        )

    last = date.fromisoformat(last_service_day)
    if last > end:
        last = end
    if last < start:
        unused = total
        cancel_idx = 0
    else:
        unused = (end - last).days
        cancel_idx = None
        for i, (yy, mm, _) in enumerate(month_days):
            if (yy, mm) == (last.year, last.month):
                cancel_idx = i
                break
        if cancel_idx is None:
            cancel_idx = n - 1

    refund = _share(invoice, unused, total)
    revenue = invoice - refund

    months: list[MonthRevenue] = []
    closed = Decimal("0.00")
    for i in range(cancel_idx):
        months.append(MonthRevenue(label(i), normal[i]))
        closed += normal[i]
    months.append(MonthRevenue(label(cancel_idx), revenue - closed))

    return Schedule(months=months, refund=refund)
