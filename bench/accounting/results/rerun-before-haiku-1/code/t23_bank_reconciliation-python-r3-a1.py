import re
from dataclasses import dataclass
from decimal import Decimal


@dataclass
class StatementLine:
    id: int
    received: Decimal    # EUR, always positive
    reference: str       # the payer's text, words separated by single spaces; may be ""


@dataclass
class OpenInvoice:
    number: str          # e.g. "INV-1043"
    open_amount: Decimal # EUR, always positive


@dataclass
class LineMatch:
    id: int
    invoices: list[str]  # the invoices this line settles; empty when it stays unmatched
    charges: Decimal     # bank charges booked for this line (0 when none)


@dataclass
class Reconciliation:
    lines: list[LineMatch]   # one per statement line, in statement order
    still_open: list[str]    # invoices left open, in the order of the open-items list
    charges: Decimal         # total bank charges


_GENERIC_INVOICE = re.compile(r"(?<![A-Za-z0-9])INV-[0-9]+(?![A-Za-z0-9])", re.IGNORECASE)
_MAX_CHARGE = Decimal("15.00")


def _mentioned(reference: str, invoices: list[OpenInvoice]) -> set[str]:
    """Return the upper-cased invoice numbers that appear in the reference as whole tokens."""
    found = {m.group(0).upper() for m in _GENERIC_INVOICE.finditer(reference)}
    for inv in invoices:
        pattern = re.compile(
            r"(?<![A-Za-z0-9])" + re.escape(inv.number) + r"(?![A-Za-z0-9])",
            re.IGNORECASE,
        )
        if pattern.search(reference):
            found.add(inv.number.upper())
    return found


def reconcile(payments: list[StatementLine], invoices: list[OpenInvoice]) -> Reconciliation:
    """`payments` are one customer's incoming payments in statement order; `invoices` is
    that customer's open-items list. Invoice numbers are unique."""
    index = {inv.number.upper(): i for i, inv in enumerate(invoices)}
    still_open = [True] * len(invoices)

    mentions = [_mentioned(p.reference, invoices) for p in payments]

    # Per-payment results, indexed by position in the statement.
    matched_idx: list[list[int]] = [[] for _ in payments]
    charges: list[Decimal] = [Decimal("0.00") for _ in payments]

    # Step 1: by reference.
    for pos, line in enumerate(payments):
        mentioned = mentions[pos]
        if not mentioned:
            continue
        if any(n not in index for n in mentioned):
            continue  # references an invoice that is not in the open-items list
        idxs = sorted(index[n] for n in mentioned)
        if not all(still_open[i] for i in idxs):
            continue  # at least one invoice is not open any more
        total = sum((invoices[i].open_amount for i in idxs), Decimal("0.00"))
        difference = total - line.received
        if difference < 0 or difference > _MAX_CHARGE:
            continue  # overpayment, or a shortfall beyond the bank-charge allowance
        for i in idxs:
            still_open[i] = False
        matched_idx[pos] = idxs
        charges[pos] = difference

    # Step 2: by amount, only for payments with no invoice number in the reference.
    for pos, line in enumerate(payments):
        if mentions[pos]:
            continue
        candidates = [
            i for i, inv in enumerate(invoices)
            if still_open[i] and inv.open_amount == line.received
        ]
        if len(candidates) != 1:
            continue
        i = candidates[0]
        still_open[i] = False
        matched_idx[pos] = [i]

    lines = [
        LineMatch(
            id=line.id,
            invoices=[invoices[i].number for i in matched_idx[pos]],
            charges=charges[pos],
        )
        for pos, line in enumerate(payments)
    ]
    remaining = [inv.number for i, inv in enumerate(invoices) if still_open[i]]
    total_charges = sum((c for c in charges), Decimal("0.00"))
    return Reconciliation(lines=lines, still_open=remaining, charges=total_charges)
