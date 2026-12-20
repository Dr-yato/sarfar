from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP


CENT = Decimal("0.01")
MISSING_RECEIPT_LIMIT = Decimal("10.00")
MEAL_DAY_LIMIT = Decimal("40.00")
HOTEL_NIGHT_LIMIT = Decimal("150.00")
MILEAGE_RATE = Decimal("0.30")
DEPARTMENT_HEAD_THRESHOLD = Decimal("500.00")
FINANCE_DIRECTOR_THRESHOLD = Decimal("2500.00")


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
    """Convert a receipt amount to EUR, rounded commercially to the cent."""
    if line.currency == "EUR":
        return line.amount.quantize(CENT, rounding=ROUND_HALF_UP)
    return (line.amount * rate).quantize(CENT, rounding=ROUND_HALF_UP)


def expense_payout(lines: list[ClaimLine], rate: Decimal) -> Payout:
    """`rate` is EUR for 1 unit of the trip's foreign currency (1 when the claim has no
    foreign receipts)."""
    claimed_total = Decimal("0.00")
    paid_total = Decimal("0.00")
    meals_by_day: dict[int, Decimal] = {}

    for line in lines:
        if line.category == "mileage":
            if line.quantity < 0:
                raise ValueError("mileage distance cannot be negative")
            amount = (Decimal(line.quantity) * MILEAGE_RATE).quantize(CENT, rounding=ROUND_HALF_UP)
            claimed_total += amount
            paid_total += amount
            continue

        if line.category not in ("meal", "hotel", "other"):
            raise ValueError(f"unknown expense category: {line.category!r}")

        eur = _to_eur(line, rate)
        claimed_total += eur

        # A line without a receipt is only eligible if it is at most EUR 10.00.
        if not line.has_receipt and eur > MISSING_RECEIPT_LIMIT:
            continue

        if line.category == "meal":
            meals_by_day[line.day] = meals_by_day.get(line.day, Decimal("0.00")) + eur
        elif line.category == "hotel":
            if line.quantity < 1:
                raise ValueError("hotel bill must cover at least one night")
            paid_total += min(eur, HOTEL_NIGHT_LIMIT * line.quantity)
        else:
            paid_total += eur

    # Meal allowance is capped per day of the trip.
    for day_total in meals_by_day.values():
        paid_total += min(day_total, MEAL_DAY_LIMIT)

    paid_total = paid_total.quantize(CENT, rounding=ROUND_HALF_UP)
    claimed_total = claimed_total.quantize(CENT, rounding=ROUND_HALF_UP)
    not_paid = (claimed_total - paid_total).quantize(CENT, rounding=ROUND_HALF_UP)

    approvals = ["manager"]
    if paid_total > DEPARTMENT_HEAD_THRESHOLD:
        approvals.append("department_head")
    if paid_total > FINANCE_DIRECTOR_THRESHOLD:
        approvals.append("finance_director")

    return Payout(paid=paid_total, not_paid=not_paid, approvals=approvals)
