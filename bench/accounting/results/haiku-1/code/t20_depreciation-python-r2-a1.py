from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class ScheduleYear:
    year: int
    depreciation: Decimal  # EUR
    book_value: Decimal    # EUR, at the end of the year


CENT = Decimal("0.01")
LOW_VALUE_THRESHOLD = Decimal("800.00")


def _month_allocation(useful_life: int, purchase_month: int) -> list[int]:
    """Months depreciated in each calendar year, starting with the purchase year.
    The purchase month counts as a full month, so the first year has 13 - purchase_month
    months. The total is always 12 * useful_life months."""
    remaining = 12 * useful_life
    months: list[int] = []
    first = min(13 - purchase_month, remaining)
    months.append(first)
    remaining -= first
    while remaining > 0:
        take = min(12, remaining)
        months.append(take)
        remaining -= take
    return months


def depreciation_schedule(cost: Decimal, residual_value: Decimal, useful_life: int, purchase_year: int, purchase_month: int) -> list[ScheduleYear]:
    """`cost` and `residual_value` are net EUR amounts (`residual_value` may be 0 and is below
    `cost`). `useful_life` is in whole years (at least 1). The asset was bought in month
    `purchase_month` (1 to 12) of `purchase_year`. Returns one entry per year, in order."""
    if not 1 <= purchase_month <= 12:
        raise ValueError("purchase_month must be between 1 and 12")
    if useful_life < 1:
        raise ValueError("useful_life must be at least 1 year")

    # Low-value assets are expensed in full in the year of purchase.
    if cost <= LOW_VALUE_THRESHOLD:
        return [ScheduleYear(purchase_year, cost.quantize(CENT), Decimal("0.00"))]

    depreciable = cost - residual_value
    total_months = 12 * useful_life
    months = _month_allocation(useful_life, purchase_month)

    result: list[ScheduleYear] = []
    cumulative = Decimal(0)

    with localcontext() as ctx:
        ctx.prec = 50
        last = len(months) - 1
        for i, m in enumerate(months):
            year = purchase_year + i
            if i == last:
                # The final year takes whatever is left, so book value ends at residual value.
                dep = (depreciable - cumulative).quantize(CENT)
            else:
                dep = (depreciable * m / total_months).quantize(CENT, rounding=ROUND_HALF_UP)
            cumulative += dep
            book = (cost - cumulative).quantize(CENT)
            result.append(ScheduleYear(year, dep, book))

    return result
