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


_DATE_RE = re.compile(r"\d{4}-\d{2}-\d{2}")
_CONVENTIONS = ("ACT/365", "ACT/360", "30E/360")


def _parse_date(text: object, what: str) -> date:
    if not isinstance(text, str) or not _DATE_RE.fullmatch(text):
        raise ValueError(f"invalid {what}: {text!r}")
    try:
        return date.fromisoformat(text)
    except ValueError:
        raise ValueError(f"invalid {what}: {text!r}") from None


def _to_decimal(value: object, what: str) -> Decimal:
    if isinstance(value, bool):
        raise ValueError(f"{what} must be a number, not a bool")
    if isinstance(value, int):
        return Decimal(value)
    if isinstance(value, Decimal):
        if not value.is_finite():
            raise ValueError(f"{what} must be finite")
        return value
    raise ValueError(f"{what} must be a Decimal")


def _is_month_start(d: date) -> bool:
    return d.day == 1


def _is_month_end(d: date) -> bool:
    return (d + timedelta(days=1)).day == 1


def _day_index_30e360(d: date) -> int:
    # Every month has 30 days, the 31st counts as the 30th.
    return 360 * d.year + 30 * d.month + min(d.day, 30)


def _days_between(a: date, b: date, convention: str) -> int:
    if convention == "30E/360":
        return _day_index_30e360(b) - _day_index_30e360(a)
    return (b - a).days


def period_interest(opening_balance: Decimal, period_start: str, period_end: str,
                    movements: list[Movement], rates: list[RateChange], convention: str) -> InterestResult:
    """`opening_balance` is the balance in EUR at the start of `period_start`, 0 or more.
    `period_start` is the first day of a month and `period_end` the last day of a month ("YYYY-MM-DD").
    `movements` are in booking order. `rates` is in date order; its first entry is on or before `period_start`.
    `convention` is "ACT/365", "ACT/360" or "30E/360". Raise ValueError for an error."""
    if convention not in _CONVENTIONS:
        raise ValueError(f"unsupported convention: {convention!r}")

    opening = _to_decimal(opening_balance, "opening_balance")
    if opening < 0:
        raise ValueError("opening_balance must be 0 or more")

    start = _parse_date(period_start, "period_start")
    end = _parse_date(period_end, "period_end")
    if not _is_month_start(start):
        raise ValueError("period_start must be the first day of a month")
    if not _is_month_end(end):
        raise ValueError("period_end must be the last day of a month")
    if end < start:
        raise ValueError("period_end is before period_start")
    first_after = end + timedelta(days=1)

    # Rate table
    if not rates:
        raise ValueError("the rate table is empty")
    rate_table: list[tuple[date, Decimal]] = []
    for r in rates:
        rd = _parse_date(r.valid_from, "rate valid_from")
        rp = _to_decimal(r.rate_pct, "rate_pct")
        rate_table.append((rd, rp))
    rate_table.sort(key=lambda t: t[0])
    for i in range(1, len(rate_table)):
        if rate_table[i][0] == rate_table[i - 1][0]:
            raise ValueError("duplicate rate valid_from date")
    if rate_table[0][0] > start:
        raise ValueError("no rate applies on the first day of the period")

    def rate_on(d: date) -> Decimal:
        current = None
        for rd, rp in rate_table:
            if rd <= d:
                current = rp
            else:
                break
        if current is None:
            raise ValueError("no rate applies on the given date")
        return current

    # Movements, aggregated by value date
    deltas: dict[date, Decimal] = {}
    for m in movements:
        vd = _parse_date(m.value_date, "value_date")
        if not (start <= vd <= end):
            raise ValueError(f"value date {m.value_date} is outside the period")
        amt = _to_decimal(m.amount, "amount")
        deltas[vd] = deltas.get(vd, Decimal(0)) + amt

    # Breakpoints where the balance or the rate changes, plus the end of the period
    points = {start, first_after}
    points.update(deltas.keys())
    points.update(rd for rd, _ in rate_table if start < rd <= end)
    ordered = sorted(points)

    basis = 360 if convention == "ACT/360" else 365
    if convention == "30E/360":
        basis = 360

    with localcontext() as ctx:
        ctx.prec = 60
        numerator = Decimal(0)
        running = opening
        for idx in range(len(ordered) - 1):
            a = ordered[idx]
            b = ordered[idx + 1]
            running += deltas.get(a, Decimal(0))
            if running < 0:
                raise ValueError("balance would become negative")
            days = _days_between(a, b, convention)
            numerator += running * rate_on(a) * days

        total_days = _days_between(start, first_after, convention)
        raw = numerator / (Decimal(100) * basis)
        interest = raw.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
        closing = running + interest

    return InterestResult(interest_days=total_days, interest=interest, closing_balance=closing)
