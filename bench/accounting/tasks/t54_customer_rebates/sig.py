from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP
from typing import Optional

# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3
#   a value that may be absent (`Optional`) is null; in a document that comes in it may also be left out


class CheckFailed(Exception):
    """The result breaks a rule: the program is wrong, not the request."""


@dataclass
class Tier:
    start: Decimal           # EUR, the percentage applies to turnover above this
    pct: Decimal             # percent

    def __post_init__(self):
        if not self.start >= 0:
            raise ValueError("the start of a tier must not be negative")
        if not (self.pct >= 0 and self.pct <= 100):
            raise ValueError("the percentage of a tier must be from 0 to 100")


@dataclass
class Customer:
    customer_id: str
    joined_on: date
    guaranteed_minimum: Decimal   # EUR, for a full year
    paid_on_account: Decimal # EUR

    def __post_init__(self):
        if not self.guaranteed_minimum >= 0:
            raise ValueError("the guaranteed minimum must not be negative")
        if not self.paid_on_account >= 0:
            raise ValueError("the payment on account must not be negative")


@dataclass
class Document:
    number: str
    customer_id: str
    kind: str                # "invoice" or "return"
    dated: date
    amount: Decimal          # EUR, positive for both kinds
    invoice_number: Optional[str]   # for a return: the invoice it belongs to

    def __post_init__(self):
        if not self.kind in ("invoice", "return"):
            raise ValueError("unknown kind of document")
        if not self.amount > 0:
            raise ValueError("the amount of a document must be above zero")
        if not (self.kind != "return" or self.invoice_number is not None):
            raise ValueError("a return must name its invoice")
        if not (self.kind != "invoice" or self.invoice_number is None):
            raise ValueError("an invoice must not name an invoice")


@dataclass
class RebateRequest:         # the document that comes in
    for_year: int            # the calendar year of the rebate
    tiers: list[Tier]
    customers: list[Customer]
    documents: list[Document]


@dataclass
class Row:
    customer_id: str
    turnover: Decimal        # EUR
    tier_rebate: Decimal     # EUR
    rebate: Decimal          # EUR, after the guaranteed minimum
    to_pay: Decimal          # EUR
    carried_forward: Decimal # EUR


@dataclass
class Rebates:               # the document to return
    rows: list[Row]          # one for each customer, in the order of the request
    total_to_pay: Decimal    # EUR
    total_carried_forward: Decimal   # EUR


def tiers_rise(tiers: list[Tier]) -> bool:
    return all(a.start < b.start for a, b in zip(tiers, tiers[1:]))


def customers_are_different(customers: list[Customer]) -> bool:
    return len({c.customer_id for c in customers}) == len(customers)


def documents_are_different(documents: list[Document]) -> bool:
    return len({d.number for d in documents}) == len(documents)


def customers_are_known(documents: list[Document], customers: list[Customer]) -> bool:
    return {d.customer_id for d in documents} <= {c.customer_id for c in customers}


def returns_have_invoices(documents: list[Document]) -> bool:
    """Every return names an invoice of the same customer that is not dated after it."""
    invoices = {d.number: d for d in documents if d.kind == "invoice"}
    return all(d.invoice_number in invoices
               and invoices[d.invoice_number].customer_id == d.customer_id
               and invoices[d.invoice_number].dated <= d.dated
               for d in documents if d.kind == "return")


def rows_match(rows: list[Row], customers: list[Customer]) -> bool:
    return [r.customer_id for r in rows] == [c.customer_id for c in customers]


def turnover_was_invoiced(rows: list[Row], documents: list[Document]) -> bool:
    """No turnover above everything invoiced to the customer."""
    return all(r.turnover <= sum(d.amount for d in documents if d.kind == "invoice" and d.customer_id == r.customer_id)
               for r in rows)


def within_highest_tier(rows: list[Row], tiers: list[Tier]) -> bool:
    """No tier rebate above the highest percentage of the turnover."""
    highest = max(t.pct for t in tiers)
    return all(r.tier_rebate <= (r.turnover * highest / 100).quantize(Decimal("0.01"), rounding=ROUND_HALF_UP) for r in rows)


def within_guarantee(rows: list[Row], customers: list[Customer]) -> bool:
    """No rebate above both the tier rebate and the guaranteed minimum of a full year."""
    return all(r.rebate <= max(r.tier_rebate, c.guaranteed_minimum) for r, c in zip(rows, customers))


def accounts_settle(rows: list[Row], customers: list[Customer]) -> bool:
    """To pay less carried forward is the rebate less what was paid on account."""
    return all(r.to_pay - r.carried_forward == r.rebate - c.paid_on_account for r, c in zip(rows, customers))


def check_request(request: RebateRequest) -> None:
    if not len(request.tiers) > 0:
        raise ValueError("there are no tiers")
    if not tiers_rise(request.tiers):
        raise ValueError("the tiers are not in rising order")
    if not customers_are_different(request.customers):
        raise ValueError("a customer is there twice")
    if not all(c.joined_on.year <= request.for_year for c in request.customers):
        raise ValueError("a customer joined after the year")
    if not documents_are_different(request.documents):
        raise ValueError("a document is there twice")
    if not customers_are_known(request.documents, request.customers):
        raise ValueError("a document is of a customer who is not in the request")
    if not returns_have_invoices(request.documents):
        raise ValueError("a return does not fit its invoice")


def check_result(request: RebateRequest, result: Rebates) -> None:
    rows = result.rows
    if not rows_match(rows, request.customers):
        raise CheckFailed("the rows are not the customers of the request in their order")
    if not all(r.turnover >= 0 and r.tier_rebate >= 0 and r.to_pay >= 0 and r.carried_forward >= 0 for r in rows):
        raise CheckFailed("a row has a negative amount")
    if not turnover_was_invoiced(rows, request.documents):
        raise CheckFailed("a turnover is above what was invoiced")
    if not within_highest_tier(rows, request.tiers):
        raise CheckFailed("a tier rebate is above the highest percentage")
    if not all(r.rebate >= r.tier_rebate for r in rows):
        raise CheckFailed("a rebate is below the tier rebate")
    if not within_guarantee(rows, request.customers):
        raise CheckFailed("a rebate is above the guaranteed minimum and the tier rebate")
    if not all(r.to_pay == 0 or r.carried_forward == 0 for r in rows):
        raise CheckFailed("a customer has both an amount to pay and one carried forward")
    if not accounts_settle(rows, request.customers):
        raise CheckFailed("the payment on account is not settled")
    if not sum(r.to_pay for r in rows) == result.total_to_pay:
        raise CheckFailed("the total to pay does not add up")
    if not sum(r.carried_forward for r in rows) == result.total_carried_forward:
        raise CheckFailed("the total carried forward does not add up")


def read_request(text: str) -> RebateRequest:
    """Read the JSON document. Raise ValueError for bad data."""
    ...


def compute(request: RebateRequest) -> Rebates:
    """The rebates of the year. Raise ValueError when the request must be refused for a reason that no check
    above covers."""
    ...


def write_result(result: Rebates) -> str:
    """The result as one JSON document with the fields of `Rebates`."""
    ...


def yearly_rebates(text: str) -> str:
    """`text` is one JSON document with the fields of `RebateRequest`. Return one JSON document with the
    fields of `Rebates`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
