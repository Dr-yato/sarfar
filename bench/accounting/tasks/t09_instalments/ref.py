import calendar
from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, ROUND_DOWN

CENT = Decimal("0.01")


@dataclass
class Payment:
    due_date: str
    amount: Decimal


def payment_plan(total: Decimal, start_date: str, instalments: int, down_payment_pct: Decimal) -> list[Payment]:
    if not 1 <= instalments <= 60:
        raise ValueError("a plan has 1 to 60 monthly instalments")
    y, m, d = (int(x) for x in start_date.split("-"))
    down = (total * down_payment_pct / 100).quantize(CENT, rounding=ROUND_HALF_UP)
    rest = total - down
    each = (rest / instalments).quantize(CENT, rounding=ROUND_DOWN)
    if each < Decimal("25.00"):
        raise ValueError("instalments below 25.00")
    first = rest - each * (instalments - 1)
    out = []
    if down_payment_pct > 0:
        out.append(Payment(start_date, down))
    for i in range(1, instalments + 1):
        mi = m - 1 + i
        yy, mm = y + mi // 12, mi % 12 + 1
        dd = min(d, calendar.monthrange(yy, mm)[1])
        out.append(Payment(f"{yy:04d}-{mm:02d}-{dd:02d}", first if i == 1 else each))
    return out
