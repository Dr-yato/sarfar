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


# ---------- reading: every value is taken strictly, anything else is a ValueError ----------

PLAIN = re.compile(r"-?(0|[1-9][0-9]*)(\.[0-9]+)?")
DAY = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")
CENT = Decimal("0.01")
ZERO = Decimal("0.00")


def once(pairs):
    seen = {}
    for key, value in pairs:
        if key in seen:
            raise ValueError(f"the key {key} is written twice")
        seen[key] = value
    return seen


def fields(value, *names):
    if not isinstance(value, dict) or set(value) != set(names):
        raise ValueError(f"expected an object with exactly the fields {', '.join(names)}")
    return [value[name] for name in names]


def text_of(value):
    if not isinstance(value, str):
        raise ValueError("expected a string")
    return value


def whole(value):
    if isinstance(value, bool) or not isinstance(value, int):
        raise ValueError("expected a whole number")
    return value


def flag(value):
    if not isinstance(value, bool):
        raise ValueError("expected true or false")
    return value


def number(value):
    if not isinstance(value, str) or not PLAIN.fullmatch(value):
        raise ValueError("expected a decimal number as a string")
    return Decimal(value)


def euros(value):
    amount, currency = fields(value, "amount", "currency")
    if currency != "EUR":
        raise ValueError("expected an amount in EUR")
    amount = number(amount)
    if amount != amount.quantize(CENT):
        raise ValueError("an amount finer than a cent")
    return amount.quantize(CENT)


def day(value):
    if not isinstance(value, str) or not DAY.fullmatch(value):
        raise ValueError("expected a date YYYY-MM-DD")
    return date.fromisoformat(value)


def items(value, read):
    if not isinstance(value, list):
        raise ValueError("expected a list")
    return [read(v) for v in value]


def cents(value):
    return value.quantize(CENT, rounding=ROUND_HALF_UP)


def eur(value):
    return {"amount": str(value.quantize(CENT)), "currency": "EUR"}


def kind_of(value):
    return PaymentKind(text_of(value))      # an unknown kind is a ValueError


def read_receipt(value):
    number_, kind, sales, tip, voided = fields(value, "number", "kind", "sales", "tip", "voided")
    return Receipt(text_of(number_), kind_of(kind), euros(sales), euros(tip), flag(voided))


def read_paid_out(value):
    reason, amount = fields(value, "reason", "amount")
    return PaidOut(text_of(reason), euros(amount))


def in_steps(amount):
    """To the nearest 5 cents."""
    return ((amount * 20).quantize(Decimal(1), rounding=ROUND_HALF_UP) / 20).quantize(CENT)


def read_request(text: str) -> ClosingRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    doc = json.loads(text, object_pairs_hook=once)
    register, day_, opening, target, limit, receipts, paid_out, counted = fields(
        doc, "register", "day", "opening_float", "float_target", "difference_limit", "receipts", "paid_out", "counted")
    return ClosingRequest(text_of(register), day(day_), euros(opening), euros(target), euros(limit),
                          items(receipts, read_receipt), items(paid_out, read_paid_out),
                          Counted(*(euros(v) for v in fields(counted, "cash", "card", "voucher"))))


def compute(request: ClosingRequest) -> Closing:
    """Work out the closing. Raise ValueError when the request must be refused."""
    valid = [r for r in request.receipts if not r.voided]
    by_kind = {k: [r for r in valid if r.kind is k] for k in PaymentKind}
    sales, tips = sum((r.sales for r in valid), ZERO), sum((r.tip for r in valid), ZERO)
    cash_taken = sum((in_steps(r.sales + r.tip) for r in by_kind[PaymentKind.CASH]), ZERO)
    rounding = cash_taken - sum((r.sales + r.tip for r in by_kind[PaymentKind.CASH]), ZERO)
    paid_out = sum((p.amount for p in request.paid_out), ZERO)
    c = request.counted
    kinds = []
    for kind, expected, counted in (
            (PaymentKind.CASH, request.opening_float + cash_taken - paid_out - tips, c.cash),
            (PaymentKind.CARD, sum((r.sales + r.tip for r in by_kind[PaymentKind.CARD]), ZERO), c.card),
            (PaymentKind.VOUCHER, sum((r.sales for r in by_kind[PaymentKind.VOUCHER]), ZERO), c.voucher)):
        difference = counted - expected
        if abs(difference) > request.difference_limit:
            raise ValueError(f"the difference in {kind.value} is above the limit")
        kinds.append(KindTotal(kind, expected, counted, difference))
    surplus = sum((k.difference for k in kinds if k.difference > 0), ZERO)
    shortage = -sum((k.difference for k in kinds if k.difference < 0), ZERO)
    over = c.cash - request.float_target
    deposit = over // 5 * 5 if over > 0 else ZERO
    return Closing(kinds, sales, tips, rounding, surplus, abs(shortage), deposit, c.cash - deposit)


def write_result(result: Closing) -> str:
    """Write the result as one JSON document with the fields of `Closing`."""
    return json.dumps({
        "kinds": [{"kind": k.kind.value, "expected": eur(k.expected), "counted": eur(k.counted), "difference": eur(k.difference)}
                  for k in result.kinds],
        "sales": eur(result.sales), "tips": eur(result.tips), "cash_rounding": eur(result.cash_rounding),
        "surplus": eur(result.surplus), "shortage": eur(result.shortage),
        "deposit": eur(result.deposit), "next_float": eur(result.next_float)})


def close_register(text: str) -> str:
    """`text` is one JSON document with the fields of `ClosingRequest`. Return one JSON document with the
    fields of `Closing`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
