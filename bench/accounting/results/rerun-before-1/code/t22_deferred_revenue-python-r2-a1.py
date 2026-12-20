from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")


@dataclass
class MonthRevenue:
    month: str        # "YYYY-MM"
    revenue: Decimal


@dataclass
class Schedule:
    months: list[MonthRevenue]   # in calendar order
    refund: Decimal


def _q(x: Decimal) -> Decimal:
    return x.quantize(CENT, rounding=ROUND_HALF_UP)


def revenue_schedule(invoice: Decimal, period_start: str, period_end: str, last_service_day: str) -> Schedule:
    start = date.fromisoformat(period_start)
    end = date.fromisoformat(period_end)
    total_days = (end - start).days + 1

    # days per month, in calendar order
    keys: list[str] = []
    days: dict[str, int] = {}
    d = start
    while d <= end:
        key = f"{d.year:04d}-{d.month:02d}"
        if key not in days:
            keys.append(key)
            days[key] = 0
        days[key] += 1
        d += timedelta(days=1)

    invoice = Decimal(invoice)
    cancelled = bool(last_service_day)
    zero = Decimal("0.00")

    if cancelled:
        last = date.fromisoformat(last_service_day)
        unused = (end - last).days
        unused = max(0, min(total_days, unused))
        refund = _q(invoice * unused / Decimal(total_days)) if unused else zero
        revenue_total = invoice - refund
        if last < start:
            return Schedule([MonthRevenue(k, zero) for k in keys], refund)
        if last > end:
            last = end
        last_key = f"{last.year:04d}-{last.month:02d}"
        cut = keys.index(last_key)
        used_keys = keys[:cut + 1]
    else:
        refund = zero
        revenue_total = invoice
        used_keys = keys

    result: list[MonthRevenue] = []
    running = Decimal("0")
    for i, k in enumerate(used_keys):
        if i == len(used_keys) - 1:
            rev = revenue_total - running
        else:
            rev = _q(invoice * days[k] / Decimal(total_days))
            running += rev
        result.append(MonthRevenue(k, rev.quantize(CENT)))

    return Schedule(result, refund.quantize(CENT))
