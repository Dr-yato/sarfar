import json
import re
from decimal import ROUND_HALF_UP, localcontext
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


CENT = Decimal("0.01")


def unique(pairs):              # refuses a key written twice
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a key is written twice")
    return d


def fields(v, required, optional=()):   # an object with these keys and no others
    if type(v) is not dict:
        raise ValueError("expected an object")
    for k in v:
        if k not in required and k not in optional:
            raise ValueError(f"unknown field {k}")
    for k in required:
        if k not in v:
            raise ValueError(f"missing field {k}")
    return v


def typed(v, kind):             # `type` and not `isinstance`
    if type(v) is not kind:
        raise ValueError(f"expected {kind.__name__}")
    return v


def read_decimal(v, places=18):
    if not re.fullmatch(r"-?(0|[1-9][0-9]*)(\.[0-9]{1,%d}0*)?" % places, typed(v, str)):
        raise ValueError(f"not a decimal with at most {places} places")
    return Decimal(v)


def read_eur(v):
    fields(v, ("amount", "currency"))
    if v["currency"] != "EUR":
        raise ValueError("expected an amount in EUR")
    return read_decimal(v["amount"], 2)


def read_date(v):
    d = date.fromisoformat(typed(v, str))
    if d.isoformat() != v:
        raise ValueError("not YYYY-MM-DD")
    return d


def read_kind(v):
    s = typed(v, str)
    for k in PaymentKind:
        if k.value == s:
            return k
    raise ValueError("unknown kind of payment")


def read_receipt(v):
    fields(v, ("number", "kind", "sales", "tip", "voided"))
    return Receipt(typed(v["number"], str), read_kind(v["kind"]), read_eur(v["sales"]),
                   read_eur(v["tip"]), typed(v["voided"], bool))


def read_paid_out(v):
    fields(v, ("reason", "amount"))
    return PaidOut(typed(v["reason"], str), read_eur(v["amount"]))


def round5(x: Decimal) -> Decimal:
    """Round to the nearest 5 cents, halves away from zero."""
    steps = (x * 20).quantize(Decimal("1"), rounding=ROUND_HALF_UP)
    return (steps * Decimal("0.05")).quantize(CENT)


def eur(d: Decimal) -> dict:
    return {"amount": str((d + Decimal(0)).quantize(CENT)), "currency": "EUR"}


def read_request(text: str) -> ClosingRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    doc = fields(json.loads(text, object_pairs_hook=unique, parse_float=Decimal),
                 ("register", "day", "opening_float", "float_target", "difference_limit",
                  "receipts", "paid_out", "counted"))
    register = typed(doc["register"], str)
    day = read_date(doc["day"])
    opening = read_eur(doc["opening_float"])
    target = read_eur(doc["float_target"])
    limit = read_eur(doc["difference_limit"])
    receipts = [read_receipt(v) for v in typed(doc["receipts"], list)]
    paid = [read_paid_out(v) for v in typed(doc["paid_out"], list)]
    c = fields(doc["counted"], ("cash", "card", "voucher"))
    counted = Counted(read_eur(c["cash"]), read_eur(c["card"]), read_eur(c["voucher"]))
    return ClosingRequest(register, day, opening, target, limit, receipts, paid, counted)


def compute(request: ClosingRequest) -> Closing:
    """Work out the closing. Raise ValueError when the request must be refused."""
    r = request
    with localcontext() as ctx:
        ctx.prec = 60
        sales = Decimal(0)
        tips = Decimal(0)
        cash_taken = Decimal(0)
        cash_exact = Decimal(0)
        card_expected = Decimal(0)
        voucher_expected = Decimal(0)
        for rec in r.receipts:
            if rec.voided:
                continue
            sales += rec.sales
            tips += rec.tip
            if rec.kind == PaymentKind.CASH:
                owed = rec.sales + rec.tip
                cash_exact += owed
                cash_taken += round5(owed)
            elif rec.kind == PaymentKind.CARD:
                card_expected += rec.sales + rec.tip
            else:
                voucher_expected += rec.sales
        paid_out = sum((p.amount for p in r.paid_out), Decimal(0))
        cash_expected = r.opening_float + cash_taken - paid_out - tips

        plan = [
            (PaymentKind.CASH, cash_expected, r.counted.cash),
            (PaymentKind.CARD, card_expected, r.counted.card),
            (PaymentKind.VOUCHER, voucher_expected, r.counted.voucher),
        ]
        kinds = []
        for kind, expected, counted in plan:
            difference = counted - expected
            if abs(difference) > r.difference_limit:
                raise ValueError(f"the difference of {kind.value} is above the limit")
            kinds.append(KindTotal(kind, expected, counted, difference))

        surplus = sum((k.difference for k in kinds if k.difference > 0), Decimal(0))
        shortage = sum((-k.difference for k in kinds if k.difference < 0), Decimal(0))

        cash_counted = r.counted.cash
        excess = cash_counted - r.float_target
        if excess > 0:
            deposit = ((excess // 5) * 5).quantize(CENT)
        else:
            deposit = Decimal(0).quantize(CENT)
        next_float = cash_counted - deposit

        return Closing(
            kinds=kinds,
            sales=sales,
            tips=tips,
            cash_rounding=cash_taken - cash_exact,
            surplus=surplus,
            shortage=shortage,
            deposit=deposit,
            next_float=next_float,
        )


def write_result(result: Closing) -> str:
    """Write the result as one JSON document with the fields of `Closing`."""
    with localcontext() as ctx:
        ctx.prec = 60
        out = {
            "kinds": [
                {
                    "kind": k.kind.value,
                    "expected": eur(k.expected),
                    "counted": eur(k.counted),
                    "difference": eur(k.difference),
                }
                for k in result.kinds
            ],
            "sales": eur(result.sales),
            "tips": eur(result.tips),
            "cash_rounding": eur(result.cash_rounding),
            "surplus": eur(result.surplus),
            "shortage": eur(result.shortage),
            "deposit": eur(result.deposit),
            "next_float": eur(result.next_float),
        }
    return json.dumps(out)


def close_register(text: str) -> str:
    """`text` is one JSON document with the fields of `ClosingRequest`. Return one JSON document with the
    fields of `Closing`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
