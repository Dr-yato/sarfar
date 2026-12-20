from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class ScheduleYear:
    year: int
    depreciation: Decimal  # EUR
    book_value: Decimal    # EUR, at the end of the year


CENT = Decimal("0.01")
LOW_VALUE_LIMIT = Decimal("800.00")


def _cents(amount: Decimal) -> Decimal:
    return amount.quantize(CENT, rounding=ROUND_HALF_UP)


def depreciation_schedule(cost: Decimal, residual_value: Decimal, useful_life: int, purchase_year: int, purchase_month: int) -> list[ScheduleYear]:
    """`cost` and `residual_value` are net EUR amounts (`residual_value` may be 0 and is below
    `cost`). `useful_life` is in whole years (at least 1). The asset was bought in month
    `purchase_month` (1 to 12) of `purchase_year`. Returns one entry per year, in order."""
    if not 1 <= purchase_month <= 12:
        raise ValueError("purchase_month must be between 1 and 12")
    if useful_life < 1:
        raise ValueError("useful_life must be at least 1")

    # Low-value assets are expensed in full in the year of purchase.
    if cost <= LOW_VALUE_LIMIT:
        return [ScheduleYear(purchase_year, _cents(cost), Decimal("0.00"))]

    depreciable = cost - residual_value
    total_months = 12 * useful_life

    # Months depreciated in each calendar year. The month of purchase counts as a full month.
    months_per_year: list[int] = []
    remaining = total_months
    first_year_months = min(13 - purchase_month, remaining)
    months_per_year.append(first_year_months)
    remaining -= first_year_months
    while remaining > 0:
        take = min(12, remaining)
        months_per_year.append(take)
        remaining -= take

    result: list[ScheduleYear] = []
    accumulated = Decimal("0.00")
    last_index = len(months_per_year) - 1

    for i, months in enumerate(months_per_year):
        year = purchase_year + i
        if i == last_index:
            # Final year takes whatever is left so book value ends at residual value.
            dep = _cents(depreciable - accumulated)
        else:
            with localcontext() as ctx:
                ctx.prec = 60
                raw = depreciable * months / total_months
            dep = _cents(raw)
        accumulated += dep
        book_value = _cents(cost - accumulated)
        result.append(ScheduleYear(year, dep, book_value))

    return result
