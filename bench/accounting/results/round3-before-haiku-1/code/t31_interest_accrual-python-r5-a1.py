import math
import re
from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal
from fractions import Fraction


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


_BASIS = {"ACT/365": 365, "ACT/360": 360, "30E/360": 360}
_DATE_RE = re.compile(r"\d{4}-\d{2}-\d{2}")


def _parse_date(text) -> date:
    if not isinstance(text, str) or _DATE_RE.fullmatch(text) is None:
        raise ValueError(f"invalid date: {text!r}")
    try:
        return date.fromisoformat(text)
    except ValueError as exc:
        raise ValueError(f"invalid date: {text!r}") from exc


def _dc_30e360_point(d: date) -> int:
    day = 30 if d.day == 31 else d.day
    return 360 * d.year + 30 * d.month + day


def _days_between(a: date, b: date, convention: str) -> int:
    """Interest days from a (inclusive) to b (exclusive) under the convention."""
    if convention in ("ACT/365", "ACT/360"):
        return (b - a).days
    # 30E/360
    return _dc_30e360_point(b) - _dc_30e360_point(a)


def _rate_on(rate_list: list, d: date) -> Decimal:
    current = None
    for valid_from, rate in rate_list:
        if valid_from <= d:
            current = rate
        else:
            break
    if current is None:
        raise ValueError("no rate applies to the period")
    return current


def period_interest(opening_balance: Decimal, period_start: str, period_end: str,
                    movements: list[Movement], rates: list[RateChange], convention: str) -> InterestResult:
    """`opening_balance` is the balance in EUR at the start of `period_start`, 0 or more.
    `period_start` is the first day of a month and `period_end` the last day of a month ("YYYY-MM-DD").
    `movements` are in booking order. `rates` is in date order; its first entry is on or before `period_start`.
    `convention` is "ACT/365", "ACT/360" or "30E/360". Raise ValueError for an error."""
    if convention not in _BASIS:
        raise ValueError(f"unsupported convention: {convention!r}")
    basis = _BASIS[convention]

    start = _parse_date(period_start)
    end = _parse_date(period_end)
    if start.day != 1:
        raise ValueError("period_start must be the first day of a month")
    if (end + timedelta(days=1)).day != 1:
        raise ValueError("period_end must be the last day of a month")
    if end < start:
        raise ValueError("period_end is before period_start")
    end_excl = end + timedelta(days=1)

    if not isinstance(opening_balance, Decimal) or not opening_balance.is_finite():
        raise ValueError("opening balance must be a finite amount")
    if opening_balance < 0:
        raise ValueError("opening balance must not be negative")

    # Rates: parse, sort, reject duplicates, require a rate on or before period start.
    rate_list: list[tuple[date, Decimal]] = []
    for r in rates:
        d = _parse_date(r.valid_from)
        if not isinstance(r.rate_pct, Decimal) or not r.rate_pct.is_finite():
            raise ValueError("rate must be a finite percentage")
        rate_list.append((d, r.rate_pct))
    rate_list.sort(key=lambda item: item[0])
    for i in range(1, len(rate_list)):
        if rate_list[i][0] == rate_list[i - 1][0]:
            raise ValueError("duplicate rate date")
    if not rate_list or rate_list[0][0] > start:
        raise ValueError("no rate applies on the first day of the period")

    # Movements: validate, group by value date (sum is order-independent).
    deltas: dict[date, Decimal] = {}
    for m in movements:
        d = _parse_date(m.value_date)
        if d < start or d > end:
            raise ValueError("movement value date outside the period")
        if not isinstance(m.amount, Decimal) or not m.amount.is_finite():
            raise ValueError("movement amount must be a finite amount")
        deltas[d] = deltas.get(d, Decimal(0)) + m.amount

    # Breakpoints: period bounds, movement value dates, rate changes inside the period.
    points = {start, end_excl}
    points.update(deltas.keys())
    points.update(d for d, _ in rate_list if start < d <= end)
    pts = sorted(points)

    balance = opening_balance
    total_days = 0
    interest_exact = Fraction(0)

    for i in range(len(pts) - 1):
        a = pts[i]
        b = pts[i + 1]
        if a in deltas:
            balance += deltas[a]
        if balance < 0:
            raise ValueError("balance would become negative")
        rate = _rate_on(rate_list, a)
        days = _days_between(a, b, convention)
        total_days += days
        interest_exact += (Fraction(balance) * Fraction(rate) * days) / (100 * basis)

    # Round once, commercially (half away from zero), to the cent.
    scaled = interest_exact * 100
    negative = scaled < 0
    cents = math.floor(abs(scaled) + Fraction(1, 2))
    if negative:
        cents = -cents
    interest = Decimal(cents).scaleb(-2).quantize(Decimal("0.01"))

    closing = balance + interest
    return InterestResult(interest_days=total_days, interest=interest, closing_balance=closing)
