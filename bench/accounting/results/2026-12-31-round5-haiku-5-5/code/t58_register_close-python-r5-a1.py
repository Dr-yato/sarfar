import json
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP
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


CENT = Decimal("0.01")
FIVE_CENTS = Decimal("0.05")
_MONEY = re.compile(r"-?(0|[1-9][0-9]*)(\.[0-9]{1,2}0*)?")


def _unique(pairs):
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a key is written twice")
    return d


def _fields(v, required, optional=()):
    if type(v) is not dict:
        raise ValueError(f"expected an object, found {v!r}")
    for k in v:
        if k not in required and k not in optional:
            raise ValueError(f"unknown field {k}")
    for k in required:
        if k not in v:
            raise ValueError(f"missing field {k}")
    return v


def _typed(v, kind):
    if type(v) is not kind:
        raise ValueError(f"expected {kind.__name__}, found {v!r}")
    return v


def _read_money(v) -> Decimal:
    if not _MONEY.fullmatch(_typed(v, str)):
        raise ValueError(f"not an amount with at most 2 places: {v}")
    return Decimal(v)


def _read_eur(v) -> Decimal:
    _fields(v, ("amount", "currency"))
    if _typed(v["currency"], str) != "EUR":
        raise ValueError("expected an amount in EUR")
    return _read_money(v["amount"]).quantize(CENT)


def _read_date(v) -> date:
    d = date.fromisoformat(_typed(v, str))
    if d.isoformat() != v:
        raise ValueError(f"not YYYY-MM-DD: {v}")
    return d


def _read_receipt(v) -> Receipt:
    _fields(v, ("number", "kind", "sales", "tip", "voided"))
    kind = PaymentKind(_typed(v["kind"], str))
    return Receipt(
        number=_typed(v["number"], str),
        kind=kind,
        sales=_read_eur(v["sales"]),
        tip=_read_eur(v["tip"]),
        voided=_typed(v["voided"], bool),
    )


def _read_paid_out(v) -> PaidOut:
    _fields(v, ("reason", "amount"))
    return PaidOut(reason=_typed(v["reason"], str), amount=_read_eur(v["amount"]))


def _read_counted(v) -> Counted:
    _fields(v, ("cash", "card", "voucher"))
    return Counted(
        cash=_read_eur(v["cash"]),
        card=_read_eur(v["card"]),
        voucher=_read_eur(v["voucher"]),
    )


def _round_cash(x: Decimal) -> Decimal:
    """To the nearest 5 cents, halves away from zero."""
    steps = (x / FIVE_CENTS).quantize(Decimal(1), rounding=ROUND_HALF_UP)
    return steps * FIVE_CENTS


def _clean(d: Decimal) -> Decimal:
    """Two places, and no negative zero."""
    return d.quantize(CENT) + 0


def _eur(d: Decimal) -> dict:
    return {"amount": str(_clean(d)), "currency": "EUR"}


def read_request(text: str) -> ClosingRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    try:
        doc = _fields(
            json.loads(text, object_pairs_hook=_unique, parse_float=Decimal),
            ("register", "day", "opening_float", "float_target", "difference_limit",
             "receipts", "paid_out", "counted"),
        )
        receipts = [_read_receipt(v) for v in _typed(doc["receipts"], list)]
        paid_out = [_read_paid_out(v) for v in _typed(doc["paid_out"], list)]
        return ClosingRequest(
            register=_typed(doc["register"], str),
            day=_read_date(doc["day"]),
            opening_float=_read_eur(doc["opening_float"]),
            float_target=_read_eur(doc["float_target"]),
            difference_limit=_read_eur(doc["difference_limit"]),
            receipts=receipts,
            paid_out=paid_out,
            counted=_read_counted(doc["counted"]),
        )
    except RecursionError as e:
        raise ValueError("the document is nested too deeply") from e
    except ArithmeticError as e:
        raise ValueError("an amount is out of range") from e


def compute(request: ClosingRequest) -> Closing:
    """Work out the closing. Raise ValueError when the request must be refused."""
    try:
        valid = [r for r in request.receipts if not r.voided]
        cash = [r for r in valid if r.kind == PaymentKind.CASH]
        card = [r for r in valid if r.kind == PaymentKind.CARD]
        voucher = [r for r in valid if r.kind == PaymentKind.VOUCHER]

        sales = sum((r.sales for r in valid), Decimal(0))
        tips = sum((r.tip for r in valid), Decimal(0))

        cash_exact = sum((r.sales + r.tip for r in cash), Decimal(0))
        cash_taken = sum((_round_cash(r.sales + r.tip) for r in cash), Decimal(0))
        cash_rounding = cash_taken - cash_exact

        paid = sum((p.amount for p in request.paid_out), Decimal(0))
        expected_cash = request.opening_float + cash_taken - paid - tips
        expected_card = sum((r.sales + r.tip for r in card), Decimal(0))
        expected_voucher = sum((r.sales for r in voucher), Decimal(0))

        counted = request.counted
        pairs = [
            (PaymentKind.CASH, expected_cash, counted.cash),
            (PaymentKind.CARD, expected_card, counted.card),
            (PaymentKind.VOUCHER, expected_voucher, counted.voucher),
        ]
        kinds = [
            KindTotal(kind=k, expected=e, counted=c, difference=c - e)
            for k, e, c in pairs
        ]
        for k in kinds:
            if abs(k.difference) > request.difference_limit:
                raise ValueError(f"the difference of {k.kind.value} is above the limit")

        surplus = sum((k.difference for k in kinds if k.difference > 0), Decimal(0))
        shortage = sum((-k.difference for k in kinds if k.difference < 0), Decimal(0))

        excess = counted.cash - request.float_target
        deposit = (excess // 5) * 5 if excess > 0 else Decimal(0)
        next_float = counted.cash - deposit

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
    except ArithmeticError as e:
        raise ValueError("an amount is out of range") from e


def write_result(result: Closing) -> str:
    """Write the result as one JSON document with the fields of `Closing`."""
    doc = {
        "kinds": [
            {
                "kind": k.kind.value,
                "expected": _eur(k.expected),
                "counted": _eur(k.counted),
                "difference": _eur(k.difference),
            }
            for k in result.kinds
        ],
        "sales": _eur(result.sales),
        "tips": _eur(result.tips),
        "cash_rounding": _eur(result.cash_rounding),
        "surplus": _eur(result.surplus),
        "shortage": _eur(result.shortage),
        "deposit": _eur(result.deposit),
        "next_float": _eur(result.next_float),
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
