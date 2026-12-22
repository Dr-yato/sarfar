from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from typing import Optional

# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3
#   true/false are true and false; a value that may be absent (`Optional`) is null


@dataclass
class TaxCode:
    code: str
    kind: str                     # "standard", "reduced", "exempt" or "reverse_charge"
    rate: Decimal                 # percent, such as 19
    valid_from: date              # first day of validity
    valid_to: Optional[date]      # last day of validity; None for the current version


@dataclass
class InvoiceLine:
    description: str
    tax_code: str
    quantity: int                 # negative for returned goods
    unit_price: Decimal           # EUR; net, or gross when price_includes_tax
    price_includes_tax: bool

    def __post_init__(self):
        if self.unit_price < 0:
            raise ValueError("unit price must not be negative")


@dataclass
class SupplierInvoice:            # the document that comes in
    invoice_number: str
    supplier: str
    invoice_date: date
    delivery_date: date
    tax_codes: list[TaxCode]
    items: list[InvoiceLine]


@dataclass
class TaxLine:
    tax_code: str
    kind: str
    rate: Decimal                 # the rate that applied
    base: Decimal                 # EUR
    tax: Decimal                  # EUR


@dataclass
class InvoiceTax:                 # the document to return
    invoice_number: str
    tax_lines: list[TaxLine]      # one for each tax code used, in the order the codes first appear on the lines
    net_total: Decimal            # EUR
    tax_charged: Decimal          # EUR; the tax the supplier charges us
    reverse_charge_tax: Decimal   # EUR; the tax we declare ourselves
    amount_payable: Decimal       # EUR; what we pay the supplier


def invoice_tax(text: str) -> str:
    """`text` is one JSON document with the fields of `SupplierInvoice`. Return one JSON document with the
    fields of `InvoiceTax`. Raise ValueError to reject the invoice."""
    ...
