from dataclasses import dataclass
from decimal import Decimal


@dataclass
class ScheduleYear:
    year: int
    depreciation: Decimal  # EUR
    book_value: Decimal    # EUR, at the end of the year


def depreciation_schedule(cost: Decimal, residual_value: Decimal, useful_life: int, purchase_year: int, purchase_month: int) -> list[ScheduleYear]:
    """`cost` and `residual_value` are net EUR amounts (`residual_value` may be 0 and is below
    `cost`). `useful_life` is in whole years (at least 1). The asset was bought in month
    `purchase_month` (1 to 12) of `purchase_year`. Returns one entry per year, in order."""
    ...
