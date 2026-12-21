from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from typing import Optional

# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3
#   a value that may be absent (`Optional`) is null


@dataclass
class OrderLine:
    line: int                        # the line number
    cost_center: str
    account_group: str
    delivery_date: date
    quantity: int                    # above zero
    unit_price: Decimal              # EUR
    discount_pct: Decimal            # percent, 0 to 100

    def __post_init__(self):
        if self.quantity <= 0:
            raise ValueError("quantity must be above zero")
        if not (0 <= self.discount_pct <= 100):
            raise ValueError("discount_pct must be from 0 to 100")


@dataclass
class Budget:
    cost_center: str
    account_group: str
    year: int
    budget: Decimal                  # EUR; the budget of the year
    spent: Decimal                   # EUR; actual costs already posted
    committed: Decimal               # EUR; committed by other open orders


@dataclass
class PurchaseOrder:                 # the document that comes in
    po_number: str
    order_date: date
    tolerance_pct: Decimal
    lines: list[OrderLine]
    budgets: list[Budget]


@dataclass
class LineCheck:
    line: int
    amount: Decimal                  # EUR
    available: Optional[Decimal]     # EUR; available before this line; none when there is no budget
    status: str                      # "ok", "tolerance", "over" or "no budget"


@dataclass
class BudgetCheck:                   # the document to return
    po_number: str
    lines: list[LineCheck]           # in the order of the document
    total: Decimal                   # EUR
    status: str                      # "released", "approval" or "blocked"


def check_po_budget(text: str) -> str:
    """`text` is one JSON document with the fields of `PurchaseOrder`. Return one JSON document with the
    fields of `BudgetCheck`."""
    ...
