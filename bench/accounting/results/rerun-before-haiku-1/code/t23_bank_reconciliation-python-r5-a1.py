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


_INVOICE_RE = re.compile(r"(?<![A-Za-z0-9])INV-[0-9]+(?![A-Za-z0-9])", re.IGNORECASE)
_TOLERANCE = Decimal("15.00")


def _referenced(reference: str) -> list[str]:
    """Distinct invoice numbers in the reference, upper-cased, in order of appearance."""
    found = [m.group(0).upper() for m in _INVOICE_RE.finditer(reference)]
    return list(dict.fromkeys(found))


def reconcile(payments: list[StatementLine], invoices: list[OpenInvoice]) -> Reconciliation:
    """`payments` are one customer's incoming payments in statement order; `invoices` is
    that customer's open-items list. Invoice numbers are unique."""
    position: dict[str, int] = {}
    for idx, inv in enumerate(invoices):
        position[inv.number.upper()] = idx

    refs_per_line = [_referenced(p.reference) for p in payments]
    settled: set[int] = set()
    # per payment position: (settled invoice indices, charges)
    found: list[tuple[list[int], Decimal]] = [([], Decimal("0")) for _ in payments]

    # Step 1: payments whose reference contains invoice numbers.
    for pos, payment in enumerate(payments):
        refs = refs_per_line[pos]
        if not refs:
            continue
        indices: list[int] = []
        eligible = True
        for ref in refs:
            idx = position.get(ref)
            if idx is None or idx in settled:
                eligible = False
                break
            indices.append(idx)
        if not eligible:
            continue
        total = sum((invoices[i].open_amount for i in indices), Decimal("0"))
        difference = total - payment.received
        if difference < 0 or difference > _TOLERANCE:
            continue
        settled.update(indices)
        found[pos] = (indices, difference)

    # Step 2: payments with no invoice number in the reference, matched by exact amount.
    for pos, payment in enumerate(payments):
        if refs_per_line[pos]:
            continue
        candidates = [
            i for i, inv in enumerate(invoices)
            if i not in settled and inv.open_amount == payment.received
        ]
        if len(candidates) == 1:
            settled.add(candidates[0])
            found[pos] = ([candidates[0]], Decimal("0"))

    lines: list[LineMatch] = []
    total_charges = Decimal("0")
    for pos, payment in enumerate(payments):
        indices, charges = found[pos]
        ordered = sorted(indices)
        lines.append(LineMatch(
            id=payment.id,
            invoices=[invoices[i].number for i in ordered],
            charges=charges,
        ))
        total_charges += charges

    still_open = [inv.number for i, inv in enumerate(invoices) if i not in settled]

    return Reconciliation(lines=lines, still_open=still_open, charges=total_charges)
