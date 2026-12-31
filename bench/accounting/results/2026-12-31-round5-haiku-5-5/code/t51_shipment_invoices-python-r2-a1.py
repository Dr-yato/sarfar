import json
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext

CENT = Decimal("0.01")


# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3


class CheckFailed(Exception):
    """The result breaks a rule: the program is wrong, not the request."""


@dataclass
class OrderLine:
    line: int
    article: str
    quantity: int            # ordered
    unit_price: Decimal      # EUR
    discount_pct: Decimal    # percent; 0 when there is no discount

    def __post_init__(self):
        if not self.quantity > 0:
            raise ValueError("the ordered quantity must be above zero")
        if not self.unit_price >= 0:
            raise ValueError("the unit price must not be negative")
        if not (self.discount_pct >= 0 and self.discount_pct <= 100):
            raise ValueError("the discount must be from 0 to 100 percent")


@dataclass
class Order:
    order_number: str
    freight: Decimal         # EUR
    prepayment: Decimal      # EUR, received for this order
    lines: list[OrderLine]

    def __post_init__(self):
        if not self.freight >= 0:
            raise ValueError("the freight must not be negative")
        if not self.prepayment >= 0:
            raise ValueError("the prepayment must not be negative")


@dataclass
class ShippedLine:
    line: int                # the line of the order
    quantity: int

    def __post_init__(self):
        if not self.quantity > 0:
            raise ValueError("the shipped quantity must be above zero")


@dataclass
class Shipment:
    shipment_number: str
    shipped_on: date
    lines: list[ShippedLine]

    def __post_init__(self):
        if not len(self.lines) > 0:
            raise ValueError("the shipment has no lines")


@dataclass
class BillingRequest:        # the document that comes in
    order: Order
    credit_limit: Decimal    # EUR
    open_balance: Decimal    # EUR, what the customer already owes
    shipments: list[Shipment]


@dataclass
class Invoice:
    shipment_number: str
    shipped_on: date
    goods: Decimal           # EUR
    freight: Decimal         # EUR
    prepayment_used: Decimal # EUR
    to_pay: Decimal          # EUR


@dataclass
class Billing:               # the document to return
    invoices: list[Invoice]  # in the order in which the shipments were examined
    held: list[str]          # shipment numbers, in the same order
    prepayment_left: Decimal # EUR
    balance_after: Decimal   # EUR


def lines_are_different(lines: list[OrderLine]) -> bool:
    return len({l.line for l in lines}) == len(lines)


def shipments_are_different(shipments: list[Shipment]) -> bool:
    return len({s.shipment_number for s in shipments}) == len(shipments)


def shipments_fit_order(shipments: list[Shipment], order: Order) -> bool:
    """Every shipped line is on the order, and none is twice in one shipment."""
    on_order = {l.line for l in order.lines}
    return all(l.line in on_order for s in shipments for l in s.lines) and all(
        len({l.line for l in s.lines}) == len(s.lines) for s in shipments)


def every_shipment_once(shipments: list[Shipment], billing: Billing) -> bool:
    """Every shipment number is in the result once, invoiced or held."""
    numbers = [i.shipment_number for i in billing.invoices] + billing.held
    return all(numbers.count(s.shipment_number) == 1 for s in shipments)


def in_date_order(invoices: list[Invoice]) -> bool:
    return all(a.shipped_on <= b.shipped_on for a, b in zip(invoices, invoices[1:]))


def order_value(order: Order) -> Decimal:
    """The goods of the whole order, each line less its discount."""
    return sum(((l.unit_price * l.quantity * (100 - l.discount_pct) / 100).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP)
                for l in order.lines), Decimal(0))


def check_request(request: BillingRequest) -> None:
    if not request.credit_limit >= 0:
        raise ValueError("the credit limit must not be negative")
    if not request.open_balance >= 0:
        raise ValueError("the open balance must not be negative")
    if not lines_are_different(request.order.lines):
        raise ValueError("an order line is there twice")
    if not shipments_are_different(request.shipments):
        raise ValueError("a shipment is there twice")
    if not shipments_fit_order(request.shipments, request.order):
        raise ValueError("a shipment does not fit the order")


def check_result(request: BillingRequest, result: Billing) -> None:
    invoices = result.invoices
    if not len(invoices) + len(result.held) == len(request.shipments):
        raise CheckFailed("a shipment is missing or too many")
    if not every_shipment_once(request.shipments, result):
        raise CheckFailed("every shipment must be there once, invoiced or held")
    if not in_date_order(invoices):
        raise CheckFailed("the invoices are not in date order")
    if not all(i.goods >= 0 and i.freight >= 0 and i.prepayment_used >= 0 and i.to_pay >= 0 for i in invoices):
        raise CheckFailed("an invoice has a negative amount")
    if not all(i.to_pay == i.goods + i.freight - i.prepayment_used for i in invoices):
        raise CheckFailed("the parts of an invoice do not add up")
    if not sum(i.goods for i in invoices) <= order_value(request.order):
        raise CheckFailed("more goods are billed than the order is worth")
    if not sum(i.freight for i in invoices) <= request.order.freight:
        raise CheckFailed("more freight is billed than agreed")
    if not result.prepayment_left >= 0:
        raise CheckFailed("more prepayment is used than there is")
    if not sum(i.prepayment_used for i in invoices) + result.prepayment_left == request.order.prepayment:
        raise CheckFailed("the prepayment does not add up")
    if not sum(i.to_pay for i in invoices) + request.open_balance == result.balance_after:
        raise CheckFailed("the balance does not add up")
    if not (result.balance_after <= request.credit_limit or result.balance_after == request.open_balance):
        raise CheckFailed("the credit limit is passed")


