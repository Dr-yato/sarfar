from dataclasses import dataclass
from datetime import date, datetime, timedelta
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class Meal:
    date: str   # "YYYY-MM-DD", a day of the trip
    kind: str   # "breakfast", "lunch" or "dinner"


@dataclass
class Allowance:
    days: list[Decimal]  # one per calendar day, from the day of departure to the day of return
    total: Decimal


SHARE = {"breakfast": Decimal("0.20"), "lunch": Decimal("0.40"), "dinner": Decimal("0.40")}


def per_diem(departure: str, back_home: str, full_day: Decimal, reduced: Decimal, meals: list[Meal]) -> Allowance:
    """`departure` and `back_home` are local times "YYYY-MM-DD HH:MM"; `back_home` is after `departure`.
    `full_day` and `reduced` are the country's rates in EUR."""
    t0 = datetime.strptime(departure, "%Y-%m-%d %H:%M")
    t1 = datetime.strptime(back_home, "%Y-%m-%d %H:%M")
    d0, d1 = t0.date(), t1.date()
    days = []
    d = d0
    while d <= d1:
        if d0 == d1:
            base = reduced if t1 - t0 > timedelta(hours=8) else Decimal("0.00")
        elif d == d0 or d == d1:
            base = reduced
        else:
            base = full_day
        cut = sum((( full_day * SHARE[m.kind]).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
                   for m in meals if date.fromisoformat(m.date) == d), Decimal("0.00"))
        days.append(max(base - cut, Decimal("0.00")))
        d += timedelta(days=1)
    return Allowance(days, sum(days, Decimal("0.00")))
