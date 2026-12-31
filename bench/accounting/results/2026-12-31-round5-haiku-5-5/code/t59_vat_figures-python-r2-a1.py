from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from enum import Enum
import json
import re
from calendar import monthrange
from decimal import ROUND_DOWN, ROUND_HALF_UP, InvalidOperation, localcontext

# How the JSON documents write values:
#   an amount of money (`Decimal` marked EUR below) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a `DocumentKind` is the string of its value: "SalesInvoice"


class DocumentKind(Enum):
    SALES_INVOICE = "SalesInvoice"
    SALES_CREDIT_NOTE = "SalesCreditNote"
    PURCHASE_INVOICE = "PurchaseInvoice"
    PURCHASE_CREDIT_NOTE = "PurchaseCreditNote"


@dataclass
class Document:
    number: str
    kind: DocumentKind
    supplied: date           # the day of the supply
    dated: date              # the day we issued it; for a purchase, the day we received it
    net: Decimal             # EUR, never negative, also for a credit note
    rate: Decimal            # percent
    vat: Decimal             # EUR, as printed

    def __post_init__(self):
        if not (self.net >= 0 and self.vat >= 0):
            raise ValueError("the amounts of a document must not be negative")


@dataclass
class BadDebt:
    invoice: str
    due: date
    written_off: date
    unpaid: Decimal          # EUR, VAT included
    rate: Decimal            # percent

    def __post_init__(self):
        if not self.unpaid > 0:
            raise ValueError("the unpaid amount must be above zero")
        if not self.written_off >= self.due:
            raise ValueError("an invoice must not be written off before it is due")


@dataclass
class Correction:
    period_end: date         # the last day of the earlier period
    amount: Decimal          # EUR, above zero when we still owe VAT, below zero when we paid too much


@dataclass
class VatRequest:            # the document that comes in
    period_start: date
    period_end: date
    rates: list[Decimal]     # the VAT rates in force, in percent
    documents: list[Document]
    bad_debts: list[BadDebt]
    corrections: list[Correction]
    correction_limit: Decimal   # EUR


@dataclass
class RateLine:
    rate: Decimal
    base: Decimal            # EUR, whole euros
    tax: Decimal             # EUR


@dataclass
class VatReturn:             # the document to return
    rates: list[RateLine]    # one for each rate of the request, in that order
    output_tax: Decimal      # EUR
    input_tax: Decimal       # EUR
    corrections: Decimal     # EUR
    payable: Decimal         # EUR, negative when the tax office owes us
    reported: list[str]      # numbers of the documents of this period
    left_out: list[str]      # numbers of the other documents
    debts_relieved: list[str]
    debts_waiting: list[str]


class CheckFailed(Exception):
    """The result breaks a rule: the program is wrong, not the request."""


def distinct(names: list[str]) -> bool:
    return len(set(names)) == len(names)


def no_rate_twice(rates: list[Decimal]) -> bool:
    return len(set(rates)) == len(rates)


def rates_listed(documents: list[Document], bad_debts: list[BadDebt], rates: list[Decimal]) -> bool:
    return all(d.rate in rates for d in documents) and all(b.rate in rates for b in bad_debts)


def shared_out(all_names: list[str], first: list[str], second: list[str]) -> bool:
    """Every name of `all_names` is in exactly one of the two lists, and both keep the order of `all_names`."""
    i = j = 0
    for n in all_names:
        if i < len(first) and first[i] == n:
            i += 1
        elif j < len(second) and second[j] == n:
            j += 1
        else:
            return False
    return i == len(first) and j == len(second)


def whole_euros(m: Decimal) -> bool:
    return m % 1 == 0


def check_request(request: VatRequest) -> None:
    r = request
    if not r.period_start <= r.period_end:
        raise ValueError("the period must not end before it starts")
    if not (len(r.rates) >= 1 and all(0 <= x <= 100 for x in r.rates)):
        raise ValueError("there must be rates, from 0 to 100 percent")
    if not no_rate_twice(r.rates):
        raise ValueError("a rate is given twice")
    if not distinct([d.number for d in r.documents]):
        raise ValueError("a document number is given twice")
    if not distinct([b.invoice for b in r.bad_debts]):
        raise ValueError("a bad debt is given twice")
    if not rates_listed(r.documents, r.bad_debts, r.rates):
        raise ValueError("a rate that is not one of the rates in force")
    if not all(c.period_end < r.period_start for c in r.corrections):
        raise ValueError("a correction must be of an earlier period")
    if not r.correction_limit >= 0:
        raise ValueError("the limit must not be negative")


