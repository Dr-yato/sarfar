from dataclasses import dataclass
from datetime import date
from decimal import Decimal

# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage, a weight) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3


@dataclass
class ReceiptLine:
    item: str
    quantity: int                 # pieces, above zero
    unit_price: Decimal           # EUR; purchase price; 0.00 for a free sample
    weight_kg: Decimal            # gross weight of the whole line

    def __post_init__(self):
        if self.quantity <= 0:
            raise ValueError("quantity must be above zero")


@dataclass
class Charge:
    kind: str                     # "freight", "insurance", "customs_duty" or "handling"
    reference: str                # the invoice or credit note
    amount: Decimal               # EUR; negative for a credit note


@dataclass
class GoodsReceipt:               # the document that comes in
    receipt_number: str
    arrival_date: date
    pickup_date: date
    free_days: int
    storage_fee_per_day: Decimal  # EUR
    items: list[ReceiptLine]
    charges: list[Charge]


@dataclass
class LandedLine:
    item: str
    quantity: int
    goods_value: Decimal          # EUR
    charges: Decimal              # EUR; its shares of all charges together
    landed_cost: Decimal          # EUR
    unit_cost: Decimal            # four decimal places


@dataclass
class LandedCosts:                # the document to return
    receipt_number: str
    storage: Decimal              # EUR
    lines: list[LandedLine]       # in the order of the receipt
    total_charges: Decimal        # EUR
    total_landed_cost: Decimal    # EUR


def landed_costs(text: str) -> str:
    """`text` is one JSON document with the fields of `GoodsReceipt`. Return one JSON document with the
    fields of `LandedCosts`. Raise ValueError to reject the receipt."""
    ...
