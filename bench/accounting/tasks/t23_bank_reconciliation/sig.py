from dataclasses import dataclass
from decimal import Decimal


@dataclass
class StatementLine:
    id: int
    received: Decimal    # EUR, always positive
    reference: str       # the payer's text, words separated by single spaces; may be ""


@dataclass
class OpenInvoice:
    number: str          # e.g. "INV-1043"
    open_amount: Decimal # EUR, always positive


@dataclass
class LineMatch:
    id: int
    invoices: list[str]  # the invoices this line settles; empty when it stays unmatched
    charges: Decimal     # bank charges booked for this line (0 when none)


@dataclass
class Reconciliation:
    lines: list[LineMatch]   # one per statement line, in statement order
    still_open: list[str]    # invoices left open, in the order of the open-items list
    charges: Decimal         # total bank charges


def reconcile(payments: list[StatementLine], invoices: list[OpenInvoice]) -> Reconciliation:
    """`payments` are one customer's incoming payments in statement order; `invoices` is
    that customer's open-items list. Invoice numbers are unique."""
    ...
