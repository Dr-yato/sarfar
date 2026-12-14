from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")
NO_RECEIPT_LIMIT = Decimal("10.00")
MEALS_PER_DAY = Decimal("40.00")
HOTEL_PER_NIGHT = Decimal("150.00")
PER_KM = Decimal("0.30")


@dataclass
class ClaimLine:
    day: int
    category: str
    amount: Decimal
    currency: str
    quantity: int
    has_receipt: bool


@dataclass
class Payout:
    paid: Decimal
    not_paid: Decimal
    approvals: list[str]


def expense_payout(lines: list[ClaimLine], rate: Decimal) -> Payout:
    claimed = Decimal("0.00")
    paid = Decimal("0.00")
    meals: dict[int, Decimal] = {}
    for l in lines:
        if l.category == "mileage":
            value = PER_KM * l.quantity
            claimed += value
            paid += value
            continue
        value = l.amount if l.currency == "EUR" else (l.amount * rate).quantize(CENT, rounding=ROUND_HALF_UP)
        claimed += value
        if not l.has_receipt and value > NO_RECEIPT_LIMIT:
            continue
        if l.category == "meal":
            meals[l.day] = meals.get(l.day, Decimal("0.00")) + value
        elif l.category == "hotel":
            paid += min(value, HOTEL_PER_NIGHT * l.quantity)
        else:
            paid += value
    for total in meals.values():
        paid += min(total, MEALS_PER_DAY)
    approvals = ["manager"]
    if paid > Decimal("500.00"):
        approvals.append("department_head")
    if paid > Decimal("2500.00"):
        approvals.append("finance_director")
    return Payout(paid, claimed - paid, approvals)
