from dataclasses import dataclass
from decimal import Decimal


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
    ...
