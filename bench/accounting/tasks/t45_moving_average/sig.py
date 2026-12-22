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
class Movement:
    doc: str                         # the document number
    kind: str                        # "receipt", "issue" or "invoice"
    posted: date                     # the posting date
    quantity: int                    # units; for an invoice, the units of its receipt
    amount: Optional[Decimal]        # EUR; receipt: its value at the order price; invoice: the invoiced amount; issue: none
    receipt: Optional[str]           # invoice: the document number of its receipt; otherwise none

    def __post_init__(self):
        if self.quantity <= 0:
            raise ValueError("quantity must be above zero")


@dataclass
class StockMovements:                # the document that comes in
    material: str
    opening_quantity: int
    opening_value: Decimal           # EUR
    movements: list[Movement]


@dataclass
class StockLine:
    doc: str
    stock_change: Decimal            # EUR; what the movement changed in the stock value; negative for an issue
    price_difference: Decimal        # EUR; what it put on the price difference account
    quantity: int                    # units in stock after the movement
    value: Decimal                   # EUR; stock value after the movement
    average_price: Optional[Decimal] # EUR; value / units after the movement; none when no units are left


@dataclass
class StockValuation:                # the document to return
    material: str
    lines: list[StockLine]           # one per movement, by posting date, same date in the order of the document
    issued: Decimal                  # EUR; the value of all issues, positive
    price_differences: Decimal       # EUR; the total put on the price difference account
    closing_quantity: int
    closing_value: Decimal           # EUR


def value_stock(text: str) -> str:
    """`text` is one JSON document with the fields of `StockMovements`. Return one JSON document with the
    fields of `StockValuation`. Raise ValueError to reject the month."""
    ...
