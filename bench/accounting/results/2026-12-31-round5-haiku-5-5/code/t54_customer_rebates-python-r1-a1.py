import json
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext
from typing import Optional

CENT = Decimal("0.01")
ZERO_EUR = Decimal("0.00")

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


# ---- reading and writing helpers ----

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
        raise ValueError(f"not a decimal with at most {places} places: {v}")
    return Decimal(v)


def read_eur(v):                 # {"amount": "19.99", "currency": "EUR"}
    fields(v, ("amount", "currency"))
    if v["currency"] != "EUR":
        raise ValueError("expected an amount in EUR")
    return read_decimal(v["amount"], 2)


def read_date(v):                # exactly YYYY-MM-DD
    d = date.fromisoformat(typed(v, str))
    if d.isoformat() != v:
        raise ValueError(f"not YYYY-MM-DD: {v}")
    return d


def read_tier(v):
    fields(v, ("start", "pct"))
    return Tier(read_eur(v["start"]), read_decimal(v["pct"]))


def read_customer(v):
    fields(v, ("customer_id", "joined_on", "guaranteed_minimum", "paid_on_account"))
    return Customer(typed(v["customer_id"], str),
                    read_date(v["joined_on"]),
                    read_eur(v["guaranteed_minimum"]),
                    read_eur(v["paid_on_account"]))


def read_document(v):
    fields(v, ("number", "customer_id", "kind", "dated", "amount"), ("invoice_number",))
    inv = v.get("invoice_number")
    if inv is not None:
        typed(inv, str)
    return Document(typed(v["number"], str),
                    typed(v["customer_id"], str),
                    typed(v["kind"], str),
                    read_date(v["dated"]),
                    read_eur(v["amount"]),
                    inv)


def write_eur(d: Decimal) -> dict:
    # adding Decimal(0) turns a negative zero into a plain zero
    return {"amount": str(d.quantize(CENT, rounding=ROUND_HALF_UP) + Decimal(0)), "currency": "EUR"}


# ---- the computation ----

def tier_rebate(turnover: Decimal, tiers: list[Tier]) -> Decimal:
    """Each tier pays its percentage on the part of the turnover above its start, up to the next start."""
    with localcontext() as ctx:
        ctx.prec = 60
        total = Decimal(0)
        for i, t in enumerate(tiers):
            upper = turnover if i + 1 == len(tiers) else min(turnover, tiers[i + 1].start)
            part = upper - t.start
            if part > 0:
                total += part * t.pct
        return (total / 100).quantize(CENT, rounding=ROUND_HALF_UP)


def minimum_for(c: Customer, year: int) -> Decimal:
    """The guaranteed minimum, reduced to the months from joining to December in the year of joining."""
    if c.joined_on.year == year:
        months = 13 - c.joined_on.month
        with localcontext() as ctx:
            ctx.prec = 60
            share = c.guaranteed_minimum * months / 12
            return share.quantize(CENT, rounding=ROUND_HALF_UP)
    return c.guaranteed_minimum.quantize(CENT, rounding=ROUND_HALF_UP)


def read_request(text: str) -> RebateRequest:
    """Read the JSON document. Raise ValueError for bad data."""
    doc = fields(json.loads(text, object_pairs_hook=unique, parse_float=Decimal),
                 ("for_year", "tiers", "customers", "documents"))
    for_year = typed(doc["for_year"], int)
    tiers = [read_tier(v) for v in typed(doc["tiers"], list)]
    customers = [read_customer(v) for v in typed(doc["customers"], list)]
    documents = [read_document(v) for v in typed(doc["documents"], list)]
    return RebateRequest(for_year, tiers, customers, documents)


def compute(request: RebateRequest) -> Rebates:
    """The rebates of the year. Raise ValueError when the request must be refused."""
    # Returns are checked against their invoices across all years, whether or not they count.
    invoices = {d.number: d for d in request.documents if d.kind == "invoice"}
    returned: dict[str, Decimal] = {}
    for d in request.documents:
        if d.kind == "return":
            returned[d.invoice_number] = returned.get(d.invoice_number, Decimal(0)) + d.amount
    for number, total in returned.items():
        inv = invoices.get(number)
        if inv is None:
            raise ValueError("a return names no invoice of the request")
        if total > inv.amount:
            raise ValueError(f"the returns of invoice {number} are more than the invoice")

    rows: list[Row] = []
    for c in request.customers:
        counted = [d for d in request.documents
                   if d.kind == "invoice"
                   and d.customer_id == c.customer_id
                   and d.dated.year == request.for_year
                   and d.dated >= c.joined_on]
        turnover = sum((d.amount - returned.get(d.number, Decimal(0)) for d in counted),
                       Decimal(0)).quantize(CENT)

        tier = tier_rebate(turnover, request.tiers)
        if turnover == 0:
            rebate = ZERO_EUR
        else:
            rebate = max(tier, minimum_for(c, request.for_year))

        diff = rebate - c.paid_on_account
        if diff > 0:
            to_pay = diff
            carried = ZERO_EUR
        else:
            to_pay = ZERO_EUR
            carried = ZERO_EUR if diff == 0 else -diff

        rows.append(Row(
            customer_id=c.customer_id,
            turnover=turnover,
            tier_rebate=tier,
            rebate=rebate,
            to_pay=to_pay,
            carried_forward=carried,
        ))

    total_to_pay = sum((r.to_pay for r in rows), Decimal(0))
    total_carried = sum((r.carried_forward for r in rows), Decimal(0))
    return Rebates(rows=rows, total_to_pay=total_to_pay, total_carried_forward=total_carried)


def write_result(result: Rebates) -> str:
    """The result as one JSON document with the fields of `Rebates`."""
    return json.dumps({
        "rows": [
            {
                "customer_id": r.customer_id,
                "turnover": write_eur(r.turnover),
                "tier_rebate": write_eur(r.tier_rebate),
                "rebate": write_eur(r.rebate),
                "to_pay": write_eur(r.to_pay),
                "carried_forward": write_eur(r.carried_forward),
            }
            for r in result.rows
        ],
        "total_to_pay": write_eur(result.total_to_pay),
        "total_carried_forward": write_eur(result.total_carried_forward),
    })


def yearly_rebates(text: str) -> str:
    """`text` is one JSON document with the fields of `RebateRequest`. Return one JSON document with the
    fields of `Rebates`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
