from dataclasses import dataclass
from decimal import Decimal, ROUND_HALF_UP, localcontext


MISSING_RECEIPT_LIMIT = Decimal("10.00")
MEAL_LIMIT_PER_DAY = Decimal("40.00")
HOTEL_LIMIT_PER_NIGHT = Decimal("150.00")
MILEAGE_RATE = Decimal("0.30")
CENT = Decimal("0.01")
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


def _line_eur(line: ClaimLine, rate: Decimal) -> Decimal:
    """EUR value of a non-mileage line, rounded commercially to the cent."""
    if line.currency == "EUR":
        return line.amount
    return (line.amount * rate).quantize(CENT, rounding=ROUND_HALF_UP)


def expense_payout(lines: list[ClaimLine], rate: Decimal) -> Payout:
    """`rate` is EUR for 1 unit of the trip's foreign currency (1 when the claim has no
    foreign receipts)."""
    with localcontext() as ctx:
        ctx.prec = 50

        claimed = Decimal("0.00")
        paid = Decimal("0.00")
        meal_totals: dict[int, Decimal] = {}

        for line in lines:
            if line.category == "mileage":
                eur = (Decimal(line.quantity) * MILEAGE_RATE).quantize(
                    CENT, rounding=ROUND_HALF_UP
                )
                claimed += eur
                paid += eur
                continue

            eur = _line_eur(line, rate)
            claimed += eur

            # Missing receipts count only up to the limit.
            if not line.has_receipt and eur > MISSING_RECEIPT_LIMIT:
                continue

            if line.category == "meal":
                # Meal limit is per day, so pool meals by day.
                meal_totals[line.day] = meal_totals.get(line.day, Decimal("0.00")) + eur
            elif line.category == "hotel":
                # Hotel limit is per night covered by this bill.
                cap = HOTEL_LIMIT_PER_NIGHT * line.quantity
                paid += min(eur, cap)
            else:
                paid += eur

        for day_total in meal_totals.values():
            paid += min(day_total, MEAL_LIMIT_PER_DAY)

        approvals = ["manager"]
        if paid > DEPARTMENT_HEAD_THRESHOLD:
            approvals.append("department_head")
        if paid > FINANCE_DIRECTOR_THRESHOLD:
            approvals.append("finance_director")

        return Payout(paid=paid, not_paid=claimed - paid, approvals=approvals)
