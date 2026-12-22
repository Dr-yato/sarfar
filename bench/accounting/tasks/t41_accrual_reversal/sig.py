from dataclasses import dataclass
from datetime import date
from decimal import Decimal

# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3


@dataclass
class Receipt:
    received: date
    quantity: int            # negative for a return to the supplier


@dataclass
class SupplierInvoice:
    invoice_number: str
    posted: date
    quantity: int            # negative for a credit note
    amount: Decimal          # EUR, as invoiced
    final_invoice: bool      # the supplier will bill nothing more for this line


@dataclass
class PoLine:
    po_number: str
    line_no: int
    expense_account: str
    price: Decimal           # EUR, the order price for `price_unit` units
    price_unit: int          # above zero
    receipts: list[Receipt]
    invoices: list[SupplierInvoice]

    def __post_init__(self):
        if self.price_unit <= 0:
            raise ValueError("the price unit must be above zero")


@dataclass
class AccrualRequest:        # the document that comes in
    period_end: date
    accrual_account: str
    po_lines: list[PoLine]


@dataclass
class AccruedLine:
    po_number: str
    line_no: int
    quantity: int
    amount: Decimal          # EUR


@dataclass
class Posting:
    account: str
    side: str                # "D" for debit, "C" for credit
    amount: Decimal          # EUR


@dataclass
class JournalEntry:
    posting_date: date
    lines: list[Posting]


@dataclass
class AccrualRun:            # the document to return
    accrued: list[AccruedLine]   # in the order of `po_lines`
    accrual: JournalEntry
    reversal: JournalEntry


def accrue_uninvoiced(text: str) -> str:
    """`text` is one JSON document with the fields of `AccrualRequest`. Return one JSON document with the
    fields of `AccrualRun`."""
    ...
