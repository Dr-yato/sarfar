from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from enum import Enum

# How the JSON documents write values:
#   an amount of money (`Decimal` marked EUR below) is an object {"amount": "12.50", "currency": "EUR"}
#   a date is a string "YYYY-MM-DD"
#   a `PaymentKind` is the string of its value: "Cash"
#   true and false are JSON's true and false


class PaymentKind(Enum):
    CASH = "Cash"
    CARD = "Card"
    VOUCHER = "Voucher"


@dataclass
class Receipt:
    number: str
    kind: PaymentKind
    sales: Decimal           # EUR, negative for a refund
    tip: Decimal             # EUR
    voided: bool

    def __post_init__(self):
        if not self.tip >= 0:
            raise ValueError("a tip must not be negative")
        if not (self.tip == 0 or self.sales > 0 and self.kind != PaymentKind.VOUCHER):
            raise ValueError("a tip needs a sale in cash or by card")


@dataclass
class PaidOut:
    reason: str
    amount: Decimal          # EUR, taken from the drawer in cash

    def __post_init__(self):
        if not self.amount > 0:
            raise ValueError("an amount paid out must be above zero")


@dataclass
class Counted:
    cash: Decimal            # EUR, everything in the drawer, the float included
    card: Decimal            # EUR, the total of the card terminal
    voucher: Decimal         # EUR, the vouchers in the drawer

    def __post_init__(self):
        if not self.cash >= 0:
            raise ValueError("the cash counted must not be negative")


@dataclass
class ClosingRequest:        # the document that comes in
    register: str
    day: date
    opening_float: Decimal   # EUR
    float_target: Decimal    # EUR
    difference_limit: Decimal   # EUR
    receipts: list[Receipt]
    paid_out: list[PaidOut]
    counted: Counted


@dataclass
class KindTotal:
    kind: PaymentKind
    expected: Decimal        # EUR
    counted: Decimal         # EUR
    difference: Decimal      # EUR, counted less expected: negative when something is missing


@dataclass
class Closing:               # the document to return
    kinds: list[KindTotal]   # Cash, Card, Voucher, always all three
    sales: Decimal           # EUR
    tips: Decimal            # EUR
    cash_rounding: Decimal   # EUR, cash taken less the exact amounts: negative when we took less
    surplus: Decimal         # EUR
    shortage: Decimal        # EUR, not negative
    deposit: Decimal         # EUR
    next_float: Decimal      # EUR


class CheckFailed(Exception):
    """The result breaks a rule: the program is wrong, not the request."""


def distinct(numbers: list[str]) -> bool:
    return len(set(numbers)) == len(numbers)


def in_notes(m: Decimal) -> bool:
    """A whole number of 5-euro notes."""
    return m % 5 == 0


def check_request(request: ClosingRequest) -> None:
    r = request
    if not r.opening_float >= 0:
        raise ValueError("the opening float must not be negative")
    if not r.float_target >= 0:
        raise ValueError("the target of the float must not be negative")
    if not r.difference_limit >= 0:
        raise ValueError("the limit must not be negative")
    if not distinct([x.number for x in r.receipts]):
        raise ValueError("a receipt number is given twice")


def check_result(request: ClosingRequest, result: Closing) -> None:
    kinds, counted = result.kinds, request.counted
    if not [k.kind for k in kinds] == [PaymentKind.CASH, PaymentKind.CARD, PaymentKind.VOUCHER]:
        raise CheckFailed("the kinds must be Cash, Card and Voucher, in this order")
    if not [k.counted for k in kinds] == [counted.cash, counted.card, counted.voucher]:
        raise CheckFailed("the counted amounts must be those of the request")
    if not all(k.difference == k.counted - k.expected for k in kinds):
        raise CheckFailed("a difference must be counted less expected")
    if not all(abs(k.difference) <= request.difference_limit for k in kinds):
        raise CheckFailed("no difference may be above the limit")
    if not (result.surplus >= 0 and result.shortage >= 0 and result.tips >= 0):
        raise CheckFailed("surplus, shortage and tips must not be negative")
    if not result.surplus - result.shortage == sum(k.difference for k in kinds):
        raise CheckFailed("surplus less shortage must be the sum of the differences")
    if not (result.deposit >= 0 and in_notes(result.deposit)):
        raise CheckFailed("the deposit must be a number of 5-euro notes")
    if not result.deposit + result.next_float == counted.cash:
        raise CheckFailed("deposit and next float must be the cash counted")
    if not (result.deposit == 0 or result.next_float >= request.float_target):
        raise CheckFailed("a deposit must leave the target float in the drawer")


def read_request(text: str) -> ClosingRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    ...


def compute(request: ClosingRequest) -> Closing:
    """Work out the closing. Raise ValueError when the request must be refused."""
    ...


def write_result(result: Closing) -> str:
    """Write the result as one JSON document with the fields of `Closing`."""
    ...


def close_register(text: str) -> str:
    """`text` is one JSON document with the fields of `ClosingRequest`. Return one JSON document with the
    fields of `Closing`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
