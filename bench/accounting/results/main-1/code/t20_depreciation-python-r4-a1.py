from dataclasses import dataclass
from decimal import Decimal
from fractions import Fraction
from math import floor


@dataclass
class ScheduleYear:
    year: int
    depreciation: Decimal  # EUR
    book_value: Decimal    # EUR, at the end of the year


def _cents(d: Decimal) -> Decimal:
    return d.quantize(Decimal("0.01"))


def depreciation_schedule(cost: Decimal, residual_value: Decimal, useful_life: int, purchase_year: int, purchase_month: int) -> list[ScheduleYear]:
    """`cost` and `residual_value` are net EUR amounts (`residual_value` may be 0 and is below
    `cost`). `useful_life` is in whole years (at least 1). The asset was bought in month
    `purchase_month` (1 to 12) of `purchase_year`. Returns one entry per year, in order."""
    cost = Decimal(cost)
    residual_value = Decimal(residual_value)

    if cost <= Decimal("800.00"):
        return [ScheduleYear(purchase_year, _cents(cost), Decimal("0.00"))]

    total_months = useful_life * 12
    first = 13 - purchase_month
    month_list = [min(first, total_months)]
    remaining = total_months - month_list[0]
    while remaining > 0:
        m = min(12, remaining)
        month_list.append(m)
        remaining -= m

    depreciable = cost - residual_value
    dep_frac = Fraction(depreciable)
    result: list[ScheduleYear] = []
    book = cost
    last = len(month_list) - 1
    for i, m in enumerate(month_list):
        if i == last:
            dep = book - residual_value
        else:
            cents = dep_frac * 100 * m / total_months
            rounded = floor(cents + Fraction(1, 2))
            dep = Decimal(rounded) / Decimal(100)
        dep = _cents(dep)
        book = book - dep
        result.append(ScheduleYear(purchase_year + i, dep, _cents(book)))
    return result
