from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP
from fractions import Fraction
import re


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


_DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")


def _parse(s: str) -> date:
    if not isinstance(s, str) or not _DATE_RE.match(s):
        raise ValueError(f"invalid date: {s!r}")
    try:
        return date.fromisoformat(s)
    except ValueError:
        raise ValueError(f"invalid date: {s!r}")


def _check_decimal(x, name: str) -> Decimal:
    if not isinstance(x, Decimal) or not x.is_finite():
        raise ValueError(f"invalid {name}")
    return x


def _days(conv: str, d1: date, d2: date) -> int:
    if conv == "30E/360":
        a = min(d1.day, 30)
        b = min(d2.day, 30)
        return 360 * (d2.year - d1.year) + 30 * (d2.month - d1.month) + (b - a)
    return (d2 - d1).days


def period_interest(opening_balance: Decimal, period_start: str, period_end: str,
                    movements: list[Movement], rates: list[RateChange], convention: str) -> InterestResult:
    if convention == "ACT/365":
        basis = 365
    elif convention == "ACT/360" or convention == "30E/360":
        basis = 360
    else:
        raise ValueError(f"unsupported convention: {convention!r}")

    _check_decimal(opening_balance, "opening balance")
    if opening_balance < 0:
        raise ValueError("negative opening balance")

    start = _parse(period_start)
    end = _parse(period_end)
    if start.day != 1:
        raise ValueError("period start must be first day of a month")
    if (end + timedelta(days=1)).day != 1:
        raise ValueError("period end must be last day of a month")
    if end < start:
        raise ValueError("period end before start")
    after = end + timedelta(days=1)

    # movements
    mv = []
    for m in movements:
        d = _parse(m.value_date)
        _check_decimal(m.amount, "amount")
        if d < start or d > end:
            raise ValueError("movement outside the period")
        mv.append((d, m.amount))

    # rates
    if not rates:
        raise ValueError("empty rate table")
    rt = []
    prev = None
    for r in rates:
        d = _parse(r.valid_from)
        _check_decimal(r.rate_pct, "rate")
        if r.rate_pct < 0:
            raise ValueError("negative rate")
        if prev is not None and d < prev:
            raise ValueError("rates not in date order")
        prev = d
        rt.append((d, r.rate_pct))
    if rt[0][0] > start:
        raise ValueError("no rate for the period start")

    # day-by-day balance check (end-of-day balances after netting same-date movements)
    bal = opening_balance
    for d in sorted({d for d, _ in mv}):
        bal = opening_balance + sum((a for dd, a in mv if dd <= d), Decimal(0))
        if bal < 0:
            raise ValueError("balance would become negative")

    points = {start, after}
    for d, _ in mv:
        points.add(d)
    for d, _ in rt:
        if start < d <= end:
            points.add(d)
    pts = sorted(points)

    total = Fraction(0)
    for i in range(len(pts) - 1):
        d1, d2 = pts[i], pts[i + 1]
        balance = opening_balance + sum((a for dd, a in mv if dd <= d1), Decimal(0))
        rate = None
        for rd, rp in rt:
            if rd <= d1:
                rate = rp
            else:
                break
        n = _days(convention, d1, d2)
        total += Fraction(balance) * Fraction(rate) / 100 * n / basis

    cents = total * 100
    num, den = cents.numerator, cents.denominator
    # round half up (away from zero for negatives)
    sign = -1 if num < 0 else 1
    q = (abs(num) * 2 + den) // (2 * den)
    interest = (Decimal(sign * q)).scaleb(-2)
    interest = interest.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)

    end_balance = opening_balance + sum((a for _, a in mv), Decimal(0))
    closing = end_balance + interest

    return InterestResult(
        interest_days=_days(convention, start, after),
        interest=interest,
        closing_balance=closing,
    )
