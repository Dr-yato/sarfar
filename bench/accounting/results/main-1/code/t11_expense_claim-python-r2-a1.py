from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP

CENT = Decimal("0.01")
MEAL_DAY_CAP = Decimal("40.00")
HOTEL_NIGHT_CAP = Decimal("150.00")
MILEAGE_RATE = Decimal("0.30")
NO_RECEIPT_LIMIT = Decimal("10.00")
DEPT_HEAD_THRESHOLD = Decimal("500.00")
FINANCE_THRESHOLD = Decimal("2500.00")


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


def _to_eur(line: ClaimLine, rate: Decimal) -> Decimal:
    if line.currency == "EUR":
        return line.amount.quantize(CENT, rounding=ROUND_HALF_UP)
    return (line.amount * rate).quantize(CENT, rounding=ROUND_HALF_UP)


def expense_payout(lines: list[ClaimLine], rate: Decimal) -> Payout:
    """`rate` is EUR for 1 unit of the trip's foreign currency (1 when the claim has no
    foreign receipts)."""
    claimed = Decimal("0.00")
    paid = Decimal("0.00")
    meals_by_day: dict[int, Decimal] = {}

    for line in lines:
        if line.category == "mileage":
            amt = (MILEAGE_RATE * line.quantity).quantize(CENT, rounding=ROUND_HALF_UP)
            claimed += amt
            paid += amt
            continue

        eur = _to_eur(line, rate)
        claimed += eur

        if not line.has_receipt and eur > NO_RECEIPT_LIMIT:
            continue

        if line.category == "meal":
            meals_by_day[line.day] = meals_by_day.get(line.day, Decimal("0.00")) + eur
        elif line.category == "hotel":
            cap = HOTEL_NIGHT_CAP * line.quantity
            paid += min(eur, cap)
        else:
            paid += eur

    for total in meals_by_day.values():
        paid += min(total, MEAL_DAY_CAP)

    paid = paid.quantize(CENT, rounding=ROUND_HALF_UP)
    not_paid = (claimed - paid).quantize(CENT, rounding=ROUND_HALF_UP)

    approvals = ["manager"]
    if paid > DEPT_HEAD_THRESHOLD:
        approvals.append("department_head")
    if paid > FINANCE_THRESHOLD:
        approvals.append("finance_director")

    return Payout(paid=paid, not_paid=not_paid, approvals=approvals)
