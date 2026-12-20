from dataclasses import dataclass
from datetime import datetime, timedelta
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class Meal:
    date: str   # "YYYY-MM-DD", a day of the trip
    kind: str   # "breakfast", "lunch" or "dinner"


@dataclass
class Allowance:
    days: list[Decimal]  # one per calendar day, from the day of departure to the day of return
    total: Decimal


_CENT = Decimal("0.01")
_CUT_PCT = {
    "breakfast": Decimal("0.20"),
    "lunch": Decimal("0.40"),
    "dinner": Decimal("0.40"),
}


def _q(d: Decimal) -> Decimal:
    return d.quantize(_CENT, rounding=ROUND_HALF_UP)


def per_diem(departure: str, back_home: str, full_day: Decimal, reduced: Decimal, meals: list[Meal]) -> Allowance:
    """`departure` and `back_home` are local times "YYYY-MM-DD HH:MM"; `back_home` is after `departure`.
    `full_day` and `reduced` are the country's rates in EUR."""
    fmt = "%Y-%m-%d %H:%M"
    start = datetime.strptime(departure, fmt)
    end = datetime.strptime(back_home, fmt)
    first = start.date()
    last = end.date()
    n_days = (last - first).days + 1

    # Unique meals per date
    given: dict[str, set[str]] = {}
    for m in meals:
        given.setdefault(m.date, set()).add(m.kind)

    days: list[Decimal] = []
    for i in range(n_days):
        day = first + timedelta(days=i)
        if n_days == 1:
            base = reduced if (end - start) > timedelta(hours=8) else Decimal(0)
        elif i == 0 or i == n_days - 1:
            base = reduced
        else:
            base = full_day

        cuts = Decimal(0)
        for kind in given.get(day.isoformat(), ()):
            pct = _CUT_PCT.get(kind)
            if pct is not None:
                cuts += _q(full_day * pct)

        amount = _q(max(Decimal(0), base - cuts))
        days.append(amount)

    total = sum(days, Decimal(0))
    return Allowance(days=days, total=total)