# ---- reading helpers ----

def unique(pairs):               # refuses a key written twice
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a key is written twice")
    return d


def fields(v, required, optional=()):      # an object with these keys and no others
    if type(v) is not dict:
        raise ValueError("expected an object")
    for k in v:
        if k not in required and k not in optional:
            raise ValueError(f"unknown field {k}")
    for k in required:
        if k not in v:
            raise ValueError(f"missing field {k}")
    return v


def typed(v, kind):              # `type` and not `isinstance`: True is an int for `isinstance`
    if type(v) is not kind:
        raise ValueError(f"expected {kind.__name__}")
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


def read_order_line(v) -> OrderLine:
    fields(v, ("line", "article", "quantity", "unit_price", "discount_pct"))
    return OrderLine(typed(v["line"], int), typed(v["article"], str), typed(v["quantity"], int),
                     read_eur(v["unit_price"]), read_decimal(v["discount_pct"]))


def read_order(v) -> Order:
    fields(v, ("order_number", "freight", "prepayment", "lines"))
    return Order(typed(v["order_number"], str), read_eur(v["freight"]), read_eur(v["prepayment"]),
                 [read_order_line(x) for x in typed(v["lines"], list)])


def read_shipped_line(v) -> ShippedLine:
    fields(v, ("line", "quantity"))
    return ShippedLine(typed(v["line"], int), typed(v["quantity"], int))


def read_shipment(v) -> Shipment:
    fields(v, ("shipment_number", "shipped_on", "lines"))
    return Shipment(typed(v["shipment_number"], str), read_date(v["shipped_on"]),
                    [read_shipped_line(x) for x in typed(v["lines"], list)])


def read_request(text: str) -> BillingRequest:
    """Read the JSON document. Raise ValueError for bad data."""
    doc = fields(json.loads(text, object_pairs_hook=unique, parse_float=Decimal),
                 ("order", "credit_limit", "open_balance", "shipments"))
    return BillingRequest(read_order(doc["order"]),
                          read_eur(doc["credit_limit"]),
                          read_eur(doc["open_balance"]),
                          [read_shipment(x) for x in typed(doc["shipments"], list)])


# ---- computing ----

def _compute(request: BillingRequest) -> Billing:
    order = request.order
    lines = {l.line: l for l in order.lines}

    # Refuse when the shipments, held ones included, deliver more than ordered.
    shipped_total: dict[int, int] = {}
    for s in request.shipments:
        for sl in s.lines:
            shipped_total[sl.line] = shipped_total.get(sl.line, 0) + sl.quantity
    for n, q in shipped_total.items():
        if q > lines[n].quantity:
            raise ValueError("more is shipped than was ordered")

    def worth(ol: OrderLine, qty: int) -> Decimal:
        return (ol.unit_price * qty * (100 - ol.discount_pct) / 100).quantize(CENT, rounding=ROUND_HALF_UP)

    invoiced_qty = {n: 0 for n in lines}     # quantities on issued invoices only
    billed = {n: Decimal(0) for n in lines}  # worth of invoiced_qty, per line
    freight_left = order.freight
    prepay_left = order.prepayment
    balance = request.open_balance
    invoices: list[Invoice] = []
    held: list[str] = []

    # Examined by date; same-day shipments keep the order of the request (stable sort).
    for s in sorted(request.shipments, key=lambda sh: sh.shipped_on):
        goods = Decimal(0)
        new_qty: dict[int, int] = {}
        new_billed: dict[int, Decimal] = {}
        for sl in s.lines:
            ol = lines[sl.line]
            cum = invoiced_qty[sl.line] + sl.quantity
            w = worth(ol, cum)
            goods += w - billed[sl.line]
            new_qty[sl.line] = cum
            new_billed[sl.line] = w

        freight = freight_left
        used = min(prepay_left, goods)
        to_pay = goods + freight - used

        if to_pay == 0 or balance + to_pay <= request.credit_limit:
            invoices.append(Invoice(s.shipment_number, s.shipped_on, goods, freight, used, to_pay))
            balance += to_pay
            prepay_left -= used
            freight_left = Decimal(0)
            invoiced_qty.update(new_qty)
            billed.update(new_billed)
        else:
            held.append(s.shipment_number)

    return Billing(invoices, held, prepay_left, balance)


def _eur(d: Decimal) -> dict:
    return {"amount": str(d.quantize(CENT, rounding=ROUND_HALF_UP) + Decimal(0)), "currency": "EUR"}


def compute(request: BillingRequest) -> Billing:
    """The invoices and the held shipments. Raise ValueError when the request must be refused."""
    with localcontext() as ctx:
        ctx.prec = 100
        return _compute(request)


def write_result(result: Billing) -> str:
    """The result as one JSON document with the fields of `Billing`."""
    with localcontext() as ctx:
        ctx.prec = 100
        doc = {
            "invoices": [
                {
                    "shipment_number": i.shipment_number,
                    "shipped_on": i.shipped_on.isoformat(),
                    "goods": _eur(i.goods),
                    "freight": _eur(i.freight),
                    "prepayment_used": _eur(i.prepayment_used),
                    "to_pay": _eur(i.to_pay),
                }
                for i in result.invoices
            ],
            "held": list(result.held),
            "prepayment_left": _eur(result.prepayment_left),
            "balance_after": _eur(result.balance_after),
        }
    return json.dumps(doc)


def invoice_shipments(text: str) -> str:
    """`text` is one JSON document with the fields of `BillingRequest`. Return one JSON document with the
    fields of `Billing`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
