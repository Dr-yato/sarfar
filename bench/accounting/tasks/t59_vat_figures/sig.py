from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from enum import Enum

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


def read_request(text: str) -> VatRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    ...


def compute(request: VatRequest) -> VatReturn:
    """Work out the return. Raise ValueError when the request must be refused."""
    ...


def write_result(result: VatReturn) -> str:
    """Write the result as one JSON document with the fields of `VatReturn`."""
    ...


def vat_return(text: str) -> str:
    """`text` is one JSON document with the fields of `VatRequest`. Return one JSON document with the
    fields of `VatReturn`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
