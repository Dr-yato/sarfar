import re
from dataclasses import dataclass
from datetime import date, timedelta
from decimal import Decimal, ROUND_HALF_UP, localcontext
from decimal import Decimal  # noqa: F811  (kept as written in the required declarations)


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


_DATE_RE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")
_BASES = {"ACT/365": 365, "ACT/360": 360, "30E/360": 360}


def _parse_date(text: str, what: str) -> date:
    if not isinstance(text, str) or not _DATE_RE.fullmatch(text):
        raise ValueError(f"{what}: invalid date {text!r}")
    try:
        return date.fromisoformat(text)
    except ValueError as exc:
        raise ValueError(f"{what}: invalid date {text!r}") from exc


def _to_decimal(value, what: str) -> Decimal:
    if isinstance(value, bool):
        raise ValueError(f"{what} must be a Decimal")
    if isinstance(value, int):
        return Decimal(value)
    if isinstance(value, Decimal):
        if not value.is_finite():
            raise ValueError(f"{what} must be finite")
        return value
    raise ValueError(f"{what} must be a Decimal")


def _30e_key(d: date) -> int:
    # 30E/360: every month has 30 days, the 31st counts as the 30th.
    return 360 * d.year + 30 * d.month + min(d.day, 30)


def _days(convention: str, a: date, b: date) -> int:
    """Days from a up to, not including, b, counted by the convention (a <= b)."""
    if convention == "30E/360":
        return _30e_key(b) - _30e_key(a)
    return (b - a).days


def period_interest(opening_balance: Decimal, period_start: str, period_end: str,
                    movements: list[Movement], rates: list[RateChange], convention: str) -> InterestResult:
    """`opening_balance` is the balance in EUR at the start of `period_start`, 0 or more.
    `period_start` is the first day of a month and `period_end` the last day of a month ("YYYY-MM-DD").
    `movements` are in booking order. `rates` is in date order; its first entry is on or before `period_start`.
    `convention` is "ACT/365", "ACT/360" or "30E/360". Raise ValueError for an error."""
    if not isinstance(convention, str) or convention not in _BASES:
        raise ValueError(f"unsupported day-count convention: {convention!r}")
    basis = _BASES[convention]

    start = _parse_date(period_start, "period_start")
    end = _parse_date(period_end, "period_end")
    if start.day != 1:
        raise ValueError("period_start must be the first day of a month")
    if (end + timedelta(days=1)).day != 1:
        raise ValueError("period_end must be the last day of a month")
    if start > end:
        raise ValueError("period_start is after period_end")
    stop = end + timedelta(days=1)  # first day after the period

    opening = _to_decimal(opening_balance, "opening_balance")
    if opening < 0:
        raise ValueError("opening balance must be 0 or more")

    # Net movement per value date (several movements may share a value date).
    deltas: dict[date, Decimal] = {}
    for m in movements:
        vd = _parse_date(m.value_date, "movement value_date")
        if not (start <= vd <= end):
            raise ValueError(f"movement value date {m.value_date} is outside the period")
        amount = _to_decimal(m.amount, "movement amount")
        deltas[vd] = deltas.get(vd, Decimal(0)) + amount

    # Rate table: ordered by date, first entry on or before period_start.
    if not rates:
        raise ValueError("rate table is empty")
    rate_table: list[tuple[date, Decimal]] = []
    for r in rates:
        rd = _parse_date(r.valid_from, "rate valid_from")
        rp = _to_decimal(r.rate_pct, "rate_pct")
        rate_table.append((rd, rp))
    for i in range(1, len(rate_table)):
        if rate_table[i][0] <= rate_table[i - 1][0]:
            raise ValueError("rate table must be in strictly ascending date order")
    if rate_table[0][0] > start:
        raise ValueError("no rate applies on period_start")

    # Breakpoints where the balance or the rate may change.
    points = {start, stop}
    points.update(deltas.keys())
    points.update(d for d, _ in rate_table if start < d <= end)
    ordered = sorted(points)

    interest_raw = Decimal(0)
    balance = opening
    ri = 0
    with localcontext() as ctx:
        ctx.prec = 50
        for a, b in zip(ordered, ordered[1:]):
            if a in deltas:
                balance += deltas[a]
            if balance < 0:
                raise ValueError("balance becomes negative during the period")
            while ri + 1 < len(rate_table) and rate_table[ri + 1][0] <= a:
                ri += 1
            rate_pct = rate_table[ri][1]
            days = _days(convention, a, b)
            if days:
                interest_raw += balance * rate_pct * days / (Decimal(100) * basis)

        interest_days = _days(convention, start, stop)
        interest = interest_raw.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)

        total_movements = sum(deltas.values(), Decimal(0))
        closing_balance = opening + total_movements + interest

    return InterestResult(
        interest_days=interest_days,
        interest=interest,
        closing_balance=closing_balance,
    )
