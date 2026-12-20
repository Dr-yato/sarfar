import math
from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP
from fractions import Fraction


@dataclass
class ScheduleYear:
    year: int
    depreciation: Decimal  # EUR
    book_value: Decimal    # EUR, at the end of the year


LOW_VALUE_LIMIT = Decimal("800.00")
CENT = Decimal("0.01")


def _quant(value: Decimal) -> Decimal:
    """Round a Decimal to the cent, halves away from zero."""
    return value.quantize(CENT, rounding=ROUND_HALF_UP)


def _round_fraction_to_cents(value: Fraction) -> Decimal:
    """Round an exact rational amount to the cent, halves away from zero."""
    sign = -1 if value < 0 else 1
    units = math.floor(abs(value) * 100 + Fraction(1, 2))
    return Decimal(sign * units).scaleb(-2).quantize(CENT)


def depreciation_schedule(cost: Decimal, residual_value: Decimal, useful_life: int, purchase_year: int, purchase_month: int) -> list[ScheduleYear]:
    """`cost` and `residual_value` are net EUR amounts (`residual_value` may be 0 and is below
    `cost`). `useful_life` is in whole years (at least 1). The asset was bought in month
    `purchase_month` (1 to 12) of `purchase_year`. Returns one entry per year, in order."""

    # Low-value assets are expensed in full in the year of purchase.
    if cost <= LOW_VALUE_LIMIT:
        return [ScheduleYear(purchase_year, _quant(cost), Decimal("0.00"))]

    total_months = 12 * useful_life

    # The month of purchase counts as a full month.
    first_year_months = 13 - purchase_month
    month_counts = [first_year_months]
    remaining = total_months - first_year_months
    while remaining > 0:
        step = min(12, remaining)
        month_counts.append(step)
        remaining -= step

    depreciable = cost - residual_value
    depreciable_exact = Fraction(depreciable)

    schedule: list[ScheduleYear] = []
    cumulative = Decimal("0")
    last_index = len(month_counts) - 1

    for index, months in enumerate(month_counts):
        year = purchase_year + index
        if index == last_index:
            # The final year takes whatever is left.
            depreciation = _quant(depreciable - cumulative)
        else:
            # Pro rata by months, rounded once for the whole year.
            depreciation = _round_fraction_to_cents(
                depreciable_exact * months / total_months
            )
        cumulative += depreciation
        book_value = _quant(cost - cumulative)
        schedule.append(ScheduleYear(year, depreciation, book_value))

    return schedule
