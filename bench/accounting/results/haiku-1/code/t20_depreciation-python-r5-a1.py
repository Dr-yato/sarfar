import math
from dataclasses import dataclass
from decimal import Decimal
from fractions import Fraction


@dataclass
class ScheduleYear:
    year: int
    depreciation: Decimal  # EUR
    book_value: Decimal    # EUR, at the end of the year


LOW_VALUE_LIMIT = Decimal("800.00")
CENT = Decimal("0.01")


def _round_half_up_to_cent(amount: Fraction) -> Decimal:
    """Round a non-negative exact amount to the cent, halves rounded up."""
    cents = math.floor(amount * 100 + Fraction(1, 2))
    return (Decimal(cents) / Decimal(100)).quantize(CENT)


def _months_by_year(useful_life: int, purchase_month: int) -> list[int]:
    """Months of depreciation falling in each calendar year, starting with the purchase year.
    The month of purchase counts as a full month."""
    total_months = 12 * useful_life
    first_year_months = 13 - purchase_month
    months = [first_year_months]
    remaining = total_months - first_year_months
    while remaining > 0:
        chunk = min(12, remaining)
        months.append(chunk)
        remaining -= chunk
    return months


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
        return [ScheduleYear(purchase_year, cost.quantize(CENT), Decimal("0.00"))]

    depreciable = cost - residual_value
    total_months = 12 * useful_life
    months = _months_by_year(useful_life, purchase_month)

    schedule: list[ScheduleYear] = []
    cumulative_dep = Decimal("0.00")
    last_index = len(months) - 1

    for index, month_count in enumerate(months):
        year = purchase_year + index
        if index == last_index:
            # Final year takes whatever is left so the book value ends at residual value.
            dep = depreciable - cumulative_dep
        else:
            dep = _round_half_up_to_cent(Fraction(depreciable) * month_count / total_months)
        dep = dep.quantize(CENT)
        cumulative_dep = (cumulative_dep + dep).quantize(CENT)
        book_value = (cost - cumulative_dep).quantize(CENT)
        schedule.append(ScheduleYear(year, dep, book_value))

    return schedule
