from dataclasses import dataclass
from decimal import Decimal


@dataclass
class OpenItem:
    number: int
    kind: str               # "invoice" or "credit_note"
    date: str               # "YYYY-MM-DD"
    amount: Decimal         # EUR, always positive (also for a credit note)
    discount_pct: Decimal   # 0 for no discount; always 0 on a credit note
    discount_days: int


@dataclass
class Applied:
    number: int
    applied: Decimal
    discount: Decimal


@dataclass
class Application:
    lines: list[Applied]
    left_on_account: Decimal


def apply_payment(payment: Decimal, payment_date: str, items: list[OpenItem]) -> Application:
    """`payment` is in EUR and positive; `payment_date` is "YYYY-MM-DD"."""
    ...