def check_result(request: VatRequest, result: VatReturn) -> None:
    if not [r.rate for r in result.rates] == request.rates:
        raise CheckFailed("there must be one line for each rate, in the order of the request")
    if not all(whole_euros(r.base) for r in result.rates):
        raise CheckFailed("a base must be in whole euros")
    if not all(r.tax == 0 or (r.tax > 0) == (r.base > 0) and r.base != 0 for r in result.rates):
        raise CheckFailed("a tax must have the sign of its base")
    if not result.output_tax == sum(r.tax for r in result.rates):
        raise CheckFailed("the output tax must be the sum of the lines")
    if not result.corrections == sum(c.amount for c in request.corrections):
        raise CheckFailed("the corrections must be the sum of those in the request")
    if not result.payable == result.output_tax - result.input_tax + result.corrections:
        raise CheckFailed("payable must be output tax less input tax plus corrections")
    if not shared_out([d.number for d in request.documents], result.reported, result.left_out):
        raise CheckFailed("every document must be either reported or left out, in order")
    if not shared_out([b.invoice for b in request.bad_debts], result.debts_relieved, result.debts_waiting):
        raise CheckFailed("every bad debt must be either relieved or waiting, in order")


# ---------------------------------------------------------------- helpers

CENT = Decimal("0.01")
WHOLE = Decimal(1)
ZERO = Decimal(0)


def unique(pairs):              # refuses a key written twice
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a key is written twice")
    return d


def fields(v, required, optional=()):   # an object with these keys and no others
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


def read_document(v) -> Document:
    fields(v, ("number", "kind", "supplied", "dated", "net", "rate", "vat"))
    return Document(
        number=typed(v["number"], str),
        kind=DocumentKind(typed(v["kind"], str)),
        supplied=read_date(v["supplied"]),
        dated=read_date(v["dated"]),
        net=read_eur(v["net"]),
        rate=read_decimal(v["rate"]),
        vat=read_eur(v["vat"]),
    )


def read_bad_debt(v) -> BadDebt:
    fields(v, ("invoice", "due", "written_off", "unpaid", "rate"))
    return BadDebt(
        invoice=typed(v["invoice"], str),
        due=read_date(v["due"]),
        written_off=read_date(v["written_off"]),
        unpaid=read_eur(v["unpaid"]),
        rate=read_decimal(v["rate"]),
    )


def read_correction(v) -> Correction:
    fields(v, ("period_end", "amount"))
    return Correction(period_end=read_date(v["period_end"]), amount=read_eur(v["amount"]))


def add_months(d: date, n: int) -> date:      # the last day when the month is too short
    y, m = divmod(d.year * 12 + d.month - 1 + n, 12)
    return date(y, m + 1, min(d.day, monthrange(y, m + 1)[1]))


def six_months_on(d: date) -> date | None:
    try:
        return add_months(d, 6)
    except ValueError:
        return None


def relief_of(b: BadDebt) -> Decimal:
    # the net amount in the unpaid amount: unpaid / (1 + rate/100), rounded commercially to the cent
    return (b.unpaid * 100 / (100 + b.rate)).quantize(CENT, rounding=ROUND_HALF_UP)


def deciding_day(d: Document) -> date:
    if d.kind is DocumentKind.SALES_INVOICE:
        return d.supplied
    if d.kind is DocumentKind.PURCHASE_INVOICE:
        return max(d.supplied, d.dated)
    # sales credit notes and purchase credit notes: the day we issued or received them
    return d.dated


