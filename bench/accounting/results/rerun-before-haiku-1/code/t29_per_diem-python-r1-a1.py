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
_MEAL_SHARE = {
    "breakfast": Decimal("0.20"),
    "lunch": Decimal("0.40"),
    "dinner": Decimal("0.40"),
}
_SAME_DAY_MIN_SECONDS = 8 * 3600


def _to_cents(amount: Decimal) -> Decimal:
    return amount.quantize(_CENT, rounding=ROUND_HALF_UP)


def per_diem(departure: str, back_home: str, full_day: Decimal, reduced: Decimal, meals: list[Meal]) -> Allowance:
    """`departure` and `back_home` are local times "YYYY-MM-DD HH:MM"; `back_home` is after `departure`.
    `full_day` and `reduced` are the country's rates in EUR."""
    dep = datetime.strptime(departure, "%Y-%m-%d %H:%M")
    back = datetime.strptime(back_home, "%Y-%m-%d %H:%M")
    if back <= dep:
        raise ValueError("back_home must be after departure")

    first_day = dep.date()
    last_day = back.date()
    span = (last_day - first_day).days

    # A meal counts once per (date, kind), however many times it is listed.
    given: set[tuple[str, str]] = set()
    for meal in meals:
        if meal.kind not in _MEAL_SHARE:
            raise ValueError(f"unknown meal kind: {meal.kind!r}")
        given.add((meal.date, meal.kind))

    full_day = Decimal(full_day)
    reduced = Decimal(reduced)
    zero = Decimal("0.00")

    days: list[Decimal] = []
    for offset in range(span + 1):
        day_str = (first_day + timedelta(days=offset)).isoformat()

        if span == 0:
            elapsed = (back - dep).total_seconds()
            base = reduced if elapsed > _SAME_DAY_MIN_SECONDS else zero
        elif offset == 0 or offset == span:
            base = reduced
        else:
            base = full_day

        cut = zero
        for kind, share in _MEAL_SHARE.items():
            if (day_str, kind) in given:
                cut += _to_cents(full_day * share)

        amount = base - cut
        if amount < zero:
            amount = zero
        days.append(_to_cents(amount))

    total = _to_cents(sum(days, zero))
    return Allowance(days=days, total=total)
