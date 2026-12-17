from dataclasses import dataclass
from datetime import date, datetime, timedelta
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class Movement:
    value_date: str    # "YYYY-MM-DD", a day inside the period
    amount: Decimal    # EUR; a deposit is positive, a withdrawal is negative


@dataclass
class RateChange:
    valid_from: str    # "YYYY-MM-DD", the first day the rate applies
    rate_pct: Decimal  # percent per year (1.75 means 1.75%)


@dataclass
class InterestResult:
    interest_days: int        # the days of the whole period, counted by the convention
    interest: Decimal         # EUR
    closing_balance: Decimal  # the balance at the end of the period plus the interest


def _parse(s: str) -> date:
    if not isinstance(s, str) or len(s) != 10:
        raise ValueError(f"invalid date: {s!r}")
    try:
        return datetime.strptime(s, "%Y-%m-%d").date()
    except ValueError:
        raise ValueError(f"invalid date: {s!r}")


def _days(convention: str, d1: date, d2: date) -> int:
    if convention in ("ACT/365", "ACT/360"):
        return (d2 - d1).days
    return (360 * (d2.year - d1.year) + 30 * (d2.month - d1.month)
            + (min(d2.day, 30) - min(d1.day, 30)))


def period_interest(opening_balance: Decimal, period_start: str, period_end: str,
                    movements: list[Movement], rates: list[RateChange], convention: str) -> InterestResult:
    if convention not in ("ACT/365", "ACT/360", "30E/360"):
        raise ValueError(f"unsupported convention: {convention!r}")
    if not isinstance(opening_balance, Decimal) or not opening_balance.is_finite():
        raise ValueError("invalid opening balance")
    if opening_balance < 0:
        raise ValueError("opening balance must not be negative")

    start = _parse(period_start)
    end = _parse(period_end)
    if start.day != 1:
        raise ValueError("period start must be the first day of a month")
    if (end + timedelta(days=1)).day != 1:
        raise ValueError("period end must be the last day of a month")
    if end < start:
        raise ValueError("period end before start")
    after = end + timedelta(days=1)

    if not rates:
        raise ValueError("rate table is empty")
    rate_list = []
    for r in rates:
        if not isinstance(r.rate_pct, Decimal) or not r.rate_pct.is_finite():
            raise ValueError("invalid rate")
        rate_list.append((_parse(r.valid_from), r.rate_pct))
    if rate_list[0][0] > start:
        raise ValueError("first rate starts after the period start")
    rate_list.sort(key=lambda x: x[0])  # stable: later entries win on same date

    mov = []
    for m in movements:
        if not isinstance(m.amount, Decimal) or not m.amount.is_finite():
            raise ValueError("invalid amount")
        d = _parse(m.value_date)
        if d < start or d > end:
            raise ValueError("value date outside the period")
        mov.append((d, m.amount))

    points = {start, after}
    for d, _ in mov:
        points.add(d)
    for d, _ in rate_list:
        if start < d <= end:
            points.add(d)
    pts = sorted(points)

    total_days = _days(convention, start, after)
    denom = 365 if convention == "ACT/365" else 360

    numerator = Decimal(0)
    for i in range(len(pts) - 1):
        d = pts[i]
        n = _days(convention, d, pts[i + 1])
        bal = opening_balance + sum((a for md, a in mov if md <= d), Decimal(0))
        rate = None
        for rd, rp in rate_list:
            if rd <= d:
                rate = rp
            else:
                break
        numerator += bal * rate * n

    final_balance = opening_balance + sum((a for _, a in mov), Decimal(0))
    if final_balance < 0:
        raise ValueError("balance would become negative")

    with localcontext() as ctx:
        ctx.prec = 80
        raw = numerator / Decimal(100 * denom)
        interest = raw.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        closing = final_balance + interest

    return InterestResult(total_days, interest, closing)
