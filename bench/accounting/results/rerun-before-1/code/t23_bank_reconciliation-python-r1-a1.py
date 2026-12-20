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


_PATTERN = re.compile(r"(?<![A-Za-z0-9])INV-(\d+)(?!\d)", re.IGNORECASE)
_MAX_CHARGE = Decimal("15.00")


def _refs(reference: str) -> list[str]:
    seen: list[str] = []
    for m in _PATTERN.finditer(reference or ""):
        num = "INV-" + m.group(1)
        if num not in seen:
            seen.append(num)
    return seen


def reconcile(payments: list[StatementLine], invoices: list[OpenInvoice]) -> Reconciliation:
    """`payments` are one customer's incoming payments in statement order; `invoices` is
    that customer's open-items list. Invoice numbers are unique."""
    amounts = {inv.number.upper(): inv.open_amount for inv in invoices}
    canon = {inv.number.upper(): inv.number for inv in invoices}
    order = {inv.number.upper(): i for i, inv in enumerate(invoices)}
    open_set = set(amounts)

    results: dict[int, tuple[list[str], Decimal]] = {}
    refs_by_index = [_refs(p.reference) for p in payments]

    # Step 1: by reference
    for idx, p in enumerate(payments):
        refs = refs_by_index[idx]
        if not refs:
            continue
        if not all(r in open_set for r in refs):
            continue
        total = sum((amounts[r] for r in refs), Decimal(0))
        diff = total - p.received
        if diff < 0 or diff > _MAX_CHARGE:
            continue
        for r in refs:
            open_set.discard(r)
        refs_sorted = sorted(refs, key=lambda r: order[r])
        results[idx] = ([canon[r] for r in refs_sorted], diff)

    # Step 2: by amount
    for idx, p in enumerate(payments):
        if refs_by_index[idx]:
            continue
        cands = [k for k in open_set if amounts[k] == p.received]
        if len(cands) == 1:
            k = cands[0]
            open_set.discard(k)
            results[idx] = ([canon[k]], Decimal("0.00"))

    lines: list[LineMatch] = []
    total_charges = Decimal("0.00")
    for idx, p in enumerate(payments):
        invs, ch = results.get(idx, ([], Decimal("0.00")))
        total_charges += ch
        lines.append(LineMatch(id=p.id, invoices=invs, charges=ch))

    still_open = [inv.number for inv in invoices if inv.number.upper() in open_set]
    return Reconciliation(lines=lines, still_open=still_open, charges=total_charges)
