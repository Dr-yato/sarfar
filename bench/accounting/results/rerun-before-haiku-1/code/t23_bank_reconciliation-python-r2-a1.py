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
_CENT = Decimal("0.01")
_INV_RE = re.compile(r"(?<![A-Za-z0-9])INV-\d+(?![A-Za-z0-9])", re.IGNORECASE)


def reconcile(payments: list[StatementLine], invoices: list[OpenInvoice]) -> Reconciliation:
    """`payments` are one customer's incoming payments in statement order; `invoices` is
    that customer's open-items list. Invoice numbers are unique."""
    # Normalized (upper-case) key -> position in open-items list, amount, original name.
    position = {}
    amounts = {}
    names = {}
    for i, inv in enumerate(invoices):
        key = inv.number.upper()
        position[key] = i
        amounts[key] = inv.open_amount
        names[key] = inv.number

    still = set(position)  # keys of invoices still open
    matches: list[LineMatch | None] = [None] * len(payments)

    # Step 1: payments whose reference contains invoice numbers.
    for idx, line in enumerate(payments):
        refs: list[str] = []
        for tok in _INV_RE.findall(line.reference):
            key = tok.upper()
            if key not in refs:
                refs.append(key)
        if not refs:
            continue
        if not all(k in still for k in refs):
            continue
        total = sum((amounts[k] for k in refs), Decimal("0"))
        diff = total - line.received
        if diff < 0 or diff > _TOLERANCE:
            continue
        settled = sorted(refs, key=lambda k: position[k])
        for k in settled:
            still.discard(k)
        matches[idx] = LineMatch(
            id=line.id,
            invoices=[names[k] for k in settled],
            charges=diff.quantize(_CENT),
        )

    # Step 2: payments with no invoice number in the reference, matched by amount.
    for idx, line in enumerate(payments):
        if matches[idx] is not None or _INV_RE.search(line.reference):
            continue
        candidates = [
            k for k in position
            if k in still and amounts[k] == line.received
        ]
        if len(candidates) == 1:
            k = candidates[0]
            still.discard(k)
            matches[idx] = LineMatch(
                id=line.id,
                invoices=[names[k]],
                charges=_ZERO,
            )

    lines: list[LineMatch] = []
    for idx, line in enumerate(payments):
        m = matches[idx]
        if m is None:
            m = LineMatch(id=line.id, invoices=[], charges=_ZERO)
        lines.append(m)

    still_open = [inv.number for inv in invoices if inv.number.upper() in still]
    total_charges = sum((m.charges for m in lines), _ZERO)

    return Reconciliation(lines=lines, still_open=still_open, charges=total_charges)
