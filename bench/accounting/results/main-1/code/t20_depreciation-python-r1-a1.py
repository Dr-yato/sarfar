from dataclasses import dataclass
from decimal import Decimal
from fractions import Fraction
from math import floor


@dataclass
class ScheduleYear:
    year: int
    depreciation: Decimal  # EUR
    book_value: Decimal    # EUR, at the end of the year


def _round_cents(x: Fraction) -> Decimal:
    cents = floor(x * 100 + Fraction(1, 2))
    return Decimal(cents).scaleb(-2)


def depreciation_schedule(cost: Decimal, residual_value: Decimal, useful_life: int, purchase_year: int, purchase_month: int) -> list[ScheduleYear]:
    """`cost` and `residual_value` are net EUR amounts (`residual_value` may be 0 and is below
    `cost`). `useful_life` is in whole years (at least 1). The asset was bought in month
    `purchase_month` (1 to 12) of `purchase_year`. Returns one entry per year, in order."""
    zero = Decimal("0.00")
    if cost <= Decimal("800.00"):
        return [ScheduleYear(purchase_year, cost, zero)]

    total_months = useful_life * 12
    first = 13 - purchase_month
    months_list = [first]
    remaining = total_months - first
    while remaining > 0:
        m = min(12, remaining)
        months_list.append(m)
        remaining -= m

    depreciable = Fraction(cost) - Fraction(residual_value)
    book = cost
    result = []
    last_index = len(months_list) - 1
    for i, m in enumerate(months_list):
        if i == last_index:
            dep = book - residual_value
        else:
            dep = _round_cents(depreciable * m / total_months)
        book = book - dep
        result.append(ScheduleYear(purchase_year + i, dep, book))
    return result
