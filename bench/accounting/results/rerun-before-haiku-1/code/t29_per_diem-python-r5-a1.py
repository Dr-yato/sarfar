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


CENT = Decimal("0.01")
ZERO = Decimal("0")
LONG_DAY_THRESHOLD = timedelta(hours=8)
MEAL_SHARE = {
    "breakfast": Decimal("0.20"),
    "lunch": Decimal("0.40"),
    "dinner": Decimal("0.40"),
}


def _meal_cut(full_day: Decimal, kind: str) -> Decimal:
    """Cut for one meal, taken from the full-day rate and rounded commercially to the cent."""
    return (full_day * MEAL_SHARE[kind]).quantize(CENT, rounding=ROUND_HALF_UP)


def _base_allowances(start: date, end: date, dep: datetime, ret: datetime,
                     full_day: Decimal, reduced: Decimal) -> list[Decimal]:
    """Allowance for each calendar day before meal cuts."""
    day_count = (end - start).days + 1
    if day_count == 1:
        if ret - dep > LONG_DAY_THRESHOLD:
            return [reduced]
        return [ZERO]
    # Departure day and return day earn the reduced rate; days in between earn the full rate.
    return [reduced] + [full_day] * (day_count - 2) + [reduced]


def per_diem(departure: str, back_home: str, full_day: Decimal, reduced: Decimal, meals: list[Meal]) -> Allowance:
    """`departure` and `back_home` are local times "YYYY-MM-DD HH:MM"; `back_home` is after `departure`.
    `full_day` and `reduced` are the country's rates in EUR."""
    dep = datetime.strptime(departure, "%Y-%m-%d %H:%M")
    ret = datetime.strptime(back_home, "%Y-%m-%d %H:%M")
    if ret <= dep:
        raise ValueError("back_home must be after departure")

    start = dep.date()
    end = ret.date()

    base = _base_allowances(start, end, dep, ret, full_day, reduced)

    # Each (day, kind) pair counts once: a meal either was given that day or it was not.
    given: set[tuple[date, str]] = set()
    for meal in meals:
        if meal.kind not in MEAL_SHARE:
            raise ValueError(f"unknown meal kind: {meal.kind!r}")
        given.add((date.fromisoformat(meal.date), meal.kind))

    cuts: dict[date, Decimal] = {}
    for day, kind in given:
        cuts[day] = cuts.get(day, ZERO) + _meal_cut(full_day, kind)

    days: list[Decimal] = []
    for offset, base_amount in enumerate(base):
        day = start + timedelta(days=offset)
        cut = cuts.get(day, ZERO)
        # An allowance never goes below zero; the rest of the trip is unaffected.
        days.append(max(ZERO, base_amount - cut))

    total = sum(days, ZERO)
    return Allowance(days=days, total=total)
