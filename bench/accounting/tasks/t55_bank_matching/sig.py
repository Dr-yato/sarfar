from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from typing import Optional

# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a value that may be absent (`Optional`) is null; in a document that comes in it may also be left out


class CheckFailed(Exception):
    """The result breaks a rule: the program is wrong, not the request."""


@dataclass
class Line:
    line_id: str
    customer_id: Optional[str]    # None when the bank does not tell us who paid
    amount: Decimal          # EUR, negative for money out
    references: list[str]    # the invoice numbers the payer names

    def __post_init__(self):
        if not self.amount != 0:
            raise ValueError("the amount of a line must not be zero")
        if not numbers_are_different(self.references):
            raise ValueError("a line names a number twice")


@dataclass
class Invoice:
    number: str
    customer_id: str
    due_on: date
    original: Decimal        # EUR, the amount of the invoice
    open: Decimal            # EUR, what is open before the statement

    def __post_init__(self):
        if not (self.open > 0 and self.open <= self.original):
            raise ValueError("the open amount must be above zero and not above the original amount")


@dataclass
class StatementRequest:      # the document that comes in
    opening_balance: Decimal # EUR
    closing_balance: Decimal # EUR
    tolerance_amount: Decimal     # EUR
    tolerance_pct: Decimal   # percent
    lines: list[Line]
    invoices: list[Invoice]


@dataclass
class Payment:
    number: str              # the invoice
    paid: Decimal            # EUR
    written_off: Decimal     # EUR


@dataclass
class MatchedLine:
    line_id: str
    payments: list[Payment]  # in the order in which the invoices were paid
    unapplied: Decimal       # EUR


@dataclass
class InvoiceState:
    number: str
    open: Decimal            # EUR, what is open after the statement


@dataclass
class Matching:              # the document to return
    lines: list[MatchedLine] # one for each line, in the order of the statement
    invoices: list[InvoiceState]  # one for each invoice, in the order of the request
    total_written_off: Decimal    # EUR
    total_unapplied: Decimal # EUR, of money in only


def numbers_are_different(numbers: list[str]) -> bool:
    return len(set(numbers)) == len(numbers)


def lines_are_different(lines: list[Line]) -> bool:
    return len({l.line_id for l in lines}) == len(lines)


def invoices_are_different(invoices: list[Invoice]) -> bool:
    return len({v.number for v in invoices}) == len(invoices)


def lines_match(matched: list[MatchedLine], lines: list[Line]) -> bool:
    return [m.line_id for m in matched] == [l.line_id for l in lines]


def invoices_match(states: list[InvoiceState], invoices: list[Invoice]) -> bool:
    return [s.number for s in states] == [v.number for v in invoices]


def lines_add_up(matched: list[MatchedLine], lines: list[Line]) -> bool:
    """What a line pays and what stays unapplied are the amount of the line."""
    return all(sum(p.paid for p in m.payments) + m.unapplied == l.amount for m, l in zip(matched, lines))


def nothing_overspent(matched: list[MatchedLine], lines: list[Line]) -> bool:
    """Money in never pays more than there is, and money out pays nothing."""
    return all(m.unapplied >= 0 if l.amount > 0 else not m.payments for m, l in zip(matched, lines))


def payments_in_order(matched: list[MatchedLine]) -> bool:
    """Every payment is above zero, no write-off is negative, and no line pays an invoice twice."""
    return all(p.paid > 0 and p.written_off >= 0 for m in matched for p in m.payments) and all(
        len({p.number for p in m.payments}) == len(m.payments) for m in matched)


def payments_are_known(matched: list[MatchedLine], invoices: list[Invoice]) -> bool:
    return {p.number for m in matched for p in m.payments} <= {v.number for v in invoices}


def invoices_add_up(result: Matching, invoices: list[Invoice]) -> bool:
    """What was open is paid, written off, or still open."""
    gone = {v.number: Decimal(0) for v in invoices}
    for m in result.lines:
        for p in m.payments:
            gone[p.number] += p.paid + p.written_off
    return all(v.open - gone[v.number] == s.open for v, s in zip(invoices, result.invoices))


def write_offs_are_small(matched: list[MatchedLine], tolerance_amount: Decimal) -> bool:
    """Nothing is written off above the tolerance amount."""
    return all(p.written_off <= tolerance_amount for m in matched for p in m.payments)


def total_written_off(matched: list[MatchedLine]) -> Decimal:
    return sum((p.written_off for m in matched for p in m.payments), Decimal(0))


def check_request(request: StatementRequest) -> None:
    if not request.tolerance_amount >= 0:
        raise ValueError("the tolerance amount must not be negative")
    if not (request.tolerance_pct >= 0 and request.tolerance_pct <= 100):
        raise ValueError("the tolerance percentage must be from 0 to 100")
    if not lines_are_different(request.lines):
        raise ValueError("a line is there twice")
    if not invoices_are_different(request.invoices):
        raise ValueError("an invoice is there twice")
    if not sum(l.amount for l in request.lines) + request.opening_balance == request.closing_balance:
        raise ValueError("the lines do not lead from the opening to the closing balance")


def check_result(request: StatementRequest, result: Matching) -> None:
    if not lines_match(result.lines, request.lines):
        raise CheckFailed("the lines are not those of the statement in their order")
    if not invoices_match(result.invoices, request.invoices):
        raise CheckFailed("the invoices are not those of the request in their order")
    if not payments_in_order(result.lines):
        raise CheckFailed("a payment is not above zero, a write-off is negative, or a line pays an invoice twice")
    if not payments_are_known(result.lines, request.invoices):
        raise CheckFailed("a payment is for an invoice that is not in the request")
    if not nothing_overspent(result.lines, request.lines):
        raise CheckFailed("a line pays more than there is, or money out pays an invoice")
    if not lines_add_up(result.lines, request.lines):
        raise CheckFailed("the parts of a line do not add up")
    if not all(s.open >= 0 for s in result.invoices):
        raise CheckFailed("an invoice is overpaid")
    if not invoices_add_up(result, request.invoices):
        raise CheckFailed("the parts of an invoice do not add up")
    if not write_offs_are_small(result.lines, request.tolerance_amount):
        raise CheckFailed("more than the tolerance amount is written off")
    if not result.total_written_off == total_written_off(result.lines):
        raise CheckFailed("the total written off does not add up")
    if not result.total_unapplied == sum(max(m.unapplied, Decimal(0)) for m in result.lines):
        raise CheckFailed("the total unapplied does not add up")


def read_request(text: str) -> StatementRequest:
    """Read the JSON document. Raise ValueError for bad data."""
    ...


def compute(request: StatementRequest) -> Matching:
    """The matching of a statement that `check_request` has accepted."""
    ...


def write_result(result: Matching) -> str:
    """The result as one JSON document with the fields of `Matching`."""
    ...


def match_statement(text: str) -> str:
    """`text` is one JSON document with the fields of `StatementRequest`. Return one JSON document with the
    fields of `Matching`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
