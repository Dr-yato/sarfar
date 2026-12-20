from dataclasses import dataclass
from datetime import date, timedelta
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
        raise ValueError("invalid date")
    try:
        return date.fromisoformat(s)
    except (ValueError, TypeError):
        raise ValueError("invalid date")


def _days(d1: date, d2: date, convention: str) -> int:
    if convention == "30E/360":
        return (360 * (d2.year - d1.year) + 30 * (d2.month - d1.month)
                + (min(d2.day, 30) - min(d1.day, 30)))
    return (d2 - d1).days


def _dec(x) -> Decimal:
    if not isinstance(x, Decimal) or not x.is_finite():
        raise ValueError("invalid decimal")
    return x


def period_interest(opening_balance: Decimal, period_start: str, period_end: str,
                    movements: list[Movement], rates: list[RateChange], convention: str) -> InterestResult:
    if convention not in ("ACT/365", "ACT/360", "30E/360"):
        raise ValueError("unsupported convention")
    basis = 365 if convention == "ACT/365" else 360

    start = _parse(period_start)
    end = _parse(period_end)
    if start.day != 1:
        raise ValueError("period start must be first of month")
    if (end + timedelta(days=1)).day != 1:
        raise ValueError("period end must be last of month")
    if end < start:
        raise ValueError("period end before start")
    after = end + timedelta(days=1)

    opening = _dec(opening_balance)
    if opening < 0:
        raise ValueError("negative opening balance")

    movs = []
    for m in movements:
        d = _parse(m.value_date)
        if d < start or d > end:
            raise ValueError("movement outside period")
        movs.append((d, _dec(m.amount)))

    if not rates:
        raise ValueError("no rates")
    rl = []
    for r in rates:
        rl.append((_parse(r.valid_from), _dec(r.rate_pct)))
        if rl[-1][1] < 0:
            raise ValueError("negative rate")
    for i in range(1, len(rl)):
        if rl[i][0] < rl[i - 1][0]:
            raise ValueError("rates not in date order")
    if rl[0][0] > start:
        raise ValueError("no rate at period start")

    points = {start, after}
    points.update(d for d, _ in movs)
    points.update(d for d, _ in rl if start < d <= end)
    pts = sorted(points)

    total_days = _days(start, after, convention)

    with localcontext() as ctx:
        ctx.prec = 80
        acc = Decimal(0)
        for i in range(len(pts) - 1):
            p = pts[i]
            bal = opening + sum((a for d, a in movs if d <= p), Decimal(0))
            if bal < 0:
                raise ValueError("negative balance")
            rate = None
            for d, r in rl:
                if d <= p:
                    rate = r
                else:
                    break
            n = _days(p, pts[i + 1], convention)
            acc += bal * rate * n
        interest = (acc / Decimal(100 * basis)).quantize(
            Decimal("0.01"), rounding=ROUND_HALF_UP)
        closing = opening + sum((a for _, a in movs), Decimal(0)) + interest

    return InterestResult(interest_days=total_days, interest=interest,
                          closing_balance=closing)
