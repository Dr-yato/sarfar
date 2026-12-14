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
_ZERO = Decimal("0")
_MEAL_SHARE = {
    "breakfast": Decimal("0.20"),
    "lunch": Decimal("0.40"),
    "dinner": Decimal("0.40"),
}
_LONG_DAY = timedelta(hours=8)


def _cent(amount: Decimal) -> Decimal:
    return amount.quantize(_CENT, rounding=ROUND_HALF_UP)


def per_diem(departure: str, back_home: str, full_day: Decimal, reduced: Decimal, meals: list[Meal]) -> Allowance:
    """`departure` and `back_home` are local times "YYYY-MM-DD HH:MM"; `back_home` is after `departure`.
    `full_day` and `reduced` are the country's rates in EUR."""
    dep = datetime.strptime(departure, "%Y-%m-%d %H:%M")
    ret = datetime.strptime(back_home, "%Y-%m-%d %H:%M")
    if ret <= dep:
        raise ValueError("back_home must be after departure")

    # Meal cuts per calendar day. Each cut is rounded to the cent on its own.
    cuts: dict[date, Decimal] = {}
    seen: set[tuple[date, str]] = set()
    for meal in meals:
        if meal.kind not in _MEAL_SHARE:
            raise ValueError(f"unknown meal kind: {meal.kind!r}")
        meal_day = datetime.strptime(meal.date, "%Y-%m-%d").date()
        key = (meal_day, meal.kind)
        if key in seen:
            continue
        seen.add(key)
        cut = _cent(full_day * _MEAL_SHARE[meal.kind])
        cuts[meal_day] = cuts.get(meal_day, _ZERO) + cut

    first_day = dep.date()
    last_day = ret.date()
    n_days = (last_day - first_day).days + 1

    days: list[Decimal] = []
    for i in range(n_days):
        day = first_day + timedelta(days=i)
        if n_days == 1:
            # Same-day trip: reduced rate only if away for more than 8 hours.
            base = reduced if (ret - dep) > _LONG_DAY else _ZERO
        elif i == 0 or i == n_days - 1:
            # Departure and return days earn the reduced rate.
            base = reduced
        else:
            base = full_day
        amount = base - cuts.get(day, _ZERO)
        if amount < _ZERO:
            amount = _ZERO
        days.append(_cent(amount))

    total = _cent(sum(days, _ZERO))
    return Allowance(days=days, total=total)
