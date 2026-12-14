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


_TOLERANCE = Decimal("15.00")
_ZERO = Decimal("0.00")
_REF_PATTERN = re.compile(r"(?<![A-Za-z0-9])INV-[0-9]+(?![A-Za-z0-9])", re.IGNORECASE)


def reconcile(payments: list[StatementLine], invoices: list[OpenInvoice]) -> Reconciliation:
    """`payments` are one customer's incoming payments in statement order; `invoices` is
    that customer's open-items list. Invoice numbers are unique."""
    index_of: dict[str, int] = {}
    for i, inv in enumerate(invoices):
        index_of[inv.number.upper()] = i

    is_open = [True] * len(invoices)
    lines = [LineMatch(id=p.id, invoices=[], charges=_ZERO) for p in payments]

    def assign(pi: int, idxs: list[int], charge: Decimal) -> None:
        for k in idxs:
            is_open[k] = False
        lines[pi].invoices = [invoices[k].number for k in sorted(idxs)]
        lines[pi].charges = charge

    # Invoice numbers referenced by each payment (full tokens only, normalised to upper case).
    refs: list[set[str]] = []
    for p in payments:
        refs.append({m.group(0).upper() for m in _REF_PATTERN.finditer(p.reference)})

    # Step 1: by reference.
    for pi, p in enumerate(payments):
        if not refs[pi]:
            continue
        idxs: set[int] = set()
        ok = True
        for num in refs[pi]:
            k = index_of.get(num)
            if k is None or not is_open[k]:
                ok = False
                break
            idxs.add(k)
        if not ok:
            continue
        total = sum((invoices[k].open_amount for k in idxs), Decimal(0))
        diff = total - p.received
        if diff == 0:
            charge = _ZERO
        elif Decimal(0) < diff <= _TOLERANCE:
            charge = diff
        else:
            continue
        assign(pi, list(idxs), charge)

    # Step 2: by amount, only for payments without an invoice number in the reference.
    for pi, p in enumerate(payments):
        if refs[pi]:
            continue
        candidates = [
            k for k in range(len(invoices))
            if is_open[k] and invoices[k].open_amount == p.received
        ]
        if len(candidates) == 1:
            assign(pi, candidates, _ZERO)

    still_open = [inv.number for k, inv in enumerate(invoices) if is_open[k]]
    total_charges = sum((line.charges for line in lines), _ZERO)

    return Reconciliation(lines=lines, still_open=still_open, charges=total_charges)
