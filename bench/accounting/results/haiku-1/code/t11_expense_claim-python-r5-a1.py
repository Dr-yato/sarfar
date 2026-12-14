from collections import defaultdict
from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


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


CENT = Decimal("0.01")
MEAL_DAILY_LIMIT = Decimal("40.00")
HOTEL_NIGHT_LIMIT = Decimal("150.00")
NO_RECEIPT_LIMIT = Decimal("10.00")
MILEAGE_RATE = Decimal("0.30")
DEPARTMENT_HEAD_THRESHOLD = Decimal("500.00")
FINANCE_DIRECTOR_THRESHOLD = Decimal("2500.00")


def _cents(value: Decimal) -> Decimal:
    return value.quantize(CENT, rounding=ROUND_HALF_UP)


def _to_eur(line: ClaimLine, rate: Decimal) -> Decimal:
    if line.currency == "EUR":
        return _cents(line.amount)
    return _cents(line.amount * rate)


def _approvals(paid: Decimal) -> list[str]:
    approvals = ["manager"]
    if paid > DEPARTMENT_HEAD_THRESHOLD:
        approvals.append("department_head")
    if paid > FINANCE_DIRECTOR_THRESHOLD:
        approvals.append("finance_director")
    return approvals


def expense_payout(lines: list[ClaimLine], rate: Decimal) -> Payout:
    """`rate` is EUR for 1 unit of the trip's foreign currency (1 when the claim has no
    foreign receipts)."""
    claimed = Decimal("0.00")
    paid = Decimal("0.00")
    meal_pool: dict[int, Decimal] = defaultdict(lambda: Decimal("0.00"))

    for line in lines:
        if line.category == "mileage":
            if line.quantity < 0:
                raise ValueError("mileage distance cannot be negative")
            amount = _cents(MILEAGE_RATE * line.quantity)
            claimed += amount
            paid += amount
            continue

        if line.category not in ("meal", "hotel", "other"):
            raise ValueError(f"unknown category: {line.category}")

        eur = _to_eur(line, rate)
        claimed += eur

        # A line without a receipt counts only if it is at most EUR 10.00.
        if not line.has_receipt and eur > NO_RECEIPT_LIMIT:
            continue

        if line.category == "meal":
            meal_pool[line.day] += eur
        elif line.category == "hotel":
            if line.quantity < 1:
                raise ValueError("hotel bill must cover at least one night")
            night_cap = _cents(HOTEL_NIGHT_LIMIT * line.quantity)
            paid += min(eur, night_cap)
        else:
            paid += eur

    # Meal allowance is per day; unused allowance does not carry over.
    for day_total in meal_pool.values():
        paid += min(day_total, MEAL_DAILY_LIMIT)

    not_paid = claimed - paid
    return Payout(paid=paid, not_paid=not_paid, approvals=_approvals(paid))
