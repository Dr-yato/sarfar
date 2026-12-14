from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


@dataclass
class ScheduleYear:
    year: int
    depreciation: Decimal  # EUR
    book_value: Decimal    # EUR, at the end of the year


_LOW_VALUE_LIMIT_CENTS = 80000  # 800.00 EUR


def _to_cents(amount: Decimal) -> int:
    """Convert a EUR amount to an integer number of cents (rounded half up)."""
    return int(amount.quantize(Decimal("0.01"), rounding=ROUND_HALF_UP).scaleb(2))


def _from_cents(cents: int) -> Decimal:
    """Convert an integer number of cents to a two-place EUR Decimal."""
    return Decimal(cents).scaleb(-2)


def _div_round_half_up(numerator: int, denominator: int) -> int:
    """Integer division rounded half away from zero."""
    sign = -1 if numerator < 0 else 1
    quotient, remainder = divmod(abs(numerator), denominator)
    if 2 * remainder >= denominator:
        quotient += 1
    return sign * quotient


def _months_per_calendar_year(useful_life: int, purchase_month: int) -> list[int]:
    """Months of depreciation falling in each calendar year, starting with the purchase year.
    The purchase month counts as a full month."""
    remaining = 12 * useful_life
    months_in_year = 13 - purchase_month
    result: list[int] = []
    while remaining > 0:
        take = min(months_in_year, remaining)
        result.append(take)
        remaining -= take
        months_in_year = 12
    return result


def depreciation_schedule(cost: Decimal, residual_value: Decimal, useful_life: int, purchase_year: int, purchase_month: int) -> list[ScheduleYear]:
    """`cost` and `residual_value` are net EUR amounts (`residual_value` may be 0 and is below
    `cost`). `useful_life` is in whole years (at least 1). The asset was bought in month
    `purchase_month` (1 to 12) of `purchase_year`. Returns one entry per year, in order."""
    if useful_life < 1:
        raise ValueError("useful_life must be at least 1 year")
    if not 1 <= purchase_month <= 12:
        raise ValueError("purchase_month must be between 1 and 12")

    cost_cents = _to_cents(cost)

    # Low-value assets: expensed in full in the year of purchase.
    if cost_cents <= _LOW_VALUE_LIMIT_CENTS:
        return [ScheduleYear(purchase_year, _from_cents(cost_cents), Decimal("0.00"))]

    residual_cents = _to_cents(residual_value)
    depreciable_cents = cost_cents - residual_cents
    total_months = 12 * useful_life

    months = _months_per_calendar_year(useful_life, purchase_month)

    schedule: list[ScheduleYear] = []
    accumulated_cents = 0
    last_index = len(months) - 1

    for index, month_count in enumerate(months):
        if index == last_index:
            # The final year takes whatever is left.
            dep_cents = depreciable_cents - accumulated_cents
        else:
            dep_cents = _div_round_half_up(depreciable_cents * month_count, total_months)

        accumulated_cents += dep_cents
        book_cents = cost_cents - accumulated_cents

        schedule.append(
            ScheduleYear(
                year=purchase_year + index,
                depreciation=_from_cents(dep_cents),
                book_value=_from_cents(book_cents),
            )
        )

    return schedule
