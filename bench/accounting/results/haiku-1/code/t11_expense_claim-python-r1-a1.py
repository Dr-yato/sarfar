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
CATEGORIES = ("meal", "hotel", "mileage", "other")


def _line_to_eur(line: ClaimLine, rate: Decimal) -> Decimal:
    """Convert a receipt amount to EUR, rounded commercially to the cent."""
    if line.currency == "EUR":
        value = line.amount
    else:
        value = line.amount * rate
    return value.quantize(CENT, rounding=ROUND_HALF_UP)


def expense_payout(lines: list[ClaimLine], rate: Decimal) -> Payout:
    """`rate` is EUR for 1 unit of the trip's foreign currency (1 when the claim has no
    foreign receipts)."""
    claimed = ZERO
    paid = ZERO
    meal_totals: dict[int, Decimal] = {}

    for line in lines:
        if line.category not in CATEGORIES:
            raise ValueError(f"unknown category: {line.category!r}")

        if line.category == "mileage":
            eur = (Decimal(line.quantity) * MILEAGE_RATE).quantize(CENT, rounding=ROUND_HALF_UP)
            claimed += eur
            paid += eur
            continue

        eur = _line_to_eur(line, rate)
        claimed += eur

        # A line without a receipt counts only if it is at most 10.00 EUR.
        if not line.has_receipt and eur > MISSING_RECEIPT_LIMIT:
            continue

        if line.category == "meal":
            # Meal limit applies per day; collected below.
            meal_totals[line.day] = meal_totals.get(line.day, ZERO) + eur
        elif line.category == "hotel":
            nights = max(line.quantity, 0)
            cap = HOTEL_NIGHT_LIMIT * nights
            paid += min(eur, cap)
        else:
            paid += eur

    for day_total in meal_totals.values():
        paid += min(day_total, MEAL_DAY_LIMIT)

    paid = paid.quantize(CENT, rounding=ROUND_HALF_UP)
    not_paid = (claimed - paid).quantize(CENT, rounding=ROUND_HALF_UP)

    approvals = ["manager"]
    if paid > DEPARTMENT_HEAD_THRESHOLD:
        approvals.append("department_head")
    if paid > FINANCE_DIRECTOR_THRESHOLD:
        approvals.append("finance_director")

    return Payout(paid=paid, not_paid=not_paid, approvals=approvals)
