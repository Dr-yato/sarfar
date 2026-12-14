from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


@dataclass
class ScheduleYear:
    year: int
    depreciation: Decimal  # EUR
    book_value: Decimal    # EUR, at the end of the year


def depreciation_schedule(cost: Decimal, residual_value: Decimal, useful_life: int, purchase_year: int, purchase_month: int) -> list[ScheduleYear]:
    """`cost` and `residual_value` are net EUR amounts (`residual_value` may be 0 and is below
    `cost`). `useful_life` is in whole years (at least 1). The asset was bought in month
    `purchase_month` (1 to 12) of `purchase_year`. Returns one entry per year, in order."""
    cent = Decimal("0.01")
    cost = Decimal(cost)
    residual_value = Decimal(residual_value)

    if cost <= Decimal("800.00"):
        c = cost.quantize(cent, rounding=ROUND_HALF_UP)
        return [ScheduleYear(purchase_year, c, Decimal("0.00"))]

    first = 13 - purchase_month
    if first == 12:
        months = [12] * useful_life
    else:
        months = [first] + [12] * (useful_life - 1) + [purchase_month - 1]

    total_months = useful_life * 12
    depreciable = cost - residual_value

    result: list[ScheduleYear] = []
    cumulative = Decimal("0.00")
    for i, m in enumerate(months):
        if i == len(months) - 1:
            dep = depreciable - cumulative
        else:
            with localcontext() as ctx:
                ctx.prec = 60
                dep = (depreciable * m / total_months).quantize(cent, rounding=ROUND_HALF_UP)
        cumulative += dep
        book = (cost - cumulative).quantize(cent, rounding=ROUND_HALF_UP)
        result.append(ScheduleYear(purchase_year + i, dep.quantize(cent, rounding=ROUND_HALF_UP), book))
    return result
