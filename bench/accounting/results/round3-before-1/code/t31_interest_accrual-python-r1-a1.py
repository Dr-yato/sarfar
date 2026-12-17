from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP, localcontext
import calendar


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
    if not isinstance(s, str):
        raise ValueError("invalid date")
    try:
        return date.fromisoformat(s)
    except ValueError:
        raise ValueError(f"invalid date: {s!r}")


def _days(a: date, b: date, convention: str) -> int:
    if convention in ("ACT/365", "ACT/360"):
        return (b - a).days
    d1 = min(a.day, 30)
    d2 = min(b.day, 30)
    return 360 * (b.year - a.year) + 30 * (b.month - a.month) + (d2 - d1)


def period_interest(opening_balance: Decimal, period_start: str, period_end: str,
                    movements: list[Movement], rates: list[RateChange], convention: str) -> InterestResult:
    if convention not in ("ACT/365", "ACT/360", "30E/360"):
        raise ValueError("unsupported day-count convention")
    basis = 365 if convention == "ACT/365" else 360

    start = _parse(period_start)
    end = _parse(period_end)
    if start.day != 1:
        raise ValueError("period_start must be the first day of a month")
    if end.day != calendar.monthrange(end.year, end.month)[1]:
        raise ValueError("period_end must be the last day of a month")
    if end < start:
        raise ValueError("period_end before period_start")
    if opening_balance < 0:
        raise ValueError("negative opening balance")
    stop = end + timedelta(days=1)

    if not rates:
        raise ValueError("no rates")
    rate_list = sorted(((_parse(r.valid_from), r.rate_pct) for r in rates), key=lambda x: x[0])
    if rate_list[0][0] > start:
        raise ValueError("no rate applies at period start")

    by_date: dict[date, Decimal] = {}
    for m in movements:
        d = _parse(m.value_date)
        if d < start or d > end:
            raise ValueError("movement value date outside the period")
        by_date[d] = by_date.get(d, Decimal(0)) + m.amount

    points = {start}
    points.update(by_date.keys())
    for d, _ in rate_list:
        if start < d <= end:
            points.add(d)
    pts = sorted(points) + [stop]

    def rate_at(d: date) -> Decimal:
        r = rate_list[0][1]
        for vd, rp in rate_list:
            if vd <= d:
                r = rp
            else:
                break
        return r

    balance = opening_balance
    numerator = Decimal(0)
    with localcontext() as ctx:
        ctx.prec = 80
        for i in range(len(pts) - 1):
            a, b = pts[i], pts[i + 1]
            balance += by_date.get(a, Decimal(0))
            if balance < 0:
                raise ValueError("balance would become negative")
            n = _days(a, b, convention)
            numerator += balance * rate_at(a) * n
        raw = numerator / Decimal(basis * 100)
        interest = raw.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        closing = balance + interest

    return InterestResult(
        interest_days=_days(start, stop, convention),
        interest=interest,
        closing_balance=closing,
    )
