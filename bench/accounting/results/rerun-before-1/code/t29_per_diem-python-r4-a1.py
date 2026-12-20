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
_SHARES = {
    "breakfast": Decimal("0.20"),
    "lunch": Decimal("0.40"),
    "dinner": Decimal("0.40"),
}


def per_diem(departure: str, back_home: str, full_day: Decimal, reduced: Decimal, meals: list[Meal]) -> Allowance:
    """`departure` and `back_home` are local times "YYYY-MM-DD HH:MM"; `back_home` is after `departure`.
    `full_day` and `reduced` are the country's rates in EUR."""
    fmt = "%Y-%m-%d %H:%M"
    start = datetime.strptime(departure, fmt)
    end = datetime.strptime(back_home, fmt)
    first = start.date()
    last = end.date()
    n_days = (last - first).days + 1

    # Cuts per date (each distinct meal counted once per day)
    seen = set()
    cuts: dict[str, Decimal] = {}
    for m in meals:
        kind = m.kind.strip().lower()
        if kind not in _SHARES:
            raise ValueError(f"unknown meal kind: {m.kind}")
        key = (m.date, kind)
        if key in seen:
            continue
        seen.add(key)
        cut = (full_day * _SHARES[kind]).quantize(_CENT, rounding=ROUND_HALF_UP)
        cuts[m.date] = cuts.get(m.date, Decimal("0")) + cut

    days: list[Decimal] = []
    for i in range(n_days):
        d = first + timedelta(days=i)
        if n_days == 1:
            base = reduced if (end - start) > timedelta(hours=8) else Decimal("0")
        elif i == 0 or i == n_days - 1:
            base = reduced
        else:
            base = full_day
        if base > 0:
            amount = base - cuts.get(d.isoformat(), Decimal("0"))
            if amount < 0:
                amount = Decimal("0")
        else:
            amount = Decimal("0")
        days.append(amount.quantize(_CENT, rounding=ROUND_HALF_UP))

    total = sum(days, Decimal("0")).quantize(_CENT, rounding=ROUND_HALF_UP)
    return Allowance(days=days, total=total)
