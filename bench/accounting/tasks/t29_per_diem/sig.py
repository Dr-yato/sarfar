from dataclasses import dataclass
from decimal import Decimal


@dataclass
class Meal:
    date: str   # "YYYY-MM-DD", a day of the trip
    kind: str   # "breakfast", "lunch" or "dinner"


@dataclass
class Allowance:
    days: list[Decimal]  # one per calendar day, from the day of departure to the day of return
    total: Decimal


def per_diem(departure: str, back_home: str, full_day: Decimal, reduced: Decimal, meals: list[Meal]) -> Allowance:
    """`departure` and `back_home` are local times "YYYY-MM-DD HH:MM"; `back_home` is after `departure`.
    `full_day` and `reduced` are the country's rates in EUR."""
    ...
