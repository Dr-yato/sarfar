from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")
LOW_VALUE_LIMIT = Decimal("800.00")


@dataclass
class ScheduleYear:
    year: int
    depreciation: Decimal
    book_value: Decimal


def depreciation_schedule(cost: Decimal, residual_value: Decimal, useful_life: int, purchase_year: int, purchase_month: int) -> list[ScheduleYear]:
    if cost <= LOW_VALUE_LIMIT:
        return [ScheduleYear(purchase_year, cost, Decimal("0.00"))]
    base = cost - residual_value
    total_months = 12 * useful_life
    months_left = total_months
    book = cost
    year = purchase_year
    months = 13 - purchase_month
    out = []
    while months_left > 0:
        months = min(months, months_left)
        months_left -= months
        if months_left == 0:
            dep = book - residual_value
        else:
            dep = (base * months / total_months).quantize(CENT, rounding=ROUND_HALF_UP)
        book -= dep
        out.append(ScheduleYear(year, dep, book))
        year += 1
        months = 12
    return out
