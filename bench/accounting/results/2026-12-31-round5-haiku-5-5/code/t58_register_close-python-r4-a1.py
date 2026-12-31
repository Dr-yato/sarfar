import json
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext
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


# ---- helpers for reading and writing documents ----

CENT = Decimal("0.01")
FIVE_CENTS = Decimal("0.05")
ZERO = Decimal(0)
KIND_BY_TEXT = {k.value: k for k in PaymentKind}


def unique(pairs):               # refuses a key written twice
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a key is written twice")
    return d


def fields(v, required, optional=()):      # an object with these keys and no others
    if type(v) is not dict:
        raise ValueError(f"expected an object, found {v!r}")
    for k in v:
        if k not in required and k not in optional:
            raise ValueError(f"unknown field {k}")
    for k in required:
        if k not in v:
            raise ValueError(f"missing field {k}")
    return v


def typed(v, kind):              # `type` and not `isinstance`: True is an int for `isinstance`
    if type(v) is not kind:
        raise ValueError(f"expected {kind.__name__}, found {v!r}")
    return v


def read_decimal(v, places=18):  # a string such as "19.99"; a JSON number is refused
    if not re.fullmatch(r"-?(0|[1-9][0-9]*)(\.[0-9]{1,%d}0*)?" % places, typed(v, str)):
        raise ValueError(f"not a decimal with at most {places} places")
    return Decimal(v)


def read_eur(v) -> Decimal:
    fields(v, ("amount", "currency"))
    if typed(v["currency"], str) != "EUR":
        raise ValueError("expected an amount in EUR")
    return read_decimal(v["amount"], 2)


def read_date(v) -> date:        # exactly YYYY-MM-DD
    d = date.fromisoformat(typed(v, str))
    if d.isoformat() != v:
        raise ValueError("not YYYY-MM-DD")
    return d


def read_receipt(v) -> Receipt:
    fields(v, ("number", "kind", "sales", "tip", "voided"))
    kind = typed(v["kind"], str)
    if kind not in KIND_BY_TEXT:
        raise ValueError("unknown kind of payment")
    return Receipt(
        number=typed(v["number"], str),
        kind=KIND_BY_TEXT[kind],
        sales=read_eur(v["sales"]),
        tip=read_eur(v["tip"]),
        voided=typed(v["voided"], bool),
    )


def read_paid_out(v) -> PaidOut:
    fields(v, ("reason", "amount"))
    return PaidOut(reason=typed(v["reason"], str), amount=read_eur(v["amount"]))


def read_counted(v) -> Counted:
    fields(v, ("cash", "card", "voucher"))
    return Counted(cash=read_eur(v["cash"]), card=read_eur(v["card"]), voucher=read_eur(v["voucher"]))


def round_to_five_cents(owed: Decimal) -> Decimal:
    steps = (owed * 20).quantize(Decimal(1), rounding=ROUND_HALF_UP)
    return (steps * FIVE_CENTS).quantize(CENT)


def money(d: Decimal) -> dict:
    # adding zero turns a negative zero into a positive one
    return {"amount": str(d.quantize(CENT) + ZERO), "currency": "EUR"}


# ---- the required functions ----

def read_request(text: str) -> ClosingRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    doc = fields(
        json.loads(text, object_pairs_hook=unique, parse_float=Decimal),
        ("register", "day", "opening_float", "float_target", "difference_limit",
         "receipts", "paid_out", "counted"),
    )
    return ClosingRequest(
        register=typed(doc["register"], str),
        day=read_date(doc["day"]),
        opening_float=read_eur(doc["opening_float"]),
        float_target=read_eur(doc["float_target"]),
        difference_limit=read_eur(doc["difference_limit"]),
        receipts=[read_receipt(v) for v in typed(doc["receipts"], list)],
        paid_out=[read_paid_out(v) for v in typed(doc["paid_out"], list)],
        counted=read_counted(doc["counted"]),
    )


def compute(request: ClosingRequest) -> Closing:
    """Work out the closing. Raise ValueError when the request must be refused."""
    with localcontext() as ctx:
        ctx.prec = 60
        r = request
        live = [x for x in r.receipts if not x.voided]
        sales = sum((x.sales for x in live), ZERO)
        tips = sum((x.tip for x in live), ZERO)

        cash_taken = ZERO
        cash_rounding = ZERO
        card_expected = ZERO
        voucher_expected = ZERO
        for x in live:
            if x.kind is PaymentKind.CASH:
                owed = x.sales + x.tip
                rounded = round_to_five_cents(owed)
                cash_taken += rounded
                cash_rounding += rounded - owed
            elif x.kind is PaymentKind.CARD:
                card_expected += x.sales + x.tip
            else:
                voucher_expected += x.sales

        paid = sum((p.amount for p in r.paid_out), ZERO)
        cash_expected = r.opening_float + cash_taken - paid - tips

        kind_order = [PaymentKind.CASH, PaymentKind.CARD, PaymentKind.VOUCHER]
        expected = [cash_expected, card_expected, voucher_expected]
        counted_amounts = [r.counted.cash, r.counted.card, r.counted.voucher]
        diffs = [c - e for c, e in zip(counted_amounts, expected)]

        if not all(abs(d) <= r.difference_limit for d in diffs):
            raise ValueError("a difference is above the limit")

        surplus = sum((d for d in diffs if d > 0), ZERO)
        shortage = sum((-d for d in diffs if d < 0), ZERO)

        excess = r.counted.cash - r.float_target
        deposit = ZERO
        if excess > 0:
            deposit = Decimal(5 * int(excess // 5))
        next_float = r.counted.cash - deposit

        kinds = [KindTotal(kind, e, c, d)
                 for kind, e, c, d in zip(kind_order, expected, counted_amounts, diffs)]
        return Closing(
            kinds=kinds,
            sales=sales,
            tips=tips,
            cash_rounding=cash_rounding,
            surplus=surplus,
            shortage=shortage,
            deposit=deposit,
            next_float=next_float,
        )


def write_result(result: Closing) -> str:
    """Write the result as one JSON document with the fields of `Closing`."""
    with localcontext() as ctx:
        ctx.prec = 60
        doc = {
            "kinds": [
                {
                    "kind": k.kind.value,
                    "expected": money(k.expected),
                    "counted": money(k.counted),
                    "difference": money(k.difference),
                }
                for k in result.kinds
            ],
            "sales": money(result.sales),
            "tips": money(result.tips),
            "cash_rounding": money(result.cash_rounding),
            "surplus": money(result.surplus),
            "shortage": money(result.shortage),
            "deposit": money(result.deposit),
            "next_float": money(result.next_float),
        }
        return json.dumps(doc)


def close_register(text: str) -> str:
    """`text` is one JSON document with the fields of `ClosingRequest`. Return one JSON document with the
    fields of `Closing`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
