from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")


@dataclass
class ClaimLine:
    day: int            # day of the trip: 1, 2, 3, ...
    category: str       # "meal", "hotel", "mileage" or "other"
    amount: Decimal     # the receipt amount; 0.00 on a mileage line
    currency: str       # "EUR" or the trip's foreign currency
    quantity: int       # hotel: number of nights; mileage: km driven; otherwise 1
    has_receipt: bool   # always False on a mileage line


@dataclass
class Payout:
    paid: Decimal           # EUR
    not_paid: Decimal       # EUR
    approvals: list[str]


def expense_payout(lines: list[ClaimLine], rate: Decimal) -> Payout:
    """`rate` is EUR for 1 unit of the trip's foreign currency (1 when the claim has no
    foreign receipts)."""
    claimed = Decimal("0")
    paid = Decimal("0")
    meals_by_day: dict[int, Decimal] = {}

    for ln in lines:
        if ln.category == "mileage":
            amt = (Decimal("0.30") * ln.quantity).quantize(CENT, rounding=ROUND_HALF_UP)
            claimed += amt
            paid += amt
            continue

        if ln.currency == "EUR":
            eur = ln.amount.quantize(CENT, rounding=ROUND_HALF_UP)
        else:
            eur = (ln.amount * rate).quantize(CENT, rounding=ROUND_HALF_UP)
        claimed += eur

        if not ln.has_receipt and eur > Decimal("10.00"):
            continue

        if ln.category == "meal":
            meals_by_day[ln.day] = meals_by_day.get(ln.day, Decimal("0")) + eur
        elif ln.category == "hotel":
            cap = Decimal("150.00") * ln.quantity
            paid += min(eur, cap)
        else:
            paid += eur

    for total in meals_by_day.values():
        paid += min(total, Decimal("40.00"))

    not_paid = claimed - paid
    approvals = ["manager"]
    if paid > Decimal("500.00"):
        approvals.append("department_head")
    if paid > Decimal("2500.00"):
        approvals.append("finance_director")
    return Payout(paid=paid, not_paid=not_paid, approvals=approvals)
