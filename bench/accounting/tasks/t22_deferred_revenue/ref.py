from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")


@dataclass
class MonthRevenue:
    month: str
    revenue: Decimal


@dataclass
class Schedule:
    months: list[MonthRevenue]
    refund: Decimal


def revenue_schedule(invoice: Decimal, period_start: str, period_end: str, last_service_day: str) -> Schedule:
    start, end = date.fromisoformat(period_start), date.fromisoformat(period_end)
    served = date.fromisoformat(last_service_day) if last_service_day else end
    total_days = (end - start).days + 1
    refund = (invoice * (end - served).days / total_days).quantize(CENT, rounding=ROUND_HALF_UP)
    revenue = invoice - refund
    months, booked, day = [], Decimal(0), start
    while day <= served:
        nxt = date(day.year + day.month // 12, day.month % 12 + 1, 1)
        last = min(nxt - timedelta(days=1), served)
        if last == served:
            share = revenue - booked
        else:
            share = (invoice * ((last - day).days + 1) / total_days).quantize(CENT, rounding=ROUND_HALF_UP)
        months.append(MonthRevenue(f"{day.year:04d}-{day.month:02d}", share))
        booked += share
        day = nxt
    return Schedule(months, refund)
