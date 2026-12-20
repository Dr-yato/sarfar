import re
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


_BASIS = {"ACT/365": 365, "ACT/360": 360, "30E/360": 360}


def _parse_date(text, what: str) -> date:
    if not isinstance(text, str) or re.fullmatch(r"[0-9]{4}-[0-9]{2}-[0-9]{2}", text) is None:
        raise ValueError(f"{what}: not a YYYY-MM-DD date: {text!r}")
    try:
        return date.fromisoformat(text)
    except ValueError as exc:
        raise ValueError(f"{what}: invalid date {text!r}") from exc


def _to_decimal(value, what: str) -> Decimal:
    if isinstance(value, bool):
        raise ValueError(f"{what} must be a Decimal, not bool")
    if isinstance(value, int):
        return Decimal(value)
    if isinstance(value, Decimal) and value.is_finite():
        return value
    raise ValueError(f"{what} must be a finite Decimal")


def _days360(a: date, b: date) -> int:
    d1 = min(a.day, 30)
    d2 = min(b.day, 30)
    return 360 * (b.year - a.year) + 30 * (b.month - a.month) + (d2 - d1)


def _day_count(a: date, b: date, convention: str) -> int:
    if convention == "30E/360":
        return _days360(a, b)
    return (b - a).days


def period_interest(opening_balance: Decimal, period_start: str, period_end: str,
                    movements: list[Movement], rates: list[RateChange], convention: str) -> InterestResult:
    """`opening_balance` is the balance in EUR at the start of `period_start`, 0 or more.
    `period_start` is the first day of a month and `period_end` the last day of a month ("YYYY-MM-DD").
    `movements` are in booking order. `rates` is in date order; its first entry is on or before `period_start`.
    `convention` is "ACT/365", "ACT/360" or "30E/360". Raise ValueError for an error."""
    if convention not in _BASIS:
        raise ValueError(f"unsupported day-count convention: {convention!r}")
    basis = _BASIS[convention]

    start = _parse_date(period_start, "period_start")
    end = _parse_date(period_end, "period_end")
    if start.day != 1:
        raise ValueError("period_start must be the first day of a month")
    first_after = end + timedelta(days=1)
    if first_after.day != 1:
        raise ValueError("period_end must be the last day of a month")
    if end < start:
        raise ValueError("period_end is before period_start")

    opening = _to_decimal(opening_balance, "opening_balance")
    if opening < 0:
        raise ValueError("opening_balance must not be negative")

    moves: list[tuple[date, Decimal]] = []
    for m in movements:
        vd = _parse_date(m.value_date, "value_date")
        if not (start <= vd <= end):
            raise ValueError(f"value_date {m.value_date!r} is outside the period")
        moves.append((vd, _to_decimal(m.amount, "amount")))

    if not rates:
        raise ValueError("rate table is empty")
    rate_table: list[tuple[date, Decimal]] = []
    prev = None
    for rc in rates:
        d = _parse_date(rc.valid_from, "valid_from")
        if prev is not None and d <= prev:
            raise ValueError("rate table dates must be strictly increasing")
        prev = d
        rate_table.append((d, _to_decimal(rc.rate_pct, "rate_pct")))
    if rate_table[0][0] > start:
        raise ValueError("no rate applies on period_start")

    def rate_on(d: date) -> Decimal:
        current = None
        for rd, r in rate_table:
            if rd <= d:
                current = r
            else:
                break
        if current is None:
            raise ValueError("no rate applies on date")
        return current

    breakpoints = {start, first_after}
    breakpoints.update(vd for vd, _ in moves)
    breakpoints.update(rd for rd, _ in rate_table if start < rd < first_after)
    points = sorted(breakpoints)

    with localcontext() as ctx:
        ctx.prec = 80
        numerator = Decimal(0)
        total_days = 0
        for a, b in zip(points, points[1:]):
            balance = opening + sum((amt for vd, amt in moves if vd <= a), Decimal(0))
            if balance < 0:
                raise ValueError(f"balance would become negative on {a.isoformat()}")
            days = _day_count(a, b, convention)
            total_days += days
            numerator += balance * rate_on(a) * days

        raw = numerator / (Decimal(100) * basis)
        interest = raw.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        closing = opening + sum((amt for _, amt in moves), Decimal(0)) + interest

    return InterestResult(interest_days=total_days, interest=interest, closing_balance=closing)
