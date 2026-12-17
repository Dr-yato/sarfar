from dataclasses import dataclass
from decimal import Decimal
from datetime import date, timedelta
from fractions import Fraction
import calendar
import math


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
    try:
        if not isinstance(s, str) or len(s) != 10:
            raise ValueError
        return date.fromisoformat(s)
    except (ValueError, TypeError):
        raise ValueError(f"invalid date: {s!r}")


def _check_dec(x) -> Decimal:
    if not isinstance(x, Decimal) or not x.is_finite():
        raise ValueError("invalid decimal amount")
    return x


def _days(a: date, b: date, convention: str) -> int:
    if convention == "30E/360":
        d1 = min(a.day, 30)
        d2 = min(b.day, 30)
        return 360 * (b.year - a.year) + 30 * (b.month - a.month) + (d2 - d1)
    return (b - a).days


def period_interest(opening_balance: Decimal, period_start: str, period_end: str,
                    movements: list[Movement], rates: list[RateChange], convention: str) -> InterestResult:
    if convention not in ("ACT/365", "ACT/360", "30E/360"):
        raise ValueError("unsupported day-count convention")
    denom = 365 if convention == "ACT/365" else 360

    start = _parse(period_start)
    end = _parse(period_end)
    if start.day != 1:
        raise ValueError("period start must be the first day of a month")
    if end.day != calendar.monthrange(end.year, end.month)[1]:
        raise ValueError("period end must be the last day of a month")
    if end < start:
        raise ValueError("period end before start")

    opening = _check_dec(opening_balance)
    if opening < 0:
        raise ValueError("negative opening balance")

    mv = []
    for m in movements:
        d = _parse(m.value_date)
        if d < start or d > end:
            raise ValueError("movement outside the period")
        mv.append((d, _check_dec(m.amount)))

    rl = []
    for r in rates:
        rate = _check_dec(r.rate_pct)
        if rate < 0:
            raise ValueError("negative rate")
        rl.append((_parse(r.valid_from), rate))
    if not rl:
        raise ValueError("no rates")
    rl.sort(key=lambda x: x[0])
    if rl[0][0] > start:
        raise ValueError("no rate applies at the period start")

    after_end = end + timedelta(days=1)

    points = {start}
    for d, _ in mv:
        points.add(d)
    for d, _ in rl:
        if start < d <= end:
            points.add(d)
    pts = sorted(points) + [after_end]

    total = Fraction(0)
    for i in range(len(pts) - 1):
        a, b = pts[i], pts[i + 1]
        bal = opening + sum((amt for d, amt in mv if d <= a), Decimal(0))
        if bal < 0:
            raise ValueError("balance would become negative")
        rate = None
        for d, r in rl:
            if d <= a:
                rate = r
            else:
                break
        days = _days(a, b, convention)
        total += Fraction(bal) * Fraction(rate) * days / (100 * denom)

    # round once, half up, to the cent (total is >= 0)
    cents = math.floor(total * 100 + Fraction(1, 2))
    interest = Decimal(cents).scaleb(-2)

    final_bal = opening + sum((amt for _, amt in mv), Decimal(0))
    if final_bal < 0:
        raise ValueError("balance would become negative")

    return InterestResult(
        interest_days=_days(start, after_end, convention),
        interest=interest,
        closing_balance=final_bal + interest,
    )
