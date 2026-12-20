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
_CUT_SHARE = {
    "breakfast": Decimal("0.20"),
    "lunch": Decimal("0.40"),
    "dinner": Decimal("0.40"),
}
_REDUCED_MIN_HOURS = timedelta(hours=8)


def _cut(full_day: Decimal, kind: str) -> Decimal:
    """Deduction for one meal, taken from the full-day rate and rounded commercially to the cent."""
    return (full_day * _CUT_SHARE[kind]).quantize(_CENT, rounding=ROUND_HALF_UP)


def per_diem(departure: str, back_home: str, full_day: Decimal, reduced: Decimal, meals: list[Meal]) -> Allowance:
    """`departure` and `back_home` are local times "YYYY-MM-DD HH:MM"; `back_home` is after `departure`.
    `full_day` and `reduced` are the country's rates in EUR."""
    start = datetime.strptime(departure, "%Y-%m-%d %H:%M")
    end = datetime.strptime(back_home, "%Y-%m-%d %H:%M")
    if end <= start:
        raise ValueError("back_home must be after departure")

    for meal in meals:
        if meal.kind not in _CUT_SHARE:
            raise ValueError(f"unknown meal kind: {meal.kind!r}")

    first_day = start.date()
    last_day = end.date()
    day_count = (last_day - first_day).days + 1

    # A meal of a given kind is either given on a day or not, so count each (day, kind) once.
    given = {(date.fromisoformat(m.date), m.kind) for m in meals}

    days: list[Decimal] = []
    for i in range(day_count):
        current = first_day + timedelta(days=i)

        if day_count == 1:
            # Same calendar day: reduced rate only if away for more than 8 hours.
            base = reduced if (end - start) > _REDUCED_MIN_HOURS else Decimal("0")
        elif i == 0 or i == day_count - 1:
            # Departure day and return day each earn the reduced rate.
            base = reduced
        else:
            base = full_day

        cuts = sum(
            (_cut(full_day, kind) for (meal_day, kind) in given if meal_day == current),
            Decimal("0"),
        )

        amount = base - cuts
        if amount < 0:
            amount = Decimal("0")
        days.append(amount.quantize(_CENT, rounding=ROUND_HALF_UP))

    total = sum(days, Decimal("0")).quantize(_CENT, rounding=ROUND_HALF_UP)
    return Allowance(days=days, total=total)