def _compute(r: VatRequest) -> VatReturn:
    total = sum((c.amount for c in r.corrections), ZERO)
    if abs(total) > r.correction_limit:
        raise ValueError("the corrections are more than the limit")

    in_docs = []
    left_out = []
    for d in r.documents:
        if r.period_start <= deciding_day(d) <= r.period_end:
            in_docs.append(d)
        else:
            left_out.append(d.number)

    relieved = []
    waiting = []
    for b in r.bad_debts:
        due6 = six_months_on(b.due)
        if b.written_off <= r.period_end and due6 is not None and r.period_end >= due6:
            relieved.append(b)
        else:
            waiting.append(b.invoice)

    lines = []
    for rate in r.rates:
        sales = sum((d.net for d in in_docs
                     if d.kind is DocumentKind.SALES_INVOICE and d.rate == rate), ZERO)
        credits = sum((d.net for d in in_docs
                       if d.kind is DocumentKind.SALES_CREDIT_NOTE and d.rate == rate), ZERO)
        relief = sum((relief_of(b) for b in relieved if b.rate == rate), ZERO)
        # the base is cut to whole euros, toward zero
        base = (sales - credits - relief).quantize(WHOLE, rounding=ROUND_DOWN) + ZERO
        tax = (base * rate / Decimal(100)).quantize(CENT, rounding=ROUND_HALF_UP) + ZERO
        lines.append(RateLine(rate=rate, base=base, tax=tax))

    output = sum((x.tax for x in lines), ZERO) + ZERO
    input_tax = (sum((d.vat for d in in_docs if d.kind is DocumentKind.PURCHASE_INVOICE), ZERO)
                 - sum((d.vat for d in in_docs if d.kind is DocumentKind.PURCHASE_CREDIT_NOTE), ZERO)) + ZERO
    corrections = total + ZERO
    payable = (output - input_tax + corrections) + ZERO

    return VatReturn(
        rates=lines,
        output_tax=output,
        input_tax=input_tax,
        corrections=corrections,
        payable=payable,
        reported=[d.number for d in in_docs],
        left_out=left_out,
        debts_relieved=[b.invoice for b in relieved],
        debts_waiting=waiting,
    )


def _eur(d: Decimal) -> dict:
    return {"amount": str(d.quantize(CENT, rounding=ROUND_HALF_UP) + ZERO), "currency": "EUR"}


# ---------------------------------------------------------------- required functions

def read_request(text: str) -> VatRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    try:
        raw = json.loads(text, object_pairs_hook=unique, parse_float=Decimal)
    except RecursionError:
        raise ValueError("the document is nested too deeply")
    doc = fields(raw, ("period_start", "period_end", "rates", "documents",
                       "bad_debts", "corrections", "correction_limit"))
    return VatRequest(
        period_start=read_date(doc["period_start"]),
        period_end=read_date(doc["period_end"]),
        rates=[read_decimal(x) for x in typed(doc["rates"], list)],
        documents=[read_document(x) for x in typed(doc["documents"], list)],
        bad_debts=[read_bad_debt(x) for x in typed(doc["bad_debts"], list)],
        corrections=[read_correction(x) for x in typed(doc["corrections"], list)],
        correction_limit=read_eur(doc["correction_limit"]),
    )


def compute(request: VatRequest) -> VatReturn:
    """Work out the return. Raise ValueError when the request must be refused."""
    try:
        with localcontext() as ctx:
            ctx.prec = 80
            return _compute(request)
    except (InvalidOperation, ZeroDivisionError) as e:
        raise ValueError("an amount is out of range") from e


def write_result(result: VatReturn) -> str:
    """Write the result as one JSON document with the fields of `VatReturn`."""
    return json.dumps({
        "rates": [{"rate": str(x.rate + ZERO), "base": _eur(x.base), "tax": _eur(x.tax)}
                  for x in result.rates],
        "output_tax": _eur(result.output_tax),
        "input_tax": _eur(result.input_tax),
        "corrections": _eur(result.corrections),
        "payable": _eur(result.payable),
        "reported": list(result.reported),
        "left_out": list(result.left_out),
        "debts_relieved": list(result.debts_relieved),
        "debts_waiting": list(result.debts_waiting),
    })


def vat_return(text: str) -> str:
    """`text` is one JSON document with the fields of `VatRequest`. Return one JSON document with the
    fields of `VatReturn`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
