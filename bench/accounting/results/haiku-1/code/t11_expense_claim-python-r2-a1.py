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
ZERO = Decimal("0.00")
MISSING_RECEIPT_LIMIT = Decimal("10.00")
MEAL_DAY_LIMIT = Decimal("40.00")
HOTEL_NIGHT_LIMIT = Decimal("150.00")
MILEAGE_RATE = Decimal("0.30")
DEPARTMENT_HEAD_THRESHOLD = Decimal("500.00")
FINANCE_DIRECTOR_THRESHOLD = Decimal("2500.00")
CATEGORIES = {"meal", "hotel", "mileage", "other"}


def _to_eur(line: ClaimLine, rate: Decimal) -> Decimal:
    """Convert a receipt amount to EUR, rounded commercially to the cent."""
    if line.currency == "EUR":
        return line.amount.quantize(CENT, rounding=ROUND_HALF_UP)
    if rate <= 0:
        raise ValueError("a positive exchange rate is required for foreign receipts")
    return (line.amount * rate).quantize(CENT, rounding=ROUND_HALF_UP)


def expense_payout(lines: list[ClaimLine], rate: Decimal) -> Payout:
    """`rate` is EUR for 1 unit of the trip's foreign currency (1 when the claim has no
    foreign receipts)."""
    paid = ZERO
    not_paid = ZERO
    meal_eligible: dict[int, Decimal] = defaultdict(lambda: ZERO)

    for line in lines:
        if line.category not in CATEGORIES:
            raise ValueError(f"unknown category: {line.category!r}")

        if line.category == "mileage":
            if line.quantity < 0:
                raise ValueError("mileage cannot be negative")
            paid += (MILEAGE_RATE * line.quantity).quantize(CENT, rounding=ROUND_HALF_UP)
            continue

        eur = _to_eur(line, rate)

        # A line without a receipt counts only if it is for no more than EUR 10.00.
        if not line.has_receipt and eur > MISSING_RECEIPT_LIMIT:
            not_paid += eur
            continue

        if line.category == "meal":
            # Meal cap applies per day; collected here and capped below.
            meal_eligible[line.day] += eur
        elif line.category == "hotel":
            if line.quantity < 0:
                raise ValueError("hotel nights cannot be negative")
            cap = HOTEL_NIGHT_LIMIT * line.quantity
            allowed = min(eur, cap)
            paid += allowed
            not_paid += eur - allowed
        else:  # "other": train, flight, taxi, parking are paid in full
            paid += eur

    for total in meal_eligible.values():
        allowed = min(total, MEAL_DAY_LIMIT)
        paid += allowed
        not_paid += total - allowed

    approvals = ["manager"]
    if paid > DEPARTMENT_HEAD_THRESHOLD:
        approvals.append("department_head")
    if paid > FINANCE_DIRECTOR_THRESHOLD:
        approvals.append("finance_director")

    return Payout(paid=paid, not_paid=not_paid, approvals=approvals)
