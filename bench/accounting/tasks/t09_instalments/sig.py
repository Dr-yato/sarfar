from dataclasses import dataclass
from decimal import Decimal


@dataclass
class Payment:
    due_date: str   # "YYYY-MM-DD"
    amount: Decimal  # EUR


def payment_plan(total: Decimal, start_date: str, instalments: int, down_payment_pct: Decimal) -> list[Payment]:
    """`total` is the invoice total in EUR. `start_date` is "YYYY-MM-DD". `instalments` is the number
    of monthly instalments. `down_payment_pct` is a percentage of the total (0 for no down payment).
    Raise ValueError for an error."""
    ...
