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


_CENT = Decimal("0.01")
_MEAL_SHARE = {
    "breakfast": Decimal("0.20"),
    "lunch": Decimal("0.40"),
    "dinner": Decimal("0.40"),
}
_REDUCED_THRESHOLD = timedelta(hours=8)


def _meal_cut(kind: str, full_day: Decimal) -> Decimal:
    share = _MEAL_SHARE.get(kind)
    if share is None:
        raise ValueError(f"unknown meal kind: {kind!r}")
    return (full_day * share).quantize(_CENT, rounding=ROUND_HALF_UP)


def per_diem(departure: str, back_home: str, full_day: Decimal, reduced: Decimal, meals: list[Meal]) -> Allowance:
    """`departure` and `back_home` are local times "YYYY-MM-DD HH:MM"; `back_home` is after `departure`.
    `full_day` and `reduced` are the country's rates in EUR."""
    dep = datetime.strptime(departure, "%Y-%m-%d %H:%M")
    back = datetime.strptime(back_home, "%Y-%m-%d %H:%M")
    if back <= dep:
        raise ValueError("back_home must be after departure")

    first = dep.date()
    last = back.date()
    span = (last - first).days + 1

    # Total meal cut per calendar day of the trip.
    cuts: dict[date, Decimal] = {}
    for meal in meals:
        cut = _meal_cut(meal.kind, full_day)
        meal_day = date.fromisoformat(meal.date)
        if first <= meal_day <= last:
            cuts[meal_day] = cuts.get(meal_day, Decimal(0)) + cut

    days: list[Decimal] = []
    for i in range(span):
        day = first + timedelta(days=i)

        if span == 1:
            # Same-day trip: reduced rate only if away for more than 8 hours.
            earns_reduced = (back - dep) > _REDUCED_THRESHOLD
            base = reduced if earns_reduced else Decimal(0)
        elif i == 0 or i == span - 1:
            # Departure day and return day each earn the reduced rate.
            base = reduced
        else:
            base = full_day

        amount = base - cuts.get(day, Decimal(0))
        days.append(max(amount, Decimal(0)))

    total = sum(days, Decimal(0))
    return Allowance(days=days, total=total)
