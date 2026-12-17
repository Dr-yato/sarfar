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


_CONVENTIONS = {"ACT/365": 365, "ACT/360": 360, "30E/360": 360}
_DATE_PATTERN = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")


def _parse_date(text: object, what: str) -> date:
    if not isinstance(text, str) or not _DATE_PATTERN.fullmatch(text):
        raise ValueError(f"{what}: expected YYYY-MM-DD, got {text!r}")
    try:
        return date.fromisoformat(text)
    except ValueError as exc:
        raise ValueError(f"{what}: invalid date {text!r}") from exc


def _check_decimal(value: object, what: str) -> Decimal:
    if isinstance(value, bool) or not isinstance(value, (Decimal, int)):
        raise ValueError(f"{what}: must be a Decimal")
    result = Decimal(value)
    if not result.is_finite():
        raise ValueError(f"{what}: must be finite")
    return result


def _days(a: date, b: date, convention: str) -> int:
    """Days from a (inclusive) to b (exclusive) under the convention."""
    if convention == "30E/360":
        da = min(a.day, 30)
        db = min(b.day, 30)
        return 360 * (b.year - a.year) + 30 * (b.month - a.month) + (db - da)
    return (b - a).days


def _round_half_up(x: Fraction) -> int:
    """Commercial rounding of a Fraction to an integer, halves away from zero."""
    negative = x < 0
    magnitude = -x if negative else x
    n = int(magnitude + Fraction(1, 2))  # floor, since magnitude >= 0
    return -n if negative else n


def period_interest(opening_balance: Decimal, period_start: str, period_end: str,
                    movements: list[Movement], rates: list[RateChange], convention: str) -> InterestResult:
    """`opening_balance` is the balance in EUR at the start of `period_start`, 0 or more.
    `period_start` is the first day of a month and `period_end` the last day of a month ("YYYY-MM-DD").
    `movements` are in booking order. `rates` is in date order; its first entry is on or before `period_start`.
    `convention` is "ACT/365", "ACT/360" or "30E/360". Raise ValueError for an error."""
    if not isinstance(convention, str) or convention not in _CONVENTIONS:
        raise ValueError(f"unsupported convention: {convention!r}")

    start = _parse_date(period_start, "period_start")
    end = _parse_date(period_end, "period_end")
    if start.day != 1:
        raise ValueError("period_start must be the first day of a month")
    after_end = end + timedelta(days=1)
    if after_end.day != 1:
        raise ValueError("period_end must be the last day of a month")
    if end < start:
        raise ValueError("period_end is before period_start")

    opening = _check_decimal(opening_balance, "opening_balance")
    if opening < 0:
        raise ValueError("opening_balance must be 0 or more")

    # Rate table: parse, check order, check coverage of the period start.
    rate_table: list[tuple[date, Fraction]] = []
    for rc in rates:
        valid_from = _parse_date(rc.valid_from, "valid_from")
        rate_pct = _check_decimal(rc.rate_pct, "rate_pct")
        rate_table.append((valid_from, Fraction(rate_pct)))
    if not rate_table:
        raise ValueError("rates must not be empty")
    for i in range(1, len(rate_table)):
        if rate_table[i][0] <= rate_table[i - 1][0]:
            raise ValueError("rates must be in strictly increasing date order")
    if rate_table[0][0] > start:
        raise ValueError("the first rate must apply on or before period_start")

    # Movements: parse, check they fall inside the period.
    moves: list[tuple[date, Decimal]] = []
    for m in movements:
        vd = _parse_date(m.value_date, "value_date")
        if vd < start or vd > end:
            raise ValueError(f"value_date {m.value_date} is outside the period")
        moves.append((vd, _check_decimal(m.amount, "amount")))

    # The balance may not go below zero on any value date.
    per_date: dict[date, Decimal] = {}
    for vd, amt in moves:
        per_date[vd] = per_date.get(vd, Decimal(0)) + amt
    running = opening
    for vd in sorted(per_date):
        running += per_date[vd]
        if running < 0:
            raise ValueError(f"balance would become negative on {vd.isoformat()}")

    # Split the period at every point where the balance or the rate changes.
    boundaries: set[date] = {start, after_end}
    boundaries.update(vd for vd, _ in moves)
    boundaries.update(d for d, _ in rate_table if start < d <= end)
    points = sorted(boundaries)

    total_days = 0
    weighted = Fraction(0)  # sum of balance * rate% * days, exact
    for a, b in zip(points, points[1:]):
        balance = opening
        for vd, amt in moves:
            if vd <= a:
                balance += amt

        rate = None
        for d, r in rate_table:
            if d <= a:
                rate = r
        if rate is None:
            raise ValueError("no rate applies on a period date")

        days = _days(a, b, convention)
        total_days += days
        weighted += Fraction(balance) * rate * days

    basis = _CONVENTIONS[convention]
    interest_cents = _round_half_up(weighted * 100 / (100 * basis))
    interest = Decimal(interest_cents).scaleb(-2)

    closing = opening + sum((amt for _, amt in moves), Decimal(0)) + interest

    return InterestResult(
        interest_days=total_days,
        interest=interest,
        closing_balance=closing,
    )
