from dataclasses import dataclass
from datetime import date
from decimal import Decimal

# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3


@dataclass
class Participant:
    company: str             # company code
    name: str


@dataclass
class IcItem:
    item_number: str
    creditor: str            # company code of the company that issued the item
    debtor: str              # company code of the company that owes it
    due_date: date
    amount: Decimal          # EUR; negative for a credit note
    paid: Decimal            # EUR, already paid outside the netting
    disputed: bool


@dataclass
class NettingRequest:        # the document that comes in
    settlement_date: date
    netting_centre: str      # company code of the netting centre
    participants: list[Participant]
    items: list[IcItem]


@dataclass
class Position:
    company: str
    receivables: Decimal     # EUR
    payables: Decimal        # EUR
    net: Decimal             # EUR; receivables less payables, positive when the company receives


@dataclass
class Settlement:
    payer: str               # company code
    payee: str               # company code
    amount: Decimal          # EUR


@dataclass
class NettingResult:         # the document to return
    positions: list[Position]      # in order of company code
    settlements: list[Settlement]  # in order of company code
    netted_items: int
    paid_in: Decimal         # EUR, paid to the netting centre
    paid_out: Decimal        # EUR, paid by the netting centre


def net_intercompany(text: str) -> str:
    """`text` is one JSON document with the fields of `NettingRequest`. Return one JSON document with the
    fields of `NettingResult`."""
    ...
