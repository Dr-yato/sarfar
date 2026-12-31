import json
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_FLOOR, ROUND_HALF_UP, localcontext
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
FIVE_EUR = Decimal("5")
ZERO = Decimal(0)


def unique(pairs):              # refuses a key written twice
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


def typed(v, kind):             # `type` and not `isinstance`: True is an int for `isinstance`
    if type(v) is not kind:
        raise ValueError(f"expected {kind.__name__}, found {v!r}")
    return v


def read_decimal(v, places=18):  # a string such as "19.99"; a JSON number is refused
    if not re.fullmatch(r"-?(0|[1-9][0-9]*)(\.[0-9]{1,%d}0*)?" % places, typed(v, str)):
        raise ValueError(f"not a decimal with at most {places} places")
    return Decimal(v)


def read_eur(v):                 # {"amount": "19.99", "currency": "EUR"}
    fields(v, ("amount", "currency"))
    if v["currency"] != "EUR":
        raise ValueError("expected an amount in EUR")
    return read_decimal(v["amount"], 2)


def read_date(v):                # exactly YYYY-MM-DD
    d = date.fromisoformat(typed(v, str))
    if d.isoformat() != v:
        raise ValueError("not YYYY-MM-DD")
    return d


def read_kind(v) -> PaymentKind:
    text = typed(v, str)
    for kind in PaymentKind:
        if text == kind.value:
            return kind
    raise ValueError(f"unknown kind of payment: {text}")


def read_receipt(v) -> Receipt:
    fields(v, ("number", "kind", "sales", "tip", "voided"))
    return Receipt(
        number=typed(v["number"], str),
        kind=read_kind(v["kind"]),
        sales=read_eur(v["sales"]),
        tip=read_eur(v["tip"]),
        voided=typed(v["voided"], bool),
    )


def read_paid_out(v) -> PaidOut:
    fields(v, ("reason", "amount"))
    return PaidOut(reason=typed(v["reason"], str), amount=read_eur(v["amount"]))


def write_eur(d: Decimal) -> dict:
    with localcontext() as ctx:
        ctx.prec = 100
        q = d.quantize(CENT) + ZERO      # adding zero turns -0.00 into 0.00
    return {"amount": str(q), "currency": "EUR"}


def round_to_5_cents(x: Decimal) -> Decimal:
    """Nearest 5 cents for one receipt; a tie goes away from zero."""
    steps = (x / FIVE_CENTS).to_integral_value(rounding=ROUND_HALF_UP)
    return steps * FIVE_CENTS


def _closing(request: ClosingRequest) -> Closing:
    live = [r for r in request.receipts if not r.voided]
    cash = [r for r in live if r.kind == PaymentKind.CASH]
    card = [r for r in live if r.kind == PaymentKind.CARD]
    voucher = [r for r in live if r.kind == PaymentKind.VOUCHER]

    sales = sum((r.sales for r in live), ZERO)
    tips = sum((r.tip for r in live), ZERO)
    cash_exact = sum((r.sales + r.tip for r in cash), ZERO)
    cash_taken = sum((round_to_5_cents(r.sales + r.tip) for r in cash), ZERO)
    cash_rounding = cash_taken - cash_exact
    paid = sum((p.amount for p in request.paid_out), ZERO)

    counted = request.counted
    expected_cash = request.opening_float + cash_taken - paid - tips
    expected_card = sum((r.sales + r.tip for r in card), ZERO)
    expected_voucher = sum((r.sales for r in voucher), ZERO)

    kinds = []
    for kind, expected, got in (
        (PaymentKind.CASH, expected_cash, counted.cash),
        (PaymentKind.CARD, expected_card, counted.card),
        (PaymentKind.VOUCHER, expected_voucher, counted.voucher),
    ):
        diff = got - expected
        if abs(diff) > request.difference_limit:
            raise ValueError(f"the difference of {kind.value} is above the limit")
        kinds.append(KindTotal(kind=kind, expected=expected, counted=got, difference=diff))

    diffs = [k.difference for k in kinds]
    surplus = sum((d for d in diffs if d > 0), ZERO)
    shortage = sum((-d for d in diffs if d < 0), ZERO)

    excess = counted.cash - request.float_target
    if excess > 0:
        deposit = (excess / FIVE_EUR).to_integral_value(rounding=ROUND_FLOOR) * FIVE_EUR
    else:
        deposit = ZERO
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


def read_request(text: str) -> ClosingRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    doc = fields(
        json.loads(text, object_pairs_hook=unique, parse_float=Decimal),
        ("register", "day", "opening_float", "float_target", "difference_limit",
         "receipts", "paid_out", "counted"),
    )
    counted = fields(doc["counted"], ("cash", "card", "voucher"))
    return ClosingRequest(
        register=typed(doc["register"], str),
        day=read_date(doc["day"]),
        opening_float=read_eur(doc["opening_float"]),
        float_target=read_eur(doc["float_target"]),
        difference_limit=read_eur(doc["difference_limit"]),
        receipts=[read_receipt(v) for v in typed(doc["receipts"], list)],
        paid_out=[read_paid_out(v) for v in typed(doc["paid_out"], list)],
        counted=Counted(
            cash=read_eur(counted["cash"]),
            card=read_eur(counted["card"]),
            voucher=read_eur(counted["voucher"]),
        ),
    )


def compute(request: ClosingRequest) -> Closing:
    """Work out the closing. Raise ValueError when the request must be refused."""
    with localcontext() as ctx:
        ctx.prec = 100
        return _closing(request)


def write_result(result: Closing) -> str:
    """Write the result as one JSON document with the fields of `Closing`."""
    return json.dumps({
        "kinds": [
            {
                "kind": k.kind.value,
                "expected": write_eur(k.expected),
                "counted": write_eur(k.counted),
                "difference": write_eur(k.difference),
            }
            for k in result.kinds
        ],
        "sales": write_eur(result.sales),
        "tips": write_eur(result.tips),
        "cash_rounding": write_eur(result.cash_rounding),
        "surplus": write_eur(result.surplus),
        "shortage": write_eur(result.shortage),
        "deposit": write_eur(result.deposit),
        "next_float": write_eur(result.next_float),
    })


def close_register(text: str) -> str:
    """`text` is one JSON document with the fields of `ClosingRequest`. Return one JSON document with the
    fields of `Closing`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
