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


_INV_RE = re.compile(r"(?<![A-Z0-9])INV-[0-9]+(?![A-Z0-9])")
_MAX_CHARGE = Decimal("15.00")


def _referenced_invoices(reference: str, open_numbers_upper: list[str]) -> set[str]:
    """Return the canonical (upper-case) invoice numbers mentioned in a reference.
    A number counts only as a whole token, so INV-104 is not found in INV-1043."""
    text = reference.upper()
    found = {m.group(0) for m in _INV_RE.finditer(text)}
    for num in open_numbers_upper:
        pattern = r"(?<![A-Z0-9])" + re.escape(num) + r"(?![A-Z0-9])"
        if re.search(pattern, text):
            found.add(num)
    return found


def reconcile(payments: list[StatementLine], invoices: list[OpenInvoice]) -> Reconciliation:
    """`payments` are one customer's incoming payments in statement order; `invoices` is
    that customer's open-items list. Invoice numbers are unique."""
    index_of = {inv.number.upper(): i for i, inv in enumerate(invoices)}
    open_numbers_upper = list(index_of.keys())

    is_open = [True] * len(invoices)
    refs = [_referenced_invoices(p.reference, open_numbers_upper) for p in payments]
    line_invoices: list[list[int]] = [[] for _ in payments]
    line_charges: list[Decimal] = [Decimal(0) for _ in payments]

    # Step 1: payments whose reference names one or more invoices.
    for pi, payment in enumerate(payments):
        referenced = refs[pi]
        if not referenced:
            continue

        idxs: list[int] = []
        settleable = True
        for canon in referenced:
            ii = index_of.get(canon)
            if ii is None or not is_open[ii]:
                settleable = False
                break
            idxs.append(ii)
        if not settleable:
            continue

        total = sum((invoices[i].open_amount for i in idxs), Decimal(0))
        shortfall = total - payment.received
        if shortfall < 0 or shortfall > _MAX_CHARGE:
            continue

        for i in idxs:
            is_open[i] = False
        line_invoices[pi] = sorted(idxs)
        line_charges[pi] = shortfall

    # Step 2: payments with no invoice number in the reference, matched by amount.
    for pi, payment in enumerate(payments):
        if refs[pi]:
            continue
        candidates = [
            i for i, inv in enumerate(invoices)
            if is_open[i] and inv.open_amount == payment.received
        ]
        if len(candidates) != 1:
            continue
        i = candidates[0]
        is_open[i] = False
        line_invoices[pi] = [i]

    lines = [
        LineMatch(
            id=payment.id,
            invoices=[invoices[i].number for i in line_invoices[pi]],
            charges=line_charges[pi],
        )
        for pi, payment in enumerate(payments)
    ]
    still_open = [inv.number for i, inv in enumerate(invoices) if is_open[i]]
    total_charges = sum(line_charges, Decimal(0))

    return Reconciliation(lines=lines, still_open=still_open, charges=total_charges)
