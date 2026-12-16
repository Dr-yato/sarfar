from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP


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


def _days(a: date, b: date, convention: str) -> int:
    if convention == "30E/360":
        return (b.year - a.year) * 360 + (b.month - a.month) * 30 + min(b.day, 30) - min(a.day, 30)
    return (b - a).days


def period_interest(opening_balance: Decimal, period_start: str, period_end: str,
                    movements: list[Movement], rates: list[RateChange], convention: str) -> InterestResult:
    """`opening_balance` is the balance in EUR at the start of `period_start`, 0 or more.
    `period_start` is the first day of a month and `period_end` the last day of a month ("YYYY-MM-DD").
    `movements` are in booking order. `rates` is in date order; its first entry is on or before `period_start`.
    `convention` is "ACT/365", "ACT/360" or "30E/360". Raise ValueError for an error."""
    if convention not in ("ACT/365", "ACT/360", "30E/360"):
        raise ValueError(f"unknown day-count convention {convention}")
    basis = 365 if convention == "ACT/365" else 360
    start = date.fromisoformat(period_start)
    stop = date.fromisoformat(period_end) + timedelta(days=1)   # the first day after the period

    # Every day on which the balance or the rate changes starts a new stretch.
    cuts = {start, stop}
    change = {}
    for mv in movements:
        d = date.fromisoformat(mv.value_date)
        change[d] = change.get(d, Decimal(0)) + mv.amount
        cuts.add(d)
    table = [(date.fromisoformat(r.valid_from), r.rate_pct) for r in rates]
    for d, _ in table:
        if start < d < stop:
            cuts.add(d)
    cuts = sorted(cuts)

    balance = opening_balance
    weighted = Decimal(0)   # the sum of balance x rate x days, divided once at the end
    for a, b in zip(cuts, cuts[1:]):
        balance += change.get(a, Decimal(0))
        rate = [r for d, r in table if d <= a][-1]
        weighted += balance * rate * _days(a, b, convention)
    interest = (weighted / (100 * basis)).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
    return InterestResult(_days(start, stop, convention), interest, balance + interest)
