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

    if cost <= Decimal("800.00"):
        return [ScheduleYear(purchase_year, cost.quantize(cent, rounding=ROUND_HALF_UP), Decimal("0.00"))]

    total_months = useful_life * 12
    first = 13 - purchase_month
    months_list = [first]
    remaining = total_months - first
    while remaining > 0:
        m = min(12, remaining)
        months_list.append(m)
        remaining -= m

    depreciable = cost - residual_value
    result: list[ScheduleYear] = []
    cumulative = Decimal("0.00")
    last = len(months_list) - 1
    for i, m in enumerate(months_list):
        if i == last:
            dep = depreciable - cumulative
        else:
            with localcontext() as ctx:
                ctx.prec = 60
                share = depreciable * m / Decimal(total_months)
                dep = share.quantize(cent, rounding=ROUND_HALF_UP)
        dep = dep.quantize(cent, rounding=ROUND_HALF_UP)
        cumulative += dep
        book = (cost - cumulative).quantize(cent, rounding=ROUND_HALF_UP)
        result.append(ScheduleYear(purchase_year + i, dep, book))
    return result
